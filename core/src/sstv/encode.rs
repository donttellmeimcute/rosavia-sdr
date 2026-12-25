use super::{
    find,
    modes::{Part, Scan},
    Mode,
};
use anyhow::{ensure, Context, Result};
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub enum Carrier {
    Fm(f32),
    Am,
    Usb,
    Lsb,
}

impl Carrier {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "FM" => Some(Self::Fm(2500.)),
            "FM25" => Some(Self::Fm(5000.)),
            "AM" => Some(Self::Am),
            "USB" => Some(Self::Usb),
            "LSB" => Some(Self::Lsb),
            _ => None,
        }
    }
}

// La fase de los tonos y el reloj de muestra se conservan entre segmentos,
// líneas y bloques IIOD. Solo se sintetiza una imagen por pulsación.
pub struct Signal {
    pub mode: &'static Mode,
    pixels: Vec<u8>,
    carrier: Carrier,
    header: Scan,
    position: usize,
    line: Option<usize>,
    time: f64,
    start: f64,
    end: f64,
    part: Part,
    pub samples: usize,
    pub total: usize,
    phase: f32,
    rf: f32,
}
impl Signal {
    pub fn new(id: u32, carrier: &str, pixels: Vec<u8>) -> Result<Self> {
        let mode = find(id).context("Formato SSTV desconocido")?;
        let carrier = Carrier::parse(carrier).context("Modulación SSTV desconocida")?;
        ensure!(
            pixels.len() == mode.w * mode.h * 4,
            "Tamaño de imagen incorrecto"
        );
        let total = (mode.duration_ms() * 48.).round() as usize;
        Ok(Self {
            mode,
            pixels,
            carrier,
            header: mode.header(),
            position: 0,
            line: None,
            time: 0.,
            start: 0.,
            end: 0.,
            part: Part::Tone(0.),
            samples: 0,
            total,
            phase: 0.,
            rf: 0.,
        })
    }
    fn advance(&mut self) {
        let seq = if self.line.is_none() {
            &self.header
        } else {
            &self.mode.scan
        };
        let (ms, part) = if self.position < seq.len() {
            seq[self.position]
        } else {
            self.line = Some(self.line.map_or(0, |y| y + self.mode.step));
            self.position = 0;
            self.mode.scan[0]
        };
        self.position += 1;
        self.part = part;
        self.start = self.end;
        self.time += ms;
        self.end = self.time * 48.;
    }
    fn frequency(&self) -> f32 {
        use Part::*;
        if let Tone(f) = self.part {
            return f;
        }
        let m = self.mode;
        let t = (self.samples as f64 + 0.5 - self.start) / (self.end - self.start);
        let x = ((m.w as f64 * t) as usize).min(m.w - 1);
        let rgb = |row: usize| {
            let i = (m.row(row) * m.w + x) * 4;
            [
                self.pixels[i] as f32,
                self.pixels[i + 1] as f32,
                self.pixels[i + 2] as f32,
            ]
        };
        let y = self.line.unwrap();
        let mut p = rgb(y + usize::from(self.part == Y2));
        if m.step == 2 && matches!(self.part, Cr | Cb) {
            let other = rgb(y + 1);
            for i in 0..3 {
                p[i] = (p[i] + other[i]) * 0.5;
            }
        }
        let [r, g, b] = p;
        let v = match self.part {
            Red => r,
            Green => g,
            Blue => b,
            Mono => 0.299 * r + 0.587 * g + 0.114 * b,
            Y | Y2 => 16. + 0.25679 * r + 0.50413 * g + 0.09791 * b,
            Cr => 128. + 0.43922 * r - 0.36779 * g - 0.07143 * b,
            Cb => 128. - 0.14822 * r - 0.29099 * g + 0.43922 * b,
            Tone(_) => unreachable!(),
        };
        m.black + v * (m.span / 255.)
    }
}
impl Iterator for Signal {
    type Item = C;
    fn next(&mut self) -> Option<C> {
        if self.samples >= self.total {
            return None;
        }
        if self.samples as f64 + 0.5 >= self.end {
            self.advance();
        }
        let f = self.frequency();
        self.phase = (self.phase + f * (TAU / 48000.)) % TAU;
        self.samples += 1;
        Some(match self.carrier {
            Carrier::Usb => C::from_polar(0.7, self.phase),
            Carrier::Lsb => C::from_polar(0.7, -self.phase),
            Carrier::Am => C::new(0.5 + 0.35 * self.phase.sin(), 0.),
            Carrier::Fm(dev) => {
                self.rf = (self.rf + dev * (TAU / 48000.) * self.phase.sin()) % TAU;
                C::from_polar(0.72, self.rf)
            }
        })
    }
}

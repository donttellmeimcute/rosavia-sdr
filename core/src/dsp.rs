use crate::pluto::{N, RATE};
use rustfft::{num_complex::Complex32 as C, Fft, FftPlanner};
use std::{f32::consts::TAU, sync::Arc};

pub struct Filter {
    taps: Vec<f32>,
    mem: Vec<C>,
}
impl Filter {
    pub fn new(size: usize, cutoff: f32, rate: f32) -> Self {
        let mut taps: Vec<f32> = (0..size)
            .map(|i| {
                let a = TAU * (i as f32 - (size / 2) as f32) * cutoff / rate;
                let sinc = if a == 0. { 1. } else { a.sin() / a };
                sinc * (0.54 - 0.46 * (TAU * i as f32 / (size - 1) as f32).cos())
            })
            .collect();
        let sum = taps.iter().sum::<f32>();
        for t in &mut taps {
            *t /= sum;
        }
        Self {
            taps,
            mem: vec![C::default(); size - 1],
        }
    }
    pub fn run(&mut self, data: &[C], step: usize) -> Vec<C> {
        self.mem.extend_from_slice(data);
        let n = self.taps.len();
        let mut out = Vec::with_capacity(data.len() / step);
        for w in self.mem.windows(n).step_by(step) {
            let mut v = C::default();
            for (x, &k) in w.iter().zip(&self.taps) {
                v += x * k;
            }
            out.push(v)
        }
        self.mem.drain(..data.len());
        out
    }
}
pub struct Channel {
    offset: i64,
    rotor: Vec<C>,
    phase: C,
    turn: C,
    mix: Vec<C>,
    antialias: Filter,
    base: Filter,
    pub narrow: Filter,
    pub wide: Vec<C>,
    pub band: Vec<C>,
}
impl Channel {
    fn oscillator(offset: i64) -> impl Fn(usize) -> C {
        let angle = -std::f64::consts::TAU * offset as f64 / RATE as f64;
        move |i: usize| {
            C::from_polar(
                1.,
                (angle * i as f64).rem_euclid(std::f64::consts::TAU) as f32,
            )
        }
    }
    // Conservar la fase, los filtros y el decodificador durante el pase.
    pub fn set_offset(&mut self, offset: i64) {
        if self.offset == offset {
            return;
        }
        self.offset = offset;
        let osc = Self::oscillator(offset);
        for (i, value) in self.rotor.iter_mut().enumerate() {
            *value = osc(i);
        }
        self.turn = osc(N);
    }
    pub fn new(offset: i64) -> Self {
        let osc = Self::oscillator(offset);
        Self {
            offset,
            rotor: (0..N).map(&osc).collect(),
            turn: osc(N),
            phase: C::new(1., 0.),
            mix: vec![C::default(); N],
            antialias: Filter::new(111, 108000., RATE as f32),
            base: Filter::new(85, 17900., 240000.),
            narrow: Filter::new(65, 3800., 48000.),
            wide: vec![],
            band: vec![],
        }
    }
    pub fn set_width(&mut self, width: u32) {
        self.narrow = if width == 0 || width > 30000 {
            Filter::new(65, 3800., 48000.)
        } else {
            Filter::new(129, width as f32 * 0.5, 48000.)
        };
    }
    pub fn tune(&mut self, raw: &[C]) -> Vec<C> {
        for ((v, x), r) in self.mix.iter_mut().zip(raw).zip(&self.rotor) {
            *v = *x * (*r * self.phase);
        }
        self.phase *= self.turn;
        self.phase /= self.phase.norm();
        self.wide = self.antialias.run(&self.mix, 25);
        self.band = self.base.run(&self.wide, 5);
        self.narrow.run(&self.band, 1)
    }
}

/// Una columna por cada cuatro bins Hann. Promediar potencia antes del
/// logaritmo, y conservar el máximo en frecuencia para portadoras estrechas.
pub struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    work: Vec<C>,
    scratch: Vec<C>,
    power: Vec<f32>,
    frames: usize,
}
impl Analyzer {
    pub fn new(n: usize) -> Self {
        assert!(n > 0 && n % 8 == 0 && n <= N);
        let fft = FftPlanner::new().plan_fft_forward(n);
        Self {
            scratch: vec![C::default(); fft.get_inplace_scratch_len()],
            fft,
            window: (0..n)
                .map(|i| (1. - (i as f32 * TAU / n as f32).cos()) / n as f32)
                .collect(),
            work: vec![C::default(); n],
            power: vec![0.; n],
            frames: 0,
        }
    }
    pub fn clear(&mut self) {
        self.power.fill(0.);
        self.frames = 0;
    }
    pub fn measure(&mut self, raw: &[C]) {
        for ((v, x), w) in self.work.iter_mut().zip(raw).zip(&self.window) {
            *v = *x * *w;
        }
        self.fft
            .process_with_scratch(&mut self.work, &mut self.scratch);
        for (b, x) in self.power.iter_mut().zip(&self.work) {
            *b += x.norm_sqr();
        }
        self.frames += 1;
    }
    /// 0 = -128 dBFS, 255 = -0,5 dBFS. El color se elige en pantalla,
    /// así se puede volver a dibujar el historial sin perder los niveles.
    pub fn take_row(&mut self) -> Vec<u8> {
        if self.frames == 0 {
            return Vec::new();
        }
        let half = self.power.len() / 2;
        let mut row = Vec::with_capacity(half / 2);
        for side in [&self.power[half..], &self.power[..half]] {
            row.extend(side.chunks_exact(4).map(|s| {
                let peak = s.iter().copied().fold(0., f32::max) / self.frames as f32;
                (256. + 20. * peak.max(1e-14).log10()).round() as u8
            }));
        }
        self.clear();
        row
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Mode {
    Am,
    Fm,
    Wide,
    Quiet,
}
pub struct Analog {
    prev: C,
    dc: f32,
    lp: f32,
    last: Mode,
    votes: usize,
    avg: [f32; 4],
    narrow: Filter,
    wide_filter: Option<Filter>,
    forced: Option<Mode>,
    voice: Filter,
    deviations: [f32; 18],
    seq: usize,
    tonal: usize,
}
impl Default for Analog {
    fn default() -> Self {
        Self {
            prev: C::default(),
            dc: 0.,
            lp: 0.,
            last: Mode::Quiet,
            votes: 0,
            avg: [0.; 4],
            deviations: [0.; 18],
            seq: 0,
            tonal: 0,
            narrow: Filter::new(57, 5900., 48000.),
            wide_filter: None,
            forced: None,
            voice: Filter::new(65, 3250., 48000.),
        }
    }
}
impl Analog {
    pub fn configured(mode: u32, width: u32) -> Self {
        let mut a = Self::default();
        a.forced = match mode {
            1 => Some(Mode::Am),
            2 => Some(Mode::Fm),
            3 => Some(Mode::Wide),
            _ => None,
        };
        if width >= 60000 {
            a.wide_filter = Some(Filter::new(97, width as f32 * 0.5, 240000.));
        } else if width > 0 {
            a.narrow = Filter::new(129, width as f32 * 0.5, 48000.);
        }
        a
    }
    pub fn decode(&mut self, band: &[C], wide: &[C], broadcast: bool) -> (Mode, Vec<i16>) {
        let filtered = self.wide_filter.as_mut().map(|f| f.run(wide, 1));
        let wide = filtered.as_deref().unwrap_or(wide);
        let x = self.narrow.run(band, 1);
        let mean = |v: &[C]| v.iter().map(|s| s.norm_sqr()).sum::<f32>() / v.len() as f32;
        let p = mean(&x).max(1e-14);
        let total = mean(band);
        let amp = x.iter().map(|s| s.norm()).sum::<f32>() / x.len() as f32;
        let coh = x.windows(2).map(|s| s[1] * s[0].conj()).sum::<C>().arg();
        let r = C::from_polar(1., -coh);
        let mut dev = 0.;
        let mut jump = 0.;
        let mut prev = 0.;
        let mut audio = [0f32; 960];
        for (i, pair) in x.windows(2).enumerate() {
            let v = (pair[1] * pair[0].conj() * r).arg();
            audio[i] = v;
            dev += v * v;
            jump += (v - prev) * (v - prev);
            prev = v;
        }
        let fm = (dev / x.len() as f32).sqrt();
        self.deviations[self.seq % 18] = fm;
        self.seq += 1;
        // Una desviación casi constante en bloques consecutivos es típica
        // de datos FSK. Aceptar habla modulada o un tono periódico estable.
        let lo = self.deviations.iter().copied().fold(10., f32::min);
        let hi = self.deviations.iter().copied().fold(0., f32::max);
        let periodic = (14..=190).step_by(3).any(|lag| {
            let score = (0..720)
                .step_by(4)
                .map(|i| audio[i] * audio[i + lag])
                .sum::<f32>();
            score > dev * 0.157
        });
        self.tonal = if periodic {
            (self.tonal + 1).min(12)
        } else {
            self.tonal.saturating_sub(2)
        };
        let speech = self.seq >= 18 && (hi > lo * 2.6 || self.tonal >= 6);
        let am = (1. - amp * amp / p).max(0.).sqrt();
        let high = (jump / dev.max(1e-10)).sqrt();
        let w = mean(wide).max(1e-14);
        let we = wide.iter().map(|v| v.norm()).sum::<f32>() / wide.len() as f32;
        for (b, v) in self
            .avg
            .iter_mut()
            .zip([fm, am, high, p / total.max(1e-14)])
        {
            *b = 0.85 * *b + 0.15 * v;
        }
        let [fm, am, high, ratio] = self.avg;
        let mode = if broadcast && we * we / w > 0.91 && total / w < 0.85 && w > 1e-11 {
            Mode::Wide
        } else if ratio < 0.59 || p < 1e-12 || coh.abs() > 0.39 {
            Mode::Quiet
        } else if am > 0.04 && am > fm * 1.6 && fm < 0.093 {
            Mode::Am
        } else if am < 0.18 && fm > 0.006 && fm < 0.38 && high < 0.4 && speech {
            Mode::Fm
        } else {
            Mode::Quiet
        };
        let mode = self.forced.unwrap_or(mode);
        if mode != self.last {
            self.votes = 0;
            self.last = mode;
            self.prev = C::default();
            self.dc = 0.;
            self.lp = 0.;
        }
        self.votes += 1;
        if (self.forced.is_none() && self.votes < (if mode == Mode::Fm { 5 } else { 18 }))
            || mode == Mode::Quiet
        {
            return (Mode::Quiet, vec![]);
        }
        let input = if mode == Mode::Wide { wide } else { &x };
        let mut demod = Vec::with_capacity(960);
        for (i, &v) in input.iter().enumerate() {
            let y = if mode == Mode::Am {
                v.norm() / amp.max(1e-10) - 1.
            } else {
                (v * self.prev.conj()).arg()
            };
            self.prev = v;
            self.dc += if mode == Mode::Wide { 0.002 } else { 0.01 } * (y - self.dc);
            let sample = (y - self.dc)
                * match mode {
                    Mode::Fm => 1.8,
                    Mode::Wide => 0.33,
                    _ => 0.8,
                };
            self.lp += if mode == Mode::Wide { 0.07 } else { 0.42 } * (sample - self.lp);
            if mode != Mode::Wide || i % 5 == 0 {
                demod.push(C::new(self.lp, 0.));
            }
        }
        (
            mode,
            self.voice
                .run(&demod, 6)
                .iter()
                .map(|v| (v.re.tanh() * 26000.) as i16)
                .collect(),
        )
    }
}

#[cfg(test)]
#[test]
fn channel_width_rejects_adjacent_tone() {
    let input = (0..N)
        .map(|i| C::from_polar(1., std::f32::consts::TAU * 6000. * i as f32 / RATE as f32))
        .collect::<Vec<_>>();
    let mut ch = Channel::new(0);
    let mut measure = |width| {
        ch.set_width(width);
        let y = ch.tune(&input);
        y[200..].iter().map(|x| x.norm()).sum::<f32>() / (y.len() - 200) as f32
    };
    assert!(measure(8000) < 0.01);
    assert!(measure(20000) > 0.90);
}

#[cfg(test)]
#[test]
fn doppler_moves_the_passband_without_resetting_phase() {
    let mut ch = Channel::new(0);
    ch.set_width(8000);
    let mut phase = 0.0f64;
    for hz in [6111i64, 4923, 0, -4801, -6192] {
        let previous = ch.phase;
        ch.set_offset(hz);
        assert_eq!(ch.phase, previous);
        let step = std::f64::consts::TAU * hz as f64 / RATE as f64;
        let input = (0..N)
            .map(|i| C::from_polar(1., (phase + i as f64 * step) as f32))
            .collect::<Vec<_>>();
        let out = ch.tune(&input);
        assert!(out[200..].iter().all(|y| (y.re - 1.).abs() < 0.01 && y.im.abs() < 0.01));
        phase = (phase + step * N as f64).rem_euclid(std::f64::consts::TAU);
    }
}

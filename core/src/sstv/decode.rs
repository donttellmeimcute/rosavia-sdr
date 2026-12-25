use super::{
    detect::Lock,
    find,
    modes::{Part, AVT_BIT},
    Mode,
};

pub struct Frame {
    pub mode: &'static Mode,
    pub track: usize,
    pub pixels: Vec<u8>,
    pub rows: usize,
    pub lost: bool,
    offset: f32,
    start: f64,
    buf: Vec<f32>,
    misses: usize,
    check_avt: bool,
}
impl Frame {
    pub(super) fn buf_len(&self) -> usize {
        self.buf.len()
    }
    pub(super) fn new(lock: Lock, track: usize) -> Self {
        let mode = lock.mode;
        Self {
            mode,
            track,
            pixels: vec![0; mode.w * mode.h * 4],
            rows: 0,
            lost: false,
            offset: lock.offset,
            start: lock.delay,
            buf: vec![],
            misses: 0,
            check_avt: mode.id == 76,
        }
    }
    pub fn active(&self) -> bool {
        self.rows < self.mode.h && !self.lost
    }
    // Corregir la deriva por el flanco final del sincronismo. Scottie lo
    // envía en mitad de la línea. AVT no lleva sincronismos horizontales.
    fn adjust(&mut self) {
        let m = self.mode;
        let mut at = self.start;
        let mut found = false;
        for &(ms, p) in &m.scan {
            at += ms * 12.;
            if p == Part::Tone(m.sync) {
                found = true;
                break;
            }
        }
        if !found {
            return;
        }
        let max_delta = if self.rows == 0 { 150 } else { 42 };
        let center = at.round() as usize;
        let lo = center.saturating_sub(max_delta).max(15);
        let hi = (center + max_delta).min(self.buf.len().saturating_sub(6));
        let mut best = 0.;
        let mut edge = None;
        for i in lo..hi {
            let before = &self.buf[i - 15..i - 2];
            let next = &self.buf[i + 1..i + 6];
            let err = before
                .iter()
                .map(|f| (f - m.sync).abs().min(300.))
                .sum::<f32>()
                / 13.;
            let span = next.iter().sum::<f32>() / 5. - m.sync;
            if err > 85. || span < 95. {
                continue;
            }
            let jump = self.buf[i] - self.buf[i - 1];
            let score = jump.min(300.) - err - 0.18 * (i.abs_diff(center) as f32);
            if score > best {
                best = score;
                edge = Some(i);
            }
        }
        if let Some(i) = edge {
            let delta = i as f64 - at;
            self.start += if self.rows == 0 { delta } else { 0.65 * delta };
            self.misses = 0;
        } else {
            self.misses += 1;
            self.lost = self.misses >= 7;
        }
    }
    fn scan(&mut self) {
        use Part::*;
        let m = self.mode;
        let mut channels = vec![[0f32; 4]; m.w];
        let mut start = self.start;
        let mut yuv = false;
        let mut mono = false;
        for &(ms, p) in &m.scan {
            let end = start + ms * 12.;
            let idx = match p {
                Red => 0,
                Green => 1,
                Blue => 2,
                Mono => {
                    mono = true;
                    0
                }
                Y => {
                    yuv = true;
                    0
                }
                Cr => 1,
                Cb => 2,
                Y2 => 3,
                Tone(_) => {
                    start = end;
                    continue;
                }
            };
            let step = (end - start) / m.w as f64;
            for (x, c) in channels.iter_mut().enumerate() {
                let mid = start + (x as f64 + 0.5) * step;
                let a = ((mid - 0.35 * step).round() as usize).min(self.buf.len() - 1);
                let z = ((mid + 0.35 * step).round() as usize).clamp(a + 1, self.buf.len());
                let avg = self.buf[a..z].iter().sum::<f32>() / (z - a) as f32;
                c[idx] = ((avg - m.black) * 255. / m.span).clamp(0., 255.);
            }
            start = end;
        }
        for dy in 0..m.step {
            let row = m.row(self.rows + dy);
            for (x, c) in channels.iter().enumerate() {
                let rgb = if yuv {
                    let y = (c[dy * 3] - 16.) * 1.16438;
                    let cr = c[1] - 128.;
                    let cb = c[2] - 128.;
                    [y + 1.596 * cr, y - 0.813 * cr - 0.392 * cb, y + 2.017 * cb]
                } else if mono {
                    [c[0]; 3]
                } else {
                    [c[0], c[1], c[2]]
                };
                let pos = (row * m.w + x) * 4;
                self.pixels[pos..pos + 3].copy_from_slice(&rgb.map(|v| v.round() as u8));
                self.pixels[pos + 3] = 255;
            }
        }
        self.rows += m.step;
        // Mantener la fracción de muestra, incluso tras miles de segmentos.
        let drop = (start as usize).saturating_sub(180).min(self.buf.len());
        self.buf.drain(..drop);
        self.start = start - drop as f64;
    }
    fn avt188(&self) -> bool {
        // Dos palabras seguidas con contador e inverso, MSB primero.
        for n in 0..2 {
            let value = 96 + n;
            for bit in 0..16 {
                let t = ((17 * n + bit + 1) as f64 + 0.5) * AVT_BIT * 12.;
                let f = self.buf[t.round() as usize];
                let word = (value << 8) | (value ^ 255);
                let target = if word & (1 << (15 - bit)) == 0 {
                    1600.
                } else {
                    2200.
                };
                if (f - target).abs() > 120. {
                    return false;
                }
            }
        }
        true
    }
    pub fn push(&mut self, f: f32) {
        if !self.active() {
            return;
        }
        self.buf.push(f - self.offset);
        if self.check_avt && self.buf.len() >= 4100 {
            self.check_avt = false;
            if self.avt188() {
                self.mode = find(0x14c).unwrap();
                self.pixels.resize(self.mode.w * self.mode.h * 4, 0);
                self.start = self.mode.prefix.iter().map(|v| v.0).sum::<f64>() * 12.;
            }
        }
        if (self.buf.len() as f64) < self.start + self.mode.line * 12. + 36. {
            return;
        }
        self.adjust();
        if !self.lost {
            self.scan();
        }
    }
}

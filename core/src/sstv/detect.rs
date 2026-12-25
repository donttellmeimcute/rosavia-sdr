//! Discriminador de frecuencia instantánea con conversión compleja a banda
//! base. Se mide la cabecera cada milisegundo y el vídeo a 12 kS/s.
use super::{find, Mode};
use crate::dsp::Filter;
use rustfft::num_complex::Complex32 as C;
use std::{collections::VecDeque, f32::consts::TAU};

pub(super) struct Track {
    filter: Filter,
    prev: C,
    history: VecDeque<f32>,
    block: [f32; 12],
    n: usize,
    // Reconocimiento de la ráfaga de 244 Hz de FAX480 sin VIS.
    fax_run: u32,
    fax_last: i8,
    fax_len: usize,
}
impl Default for Track {
    fn default() -> Self {
        Self {
            filter: Filter::new(105, 1140., 48000.),
            prev: C::default(),
            history: VecDeque::with_capacity(700),
            block: [0.; 12],
            n: 0,
            fax_run: 0,
            fax_last: 0,
            fax_len: 0,
        }
    }
}
pub(super) struct Lock {
    pub mode: &'static Mode,
    pub offset: f32,
    pub delay: f64,
}
impl Track {
    pub fn demod(&mut self, mixed: &[C]) -> Vec<f32> {
        self.filter
            .run(mixed, 4)
            .into_iter()
            .map(|v| {
                let p = v * self.prev.conj();
                self.prev = v;
                if p.norm_sqr() < 1e-30 {
                    0.
                } else {
                    1900. + p.arg() * (12000. / TAU)
                }
            })
            .collect()
    }
    fn average(&self, ago: usize, ms: usize) -> f32 {
        let start = self.history.len() - ago;
        self.history.range(start..start + ms).sum::<f32>() / ms as f32
    }
    fn vis(&self, bits: usize) -> Option<Lock> {
        let narrow = bits == 24;
        let (step, zero, one, leader, period, start) = if narrow {
            (22, 2100., 1900., 2100., 70, 1900.)
        } else {
            (30, 1300., 1100., 1900., 150, 1200.)
        };
        let dur = step * (bits + if narrow { 1 } else { 2 });
        if self.history.len() < dur + period + 4 {
            return None;
        }
        let before = self.average(dur + 3, 2);
        let after = self.average(dur - 1, 2);
        let leader = if narrow && before > 2200. {
            2300.
        } else {
            leader
        };
        if before - after < (leader - start) * 0.68 || (after - start).abs() > 135. {
            return None;
        }
        let shift = self.average(dur + period + 2, period) - leader;
        let midpoint = (leader + start) * 0.5 + shift;
        if self.average(dur + 1, 1) < midpoint || self.average(dur, 1) >= midpoint {
            return None;
        }
        if shift.abs() > 110. || (self.average(dur - 4, step - 8) - start - shift).abs() > 45. {
            return None;
        }
        let mut code = 0u32;
        for k in 0..bits {
            let f = self.average(dur - step * (k + 1) - 5, step - 10) - shift;
            if (f - one).abs() < 62. {
                code |= 1 << k;
            } else if (f - zero).abs() >= 62. {
                return None;
            }
        }
        if !narrow && (self.average(25, 20) - shift - 1200.).abs() > 52. {
            return None;
        }
        if bits == 8 {
            if code.count_ones() % 2 != 0 {
                return None;
            }
            code &= 127;
            // Los VIS de componente individual se reciben como monocromo.
            if code < 16 && code % 4 != 0 {
                code = (code & !3) + 2;
            }
        } else if bits == 16 && code & 255 != 0x23 {
            return None;
        }
        let mode = find(code)?;
        Some(Lock {
            mode,
            offset: shift,
            delay: mode.prefix.iter().map(|p| p.0).sum::<f64>() * 12.,
        })
    }
    pub fn detect(&mut self, f: f32) -> Option<Lock> {
        self.block[self.n] = f;
        self.n += 1;
        self.fax_len += 1;
        let level = if f > 2150. {
            1
        } else if (1360.0..1700.0).contains(&f) {
            -1
        } else {
            0
        };
        if level != 0 && level != self.fax_last {
            if (19..=30).contains(&self.fax_len) {
                self.fax_run += 1;
            } else {
                self.fax_run = 0;
            }
            self.fax_last = level;
            self.fax_len = 0;
        }
        if self.n < 12 {
            return None;
        }
        self.n = 0;
        let avg = self.block.iter().sum::<f32>() / 12.;
        if self.history.len() >= 700 {
            self.history.pop_front();
        }
        self.history.push_back(avg);
        if self.fax_run > 120 && (avg - 1200.).abs() < 90. && self.fax_len > 30 {
            self.fax_run = 0;
            return Some(Lock {
                mode: find(85)?,
                offset: 0.,
                delay: 20. * 267.264 * 12. - 18.,
            });
        }
        self.vis(8)
            .or_else(|| self.vis(16))
            .or_else(|| self.vis(24))
    }
}

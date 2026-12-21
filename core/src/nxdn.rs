//! NXDN TS 1-A v1.3, RDCH convencional simplex en claro.
//! 4800 con EHR y 9600 con EFR. La cabecera y cada fragmento de control
//! se validan antes de pasar los bits de voz al vocoder.
use crate::dmr::{from_air, number, to_air, word};
use anyhow::{ensure, Result};
use blip25_vocoder::vocoder::{Rate, Vocoder};
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::{PI, TAU};

const SYNC: u64 = 0xcdf59;
const HEAD: u8 = 0x81;
const TALK: u8 = 0xac;

#[derive(Clone, Copy)]
struct Format {
    sps: usize,
    unit: f32,
    option: u8,
    bytes: usize,
}
impl Format {
    fn new(fast: bool) -> Self {
        if fast {
            Self {
                sps: 10,
                unit: 800.,
                option: 0x23,
                bytes: 18,
            }
        } else {
            Self {
                sps: 20,
                unit: 350.,
                option: 0x20,
                bytes: 9,
            }
        }
    }
    fn codec(self) -> Vocoder {
        Vocoder::new(if self.sps == 10 {
            Rate::FullRate7200x4400
        } else {
            Rate::HalfRate3600x2450
        })
    }
    fn header(self, group: u16, id: u16) -> [u8; 10] {
        let [gh, gl] = group.to_be_bytes();
        let [ih, il] = id.to_be_bytes();
        [1, 0, self.option, ih, il, gh, gl, 0, 0, 0]
    }
}
pub(crate) fn bits(data: &[u8]) -> Vec<u8> {
    data.iter().flat_map(|&v| word(v as u64, 8)).collect()
}
fn pn(frame: &mut [u8]) {
    // Aleatorización de línea estándar, reiniciada en cada FSW.
    let mut reg = 0xe4u16;
    for v in frame[20..].iter_mut().step_by(2) {
        *v ^= (reg & 1) as u8;
        reg = (reg >> 1) | (((reg ^ (reg >> 4)) & 1) << 8);
    }
}

#[derive(Clone, Copy)]
struct Code {
    info: usize,
    crc: usize,
    polynomial: u16,
    depth: usize,
    width: usize,
    period: usize,
    skip: usize,
}
const SLOW: Code = Code {
    info: 26,
    crc: 6,
    polynomial: 0x27,
    depth: 5,
    width: 12,
    period: 6,
    skip: 5,
};
const FAST: Code = Code {
    info: 80,
    crc: 12,
    polynomial: 0x80f,
    depth: 9,
    width: 16,
    period: 4,
    skip: 1,
};
pub(crate) fn convolution(reg: usize) -> [u8; 2] {
    [0x19, 0x17].map(|m| ((reg & m).count_ones() & 1) as u8)
}
impl Code {
    fn check(self, data: &[u8]) -> Vec<u8> {
        let mut reg = (1u16 << self.crc) - 1;
        for &v in data {
            let fb = ((reg >> (self.crc - 1)) & 1) ^ v as u16;
            reg = (reg << 1) ^ (fb * self.polynomial);
        }
        word(reg as u64, self.crc)
    }
    fn index(self, i: usize) -> usize {
        i % self.width * self.depth + i / self.width
    }
    fn encode(self, data: &[u8]) -> Vec<u8> {
        debug_assert_eq!(data.len(), self.info);
        let mut out = vec![0; self.width * self.depth];
        let (mut reg, mut i, mut k) = (0, 0, 0);
        for v in data.iter().copied().chain(self.check(data)).chain([0; 4]) {
            reg = ((reg << 1) | v as usize) & 31;
            for b in convolution(reg) {
                if k % self.period != self.skip {
                    out[self.index(i)] = b;
                    i += 1;
                }
                k += 1;
            }
        }
        out
    }
    fn decode(self, data: &[u8]) -> Option<Vec<u8>> {
        let n = self.info + self.crc + 4;
        let mut i = 0;
        let mut info = trellis(n, self.depth as u16, |r| {
            let mut pair = [None; 2];
            for (j, v) in pair.iter_mut().enumerate() {
                if (2 * r + j) % self.period != self.skip {
                    *v = Some(data[self.index(i)]);
                    i += 1;
                }
            }
            pair
        })?;
        if self.check(&info[..self.info]) != info[self.info..n - 4] {
            return None;
        }
        info.truncate(self.info);
        Some(info)
    }
}
pub(crate) fn trellis(
    n: usize,
    max_errors: u16,
    mut read: impl FnMut(usize) -> [Option<u8>; 2],
) -> Option<Vec<u8>> {
    let mut traces = [[0u8; 16]; 100];
    let mut scores = [1000u16; 16];
    scores[0] = 0;
    for (r, trace) in traces[..n].iter_mut().enumerate() {
        let pair = read(r);
        let mut next = [u16::MAX; 16];
        for bits in 0..32 {
            let mut cost = scores[bits >> 1];
            for (b, c) in convolution(bits).into_iter().zip(pair) {
                if c.is_some_and(|x| x != b) {
                    cost += 1;
                }
            }
            let end = bits & 15;
            if cost < next[end] {
                trace[end] = (bits >> 1) as u8;
                next[end] = cost;
            }
        }
        scores = next;
    }
    if scores[0] > max_errors {
        return None;
    }
    let mut info = vec![0; n];
    let mut node = 0usize;
    for t in (0..n).rev() {
        info[t] = (node & 1) as u8;
        node = traces[t][node] as usize;
    }
    Some(info)
}
fn prefix(lich: u8, ran: u8, part: u8, chunk: &[u8]) -> Vec<u8> {
    let mut raw = word(SYNC, 20);
    raw.extend(word(lich as u64, 8).into_iter().flat_map(|b| [b, 1]));
    let mut d = word(((part << 6) | ran) as u64, 8);
    d.extend(chunk);
    raw.extend(SLOW.encode(&d));
    raw
}
pub(crate) fn rrc(sps: usize) -> Vec<f32> {
    (0..=sps * 10)
        .map(|i| {
            let t = i as f32 / sps as f32 - 5.;
            if t == 0. {
                1. + 0.2 * (4. / PI - 1.)
            } else if t.abs() == 1.25 {
                0.2 / std::f32::consts::SQRT_2
                    * ((1. + 2. / PI) * (PI * t.abs()).sin()
                        + (1. - 2. / PI) * (PI * t.abs()).cos())
            } else {
                ((PI * 0.8 * t).sin() + 0.8 * t * (PI * 1.2 * t).cos())
                    / (PI * t * (1. - (0.8 * t).powi(2)))
            }
        })
        .collect()
}

pub struct Nxdn {
    fmt: Format,
    ran: u8,
    lc: Vec<u8>,
    vocoder: Vocoder,
    seq: usize,
    taps: Vec<f32>,
    tail: Vec<f32>,
}
impl Nxdn {
    pub fn new(fast: bool, ran: u8, group: u16, id: u16) -> Result<Self> {
        ensure!(
            ran <= 63 && group > 0 && id > 0,
            "Identificadores NXDN no válidos"
        );
        let fmt = Format::new(fast);
        Ok(Self {
            fmt,
            ran,
            lc: bits(&fmt.header(group, id)),
            vocoder: fmt.codec(),
            seq: 0,
            taps: rrc(fmt.sps),
            tail: vec![],
        })
    }
    pub fn samples(&self) -> usize {
        192 * self.fmt.sps
    }
    pub fn voice(&mut self, pcm: &[i16]) -> Result<Vec<f32>> {
        ensure!(pcm.len() * 6 == self.samples(), "Duración NXDN incorrecta");
        let mut stream = vec![];
        if self.seq == 0 {
            stream.extend(word(0x5775fd, 24));
            let mut h = prefix(HEAD, self.ran, 0, &word(0x10 << 10, 18));
            let fa = FAST.encode(&self.lc);
            h.extend(&fa);
            h.extend(fa);
            pn(&mut h);
            stream.extend(h);
        }
        let idx = self.seq % 4;
        let mut frame = prefix(
            TALK,
            self.ran,
            (3 - idx) as u8,
            &self.lc[idx * 18..idx * 18 + 18],
        );
        for chunk in pcm.chunks_exact(160) {
            let raw = self
                .vocoder
                .encode_pcm(chunk)
                .map_err(|_| anyhow::anyhow!("Error de voz NXDN"))?;
            frame.extend(if self.fmt.bytes == 9 {
                to_air(&raw)
            } else {
                bits(&raw)
            });
        }
        ensure!(frame.len() == 384, "Longitud de trama NXDN incorrecta");
        pn(&mut frame);
        stream.extend(frame);
        self.seq += 1;
        let split = stream.len() / 2 * self.fmt.sps;
        let mut out = std::mem::take(&mut self.tail);
        out.resize(split + self.taps.len() - 1, 0.);
        for (k, d) in stream.chunks_exact(2).enumerate() {
            let value = [1., 3., -1., -3.][number(d) as usize] * self.fmt.unit;
            for (i, &a) in self.taps.iter().enumerate() {
                out[k * self.fmt.sps + i] += value * a;
            }
        }
        self.tail = out.split_off(split);
        Ok(out)
    }
}
struct Active {
    ran: u8,
    lc: Vec<u8>,
    part: usize,
    codec: Vocoder,
}
pub struct Receiver {
    fmt: Format,
    prev: C,
    window: Vec<f32>,
    taps: Vec<f32>,
    active: Option<Active>,
    age: usize,
}
impl Receiver {
    pub fn new(fast: bool) -> Self {
        let fmt = Format::new(fast);
        Self {
            fmt,
            prev: C::default(),
            window: vec![],
            taps: rrc(fmt.sps),
            active: None,
            age: 0,
        }
    }
    fn parse(&mut self, mut frame: Vec<u8>) -> Option<Vec<i16>> {
        pn(&mut frame);
        let lich = frame[20..36]
            .chunks_exact(2)
            .fold(0u8, |acc, d| (acc << 1) | d[0]);
        if lich & !2 != HEAD && lich & !2 != TALK {
            return None;
        }
        let data = SLOW.decode(&frame[36..96])?;
        let ran = number(&data[2..8]) as u8;
        if lich & !2 == HEAD {
            self.active = None;
            let a = FAST.decode(&frame[96..240]);
            let b = FAST.decode(&frame[240..]);
            if a.is_some() && b.is_some() && a != b {
                return None;
            }
            let lc = a.or(b)?;
            let id = number(&lc[24..40]) as u16;
            let group = number(&lc[40..56]) as u16;
            if id == 0 || group == 0 || lc != bits(&self.fmt.header(group, id)) {
                return None;
            }
            self.active = Some(Active {
                ran,
                lc,
                part: 0,
                codec: self.fmt.codec(),
            });
            return Some(vec![]);
        }
        let call = self.active.as_mut()?;
        let k = call.part;
        if call.ran != ran
            || number(&data[..2]) as usize != 3 - k
            || call.lc[k * 18..k * 18 + 18] != data[8..]
        {
            self.active = None;
            return None;
        }
        call.part = (k + 1) % 4;
        let mut pcm = Vec::new();
        for f in frame[96..].chunks_exact(8 * self.fmt.bytes) {
            let bytes = if self.fmt.bytes == 9 {
                from_air(f).to_vec()
            } else {
                f.chunks_exact(8).map(|c| number(c) as u8).collect()
            };
            pcm.extend(call.codec.decode_bits(&bytes).ok()?);
        }
        Some(pcm)
    }
    pub fn push(&mut self, iq: &[C]) -> Option<Vec<i16>> {
        let s = self.fmt.sps;
        self.age += iq.len();
        if self.age > 192 * s * 2 {
            self.active = None;
            self.age = 192 * s * 2;
        }
        for &v in iq {
            self.window
                .push((v * self.prev.conj()).arg() * 48000. / (TAU * self.fmt.unit));
            self.prev = v;
        }
        let mut pos = 0;
        let mut result = None;
        let symbols = [-3., 1., -3., 3., -3., -3., 3., 3., -1., 3.];
        while pos + 204 * s <= self.window.len() {
            let cost = |p: usize| {
                let mut sum = 0.;
                for (k, v) in symbols.iter().enumerate() {
                    sum += (self.window[p + s * (5 + k)] - v).powi(2);
                    if sum > 10. {
                        break;
                    }
                }
                sum
            };
            let mut score = cost(pos);
            if score > 10. {
                pos += 1;
                continue;
            }
            let mut best = pos;
            for i in pos + 1..=pos + s / 2 {
                let metric = cost(i);
                if metric < score {
                    best = i;
                    score = metric;
                }
            }
            let mut raw = Vec::with_capacity(384);
            for k in 0..192 {
                let start = best + k * s;
                let v = self.window[start..]
                    .iter()
                    .zip(&self.taps)
                    .map(|(a, b)| a * b)
                    .sum::<f32>()
                    / s as f32;
                raw.extend([(v < 0.) as u8, (v.abs() > 2.) as u8]);
                if k == 9 && number(&raw) != SYNC {
                    break;
                }
            }
            if raw.len() == 384 {
                if let Some(pcm) = self.parse(raw) {
                    result = Some(pcm);
                    self.age = 0;
                    pos = best + 191 * s;
                    break;
                }
            }
            pos = best + 1;
        }
        self.window.drain(..pos);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use blip25_vocoder::{fullrate::frame as full, halfrate::frame as half};
    #[test]
    fn nxdn_vectors() {
        // Secuencias de conformidad de NXDN TS 1-A §§7.2.1 y 7.2.2.
        for (w, expected) in [
            (0xcea8fe83acc458200au128, 0xfee21212121000u64),
            (0xb9e881526173002a6b, 0xf801a99f8ce080),
        ] {
            let data: Vec<_> = (0..72).rev().map(|i| ((w >> i) & 1) as u8).collect();
            let bytes = from_air(&data);
            let orig = half::decode_frame(&std::array::from_fn(|i| {
                bytes[i / 4] >> (6 - 2 * (i % 4)) & 3
            }));
            assert_eq!(half::pack_natural(&orig.info), expected.to_be_bytes()[1..]);
            assert_eq!(orig.error_total(), 0);
            assert_eq!(to_air(&bytes), data);
        }
        let full_vec = [
            0x38u8, 0x92, 0x84, 0x90, 0xd4, 0x33, 0xc0, 0xbe, 0x1b, 0x91, 0x84, 0x4f, 0xf0, 0x58,
            0xa5, 0x89, 0xd8, 0x39,
        ];
        let x = full::decode_frame(&std::array::from_fn(|i| {
            full_vec[i / 4] >> (6 - 2 * (i % 4)) & 3
        }));
        assert_eq!(x.info, [0x9b, 0x88, 0xcc, 0x621, 0x7b4, 0x2a, 0x4c, 0]);
        assert_eq!(x.error_total(), 0);
    }
    #[test]
    fn nxdn_signaling() {
        for code in [SLOW, FAST] {
            let data: Vec<_> = (0..code.info).map(|i| (i % 3 == 1) as u8).collect();
            let mut coded = code.encode(&data);
            coded[12] ^= 1;
            assert_eq!(code.decode(&coded), Some(data));
        }
        let mut lc = Format::new(false).header(4, 12);
        lc[7] = 0x40;
        let mut f = prefix(HEAD, 2, 0, &word(0x10 << 10, 18));
        f.extend(FAST.encode(&bits(&lc)).repeat(2));
        pn(&mut f);
        assert!(Receiver::new(false).parse(f).is_none());
    }
    #[test]
    fn nxdn_roundtrip() {
        for fast in [false, true] {
            let mut encoder = Nxdn::new(fast, 10, 3, 215).unwrap();
            let mut receiver = Receiver::new(fast);
            let mut dev = vec![0.; 960];
            for _ in 0..10 {
                let pcm: Vec<_> = (0..encoder.samples() / 6)
                    .map(|i| (12000. * (i as f32 * TAU / 21.).sin()) as i16)
                    .collect();
                dev.extend(encoder.voice(&pcm).unwrap());
            }
            dev.extend([0.; 1920]);
            let mut phase = 0.;
            let iq: Vec<_> = dev
                .iter()
                .map(|d| {
                    phase = (phase + d * TAU / 48000.) % TAU;
                    C::from_polar(1., phase)
                })
                .collect();
            let frames = iq
                .chunks(960)
                .filter_map(|b| receiver.push(b))
                .filter(|p| p.iter().any(|s| *s != 0))
                .count();
            assert!(frames >= 9, "fast={fast} count={frames}");
        }
    }
}

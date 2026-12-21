//! Yaesu Amateur Radio Digital Standards 1.02, §4.
//! Comunicación directa en grupo CQ. FICH, CSD y voz sin repetidor.
use crate::{
    dmr::{from_air, number, to_air, word},
    nxdn::{bits, convolution, rrc, trellis},
};
use anyhow::{ensure, Context, Result};
use blip25_vocoder::{
    fec::{golay_24_12_decode, golay_24_12_encode},
    halfrate::frame as half,
    vocoder::{Rate, Vocoder},
};
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::TAU;
const SYNC: u64 = 0xd471c9634d;
fn crc(data: &[u8]) -> Vec<u8> {
    let mut crc = 0u16;
    for &b in data {
        let fb = (crc >> 15) ^ b as u16;
        crc = (crc << 1) ^ (fb * 0x1021);
    }
    word((!crc) as u64, 16)
}
fn whiten(data: &mut [u8]) {
    let mut reg = 0x1c9u16;
    for v in data {
        *v ^= (reg & 1) as u8;
        reg = (reg >> 1) | (((reg ^ (reg >> 4)) & 1) << 8);
    }
}
fn coding(data: &[u8], width: usize) -> Vec<u8> {
    let n = data.len() + 4;
    let mut output = vec![0; n * 2];
    let mut reg = 0;
    for (i, b) in data.iter().copied().chain([0; 4]).enumerate() {
        reg = ((reg << 1) | b as usize) & 31;
        let j = (i % width * (n / width) + i / width) * 2;
        output[j..j + 2].copy_from_slice(&convolution(reg));
    }
    output
}
fn field(header: bool, dt: u8, index: u8, total: u8) -> Vec<u8> {
    let data = bits(&[
        if header { 0x20 } else { 0x60 },
        (index << 3) | total,
        dt,
        0x80,
    ]);
    let mut protected = vec![];
    for x in [data.clone(), crc(&data)].concat().chunks_exact(12) {
        protected.extend(word(golay_24_12_encode(number(x) as u16) as u64, 24));
    }
    [word(SYNC, 40), coding(&protected, 5)].concat()
}
fn read_field(data: &[u8]) -> Option<[u8; 4]> {
    let coded = trellis(100, 15, |i| {
        let p = 40 * (i % 5) + 2 * (i / 5);
        [Some(data[p]), Some(data[p + 1])]
    })?;
    let mut msg = vec![];
    for x in coded[..96].chunks_exact(24) {
        let v = golay_24_12_decode(number(x) as u32);
        if v.errors > 3 {
            return None;
        }
        msg.extend(word(v.info as u64, 12));
    }
    if crc(&msg[..32]) != msg[32..] {
        return None;
    }
    Some(std::array::from_fn(|j| {
        number(&msg[j * 8..j * 8 + 8]) as u8
    }))
}
fn block(data: &[u8]) -> Vec<u8> {
    let mut raw = bits(data);
    whiten(&mut raw);
    raw.extend(crc(&raw));
    coding(&raw, if data.len() == 20 { 9 } else { 5 })
}
fn vd2(raw: &[u8]) -> Vec<u8> {
    let code = std::array::from_fn(|i| raw[i / 4] >> (6 - 2 * (i % 4)) & 3);
    let data = bits(&half::pack_natural(&half::decode_frame(&code).info));
    let mut input: Vec<u8> = data[..27].iter().flat_map(|&x| [x; 3]).collect();
    input.extend(&data[27..49]);
    input.push(0);
    whiten(&mut input);
    let mut out = vec![0; 104];
    for i in 0..104 {
        out[(i % 26) * 4 + i / 26] = input[i];
    }
    out
}
fn unvd2(air: &[u8]) -> Vec<u8> {
    let mut d: Vec<_> = (0..104).map(|i| air[(i % 26) * 4 + i / 26]).collect();
    whiten(&mut d);
    let mut reduced: Vec<u8> = d[..81]
        .chunks_exact(3)
        .map(|x| (x[0] + x[1] + x[2] >= 2) as u8)
        .collect();
    reduced.extend(&d[81..103]);
    reduced.resize(56, 0);
    let bytes: Vec<u8> = reduced.chunks_exact(8).map(|x| number(x) as u8).collect();
    half::encode_frame(&half::unpack_natural(&bytes))
        .chunks_exact(4)
        .map(|x| (x[0] << 6) | (x[1] << 4) | (x[2] << 2) | x[3])
        .collect()
}
fn codec(dt: u8) -> Vocoder {
    Vocoder::new(if dt == 3 {
        Rate::FullRate7200x4400
    } else {
        Rate::HalfRate3600x2450
    })
}
pub struct Ysf {
    dt: u8,
    seq: usize,
    cs: [u8; 60],
    codec: Vocoder,
    taps: Vec<f32>,
    tail: Vec<f32>,
}
impl Ysf {
    pub fn new(dt: u8, call: &str) -> Result<Self> {
        ensure!(
            matches!(dt, 0 | 2 | 3)
                && !call.is_empty()
                && call.len() <= 10
                && call
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/'),
            "Indicativo o modo YSF inválido"
        );
        let mut cs = [b' '; 60];
        cs[..10].fill(b'*');
        cs[10..10 + call.len()].copy_from_slice(call.as_bytes());
        Ok(Self {
            dt,
            seq: 0,
            cs,
            codec: codec(dt),
            taps: rrc(10),
            tail: vec![],
        })
    }
    fn speech(&mut self, audio: &[i16]) -> Result<Vec<u8>> {
        let raw = self
            .codec
            .encode_pcm(audio)
            .ok()
            .context("Error de voz YSF")?;
        Ok(match self.dt {
            0 => to_air(&raw),
            2 => vd2(&raw),
            _ => bits(&raw),
        })
    }
    pub fn voice(&mut self, pcm: &[i16]) -> Result<Vec<f32>> {
        ensure!(pcm.len() == 800, "Duración de voz YSF incorrecta");
        let mut air = vec![];
        let dt = self.dt;
        if self.seq == 0 {
            air.extend(field(true, dt, 0, 0));
            let a = block(&self.cs[..20]);
            let b = block(&self.cs[20..40]);
            for i in (0..360).step_by(72) {
                air.extend(&a[i..i + 72]);
                air.extend(&b[i..i + 72]);
            }
            if dt == 3 {
                air.extend(field(false, dt, 0, 1));
                air.extend(block(&self.cs[40..]));
                air.extend([0; 72]);
                for _ in 0..2 {
                    air.extend(self.speech(&[0; 160])?);
                }
            }
        }
        if dt == 3 {
            air.extend(field(false, dt, 0, 0));
            for chunk in pcm.chunks_exact(160) {
                air.extend(self.speech(chunk)?);
            }
        } else {
            let width = if dt == 0 { 20 } else { 10 };
            let n = 60 / width;
            let i = self.seq % n;
            air.extend(field(false, dt, i as u8, (n - 1) as u8));
            let data = block(&self.cs[i * width..(i + 1) * width]);
            for (payload, voice) in data.chunks_exact(data.len() / 5).zip(pcm.chunks_exact(160)) {
                air.extend(payload);
                air.extend(self.speech(voice)?);
            }
        }
        self.seq += 1;
        ensure!(air.len() % 960 == 0, "Longitud de trama YSF incorrecta");
        let mut out = std::mem::take(&mut self.tail);
        let split = air.len() * 5;
        out.resize(split + 100, 0.);
        for (j, d) in air.chunks_exact(2).enumerate() {
            let dev = [900., 2700., -900., -2700.][number(d) as usize];
            for (k, &v) in self.taps.iter().enumerate() {
                out[j * 10 + k] += v * dev;
            }
        }
        self.tail = out.split_off(split);
        Ok(out)
    }
}
pub struct Receiver {
    prev: C,
    buffer: Vec<f32>,
    taps: Vec<f32>,
    codec: Option<(u8, Vocoder)>,
}
impl Default for Receiver {
    fn default() -> Self {
        Self {
            prev: C::default(),
            buffer: vec![],
            taps: rrc(10),
            codec: None,
        }
    }
}
impl Receiver {
    fn parse(&mut self, raw: &[u8]) -> Option<(u8, Vec<i16>)> {
        let h = read_field(&raw[40..240])?;
        let dt = h[2] & 3;
        if h[0] & 0x0c != 0 || dt == 1 || h[2] & 0x44 != 0 {
            self.codec = None;
            return None;
        }
        match h[0] >> 6 {
            0 => {
                self.codec = Some((dt, codec(dt)));
                return Some((dt, vec![]));
            }
            1 => {}
            _ => {
                self.codec = None;
                return None;
            }
        }
        if self.codec.as_ref().map(|v| v.0) != Some(dt) {
            self.codec = Some((dt, codec(dt)));
        }
        let decoder = &mut self.codec.as_mut()?.1;
        let mut out = Vec::with_capacity(800);
        for (i, x) in raw[240..].chunks_exact(144).enumerate() {
            if dt == 3 && h[1] & 0x3f == 1 && i < 3 {
                continue;
            }
            let bytes = match dt {
                0 => from_air(&x[72..]).to_vec(),
                2 => unvd2(&x[40..]),
                _ => x.chunks_exact(8).map(|b| number(b) as u8).collect(),
            };
            out.extend(decoder.decode_bits(&bytes).ok()?);
        }
        Some((dt, out))
    }
    pub fn push(&mut self, iq: &[C]) -> Option<(u8, Vec<i16>)> {
        for &v in iq {
            self.buffer
                .push((v * self.prev.conj()).arg() * 48000. / (TAU * 900.));
            self.prev = v;
        }
        let mut start = 0;
        let mut out = None;
        while start + 4920 <= self.buffer.len() {
            let cost = |pos: usize| {
                let mut score = 0.;
                for k in 0..20 {
                    let expected = [1., 3., -1., -3.][((SYNC >> (38 - 2 * k)) & 3) as usize];
                    score += (expected - self.buffer[pos + 50 + k * 10]).powi(2);
                    if score > 16. {
                        break;
                    }
                }
                score
            };
            let mut metric = cost(start);
            if metric > 16. {
                start += 1;
                continue;
            }
            let mut best = start;
            for k in start + 1..=start + 5 {
                let d = cost(k);
                if d < metric {
                    metric = d;
                    best = k;
                }
            }
            let mut raw = Vec::with_capacity(960);
            for i in 0..480 {
                let symbol = self.buffer[best + i * 10..]
                    .iter()
                    .zip(&self.taps)
                    .map(|(a, b)| a * b)
                    .sum::<f32>()
                    / 10.;
                raw.extend([(symbol < 0.) as u8, (symbol.abs() > 2.) as u8]);
                if i == 19 && (number(&raw) ^ SYNC).count_ones() > 1 {
                    break;
                }
            }
            if raw.len() == 960 {
                if let Some(voice) = self.parse(&raw) {
                    out = Some(voice);
                    start = best + 4790;
                    break;
                }
            }
            start = best + 1;
        }
        self.buffer.drain(..start);
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ysf_fields() {
        assert_eq!(golay_24_12_encode(1), 0x18eb);
        let mut data = [0; 24];
        whiten(&mut data);
        assert_eq!(number(&data), 0x93d751);
        let mut f = field(false, 2, 3, 5);
        f[123] ^= 1;
        assert_eq!(read_field(&f[40..]), Some([0x60, 0x1d, 2, 0x80]));
        assert!(read_field(&[0; 200]).is_none());
    }
    #[test]
    fn ysf_roundtrip() {
        for dt in [0, 2, 3] {
            let mut tx = Ysf::new(dt, "TEST").unwrap();
            let mut rx = Receiver::default();
            let mut hz = vec![0.; 960];
            for _ in 0..7 {
                let audio: Vec<_> = (0..800)
                    .map(|i| ((i as f32 * TAU / 22.).sin() * 13000.) as i16)
                    .collect();
                hz.extend(tx.voice(&audio).unwrap());
            }
            hz.extend([0.; 1920]);
            let mut phase = 0.;
            let iq: Vec<_> = hz
                .iter()
                .map(|d| {
                    phase = (phase + d * TAU / 48000.) % TAU;
                    C::from_polar(1., phase)
                })
                .collect();
            let count = iq
                .chunks(960)
                .filter_map(|b| rx.push(b))
                .filter(|(t, a)| *t == dt && a.len() == 800 && a.iter().any(|x| *x != 0))
                .count();
            assert_eq!(count, 7, "YSF DT={dt}");
        }
    }
}

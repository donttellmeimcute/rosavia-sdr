//! DMR de voz directa, un solo intervalo activo. ETSI TS 102 361-1,
//! apartados 6, 7 y anexo B. Solo llamadas de grupo con LC íntegro y en claro.
use anyhow::{ensure, Result};
use blip25_vocoder::{
    halfrate::frame,
    vocoder::{Rate, Vocoder},
};
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::PI;

const DATA: u64 = 0xd5d7f77fd757;
const VOICE: u64 = 0x7f7d5dd57dfd;
const H: [u8; 11] = [9, 13, 15, 14, 7, 10, 5, 11, 12, 6, 3];
fn parity(bits: &[u8], matrix: &[u8]) -> u8 {
    bits.iter().zip(matrix).fold(0, |v, (&b, &m)| v ^ (b * m))
}
pub(crate) fn word(x: u64, n: usize) -> Vec<u8> {
    (0..n).rev().map(|i| ((x >> i) & 1) as u8).collect()
}
pub(crate) fn number(bits: &[u8]) -> u64 {
    bits.iter().fold(0, |v, &b| (v << 1) | b as u64)
}
fn extended(data: u32, poly: u32, n: usize) -> u32 {
    let original = data << n;
    let mut rem = original;
    for i in (n..n + 8).rev() {
        if rem & (1 << i) != 0 {
            rem ^= poly << (i - n);
        }
    }
    let c = original | rem;
    (c << 1) | (c.count_ones() & 1)
}
fn gf(mut a: u8, mut b: u8) -> u8 {
    let mut v = 0;
    while b > 0 {
        if b & 1 != 0 {
            v ^= a;
        }
        a = (a << 1) ^ if a & 128 != 0 { 0x1d } else { 0 };
        b >>= 1;
    }
    v
}
fn header(lc: &[u8; 9], cc: u8) -> Vec<u8> {
    let mut rs = [0; 3];
    for &v in lc {
        let a = v ^ rs[0];
        rs = [rs[1] ^ gf(a, 14), rs[2] ^ gf(a, 56), gf(a, 64)];
    }
    let mut bits = vec![0; 3];
    for byte in lc.iter().copied().chain(rs.map(|v| v ^ 0x96)) {
        bits.extend(word(byte as u64, 8));
    }
    let mut b = [0; 196];
    for (y, r) in bits.chunks_exact(11).enumerate() {
        let j = 1 + y * 15;
        b[j..j + 11].copy_from_slice(r);
        b[j + 11..j + 15].copy_from_slice(&word(parity(r, &H) as u64, 4));
    }
    for x in 1..=15 {
        let col: [u8; 9] = std::array::from_fn(|y| b[x + y * 15]);
        for (k, v) in word(parity(&col, &H[2..]) as u64, 4)
            .into_iter()
            .enumerate()
        {
            b[x + (9 + k) * 15] = v;
        }
    }
    let mut tx = vec![0; 196];
    for (i, &v) in b.iter().enumerate() {
        tx[i * 181 % 196] = v;
    }
    let slot = word(extended((cc as u32) << 4 | 1, 0xc75, 11) as u64, 20);
    tx.splice(98..98, [&slot[..10], &word(DATA, 48), &slot[10..]].concat());
    tx
}
fn embedded(lc: &[u8; 9], cc: u8, n: usize) -> Vec<u8> {
    if n == 0 {
        return word(VOICE, 48);
    }
    let check = lc.iter().map(|&x| x as u32).sum::<u32>() % 31;
    let mut rows = [[0u8; 16]; 8];
    let bits = lc
        .iter()
        .flat_map(|&x| word(x as u64, 8))
        .collect::<Vec<_>>();
    let mut pos = 0;
    for y in 0..7 {
        let len = if y < 2 { 11 } else { 10 };
        rows[y][..len].copy_from_slice(&bits[pos..pos + len]);
        pos += len;
        if y >= 2 {
            rows[y][10] = ((check >> (6 - y)) & 1) as u8;
        }
        let p = parity(&rows[y][..11], &H);
        rows[y][11..15].copy_from_slice(&word(p as u64, 4));
        rows[y][15] = rows[y][..15].iter().sum::<u8>() & 1;
        for x in 0..16 {
            rows[7][x] ^= rows[y][x];
        }
    }
    let qr = word(
        extended((cc as u32) << 3 | [0, 1, 3, 3, 2, 0][n], 0x139, 8) as u64,
        16,
    );
    let mut out = qr[..8].to_vec();
    for i in 0..32 {
        out.push(if n == 5 {
            0
        } else {
            rows[i % 8][(n - 1) * 4 + i / 8]
        });
    }
    out.extend(&qr[8..]);
    out
}
pub(crate) fn to_air(bytes: &[u8]) -> Vec<u8> {
    let dibits = std::array::from_fn(|j| (bytes[j / 4] >> (6 - 2 * (j % 4))) & 3);
    let c = frame::deinterleave(&dibits);
    let all = [24, 23, 11, 14]
        .iter()
        .zip(c)
        .flat_map(|(&n, v)| word(v as u64, n))
        .collect::<Vec<_>>();
    (0..72).map(|j| all[(j % 4) * 18 + j / 4]).collect()
}
pub(crate) fn from_air(bits: &[u8]) -> [u8; 9] {
    let mut v = [0; 72];
    for (i, &x) in bits.iter().enumerate() {
        v[(i % 4) * 18 + i / 4] = x;
    }
    let symbols = frame::interleave(&[
        number(&v[..24]) as u32,
        number(&v[24..47]) as u32,
        number(&v[47..58]) as u32,
        number(&v[58..]) as u32,
    ]);
    let mut bytes = [0; 9];
    for (i, &s) in symbols.iter().enumerate() {
        bytes[i / 4] |= s << (6 - 2 * (i % 4));
    }
    bytes
}
fn pulse() -> [f32; 101] {
    std::array::from_fn(|i| {
        let t = (i as f32 - 50.) / 10.;
        if i == 50 {
            1. + 0.2 * (4. / PI - 1.)
        } else {
            ((PI * 0.8 * t).sin() + 0.8 * t * (PI * 1.2 * t).cos())
                / (PI * t * (1. - (0.8 * t).powi(2)))
        }
    })
}
fn burst(bits: &[u8]) -> Vec<f32> {
    let mut slot = vec![f32::NAN; 2880]; // silencio I/Q durante la ranura libre
    slot[10..1421].fill(0.);
    let p = pulse();
    for (i, pair) in bits.chunks_exact(2).enumerate() {
        let hz = [648., 1944., -648., -1944.][number(pair) as usize];
        for (j, tap) in p.iter().enumerate() {
            slot[10 + i * 10 + j] += hz * tap;
        }
    }
    slot
}
pub struct Dmr {
    codec: Vocoder,
    cc: u8,
    lc: [u8; 9],
    seq: usize,
}
impl Dmr {
    pub fn new(cc: u8, group: u32, source: u32) -> Result<Self> {
        ensure!(
            cc <= 15 && (1..=0xffffff).contains(&group) && (1..=0xffffff).contains(&source),
            "Identificadores de DMR no válidos"
        );
        let mut lc = [0; 9];
        lc[3..6].copy_from_slice(&group.to_be_bytes()[1..]);
        lc[6..].copy_from_slice(&source.to_be_bytes()[1..]);
        Ok(Self {
            codec: Vocoder::new(Rate::HalfRate3600x2450),
            cc,
            lc,
            seq: 0,
        })
    }
    pub fn voice(&mut self, pcm: &[i16]) -> Result<Vec<f32>> {
        ensure!(pcm.len() == 480, "DMR requiere 60 ms");
        let mut out = vec![];
        if self.seq == 0 {
            out.extend(burst(&header(&self.lc, self.cc)));
        }
        let mut bits = vec![];
        for samples in pcm.chunks_exact(160) {
            let bytes = self
                .codec
                .encode_pcm(samples)
                .map_err(|_| anyhow::anyhow!("Error de voz AMBE"))?;
            bits.extend(to_air(&bytes));
        }
        bits.splice(108..108, embedded(&self.lc, self.cc, self.seq % 6));
        self.seq += 1;
        out.extend(burst(&bits));
        Ok(out)
    }
}
fn open_header(bits: &[u8]) -> Option<([u8; 9], u8)> {
    let cc = number(&bits[98..102]) as u8;
    let mut data = [0; 196];
    for (i, b) in data.iter_mut().enumerate() {
        let j = i * 181 % 196;
        *b = bits[if j >= 98 { j + 68 } else { j }];
    }
    let lc: [u8; 9] = std::array::from_fn(|i| {
        (0..8).fold(0, |b, k| {
            let j = 3 + 8 * i + k;
            (b << 1) | data[1 + (j / 11) * 15 + j % 11]
        })
    });
    if lc[0] != 0 || lc[1] != 0 || lc[2] & 0x40 != 0 || header(&lc, cc) != bits {
        return None;
    }
    Some((lc, cc))
}
pub struct Receiver {
    window: Vec<f32>,
    prev: C,
    taps: [f32; 101],
    mem: [f32; 101],
    index: usize,
    active: Option<([u8; 9], u8, usize)>,
    codec: Option<Vocoder>,
}
impl Default for Receiver {
    fn default() -> Self {
        Self {
            window: vec![],
            prev: C::default(),
            taps: pulse(),
            mem: [0.; 101],
            index: 0,
            active: None,
            codec: None,
        }
    }
}
impl Receiver {
    pub fn push(&mut self, iq: &[C]) -> Option<Vec<i16>> {
        for &v in iq {
            let d = (v * self.prev.conj()).arg() * 48000. / (2. * PI * 6480.);
            self.prev = v;
            self.mem[self.index] = d;
            self.index = (self.index + 1) % 101;
            self.window.push(
                self.mem[self.index..]
                    .iter()
                    .chain(&self.mem[..self.index])
                    .zip(self.taps.iter())
                    .map(|(s, w)| s * w)
                    .sum(),
            );
        }
        let mut pos = 0;
        let mut output = None;
        while pos + 1340 <= self.window.len() {
            if let Some((lc, cc, seq)) = self.active {
                if self.window.len() < pos + 2880 {
                    break;
                }
                let bits = take(&self.window[pos..]);
                if bits[108..156] != embedded(&lc, cc, seq % 6) {
                    self.active = None;
                    self.codec = None;
                    continue;
                }
                let frames = [&bits[..108], &bits[156..]].concat();
                let mut pcm = Vec::with_capacity(480);
                for f in frames.chunks_exact(72) {
                    if let Ok(v) = self.codec.as_mut()?.decode_bits(&from_air(f)) {
                        pcm.extend(v);
                    }
                }
                self.active = Some((lc, cc, seq + 1));
                output = Some(pcm);
                pos += 2880;
                break;
            }
            let mut cost = 0.;
            for k in 0..24 {
                let sign = if DATA >> (46 - 2 * k) & 2 == 0 {
                    3.
                } else {
                    -3.
                };
                cost += (self.window[pos + 540 + k * 10] - sign).powi(2);
                if cost > 28. {
                    break;
                }
            }
            if cost < 28. {
                if let Some((lc, cc)) = open_header(&take(&self.window[pos..])) {
                    self.active = Some((lc, cc, 0));
                    self.codec = Some(Vocoder::new(Rate::HalfRate3600x2450));
                    output = Some(vec![]);
                    // Descartar también la ranura vacía antes de la primera voz.
                    if pos + 2880 > self.window.len() {
                        self.active = None;
                        break;
                    }
                    pos += 2880;
                    continue;
                }
            }
            pos += 1;
        }
        self.window.drain(..pos);
        output
    }
}
fn take(data: &[f32]) -> Vec<u8> {
    let mut bits = Vec::with_capacity(264);
    for x in data.iter().step_by(10).take(132) {
        bits.push((*x < 0.) as u8);
        bits.push((x.abs() > 2.) as u8);
    }
    bits
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conventional_voice() {
        let mut tx = Dmr::new(2, 91, 1234).unwrap();
        let mut rx = Receiver::default();
        let mut phase = 0.;
        let mut count = 0;
        for _ in 0..10 {
            let voice: Vec<_> = (0..480)
                .map(|j| ((j as f32 * PI / 9.).sin() * 12000.) as i16)
                .collect();
            let wave: Vec<_> = tx
                .voice(&voice)
                .unwrap()
                .into_iter()
                .map(|d| {
                    if d.is_finite() {
                        phase = (phase + 2. * PI * d / 48000.) % (2. * PI);
                        C::from_polar(0.3, phase)
                    } else {
                        C::default()
                    }
                })
                .collect();
            for b in wave.chunks(960) {
                if let Some(p) = rx.push(b) {
                    if p.iter().any(|x| *x != 0) {
                        count += 1;
                    }
                }
            }
        }
        assert!(count >= 8, "ráfagas DMR: {count}");
    }
    #[test]
    fn clear_group_only() {
        let mut lc = [0, 0, 0, 0, 0, 91, 0, 0, 8];
        assert_eq!(open_header(&header(&lc, 1)), Some((lc, 1)));
        lc[2] = 0x40;
        assert_eq!(open_header(&header(&lc, 1)), None);
    }
}

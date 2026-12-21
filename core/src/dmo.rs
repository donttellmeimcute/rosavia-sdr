//! TETRA directo en claro, grupo en canal A. EN 300 396-2 §9.4,
//! EN 300 396-3 tablas 21, 22, 31 y 36. Sin pasarela ni repetidor.
use crate::{
    dmr::{number, word},
    mobile,
};
use anyhow::{ensure, Result};
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::PI;
const Y: &[u8] = b"11000001100111001110100111000001100111";
const N: &[u8] = b"1101000011101001110100";
const SLOT: usize = 680; // 255 símbolos a 18 kBd, expresados a 48 kHz
extern "C" {
    fn rv_dm_control(encode: i32, half: i32, src: *const u8, dst: *mut u8) -> i32;
    fn tetra_scramb_bits(init: u32, data: *mut u8, n: i32) -> i32;
}

fn control(info: &[u8], air: &mut [u8]) {
    assert!(matches!((info.len(), air.len()), (60, 120) | (124, 216)));
    unsafe {
        rv_dm_control(
            1,
            (info.len() == 124) as i32,
            info.as_ptr(),
            air.as_mut_ptr(),
        );
    }
}
fn decode(air: &[u8], info: &mut [u8]) -> bool {
    assert!(matches!((info.len(), air.len()), (60, 120) | (124, 216)));
    unsafe {
        rv_dm_control(
            0,
            (info.len() == 124) as i32,
            air.as_ptr(),
            info.as_mut_ptr(),
        ) == 1
    }
}
fn channel(data: &mut [u8; 432], id: u32, mni: u32) {
    let init = (((mni & 63) << 24 | id) << 2) | 3;
    unsafe {
        tetra_scramb_bits(init, data.as_mut_ptr(), 432);
    }
}
pub(crate) fn pulse() -> [f32; 97] {
    std::array::from_fn(|i| {
        let t = (i as f32 - 48.) / 8.;
        if i == 48 {
            1. + 0.35 * (4. / PI - 1.)
        } else {
            ((PI * t * 0.65).sin() + 1.4 * t * (PI * t * 1.35).cos())
                / (PI * t * (1. - (1.4 * t).powi(2)))
        }
    })
}
const DELTA: [i32; 4] = [1, 3, -1, -3];
fn literal(dst: &mut [u8], v: &[u8]) {
    for (d, b) in dst.iter_mut().zip(v) {
        *d = b - b'0';
    }
}
fn put(dst: &mut [u8], offset: usize, n: usize, value: u32) {
    dst[offset..offset + n].copy_from_slice(&word(value as u64, n));
}
fn adjust(b: &mut [u8; 470]) {
    let s: i32 = b[14..252]
        .chunks_exact(2)
        .map(|p| DELTA[number(p) as usize])
        .sum();
    let choice = DELTA
        .iter()
        .position(|v| (v + s).rem_euclid(8) == 0)
        .unwrap();
    put(b, 12, 2, choice as u32);
}
pub struct Dmo {
    id: u32,
    group: u32,
    mni: u32,
    seq: usize,
    rrc: [f32; 97],
}
impl Dmo {
    pub fn new(id: u32, group: u32, mcc: u32, mnc: u32) -> Result<Self> {
        ensure!(
            (1..=0xffffff).contains(&id)
                && (1..=0xffffff).contains(&group)
                && mcc <= 1023
                && mnc <= 16383,
            "Identificadores DMO no válidos"
        );
        Ok(Self {
            id,
            group,
            mni: (mcc << 14) | mnc,
            seq: 0,
            rrc: pulse(),
        })
    }
    fn sync(&self, frame: u32, slot: u32, setup: bool) -> [u8; 470] {
        let mut b = [0; 470];
        literal(&mut b, b"000101000111");
        b[14..22].fill(1);
        b[86..94].fill(1);
        let mut s = [0; 60];
        put(&mut s, 0, 4, 13); // DMO, MS a MS, A normal, sin cifrado
        put(&mut s, 12, 2, slot - 1);
        put(&mut s, 14, 5, frame);
        control(&s, &mut b[94..214]);
        literal(&mut b[214..252], Y);
        let mut h = [0; 124];
        h[10] = 1; // relleno al final del mensaje
        if setup {
            put(&mut h, 12, 2, 18 - frame);
        }
        put(&mut h, 16, 24, self.group);
        put(&mut h, 42, 24, self.id);
        put(&mut h, 66, 24, self.mni);
        put(&mut h, 90, 5, if setup { 8 } else { 13 });
        // 21 bits de servicio de voz ordinaria, sin prioridad especial.
        h[117] = 1; // llamada de grupo
        h[121] = 1; // inicio de relleno
        control(&h, &mut b[252..468]);
        adjust(&mut b);
        b
    }
    fn voice_burst(&self, pcm: &[i16; 480]) -> [u8; 470] {
        let mut b = [0; 470];
        literal(&mut b, b"001100100011");
        let mut data = mobile::speech(pcm, self.seq == 0);
        channel(&mut data, self.id, self.mni);
        b[14..230].copy_from_slice(&data[..216]);
        literal(&mut b[230..252], N);
        b[252..468].copy_from_slice(&data[216..]);
        adjust(&mut b);
        b
    }
    fn modulate(&self, b: &[u8; 470], out: &mut Vec<C>) {
        let start = out.len();
        out.resize(start + SLOT, C::default());
        let mut phase = 0;
        for (k, pair) in b.chunks_exact(2).enumerate() {
            phase = (phase + DELTA[number(pair) as usize]).rem_euclid(8);
            let v = C::from_polar(0.48, phase as f32 * PI / 4.);
            let base = 8 * (17 + k) - 48;
            for j in ((3 - base % 3) % 3..97).step_by(3) {
                let i = (base + j) / 3;
                if i < SLOT {
                    out[start + i] += v * self.rrc[j];
                }
            }
        }
    }
    pub fn voice(&mut self, pcm: &[i16; 480]) -> Vec<C> {
        let mut out = Vec::with_capacity(SLOT * 12);
        if self.seq == 0 {
            for f in [17, 18] {
                for s in 1..=4 {
                    self.modulate(&self.sync(f, s, true), &mut out);
                }
            }
        }
        // Un multitrama de 1,02 s lleva 17 pares de tramas de voz y
        // un intervalo de señalización. Las demás ranuras llevan I/Q nulo.
        let f = (self.seq % 17 + 1) as u32;
        self.modulate(&self.voice_burst(pcm), &mut out);
        out.extend([C::default(); SLOT]);
        if f == 6 || f == 12 {
            self.modulate(&self.sync(f, 3, false), &mut out);
        } else {
            out.extend([C::default(); SLOT]);
        }
        out.extend([C::default(); SLOT]);
        if f == 17 {
            for s in [1, 3] {
                self.modulate(&self.sync(18, s, false), &mut out);
                out.extend([C::default(); SLOT]);
            }
        }
        self.seq += 1;
        out
    }
}
struct Grant {
    id: u32,
    mni: u32,
    expires: usize,
    next: usize,
    reset: bool,
}
pub struct Listener {
    rrc: [f32; 97],
    overlap: [C; 96],
    tail: Vec<C>,
    sample: usize,
    grant: Option<Grant>,
}
impl Default for Listener {
    fn default() -> Self {
        Self {
            rrc: pulse(),
            overlap: [C::default(); 96],
            tail: vec![],
            sample: 0,
            grant: None,
        }
    }
}
impl Listener {
    fn handle(
        &mut self,
        b: &[u8; 470],
        is_sync: bool,
        stamp: usize,
    ) -> Option<(&'static str, Vec<i16>)> {
        if is_sync {
            let mut s = [0; 60];
            let mut h = [0; 124];
            if !decode(&b[94..214], &mut s)
                || !(12..=13).contains(&number(&s[..4]))
                || number(&s[4..8]) != 0
            {
                return None;
            }
            let slot = number(&s[12..14]) as usize;
            if number(&s[19..21]) != 0 {
                self.grant = None;
                return Some(("TETRA DMO · Llamada protegida", vec![]));
            }
            if !decode(&b[252..468], &mut h) {
                return None;
            }
            let kind = number(&h[90..95]);
            if !matches!(kind, 8 | 13)
                || h[11] != 0
                || number(&h[14..16]) >= 2
                || number(&h[40..42]) >= 2
                || number(&h[106..110]) != 0
            {
                self.grant = None;
                return Some(("TETRA DMO · Señalización", vec![]));
            }
            if h[116] != 0 {
                self.grant = None;
                return Some(("TETRA DMO · Llamada protegida", vec![]));
            }
            let id = number(&h[42..66]) as u32;
            let mni = number(&h[66..90]) as u32;
            let reset = self
                .grant
                .as_ref()
                .is_none_or(|g| g.id != id || g.mni != mni || g.reset || kind == 8);
            self.grant = Some(Grant {
                id,
                mni,
                reset,
                expires: stamp + 31 * 2040,
                next: stamp + (4 - slot) * 2040,
            });
            return Some(("TETRA DMO · Sincronizado", vec![]));
        }
        let grant = self.grant.as_mut()?;
        if stamp > grant.expires || stamp.abs_diff(grant.next) > 30 {
            return None;
        }
        grant.next = stamp + 4 * 2040;
        let mut voice = [0; 432];
        voice[..216].copy_from_slice(&b[14..230]);
        voice[216..].copy_from_slice(&b[252..468]);
        channel(&mut voice, grant.id, grant.mni);
        let y = mobile::audio(&voice, grant.reset)?;
        grant.reset = false;
        Some(("TETRA DMO · Voz en claro", y))
    }
    pub fn push(&mut self, x: &[C]) -> Option<(&'static str, Vec<i16>)> {
        // Filtro adaptado a 144 kHz. Conservar el solapamiento entre bloques.
        let mut v = std::mem::take(&mut self.tail);
        let n = v.len();
        v.resize(n + x.len() * 3 + 96, C::default());
        v[n..n + 96].copy_from_slice(&self.overlap);
        for (i, &s) in x.iter().enumerate() {
            for (w, k) in v[n + i * 3..].iter_mut().zip(self.rrc) {
                *w += s * k;
            }
        }
        let mut pos = 0;
        let mut answer = None;
        while pos + 1888 + 96 <= v.len() {
            let now = self.sample + pos;
            if let Some(g) = self.grant.as_mut() {
                if now > g.expires {
                    self.grant = None;
                } else if now > g.next + 30 {
                    g.next += 4 * 2040;
                }
            }
            // Correlación diferencial con y (DSB) o n (DNB) en la ranura prevista.
            let is_voice = self
                .grant
                .as_ref()
                .is_some_and(|g| now.abs_diff(g.next) <= 30);
            let (train, idx) = if is_voice { (N, 115) } else { (Y, 107) };
            let score = |p: usize| {
                let mut sum = C::default();
                let mut energy = 0.;
                for (i, sym) in train.chunks_exact(2).enumerate() {
                    let j = p + 8 * (idx + i);
                    let diff = v[j] * v[j - 8].conj();
                    let a = if sym[0] == b'0' { 1. } else { -1. };
                    let b = if sym[1] == b'0' { 1. } else { -1. };
                    sum += diff * C::new(b, -a);
                    energy += diff.norm_sqr();
                }
                (sum.norm_sqr() / (energy * train.len() as f32 + 1e-25), sum)
            };
            let (mut best, mut rot) = score(pos);
            if best < 0.76 {
                pos += 1;
                continue;
            }
            let mut peak = pos;
            for j in pos + 1..=pos + 7 {
                let (r, angle) = score(j);
                if r > best {
                    best = r;
                    peak = j;
                    rot = angle;
                }
            }
            if best > 0.81 {
                let mut data = [0; 470];
                for i in 1..235 {
                    let j = peak + 8 * i;
                    let d = v[j] * v[j - 8].conj() * rot.conj();
                    data[i * 2] = (d.im < 0.) as u8;
                    data[i * 2 + 1] = (d.re < 0.) as u8;
                }
                if let Some(event) = self.handle(&data, !is_voice, self.sample + peak) {
                    if answer
                        .as_ref()
                        .is_none_or(|e: &(&str, Vec<i16>)| e.1.is_empty())
                    {
                        answer = Some(event);
                    }
                    pos = peak + 1930;
                    continue;
                }
            }
            pos = peak + 1;
        }
        // Los 96 últimos puntos guardan la contribución pendiente del FIR.
        self.sample += pos;
        v.drain(..pos);
        self.overlap.copy_from_slice(&v[v.len() - 96..]);
        v.truncate(v.len() - 96);
        self.tail = v;
        answer
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_mode_multiframe() {
        let _guard = mobile::NATIVE.lock().unwrap_or_else(|e| e.into_inner());
        let mut tx = Dmo::new(1234, 11, 1, 1).unwrap();
        let mut rx = Listener::default();
        let mut wave = vec![C::default(); 330];
        for k in 0..34 {
            let in_pcm = std::array::from_fn(|i| (10500. * (PI * i as f32 / 12.).sin()) as i16);
            let block = tx.voice(&in_pcm);
            if k == 0 {
                assert_eq!(block.len(), SLOT * 12);
            }
            if k == 2 {
                assert!(block[SLOT..].iter().all(|x| x.norm() == 0.));
            }
            wave.extend(block);
        }
        assert_eq!(wave.len(), 330 + SLOT * 8 + 2 * 48960);
        wave.extend([C::default(); 1920]);
        let mut ok = 0;
        let mut filter = crate::dsp::Filter::new(129, 12500., 48000.);
        for iq in wave.chunks_exact(960) {
            if let Some((_, p)) = rx.push(&filter.run(iq, 1)) {
                if p.iter().any(|v| v.unsigned_abs() > 50) {
                    ok += 1;
                }
            }
        }
        assert!(ok >= 32, "voz DMO {ok}");
        let n = crate::engine::auto_test(&wave, "TETRA DMO");
        assert!(n >= 90, "Auto DMO {n}");
    }
    #[test]
    fn protected_header_clears_call() {
        let mut rx = Listener::default();
        let tx = Dmo::new(101, 1, 1, 1).unwrap();
        let mut sync = tx.sync(17, 1, true);
        rx.handle(&sync, true, 0).unwrap();
        assert!(rx.grant.is_some());
        let mut bits = [0; 60];
        assert!(decode(&sync[94..214], &mut bits));
        bits[19] = 1;
        control(&bits, &mut sync[94..214]);
        assert!(rx
            .handle(&sync, true, 2040)
            .unwrap()
            .0
            .contains("protegida"));
        assert!(rx.grant.is_none());
    }
}

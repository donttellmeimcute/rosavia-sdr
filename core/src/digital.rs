//! P25 FDMA a 48 kHz. El sincronismo da el reloj, la polaridad y el error de frecuencia.
use p25::{
    fec,
    frame::{Duid, EncryptionSync, HeaderData, NidDecoder, Tsbk, TsbkKind},
    trellis,
    voice::VoicePipeline,
};
use rustfft::num_complex::Complex32 as C;
use std::sync::OnceLock;
const SYNC: u64 = 0x5575f5ff77ff;
const SPS: usize = 10;
const LEVELS: [f32; 4] = [-3., -1., 1., 3.];

pub enum Event {
    Control(u16, TsbkKind),
    Data,
    Voice(Vec<i16>),
    Protected,
    End,
    Pending,
}
pub struct Decoder {
    data: Vec<f32>,
    cursor: usize,
    previous: C,
    phase: [f32; 10],
    pos: usize,
    pipe: VoicePipeline,
    clear: Option<bool>,
    age: u32,
    nac: Option<u16>,
}
impl Default for Decoder {
    fn default() -> Self {
        Self {
            data: Vec::with_capacity(11000),
            cursor: 0,
            previous: C::default(),
            phase: [0.; 10],
            pos: 0,
            pipe: VoicePipeline::new(true),
            clear: None,
            age: 0,
            nac: None,
        }
    }
}
fn dibit(v: f32) -> u8 {
    ((v < 0.) as u8) * 2 + (v.abs() >= 2.) as u8
}
fn ref_level(i: usize) -> f32 {
    if (SYNC >> (46 - 2 * i)) & 2 != 0 {
        -1.
    } else {
        1.
    }
}

impl Decoder {
    fn reset_voice(&mut self) {
        self.clear = None;
        self.pipe.reset();
    }
    pub fn push(&mut self, iq: &[C]) -> Vec<Event> {
        self.age += 1;
        if self.age == 27 {
            self.reset_voice();
        }
        for &x in iq {
            let delta = x * self.previous.conj();
            self.previous = x;
            self.phase[self.pos] = delta.arg();
            self.pos = (self.pos + 1) % 10;
            self.data.push(self.phase.iter().sum::<f32>());
        }
        let mut events = vec![];
        // Optimizar la fase de muestreo con los 24 símbolos conocidos.
        // Se vuelve a validar el NID antes de aceptar cualquier trama.
        while self.cursor + 590 <= self.data.len() {
            let at = self.cursor;
            let d = &self.data[at..];
            let mut corr = 0.;
            let mut energy = 0.;
            for j in 0..24 {
                let v = d[j * SPS];
                corr += v * ref_level(j);
                energy += v * v;
            }
            if corr * corr < 0.76 * 24. * energy || corr.abs() < 28. {
                self.cursor += 1;
                continue;
            }
            let mut best = (f32::INFINITY, 0, 0., 0.);
            for k in 0..10 {
                let (mut hi, mut lo) = (0., 0.);
                let mut nh = 0;
                for j in 0..24 {
                    if ref_level(j) > 0. {
                        hi += d[k + j * SPS];
                        nh += 1
                    } else {
                        lo += d[k + j * SPS];
                    }
                }
                hi /= nh as f32;
                lo /= (24 - nh) as f32;
                let bias = (hi + lo) * 0.5;
                let gain = (hi - lo) / 6.;
                if gain.abs() < 0.46 || gain.abs() > 1.24 || bias.abs() > 1.4 {
                    continue;
                }
                let cost = (0..24)
                    .map(|j| ((d[k + j * SPS] - bias) / gain - 3. * ref_level(j)).powi(2))
                    .sum::<f32>();
                if cost < best.0 {
                    best = (cost, k, bias, gain)
                }
            }
            let (cost, k, bias, gain) = best;
            if cost > 34. {
                self.cursor += 1;
                continue;
            }
            let sample = |j: usize| ((d[k + j * SPS] - bias) / gain).clamp(-4., 4.);
            let mut word = 0u64;
            for j in (24..57).filter(|j| *j != 35) {
                word = (word << 2) | dibit(sample(j)) as u64;
            }
            static NID: OnceLock<NidDecoder> = OnceLock::new();
            let Some(nid) = NID
                .get_or_init(NidDecoder::new)
                .decode(word)
                .filter(|v| v.fec_corrections <= 8)
            else {
                self.cursor += 5;
                continue;
            };
            let need = match nid.duid {
                Duid::Ldu1 | Duid::Ldu2 => 864,
                Duid::Tsdu => 360,
                Duid::Hdu => 396,
                _ => 57,
            };
            if d.len() < need * SPS + k {
                break;
            }
            let body: Vec<_> = (57..need)
                .filter(|j| j % 36 != 35)
                .map(|j| {
                    let v = sample(j);
                    (dibit(v), v)
                })
                .collect();
            let hard: Vec<u8> = body.iter().map(|v| v.0).collect();
            self.cursor += k + 550;
            if self.nac != Some(nid.nac) {
                self.reset_voice();
                self.nac = Some(nid.nac);
            }
            match nid.duid {
                Duid::Tsdu => {
                    let mut valid = false;
                    for piece in body.chunks_exact(98) {
                        let (block, _) =
                            trellis::trellis_decode(piece.try_into().unwrap(), &LEVELS);
                        if !trellis::tsbk_crc_ok(&block) {
                            continue;
                        }
                        valid = true;
                        let msg = Tsbk::from_block(&block, true);
                        if !msg.protected {
                            events.push(Event::Control(nid.nac, msg.parse()));
                        }
                        if msg.lb {
                            break;
                        }
                    }
                    self.reset_voice();
                    if !valid {
                        events.push(Event::Data)
                    }
                }
                Duid::Hdu => {
                    self.reset_voice();
                    if let Some((b, _)) = fec::hdu_decode(&hard[..324]) {
                        self.clear = Some(HeaderData::from_bytes(&b).ess.is_clear());
                    }
                    self.age = 0;
                    events.push(if self.clear == Some(false) {
                        Event::Protected
                    } else {
                        Event::Pending
                    });
                }
                Duid::Ldu1 | Duid::Ldu2 => {
                    let first = nid.duid == Duid::Ldu1;
                    let ldu = fec::ldu_body_decode(&hard[..784], first, None);
                    if !first {
                        self.clear = ldu
                            .extra_rs_ok
                            .then(|| EncryptionSync::from_bytes(&ldu.extra).is_clear());
                    } else if ldu.extra_rs_ok
                        && ldu.extra[0] & 0x3f == 0
                        && ldu.extra[2] & 0x40 != 0
                    {
                        self.clear = Some(false);
                    }
                    self.age = 0;
                    match self.clear {
                        Some(true) => {
                            let mut pcm = Vec::with_capacity(1440);
                            for slot in &ldu.voice {
                                let a = self.pipe.decide(slot.as_ref());
                                pcm.extend(self.pipe.render(a, slot.as_ref()));
                            }
                            events.push(Event::Voice(pcm));
                        }
                        other => {
                            self.pipe.reset();
                            events.push(if other.is_some() {
                                Event::Protected
                            } else {
                                Event::Pending
                            });
                        }
                    }
                }
                Duid::Tdu | Duid::TduLc => {
                    self.reset_voice();
                    events.push(Event::End)
                }
                Duid::Pdu => events.push(Event::Data),
                _ => {}
            }
        }
        self.data.drain(..self.cursor);
        self.cursor = 0;
        events
    }
}

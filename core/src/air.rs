//! Voz convencional en claro. No comparte sintonía, identificadores ni
//! asignaciones con el seguimiento de canales de control.
use anyhow::{ensure, Result};
use blip25_vocoder::vocoder::{Rate, Vocoder};
use codec2::{Codec2, Codec2Mode};
use m17core::{
    address::{Address, Callsign},
    modem::{Demodulator, Modulator, ModulatorFrame, SoftDemodulator, SoftModulator},
    protocol::{EncryptionType, Frame, LsfFrame, StreamFrame},
};
use p25::{
    fec,
    frame::{self, Duid},
};
use rustfft::num_complex::Complex32 as C;

pub struct M17Receiver {
    modem: SoftDemodulator,
    codec: Option<Box<Codec2>>,
    prev: C,
    valid: usize,
}
impl Default for M17Receiver {
    fn default() -> Self {
        Self {
            modem: SoftDemodulator::new(),
            codec: None,
            prev: C::default(),
            valid: 0,
        }
    }
}
impl M17Receiver {
    pub fn push(&mut self, iq: &[C]) -> Option<Vec<i16>> {
        let mut output = None;
        for &s in iq {
            let d = s * self.prev.conj();
            self.prev = s;
            self.valid = self.valid.saturating_sub(1);
            let value = (d.arg() * 48000. / std::f32::consts::TAU * 4.67) as i16;
            match self.modem.demod(value) {
                Some(Frame::Lsf(lsf)) => {
                    self.valid = 0;
                    self.codec = None;
                    if lsf.check_crc() == 0
                        && lsf.encryption_type() == EncryptionType::None
                        // TYPE usa el octeto bajo para stream y voz de 3200 bit/s.
                        && lsf.0[13]&7 == 5
                    {
                        self.valid = 14400;
                        self.codec = Some(Box::new(Codec2::new(Codec2Mode::MODE_3200)));
                        output = Some(vec![]);
                    }
                }
                Some(Frame::Stream(f)) if self.valid > 0 => {
                    if let Some(codec) = self.codec.as_mut() {
                        let mut pcm = vec![0; 320];
                        for (samples, bits) in
                            pcm.chunks_exact_mut(160).zip(f.stream_data.chunks_exact(8))
                        {
                            codec.decode(samples, bits);
                        }
                        self.valid = if f.end_of_stream { 0 } else { 14400 };
                        output = Some(pcm);
                    }
                }
                _ => {}
            }
        }
        output
    }
}

pub struct M17 {
    modem: SoftModulator,
    codec: Codec2,
    lsf: LsfFrame,
    seq: u16,
}
impl M17 {
    pub fn new(call: &str, can: u8) -> Result<Self> {
        ensure!(
            !call.is_empty()
                && call.len() <= 9
                && call
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'/')
                && can <= 15,
            "Indicativo M17 o CAN no válido"
        );
        let mut id = [b' '; 9];
        id[..call.len()].copy_from_slice(call.as_bytes());
        let mut lsf = LsfFrame::new_voice(&Address::Callsign(Callsign(id)), &Address::Broadcast);
        lsf.set_channel_access_number(can);
        Ok(Self {
            modem: SoftModulator::new(),
            codec: Codec2::new(Codec2Mode::MODE_3200),
            lsf,
            seq: 0,
        })
    }
    fn frame(&mut self, f: ModulatorFrame) -> Vec<f32> {
        self.modem.update_output_buffer(0, 4096, 0);
        self.modem.provide_next_frame(Some(f));
        let mut out = [0; 4000];
        let n = self.modem.read_output_samples(&mut out);
        out[..n].iter().map(|&v| v as f32 / 4.67).collect()
    }
    pub fn voice(&mut self, pcm: &[i16]) -> Vec<f32> {
        let mut raw = [0; 16];
        for (bits, audio) in raw.chunks_exact_mut(8).zip(pcm.chunks_exact(160)) {
            self.codec.encode(bits, audio);
        }
        let idx = (self.seq % 6) as usize;
        let mut hz = vec![];
        if self.seq == 0 {
            hz.extend(self.frame(ModulatorFrame::Preamble { tx_delay: 0 }));
            hz.extend(self.frame(ModulatorFrame::Lsf(self.lsf.clone())));
        }
        let f = StreamFrame {
            lich_idx: idx as u8,
            lich_part: self.lsf.0[idx * 5..idx * 5 + 5].try_into().unwrap(),
            frame_number: self.seq,
            end_of_stream: false,
            stream_data: raw,
        };
        hz.extend(self.frame(ModulatorFrame::Stream(f)));
        self.seq += 1;
        hz
    }
}

pub struct P25 {
    vocoder: Vocoder,
    nac: u16,
    group: u16,
    source: u32,
    seq: u32,
    shape: crate::dsp::Filter,
}
impl P25 {
    pub fn new(nac: u16, group: u16, source: u32) -> Result<Self> {
        ensure!(
            nac <= 0xfff && group > 0 && (1..=0xffffff).contains(&source),
            "Identificadores P25 no válidos"
        );
        Ok(Self {
            vocoder: Vocoder::new(Rate::FullRate7200x4400),
            nac,
            group,
            source,
            seq: 0,
            shape: crate::dsp::Filter::new(101, 2500., 48000.),
        })
    }
    fn unit(&self, duid: Duid, payload: &[u8]) -> Vec<u8> {
        let mut data: Vec<_> = (0..24)
            .map(|j| ((0x5575f5ff77ffu64 >> (46 - 2 * j)) & 3) as u8)
            .collect();
        data.extend(frame::nid_dibits(frame::nid_encode(self.nac, duid)));
        data.extend_from_slice(payload);
        data.resize(data.len().div_ceil(35) * 35, 0);
        frame::insert_status(&data, frame::STATUS_TALKAROUND)
    }
    pub fn voice(&mut self, pcm: &[i16]) -> Result<Vec<f32>> {
        ensure!(pcm.len() == 1440, "Se necesitan nueve tramas IMBE");
        let mut out = Vec::new();
        if self.seq == 0 {
            let mut hdr = [0; 15];
            hdr[10] = 0x80;
            hdr[13..].copy_from_slice(&self.group.to_be_bytes());
            out.extend(self.unit(Duid::Hdu, &fec::hdu_encode(&hdr)));
        }
        let first = self.seq % 2 == 0;
        let mut extra = vec![0; if first { 9 } else { 12 }];
        if first {
            extra[4..6].copy_from_slice(&self.group.to_be_bytes());
            extra[6..9].copy_from_slice(&self.source.to_be_bytes()[1..]);
        } else {
            extra[9] = 0x80;
        }
        let mut body = fec::ldu_body_encode(&[[0; 8]; 9], &extra, first, 0);
        for (&offset, audio) in fec::VOICE_OFFSETS.iter().zip(pcm.chunks_exact(160)) {
            let bits = self
                .vocoder
                .encode_pcm(audio.try_into().unwrap())
                .map_err(|_| anyhow::anyhow!("Error de voz IMBE"))?;
            for (j, d) in body[offset..offset + 72].iter_mut().enumerate() {
                *d = (bits[j / 4] >> (6 - 2 * (j % 4))) & 3;
            }
        }
        out.extend(self.unit(if first { Duid::Ldu1 } else { Duid::Ldu2 }, &body));
        self.seq += 1;
        let signal: Vec<_> = out
            .iter()
            .flat_map(|&d| {
                std::iter::repeat_n(C::new([600., 1800., -600., -1800.][d as usize], 0.), 10)
            })
            .collect();
        Ok(self.shape.run(&signal, 1).iter().map(|v| v.re).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digital::{Decoder, Event};
    use std::f32::consts::TAU;
    fn audio(n: usize) -> Vec<i16> {
        (0..n)
            .map(|i| (11000. * (TAU * i as f32 / 20.).sin()) as i16)
            .collect()
    }
    fn signal(dev: &[f32]) -> Vec<C> {
        let mut phase = 0.;
        dev.iter()
            .map(|v| {
                phase = (phase + v * TAU / 48000.) % TAU;
                C::from_polar(0.4, phase)
            })
            .collect()
    }
    #[test]
    fn p25_roundtrip() {
        let mut tx = P25::new(0x293, 1, 100).unwrap();
        let mut hz = vec![0.; 960];
        for _ in 0..4 {
            hz.extend(tx.voice(&audio(1440)).unwrap());
        }
        hz.extend([0.; 960]);
        let mut rx = Decoder::default();
        let mut words = 0;
        for iq in signal(&hz).chunks(960) {
            for event in rx.push(iq) {
                match event {
                    Event::Voice(p) if p.iter().any(|v| *v != 0) => words += 1,
                    Event::Protected | Event::Control(..) => panic!("señal digital incorrecta"),
                    _ => {}
                }
            }
        }
        assert!(words >= 3, "LDU con audio: {words}");
    }
    #[test]
    fn m17_roundtrip() {
        let mut tx = M17::new("TEST", 0).unwrap();
        let mut hz = vec![0.; 960];
        for _ in 0..10 {
            hz.extend(tx.voice(&audio(320)));
        }
        hz.extend([0.; 960]);
        let mut rx = M17Receiver::default();
        let count = signal(&hz)
            .chunks(960)
            .filter_map(|b| rx.push(b))
            .filter(|p| p.iter().any(|v| *v != 0))
            .count();
        assert!(count >= 8, "tramas de voz M17: {count}");
    }
}

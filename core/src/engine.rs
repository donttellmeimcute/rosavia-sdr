use crate::{
    audio::Speaker,
    digital::{Decoder, Event},
    dsp::{Analog, Analyzer, Channel, Mode},
    follow::Plan,
    pluto::{Pluto, N},
};
use anyhow::{bail, ensure, Result};
use rustfft::num_complex::Complex32 as C;
use serde_json::json;
use std::{
    net::Ipv4Addr,
    sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering},
};
pub static STOP: AtomicBool = AtomicBool::new(false);
pub static FREQ: AtomicI64 = AtomicI64::new(0);
pub static FOLLOW: AtomicBool = AtomicBool::new(true);
pub static TONE: AtomicBool = AtomicBool::new(false);
pub(crate) static GAIN_REQUEST: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
pub(crate) static RX_FILTER: AtomicU32 = AtomicU32::new(0);
pub static DOPPLER: AtomicI32 = AtomicI32::new(0);
pub static SQL: AtomicI32 = AtomicI32::new(-120);

#[derive(Default)]
struct Gate {
    hold: u8,
    muted: bool,
}
impl Gate {
    // Mantener 160 ms para evitar cortes entre sílabas.
    fn allow(&mut self, db: f32, threshold: i32) -> bool {
        if threshold <= -120 {
            *self = Self::default();
            return true;
        }
        if db >= threshold as f32 {
            self.hold = 8;
        } else if self.hold > 0 {
            self.hold -= 1;
        }
        self.muted = self.hold == 0;
        !self.muted
    }
}
const LIMIT: i64 = 2_550_000;
fn center(hz: i64) -> i64 {
    (hz + 1_200_000).min(6_000_000_000)
}
struct Call {
    hz: i64,
    channel: Channel,
    decoder: Decoder,
    until: u64,
}
struct Session {
    base: i64,
    lo: i64,
    primary: Channel,
    filter: u32,
    m17: crate::air::M17Receiver,
    dmr: crate::dmr::Receiver,
    nx: [crate::nxdn::Receiver; 2],
    ysf: crate::ysf::Receiver,
    mobile: crate::mobile::Receiver,
    dmo: crate::dmo::Listener,
    tetra_filter: crate::dsp::Filter,
    active_width: u32,
    decoder: Decoder,
    plan: Plan,
    call: Option<Call>,
    analog: Analog,
    sstv: crate::sstv::Receiver,
    sstv_band: crate::dsp::Filter,
    gate: Gate,
    tick: u64,
    hold: u64,
    cc_until: u64,
    avoid: Option<(i64, u64)>,
    skip: u64,
    mode: &'static str,
    control: u64,
    grants: u64,
    voice: u64,
    sync: u64,
    level: f32,
}
impl Session {
    fn new(base: i64) -> Self {
        let lo = center(base);
        Self {
            base,
            lo,
            primary: Channel::new(base - lo),
            filter: 0,
            m17: Default::default(),
            dmr: Default::default(),
            ysf: Default::default(),
            mobile: Default::default(),
            dmo: Default::default(),
            tetra_filter: crate::dsp::Filter::new(129, 12500., 48000.),
            nx: [false, true].map(crate::nxdn::Receiver::new),
            active_width: 12500,
            decoder: Decoder::default(),
            analog: Analog::default(),
            sstv: Default::default(),
            sstv_band: crate::dsp::Filter::new(97, 7800., 48000.),
            gate: Gate::default(),
            tick: 0,
            hold: 0,
            cc_until: 0,
            call: None,
            plan: Plan::default(),
            avoid: None,
            skip: 5,
            mode: "Buscando señal",
            control: 0,
            grants: 0,
            voice: 0,
            sync: 0,
            level: -120.,
        }
    }
    fn set_filter(&mut self, filter: u32) {
        let (mode, width) = (filter >> 24, filter & 0xffffff);
        self.filter = filter;
        self.primary
            .set_width(if mode == 7 && width == 0 { 6250 } else { width });
        self.ysf = Default::default();
        self.mobile = Default::default();
        self.dmo = Default::default();
        self.tetra_filter = crate::dsp::Filter::new(
            129,
            if width == 0 || width > 30000 {
                12500.
            } else {
                width as f32 * 0.5
            },
            48000.,
        );
        self.nx = [false, true].map(crate::nxdn::Receiver::new);
        self.analog = Analog::configured(mode, width);
        self.sstv = Default::default();
        self.m17 = Default::default();
        self.dmr = Default::default();
        if let Some(call) = &mut self.call {
            call.channel.set_width(width);
        }
    }
    fn reposition(&mut self, tune: &mut impl FnMut(i64) -> Result<()>, lo: i64) -> Result<()> {
        tune(lo)?;
        self.lo = lo;
        self.primary = Channel::new(self.base - lo);
        self.decoder = Decoder::default();
        self.set_filter(self.filter);
        self.gate = Gate::default();
        self.skip = 5;
        Ok(())
    }
    fn process(&mut self, tune: &mut impl FnMut(i64) -> Result<()>, raw: &[C]) -> Result<Vec<i16>> {
        self.tick += 1;
        if self.skip > 0 {
            self.skip -= 1;
            return Ok(vec![]);
        }
        let now = self.tick;
        let follow = FOLLOW.load(Ordering::Relaxed);
        let (rx, width) = (self.filter >> 24, self.filter & 0xffffff);
        self.active_width = if width != 0 {
            width
        } else if matches!(rx, 10 | 12)
            || (rx == 0 && now <= self.hold && self.mode.starts_with("TETRA "))
        {
            25000
        } else if rx == 7 || (rx == 0 && now <= self.hold && self.mode.starts_with("NXDN 4800")) {
            6250
        } else {
            12500
        };
        let mut pcm = vec![];
        let mut next = None;
        if (self.lo - self.base).abs() <= LIMIT {
            let shift = DOPPLER.load(Ordering::Relaxed) as i64;
            self.primary.set_offset(self.base - self.lo + shift);
            let iq = self.primary.tune(raw);
            self.level =
                10. * (iq.iter().map(|x| x.norm_sqr()).sum::<f32>() / 960. + 1e-14).log10();
            if rx == 3 {
                self.level = 10.
                    * (self.primary.wide.iter().map(|v| v.norm_sqr()).sum::<f32>() / 4800. + 1e-14)
                        .log10();
            }
            if matches!(rx, 0..=2 | 13) && self.call.is_none() {
                // Con desviación de 5 kHz, el filtro digital de 3,8 kHz
                // recortaría las bandas laterales de FM durante el VIS.
                let video;
                let channel = if width == 0 {
                    video = self.sstv_band.run(&self.primary.band, 1);
                    &video
                } else {
                    &iq
                };
                if self.sstv.push(channel, rx) {
                    self.sync += 1;
                }
                let active = self.sstv.receiving();
                if now % 5 == 0 || !active {
                    self.sstv.publish(self.base);
                }
                if active || rx == 13 {
                    self.mode = if active {
                        "SSTV · Recibiendo imagen"
                    } else {
                        "SSTV · Esperando cabecera"
                    };
                    self.gate = Gate::default();
                    return Ok(vec![]);
                }
            }
            let digital = if matches!(rx, 0 | 4) {
                self.decoder.push(&iq)
            } else {
                vec![]
            };
            if matches!(rx, 0 | 5) && self.call.is_none() && now > self.cc_until {
                if let Some(voice) = self.m17.push(&iq) {
                    self.mode = if voice.is_empty() {
                        "M17 · Sincronizado"
                    } else {
                        "M17 · Voz en claro"
                    };
                    self.hold = now + 20;
                    self.sync += 1;
                    pcm = voice;
                }
            }
            if matches!(rx, 0 | 6) && self.call.is_none() && now > self.cc_until {
                if let Some(voice) = self.dmr.push(&iq) {
                    self.mode = if voice.is_empty() {
                        "DMR · Sincronizado"
                    } else {
                        "DMR · Voz en claro"
                    };
                    self.hold = now + 20;
                    self.sync += 1;
                    pcm = voice;
                }
            }
            if matches!(rx, 0 | 7 | 8) && self.call.is_none() && now > self.cc_until {
                for (i, modem) in self.nx.iter_mut().enumerate() {
                    if rx != 0 && rx != 7 + i as u32 {
                        continue;
                    }
                    if let Some(voice) = modem.push(&iq) {
                        self.mode = match (i, voice.is_empty()) {
                            (0, true) => "NXDN 4800 · Sincronizado",
                            (0, false) => "NXDN 4800 · Voz en claro",
                            (_, true) => "NXDN 9600 · Sincronizado",
                            (_, false) => "NXDN 9600 · Voz en claro",
                        };
                        if i == 0 && width == 0 {
                            self.active_width = 6250;
                        }
                        self.hold = now + 20;
                        self.sync += 1;
                        pcm = voice;
                    }
                }
            }
            if matches!(rx, 0 | 9) && self.call.is_none() && now > self.cc_until {
                if let Some((dt, voice)) = self.ysf.push(&iq) {
                    self.mode = match (dt, voice.is_empty()) {
                        (_, true) => "YSF · Sincronizado",
                        (0, false) => "YSF · Voz V/D 1",
                        (2, false) => "YSF · Voz V/D 2",
                        _ => "YSF · Voz FR",
                    };
                    self.hold = now + 20;
                    self.sync += 1;
                    pcm = voice;
                }
            }
            if matches!(rx, 0 | 10 | 11 | 12) && self.call.is_none() && now > self.cc_until {
                let mut selected = None;
                if rx != 11 {
                    let wide_iq = self.tetra_filter.run(&self.primary.band, 1);
                    if matches!(rx, 10 | 12) {
                        self.level = 10.
                            * (wide_iq.iter().map(|v| v.norm_sqr()).sum::<f32>() / 960. + 1e-14)
                                .log10();
                    }
                    if rx != 12 {
                        selected = self.mobile.push(true, &wide_iq);
                    }
                    if rx != 10 && selected.is_none() {
                        selected = self.dmo.push(&wide_iq);
                    }
                }
                if matches!(rx, 0 | 11) && selected.is_none() {
                    selected = self.mobile.push(false, &iq);
                }
                if let Some((label, samples)) = selected {
                    self.mode = label;
                    self.sync += 1;
                    self.hold = now + 18;
                    if width == 0 && label.starts_with("TETRA ") {
                        self.active_width = 25000;
                    }
                    pcm = samples;
                }
            }
            for event in digital {
                self.sync += 1;
                self.hold = now + 36;
                match event {
                    Event::Control(nac, msg) => {
                        if now > self.cc_until {
                            self.plan = Plan::default()
                        }
                        self.control += 1;
                        self.cc_until = now + 65;
                        let target = self.plan.update(nac, msg, self.base, now);
                        if let Some(hz) = target {
                            if self.call.is_none()
                                && follow
                                && !self.avoid.is_some_and(|(f, t)| hz == f && now < t)
                            {
                                next = Some(hz)
                            }
                        }
                        if self.call.is_none() {
                            self.mode = if now < self.plan.tdma_until {
                                "P25 · Asignación TDMA"
                            } else {
                                "P25 · Canal de control"
                            }
                        }
                    }
                    Event::Voice(data) if self.call.is_none() => {
                        pcm = data;
                        self.mode = "P25 · Voz en claro";
                        self.cc_until = 0
                    }
                    Event::Protected if self.call.is_none() => {
                        self.mode = "P25 · Llamada protegida"
                    }
                    Event::Pending if self.call.is_none() => self.mode = "P25 · Verificando voz",
                    Event::End if self.call.is_none() => self.mode = "P25 · Fin de llamada",
                    Event::Data if self.call.is_none() && now > self.cc_until => {
                        self.mode = "P25 · Datos"
                    }
                    _ => {}
                }
            }
            if rx >= 4 && now > self.hold && now > self.cc_until && self.call.is_none() {
                self.mode = match rx {
                    4 => "P25 · Buscando señal",
                    5 => "M17 · Buscando señal",
                    6 => "DMR · Buscando señal",
                    7 => "NXDN 4800 · Buscando señal",
                    8 => "NXDN 9600 · Buscando señal",
                    9 => "YSF · Buscando señal",
                    10 => "TETRA TMO · Buscando señal",
                    11 => "TETRAPOL · Buscando señal",
                    _ => "TETRA DMO · Buscando señal",
                };
            } else if rx <= 3 && now > self.hold && now > self.cc_until && self.call.is_none() {
                let (mode, samples) = self.analog.decode(
                    &self.primary.band,
                    &self.primary.wide,
                    width == 0 && (87_000_000..=108_000_000).contains(&self.base),
                );
                if mode == Mode::Wide && width == 0 {
                    self.active_width = 200000;
                }
                self.mode = match mode {
                    Mode::Am => "AM",
                    Mode::Fm => "FM estrecha",
                    Mode::Wide => "FM comercial",
                    Mode::Quiet => "Buscando señal",
                };
                if self.gate.allow(self.level, SQL.load(Ordering::Relaxed)) {
                    pcm = samples;
                }
            } else {
                self.gate = Gate::default();
                if self.hold == now + 36 {
                    self.analog = Analog::configured(rx, width);
                }
            }
        }
        if let Some(target) = next {
            self.grants += 1;
            if (target - self.lo).abs() > LIMIT {
                let lo = if (target - self.base).abs() <= 2 * LIMIT {
                    (self.base + target) / 2
                } else {
                    center(target)
                };
                self.reposition(tune, lo)?;
            }
            self.call = Some(Call {
                hz: target,
                channel: {
                    let mut c = Channel::new(target - self.lo);
                    c.set_width(width);
                    c
                },
                decoder: Decoder::default(),
                until: now + 80,
            });
            self.mode = "P25 · Siguiendo asignación";
            return Ok(vec![]);
        }
        if let Some(call) = self.call.as_mut() {
            let iq = call.channel.tune(raw);
            self.level =
                10. * (iq.iter().map(|x| x.norm_sqr()).sum::<f32>() / 960. + 1e-14).log10();
            let mut finished = !follow;
            for event in call.decoder.push(&iq) {
                self.sync += 1;
                match event {
                    Event::Voice(data) => {
                        self.mode = "P25 · Voz en claro";
                        call.until = now + 36;
                        pcm = data;
                    }
                    Event::Protected => {
                        self.mode = "P25 · Llamada protegida";
                        finished = true;
                        self.avoid = Some((call.hz, now + 300));
                    }
                    Event::Pending => {
                        self.mode = "P25 · Verificando voz";
                        call.until = now + 45;
                    }
                    Event::End => {
                        finished = true;
                        self.mode = "P25 · Fin de llamada";
                    }
                    _ => {}
                }
            }
            if now > call.until || finished {
                if !finished {
                    self.avoid = Some((call.hz, now + 65));
                    self.mode = "P25 · Sin voz confirmada";
                }
                self.call = None;
                if (self.lo - self.base).abs() > LIMIT {
                    self.reposition(tune, center(self.base))?;
                }
            }
        }
        if pcm.iter().any(|x| *x != 0) {
            self.voice += pcm.len() as u64 / 160;
        }
        Ok(pcm)
    }
    fn snapshot(&self, bins: Vec<u8>, seq: u64, gain: Option<serde_json::Value>) -> String {
        json!({"running":true,"mode":self.mode,"base":self.base,"center":self.lo,
            "hz":self.call.as_ref().map_or(self.base,|c|c.hz),"db":self.level.round() as i32,
            "sync":self.sync,"control":self.control,"grants":self.grants,"voice":self.voice,
            "slot":self.mobile.slot,"scr":self.mobile.scr,"width":self.active_width,"gain":gain,"squelched":self.call.is_none() && self.gate.muted,"seq":seq,"bins":bins})
        .to_string()
    }
}
pub fn run(
    ip: Ipv4Addr,
    mut notify: impl FnMut(String),
    limit: Option<u64>,
    audio: bool,
) -> Result<()> {
    let mut base = FREQ.load(Ordering::Relaxed);
    ensure!(
        (70_000_000..=6_000_000_000).contains(&base),
        "Frecuencia no válida"
    );
    let speaker = if audio { Some(Speaker::new()?) } else { None };
    let mut radio = Pluto::open(ip, center(base))?;
    let mut session = Session::new(base);
    let mut plot = Analyzer::new(16384);
    let mut raw = vec![C::default(); N];
    let mut count = 0;
    radio.prime()?;
    while !STOP.load(Ordering::Relaxed) && !limit.is_some_and(|n| count >= n) {
        let desired = FREQ.load(Ordering::Relaxed);
        let filter = RX_FILTER.load(Ordering::Relaxed);
        if desired != base || (filter >> 24) != (session.filter >> 24) {
            base = desired;
            session = Session::new(base);
            plot.clear();
            radio.tune(session.lo)?;
            if let Some(s) = &speaker {
                s.clear()
            }
        }
        if filter != session.filter {
            session.set_filter(filter);
        }
        radio.read(&mut raw)?;
        count += 1;
        let lo = session.lo;
        let settling = session.skip > 0;
        let pcm = session.process(&mut |f| radio.tune(f), &raw)?;
        if settling || lo != session.lo {
            plot.clear();
        } else {
            plot.measure(&raw);
        }
        if let Some(s) = &speaker {
            if let Some(err) = s.error.lock().unwrap().take() {
                bail!("Salida de audio: {err}")
            }
            if TONE.swap(false, Ordering::Relaxed) {
                let tone: Vec<_> = (0..2400)
                    .map(|i| {
                        let x = i as f32 / 8000.;
                        (4000.
                            * (x * std::f32::consts::PI / 0.3).sin().powi(2)
                            * (x * std::f32::consts::TAU * 600.).sin())
                            as i16
                    })
                    .collect();
                s.play(&tone);
            } else {
                s.play(&pcm)
            }
        }
        if count % 5 == 0 {
            // Agrupar cambios rápidos. Flutter nunca espera una operación de red.
            let request = GAIN_REQUEST.lock().unwrap().take();
            if request.is_some() || count % 50 == 0 {
                radio.update_gain(request);
            }
            notify(session.snapshot(plot.take_row(), count / 5, radio.gain_report()))
        }
    }
    radio.restore()
}

#[cfg(test)]
pub(crate) fn auto_test(iq: &[C], expected: &str) -> usize {
    let mut rx = Session::new(100_000_000);
    rx.skip = 0;
    let tones: [C; 5] =
        std::array::from_fn(|i| C::from_polar(0.6, -std::f32::consts::TAU * i as f32 / 5.));
    let mut voice = 0;
    for block in iq.chunks_exact(960) {
        let raw: Vec<_> = block
            .iter()
            .flat_map(|x| tones.iter().map(move |a| x * a).cycle().take(125))
            .collect();
        let pcm = rx
            .process(&mut |_| panic!("salto inesperado"), &raw)
            .unwrap();
        if rx.mode.starts_with(expected) && pcm.iter().any(|v| v.unsigned_abs() > 30) {
            voice += pcm.len() / 160;
        }
    }
    voice
}

#[cfg(test)]
mod tests {
    use super::Gate;
    #[test]
    fn sstv_through_pluto_channel_and_picture_bridge() {
        use super::*;
        use crate::sstv::{rv_sstv_read, Signal};
        let _guard = crate::mobile::NATIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let hz = 145_000_000;
        for mode in [0, 13] {
            let mut s = Session::new(hz);
            s.set_filter(mode << 24);
            let mut signal = Signal::new(8, "FM", vec![180; 320 * 240 * 4]).unwrap();
            let rotor: [C; 5] =
                std::array::from_fn(|n| C::from_polar(1., -std::f32::consts::TAU * n as f32 / 5.));
            for _ in 0..85 {
                let raw = signal
                    .by_ref()
                    .take(960)
                    .flat_map(|z| rotor.iter().map(move |r| z * r).cycle().take(125))
                    .collect::<Vec<_>>();
                s.process(&mut |_| panic!("cambio de canal"), &raw).unwrap();
            }
            assert!(s.sstv.receiving());
            let mut out = vec![0; 28 + 320 * 240 * 4];
            assert_eq!(
                unsafe { rv_sstv_read(0, out.as_mut_ptr(), out.len()) },
                out.len()
            );
            let word = |i| u32::from_le_bytes(out[i..i + 4].try_into().unwrap());
            assert_eq!(word(4), 8);
            assert!(word(8) >= 4);
            assert_eq!(word(12), 0);
            assert_eq!(word(20), hz as u32);
            assert!(out[28 + 160 * 4].abs_diff(180) < 12);
        }
    }
    #[test]
    fn auto_voice_through_six_megasample_receiver() {
        use super::*;
        let _guard = crate::mobile::NATIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        use crate::tx::Encoder;
        use std::f32::consts::TAU;
        for (mode, name) in [
            ("P25", "P25"),
            ("M17", "M17"),
            ("DMR", "DMR"),
            ("NX48", "NXDN 4800"),
            ("NX96", "NXDN 9600"),
            ("YSF1", "YSF"),
            ("YSF2", "YSF"),
            ("YSFFR", "YSF"),
        ] {
            let mut tx=Encoder::new(&json!({"mode":mode,"id":123,"group":1,"nac":0x293,"can":2,"call":"TEST","color":1,"ran":1})).unwrap();
            let mut rx = Session::new(100_000_000);
            rx.skip = 0;
            let mut dev = vec![0.; 1920];
            let input: Vec<_> = (0..tx.frame_len())
                .map(|i| C::new(0.43 * (TAU * i as f32 / 120.).sin(), 0.))
                .collect();
            while dev.len() < 36000 {
                dev.extend(tx.modulate(&input).unwrap());
            }
            dev.extend([0.; 1920]);
            let mut phase = C::new(1., 0.);
            let mut count = 0;
            for frame in dev.chunks_exact(960) {
                let mut raw = Vec::with_capacity(N);
                for &v in frame {
                    let step = C::from_polar(
                        1.,
                        TAU * ((if v.is_finite() { v } else { 0. }) - 1200000.) / 6000000.,
                    );
                    for _ in 0..125 {
                        phase *= step;
                        raw.push(if v.is_finite() {
                            phase * 0.5
                        } else {
                            C::default()
                        });
                    }
                    phase /= phase.norm();
                }
                let pcm = rx
                    .process(&mut |_| panic!("salto inesperado"), &raw)
                    .unwrap();
                if rx.mode.starts_with(name) && pcm.iter().any(|v| *v != 0) {
                    count += 1;
                }
            }
            println!("{mode} {count} {}", rx.mode);
            assert!(count >= 2, "{mode} sin voz");
        }
    }

    #[test]
    fn analog_gate_follows_threshold_with_hold() {
        let mut g = Gate::default();
        assert!(g.allow(-128., -120));
        assert!(!g.allow(-71., -70));
        assert!(g.allow(-70., -70));
        for _ in 0..7 {
            assert!(g.allow(-80., -70));
        }
        assert!(!g.allow(-80., -70));
        assert!(g.allow(-80., -120));
        assert!(!g.muted);
    }
}

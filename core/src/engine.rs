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
    sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering},
};
pub static STOP: AtomicBool = AtomicBool::new(false);
pub static FREQ: AtomicI64 = AtomicI64::new(0);
pub static FOLLOW: AtomicBool = AtomicBool::new(true);
pub static TONE: AtomicBool = AtomicBool::new(false);
pub(crate) static GAIN_REQUEST: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);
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
    decoder: Decoder,
    plan: Plan,
    call: Option<Call>,
    analog: Analog,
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
            decoder: Decoder::default(),
            analog: Analog::default(),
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
    fn reposition(&mut self, radio: &mut Pluto, lo: i64) -> Result<()> {
        radio.tune(lo)?;
        self.lo = lo;
        self.primary = Channel::new(self.base - lo);
        self.decoder = Decoder::default();
        self.analog = Analog::default();
        self.gate = Gate::default();
        self.skip = 5;
        Ok(())
    }
    fn process(&mut self, radio: &mut Pluto, raw: &[C]) -> Result<Vec<i16>> {
        self.tick += 1;
        if self.skip > 0 {
            self.skip -= 1;
            return Ok(vec![]);
        }
        let now = self.tick;
        let follow = FOLLOW.load(Ordering::Relaxed);
        let mut pcm = vec![];
        let mut next = None;
        if (self.lo - self.base).abs() <= LIMIT {
            let iq = self.primary.tune(raw);
            self.level =
                10. * (iq.iter().map(|x| x.norm_sqr()).sum::<f32>() / 960. + 1e-14).log10();
            for event in self.decoder.push(&iq) {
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
            if now > self.hold && now > self.cc_until && self.call.is_none() {
                let (mode, samples) = self.analog.decode(
                    &self.primary.band,
                    &self.primary.wide,
                    (87_000_000..=108_000_000).contains(&self.base),
                );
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
                self.analog = Analog::default();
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
                self.reposition(radio, lo)?;
            }
            self.call = Some(Call {
                hz: target,
                channel: Channel::new(target - self.lo),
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
                    self.reposition(radio, center(self.base))?;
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
            "gain":gain,"squelched":self.call.is_none() && self.gate.muted,"seq":seq,"bins":bins})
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
        if desired != base {
            base = desired;
            session = Session::new(base);
            plot.clear();
            radio.tune(session.lo)?;
            if let Some(s) = &speaker {
                s.clear()
            }
        }
        radio.read(&mut raw)?;
        count += 1;
        let lo = session.lo;
        let settling = session.skip > 0;
        let pcm = session.process(&mut radio, &raw)?;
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
mod tests {
    use super::Gate;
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

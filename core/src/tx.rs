//! Voz de micrófono. El hilo de audio no escribe en la red.
use crate::{
    air::{M17, P25},
    dmr::Dmr,
    dsp::Filter,
    pluto::transmit::{TxRadio, FS},
};
use anyhow::{bail, ensure, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use rustfft::num_complex::Complex32 as C;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    f32::consts::TAU,
    net::Ipv4Addr,
    sync::{
        mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
        Mutex,
    },
    time::{Duration, Instant},
};

static PTT: Mutex<Option<(Instant, Instant, Duration)>> = Mutex::new(None);
const VOICE_LIMIT: Duration = Duration::from_secs(30);
pub fn begin() {
    arm(VOICE_LIMIT);
}
pub fn begin_image(image: &crate::sstv::Signal) {
    // Margen para configurar el Pluto y vaciar la cola de TX1. El envío
    // termina por número de muestras incluso si se mantiene el PTT.
    arm(Duration::from_millis(
        (image.total as u64 / 48 + 5000).min(415000),
    ));
}
fn arm(limit: Duration) {
    let now = Instant::now();
    *PTT.lock().unwrap() = Some((now, now, limit));
}
pub fn key(pressed: bool) {
    let mut latch = PTT.lock().unwrap();
    if !pressed {
        *latch = None;
    } else if let Some((start, last, limit)) = *latch {
        let now = Instant::now();
        if valid(start, last, now, limit) {
            *latch = Some((start, now, limit));
        }
    }
}
fn valid(start: Instant, last: Instant, now: Instant, limit: Duration) -> bool {
    now.duration_since(last) < Duration::from_millis(400) && now.duration_since(start) < limit
}
fn held() -> bool {
    PTT.lock()
        .unwrap()
        .is_some_and(|(start, last, limit)| valid(start, last, Instant::now(), limit))
}

type Audio = std::result::Result<Vec<f32>, String>;
fn capture<T: SizedSample>(
    d: &cpal::Device,
    cfg: StreamConfig,
    tx: SyncSender<Audio>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let ch = cfg.channels as usize;
    let status = tx.clone();
    Ok(d.build_input_stream(
        cfg,
        move |data: &[T], _| {
            let mono = data
                .chunks_exact(ch)
                .map(|x| f32::from_sample(x[0]))
                .collect();
            let _ = tx.try_send(Ok(mono));
        },
        move |e| {
            let _ = status.try_send(Err(e.to_string()));
        },
        None,
    )?)
}
fn microphone() -> Result<(Stream, Receiver<Audio>, u32)> {
    let d = cpal::default_host()
        .default_input_device()
        .context("No hay micrófono disponible")?;
    let supported = d.default_input_config()?;
    let cfg = supported.config();
    let rate = cfg.sample_rate;
    ensure!(
        (8000..=192000).contains(&rate) && cfg.channels > 0,
        "Frecuencia de micrófono no compatible"
    );
    let (tx, rx) = sync_channel(128);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => capture::<f32>(&d, cfg, tx)?,
        SampleFormat::I16 => capture::<i16>(&d, cfg, tx)?,
        SampleFormat::I32 => capture::<i32>(&d, cfg, tx)?,
        _ => bail!("Formato de micrófono no compatible"),
    };
    stream.play()?;
    Ok((stream, rx, rate))
}

pub(crate) enum Encoder {
    Fm(f32),
    Am,
    P25(Box<P25>),
    M17(Box<M17>),
    Dmr(Box<Dmr>),
    Nxdn(Box<crate::nxdn::Nxdn>),
    Ysf(Box<crate::ysf::Ysf>),
    Dmo(Box<crate::dmo::Dmo>),
}
impl Encoder {
    pub(crate) fn new(v: &Value) -> Result<Self> {
        let get = |name: &str, max: u64| {
            v[name]
                .as_u64()
                .filter(|n| *n <= max)
                .with_context(|| format!("Revisa {name}"))
        };
        Ok(match v["mode"].as_str() {
            Some("FM") => Self::Fm(if v["wide"] == true { 5000. } else { 2500. }),
            Some("AM") => Self::Am,
            Some("P25") => Self::P25(Box::new(P25::new(
                get("nac", 4095)? as u16,
                get("group", 65535)? as u16,
                get("id", 0xffffff)? as u32,
            )?)),
            Some(mode @ ("YSF1" | "YSF2" | "YSFFR")) => Self::Ysf(Box::new(crate::ysf::Ysf::new(
                match mode {
                    "YSF1" => 0,
                    "YSF2" => 2,
                    _ => 3,
                },
                v["call"].as_str().unwrap_or(""),
            )?)),
            Some("DMO") => Self::Dmo(Box::new(crate::dmo::Dmo::new(
                get("id", 0xffffff)? as u32,
                get("group", 0xffffff)? as u32,
                get("mcc", 1023)? as u32,
                get("mnc", 16383)? as u32,
            )?)),
            Some("M17") => Self::M17(Box::new(M17::new(
                v["call"].as_str().unwrap_or(""),
                get("can", 15)? as u8,
            )?)),
            Some(mode @ ("NX48" | "NX96")) => Self::Nxdn(Box::new(crate::nxdn::Nxdn::new(
                mode == "NX96",
                get("ran", 63)? as u8,
                get("group", 65535)? as u16,
                get("id", 65535)? as u16,
            )?)),
            Some("DMR") => Self::Dmr(Box::new(Dmr::new(
                get("color", 15)? as u8,
                get("group", 0xffffff)? as u32,
                get("id", 0xffffff)? as u32,
            )?)),
            _ => bail!("Modo TX desconocido"),
        })
    }
    pub(crate) fn frame_len(&self) -> usize {
        match self {
            Self::P25(_) => 8640,
            Self::M17(_) => 1920,
            Self::Dmr(_) | Self::Dmo(_) => 2880,
            Self::Nxdn(c) => c.samples(),
            Self::Ysf(_) => 4800,
            _ => 960,
        }
    }
    pub(crate) fn modulate(&mut self, voice: &[C]) -> Result<Vec<f32>> {
        let pcm = || {
            voice
                .iter()
                .step_by(6)
                .map(|v| (v.re * 29000.) as i16)
                .collect::<Vec<_>>()
        };
        match self {
            Self::Am => Ok(voice
                .iter()
                .map(|x| 0.5 + 0.40 * x.re.clamp(-1., 1.))
                .collect()),
            Self::Fm(dev) => Ok(voice.iter().map(|x| *dev * x.re.clamp(-1., 1.)).collect()),
            Self::P25(m) => m.voice(&pcm()),
            Self::M17(m) => Ok(m.voice(&pcm())),
            Self::Dmr(m) => m.voice(&pcm()),
            Self::Nxdn(m) => m.voice(&pcm()),
            Self::Ysf(m) => m.voice(&pcm()),
            Self::Dmo(_) => bail!("DMO requiere muestras complejas"),
        }
    }
}
struct Wave {
    phase: C,
    prev: f32,
    am: bool,
}
impl Wave {
    fn iq_block(&mut self, signal: &mut VecDeque<C>, bytes: &mut Vec<u8>) {
        const UPSAMPLE: usize = FS / 48000;
        bytes.clear();
        for v in signal.drain(..480) {
            for i in 1..=UPSAMPLE {
                let z = self.phase + (v - self.phase) * (i as f32 / UPSAMPLE as f32);
                for a in [z.re, z.im] {
                    bytes.extend_from_slice(
                        &(((a.clamp(-1., 1.) * 2047.) as i16) << 4).to_le_bytes(),
                    );
                }
            }
            self.phase = v;
        }
    }
    fn block(&mut self, signal: &mut VecDeque<f32>, bytes: &mut Vec<u8>) {
        const UPSAMPLE: usize = FS / 48000;
        bytes.clear();
        for v in signal.drain(..480) {
            if !v.is_finite() {
                bytes.resize(bytes.len() + UPSAMPLE * 4, 0);
                self.prev = 0.;
                continue;
            }
            let step = if self.am {
                C::new(1., 0.)
            } else {
                C::from_polar(1., TAU * v / FS as f32)
            };
            for i in 1..=UPSAMPLE {
                let amp = if self.am {
                    self.prev + (v - self.prev) * i as f32 / UPSAMPLE as f32
                } else {
                    0.72
                };
                self.phase *= step;
                let out = self.phase * (amp * 2047.);
                for c in [out.re, out.im] {
                    bytes.extend_from_slice(&((c as i16) << 4).to_le_bytes());
                }
            }
            self.phase /= self.phase.norm();
            self.prev = v;
        }
    }
}

pub(crate) fn send_image(
    ip: Ipv4Addr,
    settings: Value,
    mut image: crate::sstv::Signal,
    notify: impl Fn(String),
) -> Result<&'static str> {
    let hz = settings["hz"].as_i64().unwrap_or_default();
    let attenuation = settings["attenuation"].as_i64().unwrap_or_default();
    ensure!(settings["live"] == true && held(), "PTT liberado");
    let mut tx = TxRadio::open(ip, hz, attenuation, held)?;
    let result = (|| -> Result<&'static str> {
        let mut wave = Wave {
            phase: C::default(),
            prev: 0.,
            am: false,
        };
        let mut samples = VecDeque::with_capacity(480);
        let mut packed = Vec::with_capacity(FS / 25);
        let start = Instant::now();
        // Reloj absoluto. Permitir al DAC hasta dos bloques de adelanto
        // para absorber fluctuaciones de red y del temporizador de Windows.
        let blocks = image.total.div_ceil(480);
        for block in 0..blocks + 3 {
            if !held() {
                return Ok("Envío SSTV interrumpido");
            }
            samples.extend(image.by_ref().take(480));
            samples.resize(480, C::default());
            wave.iq_block(&mut samples, &mut packed);
            if !held() {
                return Ok("Envío SSTV interrumpido");
            }
            tx.push(&packed)?;
            let target = start + Duration::from_millis(10 * (block as u64 + 1));
            if let Some(wait) =
                target.checked_duration_since(Instant::now() + Duration::from_millis(18))
            {
                std::thread::sleep(wait);
            }
            if block % 10 == 0 {
                notify(json!({"running":true,"tx":true,"mode":"Transmitiendo SSTV","elapsed":image.samples/48000,
                    "progress":image.samples as f64/image.total as f64}).to_string());
            }
        }
        Ok("Envío SSTV completo")
    })();
    tx.close()?;
    result
}

pub(crate) fn run(ip: Ipv4Addr, settings: Value, notify: impl Fn(String)) -> Result<()> {
    let live = settings["live"] == true;
    let hz = settings["hz"].as_i64().unwrap_or_default();
    let attenuation = settings["attenuation"].as_i64().unwrap_or_default();
    let gain = settings["mic"].as_f64().unwrap_or(1.).clamp(0.1, 4.) as f32;
    let mut codec = if live || settings["mode"] == "FM" {
        Encoder::new(&settings)?
    } else {
        Encoder::Fm(2500.)
    };
    let mut wave = Wave {
        am: matches!(codec, Encoder::Am),
        prev: 0.,
        phase: if matches!(codec, Encoder::Dmo(_)) {
            C::default()
        } else {
            C::new(1., 0.)
        },
    };
    let mut radio: Option<TxRadio> = None;
    let (_stream, rx, rate) = microphone().context("No se pudo abrir el micrófono")?;
    let result = (|| -> Result<()> {
        let mut samples = VecDeque::new();
        let mut output = VecDeque::new();
        let mut iq = VecDeque::new();
        let mut packed = Vec::with_capacity(FS / 25);
        let mut filter = Filter::new(97, 3100., 48000.);
        let mut clock = 0u32;
        let mut dc = 0.;
        let mut peak = 0.0f32;
        let mut deviation = 0.0f32;
        let start = Instant::now();
        let mut last = start;
        let mut audio_time = start;
        let mut deadline = None;
        while held() {
            if output.len() < 480 && iq.len() < 480 {
                while samples.len() < codec.frame_len() && held() {
                    match rx.recv_timeout(Duration::from_millis(20)) {
                        Ok(Ok(chunk)) => {
                            ensure!(!chunk.is_empty(), "Micrófono sin datos");
                            audio_time = Instant::now();
                            for s in chunk {
                                let mic = (s * gain).clamp(-1., 1.);
                                peak = peak.max(mic.abs());
                                clock += 48000;
                                while clock >= rate {
                                    clock -= rate;
                                    dc += 0.023 * (mic - dc);
                                    samples.push_back(C::new(mic - dc, 0.));
                                }
                            }
                        }
                        Ok(Err(e)) => bail!("Micrófono: {e}"),
                        Err(RecvTimeoutError::Timeout) => ensure!(
                            audio_time.elapsed() < Duration::from_millis(300),
                            "El micrófono dejó de entregar audio"
                        ),
                        Err(_) => bail!("Micrófono desconectado"),
                    }
                }
                if !held() {
                    break;
                }
                let filtered =
                    filter.run(&samples.drain(..codec.frame_len()).collect::<Vec<_>>(), 1);
                if let Encoder::Fm(max_dev) = &codec {
                    for v in &filtered {
                        deviation = deviation.max(v.re.abs().min(1.) * max_dev);
                    }
                }
                if live {
                    if let Encoder::Dmo(dmo) = &mut codec {
                        let pcm = std::array::from_fn(|i| (filtered[6 * i].re * 29000.) as i16);
                        iq.extend(dmo.voice(&pcm));
                    } else {
                        output.extend(codec.modulate(&filtered)?);
                    }
                    if radio.is_none() {
                        radio = Some(TxRadio::open(ip, hz, attenuation, held)?);
                    }
                }
            }
            if let Some(tx) = radio.as_mut() {
                if !iq.is_empty() {
                    wave.iq_block(&mut iq, &mut packed);
                } else {
                    wave.block(&mut output, &mut packed);
                }
                if !held() {
                    break;
                }
                // Cada bloque I/Q dura 10 ms. No llenar una cola de voz obsoleta
                // cuando el módem entrega una trama completa de golpe.
                let now = Instant::now();
                let next = deadline.unwrap_or(now) + Duration::from_millis(10);
                tx.push(&packed)?;
                // Mantener el reloj de muestras aunque un envío llegue tarde.
                // Acotar la recuperación a dos bloques para no acumular voz.
                deadline = Some(next.max(Instant::now() - Duration::from_millis(20)));
                if let Some(delay) =
                    next.checked_duration_since(Instant::now() + Duration::from_millis(18))
                {
                    std::thread::sleep(delay);
                }
            }
            if last.elapsed() >= Duration::from_millis(80) {
                notify(json!({"running":true,"tx":live,"mode":if live{"Transmitiendo"}else{"Prueba de micrófono"},"peak":(peak*100.) as u32,"deviation":deviation.round() as u32,"elapsed":start.elapsed().as_secs()}).to_string());
                peak = 0.;
                deviation = 0.;
                last = Instant::now();
            }
        }
        Ok(())
    })();
    if let Some(mut tx) = radio {
        tx.close()?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watchdog_and_limits() {
        let t = Instant::now();
        begin();
        key(false);
        key(true);
        assert!(!held());
        assert!(valid(t, t, t + Duration::from_millis(300), VOICE_LIMIT));
        assert!(!valid(t, t, t + Duration::from_millis(401), VOICE_LIMIT));
        assert!(!valid(
            t,
            t + Duration::from_secs(30),
            t + Duration::from_secs(30),
            VOICE_LIMIT
        ));
        assert!(Encoder::new(&json!({"mode":"P25","id":0,"nac":0,"group":1})).is_err());
    }
    #[test]
    fn fm_dac_preserves_modulation_across_blocks() {
        for wide in [false, true] {
            let mut enc = Encoder::new(&json!({"mode":"FM","wide":wide})).unwrap();
            let mut wave = Wave {
                phase: C::new(1., 0.),
                prev: 0.,
                am: false,
            };
            let mut bytes = Vec::new();
            let mut last = C::new(1., 0.);
            let mut filter = Filter::new(97, 3100., 48000.);
            let max_dev = if wide { 5000. } else { 2500. };
            for frame in 0..10 {
                let input = (0..960)
                    .map(|i| {
                        let t = (frame * 960 + i) as f32 / 48000.;
                        C::new(
                            0.29 * (TAU * 820. * t).sin() + 0.32 * (TAU * 1875. * t).sin(),
                            0.,
                        )
                    })
                    .collect::<Vec<_>>();
                let voice = filter.run(&input, 1);
                let mut dev = VecDeque::from(enc.modulate(&voice).unwrap());
                let mut voiced = 0;
                for block in 0..2 {
                    wave.block(&mut dev, &mut bytes);
                    for (i, iq) in bytes.chunks_exact(FS / 48000 * 4).enumerate() {
                        let b = &iq[iq.len() - 4..];
                        let z = C::new(
                            i16::from_le_bytes([b[0], b[1]]) as f32,
                            i16::from_le_bytes([b[2], b[3]]) as f32,
                        );
                        let recovered = (z * last.conj()).arg() * 48000. / TAU;
                        last = z;
                        let expected = voice[block * 480 + i].re * max_dev;
                        assert!((recovered - expected).abs() < 19.);
                        if recovered.abs() > 500. {
                            voiced += 1;
                        }
                    }
                }
                assert!(voiced > 250);
            }
        }
    }
    #[test]
    fn iq_modulation() {
        for am in [true, false] {
            let mut wave = Wave {
                phase: C::new(1., 0.),
                am,
                prev: 0.,
            };
            let mut input = VecDeque::from(vec![if am { 0.5 } else { 2500. }; 480]);
            let mut bytes = vec![];
            wave.block(&mut input, &mut bytes);
            assert_eq!(bytes.len(), 96000);
            let sample = |i: usize| {
                C::new(
                    i16::from_le_bytes([bytes[i], bytes[i + 1]]) as f32,
                    i16::from_le_bytes([bytes[i + 2], bytes[i + 3]]) as f32,
                )
            };
            if am {
                assert!((sample(800).re - 16384.).abs() < 20.);
            } else {
                assert!(
                    ((sample(800) * sample(400).conj()).arg() * FS as f32 / TAU / 100. - 2500.)
                        .abs()
                        < 5.
                );
            }
        }
    }
}

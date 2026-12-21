use anyhow::{bail, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex,
    },
};
pub static VOLUME: AtomicU32 = AtomicU32::new(35);
type Queue = Arc<Mutex<VecDeque<f32>>>;
pub struct Speaker {
    queue: Queue,
    rate: u32,
    _stream: Stream,
    pub error: Arc<Mutex<Option<String>>>,
}
fn stream<T: SizedSample + FromSample<f32>>(
    device: &Device,
    cfg: StreamConfig,
    q: Queue,
    error: Arc<Mutex<Option<String>>>,
) -> Result<Stream> {
    let channels = cfg.channels as usize;
    Ok(device.build_output_stream(
        cfg,
        move |out: &mut [T], _| {
            let vol = VOLUME.load(Ordering::Relaxed) as f32 * 0.01;
            if let Ok(mut q) = q.try_lock() {
                for chunk in out.chunks_mut(channels) {
                    chunk.fill(T::from_sample(q.pop_front().unwrap_or(0.) * vol));
                }
            } else {
                out.fill(T::from_sample(0.));
            }
        },
        move |e| {
            if !matches!(
                e.kind(),
                cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
            ) {
                *error.lock().unwrap() = Some(e.to_string());
            }
        },
        None,
    )?)
}
impl Speaker {
    pub fn new() -> Result<Self> {
        let d = cpal::default_host()
            .default_output_device()
            .context("No hay salida de audio")?;
        let supported = d.default_output_config()?;
        let cfg = supported.config();
        let rate = cfg.sample_rate;
        let queue = Arc::new(Mutex::new(VecDeque::with_capacity(rate as usize)));
        let error = Arc::new(Mutex::new(None));
        let s = match supported.sample_format() {
            SampleFormat::F32 => stream::<f32>(&d, cfg, queue.clone(), error.clone())?,
            SampleFormat::I16 => stream::<i16>(&d, cfg, queue.clone(), error.clone())?,
            SampleFormat::I32 => stream::<i32>(&d, cfg, queue.clone(), error.clone())?,
            _ => bail!("Formato de audio no disponible"),
        };
        s.play()?;
        Ok(Self {
            queue,
            rate,
            _stream: s,
            error,
        })
    }
    pub fn play(&self, pcm: &[i16]) {
        if pcm.is_empty() {
            return;
        }
        let n = pcm.len() * self.rate as usize / 8000;
        let mut q = self.queue.lock().unwrap();
        if q.len() + n > self.rate as usize / 2 {
            q.clear();
        }
        for j in 0..n {
            let pos = j as f32 * 8000. / self.rate as f32;
            let i = pos as usize;
            let a = pcm[i] as f32;
            let b = pcm[(i + 1).min(pcm.len() - 1)] as f32;
            q.push_back((a + (b - a) * pos.fract()) / 32768.);
        }
    }
    pub fn clear(&self) {
        self.queue.lock().unwrap().clear();
    }
}

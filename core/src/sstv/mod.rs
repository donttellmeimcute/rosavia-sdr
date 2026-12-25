//! SSTV analógica sobre el canal sintonizado del Pluto+.
mod decode;
mod detect;
mod encode;
mod modes;
#[cfg(test)]
mod tests;
use decode::Frame;
use detect::Track;
pub use encode::Signal;
pub use modes::{find, Mode, MODES};
use rustfft::num_complex::Complex32 as C;
use std::{
    f32::consts::TAU,
    sync::{LazyLock, Mutex},
};

pub const CARRIERS: [&str; 4] = ["FM", "AM", "USB", "LSB"];
static MIX: LazyLock<Vec<C>> = LazyLock::new(|| {
    (0..960)
        .map(|i| C::from_polar(1., -TAU * 1900. * i as f32 / 48000.))
        .collect()
});

#[derive(Default)]
pub struct Receiver {
    tracks: [Track; 4],
    prev: C,
    dc: [C; 4],
    frame: Option<Frame>,
    phase: usize,
    dirty: bool,
}
impl Receiver {
    // Entrada compleja de 48 kS/s, independiente del volumen y del squelch.
    pub fn push(&mut self, iq: &[C], rx: u32) -> bool {
        let mut mixed: [Vec<C>; 4] = std::array::from_fn(|_| Vec::with_capacity(iq.len()));
        for &z in iq {
            let fm = (z * self.prev.conj()).arg();
            self.prev = z;
            let osc = MIX[self.phase];
            self.phase = (self.phase + 1) % MIX.len();
            for (k, x) in [C::new(fm, 0.), C::new(z.norm(), 0.), z, z.conj()]
                .into_iter()
                .enumerate()
            {
                self.dc[k] += (x - self.dc[k]) * 0.025;
                mixed[k].push((x - self.dc[k]) * osc);
            }
        }
        let data: [Vec<f32>; 4] = std::array::from_fn(|k| self.tracks[k].demod(&mixed[k]));
        let mut locked = false;
        for i in 0..data[0].len() {
            if let Some(frame) = &mut self.frame {
                if frame.active() {
                    let old = frame.rows;
                    frame.push(data[frame.track][i]);
                    self.dirty |= old != frame.rows || frame.lost;
                }
            }
            for (k, t) in self.tracks.iter_mut().enumerate() {
                if (rx == 1 && k != 1) || (rx == 2 && k != 0) {
                    continue;
                }
                if let Some(lock) = t.detect(data[k][i]) {
                    // Una portadora AM o FM puede producir dos bandas laterales
                    // con el mismo VIS. Priorizar la demodulación de la portadora.
                    if self.frame.as_ref().is_some_and(|f| {
                        f.active() && f.rows == 0 && f.buf_len() < 1200 && f.track <= k
                    }) {
                        continue;
                    }
                    self.frame = Some(Frame::new(lock, k));
                    self.dirty = true;
                    locked = true;
                }
            }
        }
        locked
    }
    pub fn receiving(&self) -> bool {
        self.frame.as_ref().is_some_and(Frame::active)
    }
    pub fn publish(&mut self, hz: i64) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        if let Some(f) = &self.frame {
            let mut out = SHARED.lock().unwrap_or_else(|e| e.into_inner());
            let seq = out.seq.wrapping_add(1);
            out.seq = seq;
            out.data.clear();
            for v in [
                seq,
                f.mode.id,
                f.rows as u32,
                f.track as u32,
                f.lost as u32,
                hz as u32,
                (hz >> 32) as u32,
            ] {
                out.data.extend_from_slice(&v.to_le_bytes());
            }
            out.data.extend_from_slice(&f.pixels);
        }
    }
}

#[derive(Default)]
struct Shared {
    seq: u32,
    data: Vec<u8>,
}
static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(|| Mutex::new(Shared::default()));

/// Bucle de prueba en memoria. No crea sockets ni usa el micrófono o el PTT.
/// # Safety
/// El llamador presta un búfer de len bytes RGBA, legible y escribible.
#[no_mangle]
pub unsafe extern "C" fn rv_sstv_loop(id: u32, carrier: u32, ptr: *mut u8, len: usize) -> i32 {
    if ptr.is_null() || len == 0 || len > 800 * 616 * 4 {
        return 0;
    }
    std::panic::catch_unwind(|| {
        let Some(&name) = ["FM", "FM25", "AM", "USB", "LSB"].get(carrier as usize) else {
            return 0;
        };
        let buf = std::slice::from_raw_parts_mut(ptr, len);
        let Ok(mut signal) = Signal::new(id, name, buf.to_vec()) else {
            return 0;
        };
        let mut rx = Receiver::default();
        let mut block = vec![];
        for _ in 0..signal.total.div_ceil(960) + 2 {
            block.clear();
            block.extend(signal.by_ref().take(960));
            block.resize(960, C::default());
            rx.push(&block, 0);
        }
        if let Some(frame) = rx.frame {
            if frame.rows == frame.mode.h && frame.mode.id == id {
                buf.copy_from_slice(&frame.pixels);
                return 1;
            }
        }
        0
    })
    .unwrap_or(0)
}

/// # Safety
/// El destino debe admitir cap bytes. Solo copia las imágenes nuevas.
#[no_mangle]
pub unsafe extern "C" fn rv_sstv_read(seq: u32, ptr: *mut u8, cap: usize) -> usize {
    let img = SHARED.lock().unwrap_or_else(|e| e.into_inner());
    if ptr.is_null() || seq == img.seq || cap < img.data.len() {
        return 0;
    }
    std::ptr::copy_nonoverlapping(img.data.as_ptr(), ptr, img.data.len());
    img.data.len()
}
/// # Safety
/// El destino debe admitir cap bytes de JSON UTF-8.
#[no_mangle]
pub unsafe extern "C" fn rv_sstv_modes(ptr: *mut u8, cap: usize) -> usize {
    let items=MODES.iter().map(|m|serde_json::json!({"id":m.id,"name":m.name,"w":m.w,"h":m.h,"ms":m.duration_ms().ceil() as u32})).collect::<Vec<_>>();
    let data = serde_json::json!({"modes":items,"carriers":CARRIERS}).to_string();
    if ptr.is_null() || cap < data.len() {
        return 0;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
    data.len()
}

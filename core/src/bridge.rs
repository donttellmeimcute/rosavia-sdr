//! Frontera FFI. Las operaciones de red nunca se ejecutan en el hilo de Flutter.
use crate::{
    audio::VOLUME,
    engine::{run, FOLLOW, FREQ, GAIN_REQUEST, RX_FILTER, SQL, STOP, TONE},
};
use std::{
    net::Ipv4Addr,
    sync::{
        atomic::{AtomicBool, Ordering::*},
        LazyLock, Mutex,
    },
    thread,
};
static BUSY: AtomicBool = AtomicBool::new(false);
static STATE: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::from("{}")));
fn send(text: String) {
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = text;
}
#[no_mangle]
pub extern "C" fn rv_start(ip: u32, hz: i64) -> i32 {
    if !(70_000_000..=6_000_000_000).contains(&hz) || BUSY.swap(true, AcqRel) {
        return 0;
    }
    FREQ.store(hz, Release);
    *GAIN_REQUEST.lock().unwrap() = None;
    STOP.store(false, Release);
    TONE.store(false, Release);
    send(serde_json::json!({"running":true,"mode":"Conectando…","base":hz,"hz":hz}).to_string());
    let result = thread::Builder::new()
        .name("Rosavia RX".into())
        .stack_size(6 * 1024 * 1024)
        .spawn(move || {
            let result = std::panic::catch_unwind(|| run(Ipv4Addr::from(ip), send, None, true));
            let (message, err) = match result {
                Ok(Ok(())) => ("Detenido".to_string(), false),
                Ok(Err(e)) => (format!("{e:#}"), true),
                Err(_) => (
                    "Error interno del receptor. Vuelve a conectar.".into(),
                    true,
                ),
            };
            send(serde_json::json!({"running":false,"mode":message,"error":err}).to_string());
            BUSY.store(false, Release);
        });
    if result.is_err() {
        BUSY.store(false, Release);
        send("{}".into());
        return 0;
    }
    1
}
#[no_mangle]
pub extern "C" fn rv_stop() {
    crate::tx::key(false);
    STOP.store(true, Release);
}
#[no_mangle]
pub extern "C" fn rv_set(hz: i64, volume: u32, follow: i32) {
    if (70_000_000..=6_000_000_000).contains(&hz) {
        FREQ.store(hz, Release);
    }
    VOLUME.store(volume.min(100), Release);
    FOLLOW.store(follow != 0, Release);
}
#[no_mangle]
pub extern "C" fn rv_doppler(hz: i32) {
    crate::engine::DOPPLER.store(hz.clamp(-250000, 250000), Release);
}
#[no_mangle]
pub extern "C" fn rv_filter(mode: u32, width: u32) {
    if mode <= 13
        && (width == 0
            || if mode == 3 {
                (60000..=200000).contains(&width)
            } else {
                (4000..=30000).contains(&width)
            })
    {
        RX_FILTER.store((mode << 24) | width, Release);
    }
}
#[no_mangle]
pub extern "C" fn rv_gain(mode: i32, db: i32) {
    if BUSY.load(Acquire) && !STOP.load(Acquire) && (-1..=3).contains(&mode) {
        *GAIN_REQUEST.lock().unwrap() = Some((mode, db));
    }
}
#[no_mangle]
pub extern "C" fn rv_sql(db: i32) {
    SQL.store(db.clamp(-120, -10), Release);
}
#[no_mangle]
pub extern "C" fn rv_tone() {
    TONE.store(true, Release);
}
/// # Safety
/// El llamador proporciona un búfer de escritura válido de al menos cap bytes.
#[no_mangle]
pub unsafe extern "C" fn rv_state(ptr: *mut u8, cap: usize) -> usize {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if ptr.is_null() || cap < s.len() {
        return 0;
    }
    std::ptr::copy_nonoverlapping(s.as_ptr(), ptr, s.len());
    s.len()
}

/// # Safety
/// `ptr` contiene exactamente `len` bytes de JSON UTF-8 durante esta llamada.
#[no_mangle]
pub unsafe extern "C" fn rv_tx(ip: u32, ptr: *const u8, len: usize) -> i32 {
    rv_tx_image(ip, ptr, len, std::ptr::null(), 0)
}
/// # Safety
/// JSON de configuración y, para SSTV, una imagen RGBA de tamaño exacto.
/// Ambos punteros solo son necesarios durante esta llamada.
#[no_mangle]
pub unsafe extern "C" fn rv_tx_image(
    ip: u32,
    ptr: *const u8,
    len: usize,
    rgba: *const u8,
    size: usize,
) -> i32 {
    if ptr.is_null() || len == 0 || len > 1024 {
        return 0;
    }
    let Ok(settings) =
        serde_json::from_slice::<serde_json::Value>(std::slice::from_raw_parts(ptr, len))
    else {
        return 0;
    };
    let image = if settings["mode"] == "SSTV" {
        if settings["live"] != true || rgba.is_null() || size == 0 || size > 800 * 616 * 4 {
            return 0;
        }
        let Some(id) = settings["format"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
        else {
            return 0;
        };
        let Ok(signal) = crate::sstv::Signal::new(
            id,
            settings["carrier"].as_str().unwrap_or(""),
            std::slice::from_raw_parts(rgba, size).to_vec(),
        ) else {
            return 0;
        };
        Some(signal)
    } else {
        if size != 0 {
            return 0;
        }
        None
    };
    if !settings.is_object() || BUSY.swap(true, AcqRel) {
        return 0;
    }
    let label = if let Some(ref signal) = image {
        crate::tx::begin_image(signal);
        "Preparando imagen SSTV…"
    } else {
        crate::tx::begin();
        "Preparando micrófono…"
    };
    send(serde_json::json!({"running":true,"mode":label}).to_string());
    let result = thread::Builder::new()
        .name("Rosavia PTT".into())
        .stack_size(6 * 1024 * 1024)
        .spawn(move || {
            let attempt = std::panic::catch_unwind(|| {
                if let Some(signal) = image {
                    crate::tx::send_image(Ipv4Addr::from(ip), settings, signal, send)
                } else {
                    crate::tx::run(Ipv4Addr::from(ip), settings, send).map(|_| "PTT liberado")
                }
            });
            crate::tx::key(false);
            let (message, error) = match attempt {
                Ok(Ok(status)) => (status.to_owned(), false),
                Ok(Err(e)) => (format!("{e:#}"), true),
                Err(_) => (
                    "TX interrumpida. Verifica la salida del Pluto+.".into(),
                    true,
                ),
            };
            send(
                serde_json::json!({"running":false,"mode":message,"error":error,"tx":false})
                    .to_string(),
            );
            BUSY.store(false, Release);
        });
    if result.is_err() {
        crate::tx::key(false);
        BUSY.store(false, Release);
        return 0;
    }
    1
}
#[no_mangle]
pub extern "C" fn rv_key(held: i32) {
    crate::tx::key(held == 1);
}

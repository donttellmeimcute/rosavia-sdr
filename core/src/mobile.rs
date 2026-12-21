//! TETRA TMO y TETRAPOL UHF de bajada. Solo un propietario del códec ETSI.
//! El receptor y el PTT se excluyen a través de BUSY. Las pruebas también
//! serializan el estado estático de las implementaciones nativas.
use rustfft::num_complex::Complex32 as C;
use std::{ffi::c_void, ptr::NonNull};
#[cfg(test)]
pub static NATIVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[repr(C)]
#[derive(Default)]
struct Status {
    protocol: i32,
    scr: i32,
    sync: i32,
    packets: i32,
    speech: i32,
    failures: i32,
    status: i32,
    cause: i32,
    level: f32,
}
extern "C" {
    fn rv_mobile_new() -> *mut c_void;
    fn rv_mobile_free(p: *mut c_void);
    fn rv_mobile_rx(
        p: *mut c_void,
        protocol: i32,
        iq: *const f32,
        pcm: *mut i16,
        status: *mut Status,
    ) -> i32;
    fn rv_tch_encode(reset: i32, pcm: *const i16, out: *mut u8);
    fn canal(data: *const u8, stolen: i32, speech: *mut i16) -> i32;
    fn sintetizar(speech: *const i16, stolen: i32, reset: i32, pcm: *mut i16);
}

pub(crate) fn speech(pcm: &[i16; 480], start: bool) -> [u8; 432] {
    let mut frame = [0u8; 432];
    unsafe {
        rv_tch_encode(start as i32, pcm.as_ptr(), frame.as_mut_ptr());
    }
    frame
}
pub(crate) fn audio(frame: &[u8; 432], start: bool) -> Option<Vec<i16>> {
    let mut pcm = vec![0i16; 480];
    let mut speech = [0i16; 274];
    unsafe {
        if canal(frame.as_ptr(), 0, speech.as_mut_ptr()) == 0 {
            return None;
        }
        sintetizar(speech.as_ptr(), 0, start as i32, pcm.as_mut_ptr());
    }
    Some(pcm)
}
pub struct Receiver {
    native: NonNull<c_void>,
    pub slot: i32,
    pub scr: i32,
}
impl Default for Receiver {
    fn default() -> Self {
        Self {
            native: NonNull::new(unsafe { rv_mobile_new() }).expect("Falta memoria de radio"),
            slot: 0,
            scr: -1,
        }
    }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        unsafe { rv_mobile_free(self.native.as_ptr()) }
    }
}
impl Receiver {
    pub fn push(&mut self, tetra: bool, iq: &[C]) -> Option<(&'static str, Vec<i16>)> {
        if iq.len() != 960 {
            return None;
        }
        let mut s = Status::default();
        let mut pcm = [0i16; 1920];
        // Complex32 tiene dos f32 consecutivos. El adaptador no conserva punteros.
        let n = unsafe {
            rv_mobile_rx(
                self.native.as_ptr(),
                if tetra { 1 } else { 2 },
                iq.as_ptr().cast(),
                pcm.as_mut_ptr(),
                &mut s,
            )
        };
        if s.protocol == 0 || !(0..=1920).contains(&n) {
            return None;
        }
        let name = if tetra {
            self.slot = s.cause;
            if s.status == 2 {
                "TETRA TMO · Voz"
            } else {
                "TETRA TMO · Sincronizado"
            }
        } else {
            self.scr = s.scr;
            match s.status {
                2 => "TETRAPOL · Voz en claro",
                3 => "TETRAPOL · Canal inactivo",
                4 => "TETRAPOL · Llamada protegida",
                5 => "TETRAPOL · Voz sin confirmar",
                6 => "TETRAPOL · Señalización",
                _ => "TETRAPOL · Sincronizado",
            }
        };
        Some((name, pcm[..n as usize].to_vec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    extern "C" {
        fn pol_vector(out: *mut u8, scr: i32, f: i32, input: *const u8) -> i32;
    }
    #[test]
    fn tetra_speech() {
        let _lock = NATIVE.lock().unwrap_or_else(|e| e.into_inner());
        let mut peak = 0;
        for i in 0..12 {
            let pcm = std::array::from_fn(|j| (12000. * (j as f32 * TAU / 25.).sin()) as i16);
            let air = speech(&pcm, i == 0);
            let y = audio(&air, i == 0).expect("TCH");
            peak = peak.max(y.iter().map(|x| x.unsigned_abs()).max().unwrap());
        }
        assert!(peak > 300);
    }
    #[test]
    fn tmo_auto() {
        let _guard = NATIVE.lock().unwrap_or_else(|e| e.into_inner());
        extern "C" {
            fn test_sync(info: *const u8, out: *mut u8);
            fn test_block(out: *mut u8, len: i32, usage: i32);
        }
        let bb = |usage| {
            let mut b = [0u8; 30];
            unsafe {
                test_block(b.as_mut_ptr(), 30, usage);
            }
            b
        };
        let mut data = Vec::new();
        let mut state = 8u32;
        let mut first = true;
        for frame in 0..15 {
            for slot in 0..4 {
                let mut b: [u8; 510] = std::array::from_fn(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    (state >> 31) as u8
                });
                if slot == 0 && frame < 5 {
                    let mut sb = [0u8; 60];
                    for (i, n, x) in [
                        (4, 6, 1),
                        (12, 5, frame + 1),
                        (17, 6, 1),
                        (31, 10, 1),
                        (41, 14, 1),
                    ] {
                        sb[i..i + n].copy_from_slice(&crate::dmr::word(x, n));
                    }
                    b[14..94].fill(0);
                    b[14..22].fill(1);
                    b[86..94].fill(1);
                    unsafe {
                        test_sync(sb.as_ptr(), b[94..214].as_mut_ptr());
                    }
                    for (d, x) in b[214..252]
                        .iter_mut()
                        .zip(b"11000001100111001110100111000001100111")
                    {
                        *d = x - b'0';
                    }
                    b[252..282].copy_from_slice(&bb(0));
                } else {
                    let voice = slot == 2 && frame >= 5;
                    let a = bb(if voice { 9 } else { 0 });
                    b[230..244].copy_from_slice(&a[..14]);
                    b[266..282].copy_from_slice(&a[14..]);
                    for (d, x) in b[244..266].iter_mut().zip(b"1101000011101001110100") {
                        *d = x - b'0';
                    }
                    if voice {
                        let pcm =
                            std::array::from_fn(|i| (13000. * (TAU * i as f32 / 24.).sin()) as i16);
                        let mut tch = speech(&pcm, first);
                        first = false;
                        unsafe {
                            test_block(tch.as_mut_ptr(), 432, 0);
                        }
                        b[14..230].copy_from_slice(&tch[..216]);
                        b[282..498].copy_from_slice(&tch[216..]);
                    }
                }
                data.extend(b);
            }
        }
        let mut samples = vec![C::default(); data.len() * 4 / 3 + 1920];
        let pulse = crate::dmo::pulse();
        let mut phase = 0;
        for (i, d) in data.chunks_exact(2).enumerate() {
            phase = (phase + [1, 3, -1, -3][crate::dmr::number(d) as usize]) % 8;
            let z = C::from_polar(0.45, phase as f32 * TAU / 8.);
            for (j, &v) in pulse.iter().enumerate() {
                if (8 * i + j) % 3 == 0 {
                    samples[(8 * i + j) / 3] += z * v;
                }
            }
        }
        // Variar el instante de inicio de la captura a lo largo de tres símbolos.
        for k in 0..8 {
            let mut tmp = vec![C::default(); k];
            tmp.extend_from_slice(&samples);
            let m = crate::engine::auto_test(&tmp, "TETRA TMO");
            assert_eq!(m, 30, "TMO, fase {k}");
        }
    }
    fn frame(f: i32, input: &[u8]) -> [u8; 160] {
        let mut out = [0; 160];
        assert_eq!(input.len(), if f < 0 { 120 } else { 8 });
        assert!(unsafe { pol_vector(out.as_mut_ptr(), 22, f, input.as_ptr()) } >= 0);
        out
    }
    #[test]
    fn tetrapol_clear_only() {
        let _lock = NATIVE.lock().unwrap_or_else(|e| e.into_inner());
        for variant in 0..3 {
            let mut rx = Receiver::default();
            let idle = frame(0, &[0x7f, 0xff, 3, 5, 0x58, 0x12, 0x89, 0xc8]);
            let mut frames = vec![idle; 16];
            if variant < 2 {
                let mut pkt = vec![0x7f, 0xff, 3, 5, 3, 0x3e, 0x83, variant, 0, 0, 0, 0, 0, 0];
                let mut fcs = 0xffffu16;
                for &b in &pkt {
                    fcs ^= b as u16;
                    for _ in 0..8 {
                        fcs = (fcs >> 1) ^ ((fcs & 1) * 0x8408);
                    }
                }
                pkt.extend((!fcs).to_le_bytes());
                frames.extend([frame(1, &pkt[..8]), frame(3, &pkt[8..])]);
            }
            let mut raw = [0u8; 120];
            for i in [0, 1, 3, 5, 8, 13, 18, 27, 31, 38, 42, 44, 47, 50] {
                raw[i] = 1;
            }
            frames.extend([frame(-1, &raw); 20]);
            frames.extend([idle; 9]);
            let mut phase = 0.;
            let mut samples = vec![C::default(); 337];
            for b in frames.into_iter().flatten() {
                for _ in 0..6 {
                    phase = (phase + (b as f32 * 2. - 1.) * TAU / 24.) % TAU;
                    samples.push(C::from_polar(0.5, phase));
                }
            }
            let mut voice = 0;
            let mut last = "";
            for iq in samples.chunks_exact(960) {
                if let Some((mode, pcm)) = rx.push(false, iq) {
                    last = mode;
                    if pcm.iter().any(|x| *x != 0) {
                        voice += 1;
                    }
                }
            }
            let auto = crate::engine::auto_test(&samples, "TETRAPOL");
            if variant == 0 {
                assert!(auto >= 15, "Auto POL {auto}");
            } else {
                assert_eq!(auto, 0);
            }
            assert_eq!(rx.scr, 22);
            assert!(last.contains("inactivo"));
            if variant == 0 {
                assert!(voice >= 14, "voz {voice}");
            } else {
                assert_eq!(voice, 0);
            }
        }
    }
}

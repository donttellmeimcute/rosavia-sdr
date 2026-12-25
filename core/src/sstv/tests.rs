use super::*;
// Prueba opcional con señales FM de un codificador independiente.
// Cada fichero VIS.iq contiene siete segundos de barras, complex64 a 48 kS/s.
#[test]
fn external_iq() {
    let Some(dir) = std::env::var_os("ROSAVIA_TEST_SSTV") else {
        return;
    };
    let mut errors = vec![];
    for id in [
        8, 44, 40, 60, 56, 76, 113, 99, 95, 98, 96, 97, 94, 55, 2, 10,
    ] {
        let data = std::fs::read(std::path::Path::new(&dir).join(format!("{id}.iq"))).unwrap();
        let mut filter = crate::dsp::Filter::new(97, 7800., 48000.);
        let mut rx = Receiver::default();
        for block in data.chunks_exact(960 * 8) {
            let samples = block
                .chunks_exact(8)
                .map(|b| {
                    C::new(
                        f32::from_le_bytes(b[..4].try_into().unwrap()),
                        f32::from_le_bytes(b[4..].try_into().unwrap()),
                    )
                })
                .collect::<Vec<_>>();
            rx.push(&filter.run(&samples, 1), 0);
        }
        let Some(f) = rx.frame else {
            errors.push(id);
            continue;
        };
        let m = f.mode;
        let expected = bars(m);
        let mut mae = 0.;
        let mut n = 0;
        for y in 0..f.rows {
            for col in [0, 1, 2, 3, 4] {
                if (id == 2 || id == 10) && col > 0 && col < 4 {
                    continue;
                }
                let idx = (m.w * y + (m.w * (2 * col + 1) / 10)) * 4;
                for j in idx..idx + 3 {
                    mae += f.pixels[j].abs_diff(expected[j]) as f32;
                    n += 1;
                }
            }
        }
        mae /= n as f32;
        println!("{} -> {} {} filas, error {:.1}", id, m.name, f.rows, mae);
        if m.id != id || f.lost || f.rows < 4 || mae > 29. {
            errors.push(id);
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
}

fn bars(m: &Mode) -> Vec<u8> {
    let mut pixels = vec![0; m.w * m.h * 4];
    for (i, p) in pixels.chunks_exact_mut(4).enumerate() {
        let x = (i % m.w) * 5 / m.w;
        let c = if x == 0 {
            [24, 24, 24]
        } else if x == 4 {
            [225, 225, 225]
        } else {
            let mut c = [32, 32, 32];
            c[x - 1] = 217;
            c
        };
        p[..3].copy_from_slice(&c);
        p[3] = 255;
    }
    pixels
}

fn run(id: u32, carrier: &str, full: bool, lead: usize) {
    let m = find(id).unwrap();
    let input = bars(m);
    let mut tx = Signal::new(id, carrier, input.clone()).unwrap();
    let mut rx = Receiver::default();
    rx.push(&vec![C::default(); lead], 0);
    let mut chunk = vec![];
    let mut end = 0;
    while end < 2 {
        chunk.clear();
        chunk.extend(tx.by_ref().take(960));
        if chunk.len() < 960 {
            end += 1;
            chunk.resize(960, C::default());
        }
        rx.push(&chunk, 0);
        if !full && rx.frame.as_ref().is_some_and(|f| f.rows >= 4) {
            break;
        }
        if rx.frame.as_ref().is_some_and(|f| f.lost) {
            break;
        }
        if !full && tx.samples > 48 * (m.duration_ms() as usize + 20) {
            break;
        }
    }
    let f = rx
        .frame
        .unwrap_or_else(|| panic!("Sin VIS {} {carrier}, inicio {lead}", m.name));
    assert_eq!(
        f.mode.id, id,
        "{} {carrier} {} en lugar de {}",
        m.name, f.mode.name, m.name
    );
    assert!(!f.lost, "{} {carrier} se perdió en {}", m.name, f.rows);
    assert_eq!(f.rows, if full { m.h } else { 4 }, "{} {carrier}", m.name);
    for y in 0..f.rows {
        let row = m.row(y);
        for col in [0, 1, 2, 3, 4] {
            let pos = (row * m.w + m.w * (2 * col + 1) / 10) * 4;
            if m.scan.iter().any(|v| v.1 == modes::Part::Mono) && (1..4).contains(&col) {
                continue;
            }
            let got = &f.pixels[pos..pos + 3];
            let expected = &input[pos..pos + 3];
            assert!(
                got.iter().zip(expected).all(|(&a, &b)| a.abs_diff(b) < 25),
                "{} {carrier} pista {} y={row} x={col} {got:?} esperado {expected:?}",
                m.name,
                f.track
            );
        }
    }
}
#[test]
fn all_formats() {
    let mut errors = vec![];
    for (i, m) in MODES.iter().enumerate() {
        if std::panic::catch_unwind(|| run(m.id, "FM", false, (i * 7) % 48)).is_err() {
            errors.push(&m.name);
        }
    }
    assert!(errors.is_empty(), "{errors:?}");
    println!("{} formatos", MODES.len());
}
#[test]
fn carriers() {
    for c in ["AM", "FM25", "USB", "LSB", "FM"] {
        run(8, c, false, 25);
    }
}
#[test]
fn full_frame() {
    for id in [2, 8, 95, 44, 76, 0x2523] {
        run(id, "FM", true, 0);
    }
}
#[test]
#[ignore = "Barrido exhaustivo de imágenes completas"]
fn all_full_frames() {
    for (i, m) in MODES.iter().enumerate() {
        run(m.id, "FM", true, (i * 7) % 48);
        println!("{} OK", m.name);
    }
}
#[test]
fn starts_and_modulations() {
    for c in ["AM", "FM", "FM25", "USB", "LSB"] {
        for t in (0..48).step_by(4) {
            run(8, c, false, t);
        }
    }
}
#[test]
fn malformed_headers() {
    let mut t = Track::default();
    for (duration, f) in [
        (300, 1900.),
        (10, 1200.),
        (300, 1900.),
        (30, 1200.),
        (90, 1300.),
        (30, 1100.),
        (120, 1300.),
        (30, 1200.),
        (800, 1800.),
    ] {
        for _ in 0..duration * 12 {
            assert!(t.detect(f).is_none());
        }
    }
    assert!(Signal::new(8, "FM", vec![]).is_err());
    assert!(Signal::new(8, "BAD", bars(find(8).unwrap())).is_err());
}

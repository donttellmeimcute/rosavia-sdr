//! Una descripción por modo para los dos sentidos. Tiempos en milisegundos.
//! Referencias y diferencias entre equipos en docs/SSTV.md.
use std::sync::LazyLock;
#[derive(Debug, Copy, Clone, PartialEq)]
pub(super) enum Part {
    Tone(f32),
    Red,
    Green,
    Blue,
    Y,
    Cr,
    Cb,
    Y2,
    Mono,
}
use Part::*;
pub(super) type Scan = Vec<(f64, Part)>;

pub struct Mode {
    pub name: String,
    pub id: u32,
    pub w: usize,
    pub h: usize,
    pub(super) scan: Scan,
    pub(super) line: f64,
    pub(super) step: usize,
    pub(super) fields: usize,
    pub(super) black: f32,
    pub(super) span: f32,
    pub(super) sync: f32,
    pub(super) prefix: Scan,
}
pub(super) const AVT_BIT: f64 = 9.7646;
impl Mode {
    pub(super) fn row(&self, y: usize) -> usize {
        let n = self.h / self.fields;
        (y % n) * self.fields + y / n
    }
    pub(super) fn header(&self) -> Scan {
        let mut seq = vec![(300., Tone(1900.)), (10., Tone(1200.)), (300., Tone(1900.))];
        if self.id > 0xffff {
            seq.extend([(100., Tone(2100.)), (22., Tone(1900.))]);
            for i in 0..24 {
                seq.push((
                    22.,
                    Tone(if self.id & (1 << i) != 0 {
                        1900.
                    } else {
                        2100.
                    }),
                ));
            }
        } else {
            let mut code = if self.id == 0x14c { 76 } else { self.id };
            let bits = if code > 127 {
                16
            } else {
                code |= (code.count_ones() & 1) << 7;
                8
            };
            seq.push((30., Tone(1200.)));
            for i in 0..bits {
                seq.push((30., Tone(if code & (1 << i) != 0 { 1100. } else { 1300. })));
            }
            seq.push((30., Tone(1200.)));
        }
        seq.extend_from_slice(&self.prefix);
        seq
    }
    pub fn duration_ms(&self) -> f64 {
        self.header().iter().map(|s| s.0).sum::<f64>() + self.line * (self.h / self.step) as f64
    }
}
fn mode(name: &str, id: u32, w: usize, h: usize, scan: Scan) -> Mode {
    let step = if scan.iter().any(|p| p.1 == Y2) { 2 } else { 1 };
    let narrow = id > 0xffff;
    Mode {
        name: name.into(),
        id,
        w,
        h,
        line: scan.iter().map(|s| s.0).sum(),
        scan,
        step,
        fields: if matches!(id, 104 | 105) { 4 } else { 1 },
        black: if narrow { 2044. } else { 1500. },
        span: if narrow { 256. } else { 800. },
        sync: if narrow { 1900. } else { 1200. },
        prefix: vec![],
    }
}
pub static MODES: LazyLock<Vec<Mode>> = LazyLock::new(|| {
    let mut list = vec![];
    let s = Tone(1200.);
    let b = Tone(1500.);
    let mid = Tone(1900.);
    let white = Tone(2300.);
    for (id, t, w, h, sync, porch, lum, gap) in [
        (8, 36, 320, 240, 9., 3., 88., 6.),
        (12, 72, 320, 240, 9., 3., 138., 6.),
        (4, 24, 160, 120, 6., 2., 92., 4.),
        (0, 12, 160, 120, 5., 2., 60., 3.),
    ] {
        let mut v = vec![
            (sync, s),
            (porch, b),
            (lum, Y),
            (gap * 0.75, b),
            (gap * 0.25, mid),
            (lum / 2., Cr),
        ];
        if id == 8 || id == 0 {
            v.extend([(sync, s), (porch, b), (lum, Y2)]);
        }
        v.extend([
            (gap * 0.75, white),
            (gap * 0.25, if id == 12 { b } else { mid }),
            (lum / 2., Cb),
        ]);
        list.push(mode(&format!("Robot {t}"), id, w, h, v));
    }
    for (n, id, h, c) in [
        (1, 44, 256, 146.432),
        (2, 40, 256, 73.216),
        (3, 36, 128, 146.432),
        (4, 32, 128, 73.216),
        (0, 105, 256, 146.432),
    ] {
        let name = if n == 0 {
            "MSCAN TV-2".to_owned()
        } else {
            format!("Martin M{n}")
        };
        let sep = (0.572, b);
        list.push(mode(
            &name,
            id,
            320,
            h,
            vec![
                (4.862, s),
                sep,
                (c, Green),
                sep,
                (c, Blue),
                sep,
                (c, Red),
                sep,
            ],
        ));
    }
    for (n, id, h, c) in [
        ("S1", 60, 256, 138.240),
        ("S2", 56, 256, 88.064),
        ("DX", 76, 256, 345.6),
        ("S3", 52, 128, 138.240),
        ("S4", 48, 128, 88.064),
    ] {
        let sep = (1.5, b);
        let mut m = mode(
            &format!("Scottie {n}"),
            id,
            320,
            h,
            vec![sep, (c, Green), sep, (c, Blue), (9., s), sep, (c, Red)],
        );
        m.prefix.push((9., s));
        list.push(m);
    }
    for (name, id, w, h, c) in [
        ("PD50", 93, 320, 256, 91.52),
        ("PD90", 99, 320, 256, 170.24),
        ("PD120", 95, 640, 496, 121.6),
        ("PD160", 98, 512, 400, 195.584),
        ("PD180", 96, 640, 496, 183.04),
        ("PD240", 97, 640, 496, 244.48),
        ("PD290", 94, 800, 616, 228.8),
        ("PD120W", 101, 768, 432, 145.92),
        ("JB60", 102, 640, 496, 56.24),
    ] {
        list.push(mode(
            name,
            id,
            w,
            h,
            vec![(20., s), (2.08, b), (c, Y), (c, Cr), (c, Cb), (c, Y2)],
        ));
    }
    for (n, id, rate) in [(3, 113, 4800.), (5, 114, 3200.), (7, 115, 2400.)] {
        let sep = (5000. / rate, b);
        let c = 640000. / rate;
        list.push(mode(
            &format!("Pasokon P{n}"),
            id,
            640,
            496,
            vec![
                (25000. / rate, s),
                sep,
                (c, Red),
                sep,
                (c, Green),
                sep,
                (c, Blue),
                sep,
            ],
        ));
    }
    for (name, id, h, sync, line) in [
        ("Wraase SC2-30", 51, 128, 5.5006, 240.3846),
        ("Wraase SC2-60", 59, 256, 5.5006, 240.3846),
        ("Wraase SC2-120", 63, 256, 5.52248, 475.52248),
        ("Wraase SC2-180", 55, 256, 5.5225, 711.0225),
        ("MSCAN TV-1", 104, 256, 5.5225, 711.0225),
    ] {
        let k = if id == 55 || id == 104 { 1. } else { 2. };
        let c = (line - sync - 0.5) / (2. + k);
        list.push(mode(
            name,
            id,
            320,
            h,
            vec![(sync, s), (0.5, b), (c, Red), (k * c, Green), (c, Blue)],
        ));
    }
    for (name, id, w, h, c) in [
        ("24", 16, 128, 128, 54.),
        ("48", 20, 128, 256, 54.),
        ("48Q", 24, 256, 128, 108.),
        ("96", 28, 256, 256, 108.),
    ] {
        list.push(mode(
            &format!("Wraase SC1-{name}"),
            id,
            w,
            h,
            vec![(6., s), (c, Green), (6., s), (c, Blue), (6., s), (c, Red)],
        ));
    }
    for (n, id, h, line) in [
        (8, 2, 120, 66.89709),
        (12, 6, 120, 100.),
        (24, 10, 240, 100.),
        (36, 14, 240, 150.),
    ] {
        let sync = if n == 36 { 9. } else { 6. };
        list.push(mode(
            &format!("Robot B/N {n}"),
            id,
            if h == 120 { 160 } else { 320 },
            h,
            vec![(sync, s), (line - sync, Mono)],
        ));
    }
    for (name, id, c) in [
        ("MP73", 0x2523, 140.),
        ("MP115", 0x2923, 223.),
        ("MP140", 0x2a23, 270.),
        ("MP175", 0x2c23, 340.),
        ("MP73-N", 0x5c256d, 140.),
        ("MP110-N", 0x44456d, 212.),
        ("MP140-N", 0x40556d, 270.),
    ] {
        let (a, p) = if id > 0xffff {
            (mid, Tone(2044.))
        } else {
            (s, b)
        };
        list.push(mode(
            name,
            id,
            320,
            256,
            vec![(9., a), (1., p), (c, Y), (c, Cr), (c, Cb), (c, Y2)],
        ));
    }
    for (name, id, c) in [
        ("MR73", 0x4523, 138.),
        ("MR90", 0x4623, 171.),
        ("MR115", 0x4923, 220.),
        ("MR140", 0x4a23, 269.),
        ("MR175", 0x4c23, 337.),
        ("ML180", 0x8523, 176.5),
        ("ML240", 0x8623, 236.5),
        ("ML280", 0x8923, 277.5),
        ("ML320", 0x8a23, 317.5),
    ] {
        let (w, h) = if name.starts_with("ML") {
            (640, 496)
        } else {
            (320, 256)
        };
        list.push(mode(
            name,
            id,
            w,
            h,
            vec![
                (9., s),
                (1., b),
                (c + 0.1, Y),
                (c / 2. + 0.1, Cr),
                (c / 2. + 0.1, Cb),
            ],
        ));
    }
    for (name, id, c) in [
        ("MC110-N", 0x05456d, 140.),
        ("MC140-N", 0x01556d, 180.),
        ("MC180-N", 0x0d656d, 232.),
    ] {
        list.push(mode(
            name,
            id,
            320,
            256,
            vec![
                (8., mid),
                (0.5, Tone(2044.)),
                (c, Red),
                (c, Green),
                (c, Blue),
            ],
        ));
    }
    for (name, base, w, h, c, tag) in [
        ("24", 64, 128, 120, 62.5, 2),
        ("90", 68, 320, 240, 125., 5),
        ("94", 72, 320, 200, 156.25, 3),
        ("188", 76, 320, 400, 156.25, 3),
        ("125 B/N", 80, 320, 400, 312.5, 3),
    ] {
        for (i, ext) in ["", " N", " QRM", " N+QRM"].iter().enumerate() {
            let n = base + i as u32;
            let v = if base == 80 {
                vec![(c, Mono)]
            } else {
                vec![(c, Red), (c, Green), (c, Blue)]
            };
            // El VIS 76 también designa Scottie DX. Distinguir por la cuenta AVT.
            let mut m = mode(
                &format!("AVT {name}{ext}"),
                if n == 76 { 0x14c } else { n },
                w,
                h,
                v,
            );
            let dev = if i & 1 == 1 {
                m.black = 1700.;
                m.span = 400.;
                200.
            } else {
                300.
            };
            if i >= 2 {
                m.fields = 2;
            }
            for count in 0..32 {
                m.prefix.push((AVT_BIT, mid));
                let data: u32 = tag * 32 + count;
                for j in (0..16).rev() {
                    let one = ((data << 8 | (data ^ 255)) >> j) & 1 == 1;
                    m.prefix
                        .push((AVT_BIT, Tone(if one { 1900. + dev } else { 1900. - dev })));
                }
            }
            m.prefix.push((0.305, b));
            list.push(m);
        }
    }
    let mut fax = mode("FAX480", 85, 512, 480, vec![(5.12, s), (262.144, Mono)]);
    for _ in 0..1220 {
        fax.prefix.extend([(2.048, b), (2.048, white)]);
    }
    for _ in 0..20 {
        fax.prefix.extend([(5.12, s), (262.144, white)]);
    }
    list.push(fax);
    list
});
pub fn find(id: u32) -> Option<&'static Mode> {
    MODES.iter().find(|m| m.id == id)
}

use crate::digital::{Decoder, Event};
use crate::dsp::{Analog, Filter, Mode};
use p25::{frame, trellis};
use rustfft::num_complex::Complex32 as C;
use std::f32::consts::TAU;
#[test]
fn analog_modes_and_silence() {
    for mode in [Mode::Am, Mode::Fm, Mode::Wide, Mode::Quiet] {
        let mut a = Analog::default();
        let mut lp = Filter::new(85, 17900., 240000.);
        let mut last = (Mode::Quiet, vec![]);
        for block in 0..60 {
            let wide: Vec<_> = (0..4800)
                .map(|i| {
                    let t = (block * 4800 + i) as f32 / 240000.;
                    let wave = (TAU * 750. * t).sin();
                    match mode {
                        Mode::Quiet => C::default(),
                        Mode::Am => C::new(0.4 + 0.2 * wave, 0.),
                        Mode::Fm => C::from_polar(0.4, 2. * wave),
                        Mode::Wide => C::from_polar(0.4, 75. * wave),
                    }
                })
                .collect();
            last = a.decode(&lp.run(&wide, 5), &wide, mode == Mode::Wide);
        }
        assert_eq!(last.0, mode);
        assert_eq!(last.1.iter().any(|x| *x != 0), mode != Mode::Quiet);
    }
}

#[test]
fn trunking_crc_and_inversion() {
    let sync: Vec<_> = (0..24)
        .map(|i| ((0x5575f5ff77ffu64 >> (46 - 2 * i)) & 3) as u8)
        .collect();
    for bad in [false, true] {
        for polarity in [-1., 1.] {
            let mut msg = [0u8; 12];
            msg[0] = 0x80;
            msg[4] = 11;
            msg[6] = 1;
            trellis::tsbk_seal(&mut msg);
            if bad {
                msg[11] ^= 1;
            }
            let coded = trellis::interleave(&trellis::trellis_encode(&msg));
            let frame = frame::tsdu_frame_dibits(&sync, 0x293, &[coded]);
            let mut phase = 0.;
            let iq: Vec<_> = frame
                .iter()
                .copied()
                .cycle()
                .take(frame.len() * 10)
                .flat_map(|v| std::iter::repeat_n(v, 10))
                .map(|v| {
                    phase +=
                        TAU * (170. + polarity * [600., 1800., -600., -1800.][v as usize]) / 48000.;
                    C::from_polar(0.25, phase)
                })
                .collect();
            let mut d = Decoder::default();
            let mut count = 0;
            for b in iq.chunks(960) {
                for ev in d.push(b) {
                    match ev {
                        Event::Control(_, _) => count += 1,
                        Event::Voice(_) => panic!("audio de control"),
                        _ => {}
                    }
                }
            }
            if bad {
                assert_eq!(count, 0)
            } else {
                assert!(count >= 6, "{count}")
            }
        }
    }
}

#[test]
fn spectrum_tracks_gain_without_clipping() {
    let mut fft = crate::dsp::Analyzer::new(8192);
    for gain in [0.001, 0.9] {
        let raw: Vec<_> = (0..8192)
            .map(|j| C::from_polar(gain, j as f32 * TAU / 8.))
            .collect();
        let points = fft.plot(&raw);
        assert_eq!(points.len(), 512);
        assert!(points[320] > 150);
        assert!(points.iter().filter(|v| **v < 80).count() > 450);
    }
}

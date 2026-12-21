//! Comprobación local con vectores CU8 a 48 kHz. No escribe ni reproduce audio.
use rosavia::{
    digital::{Decoder, Event},
    dsp::{Analog, Filter, Mode},
};
use rustfft::num_complex::Complex32 as C;
fn main() {
    for path in std::env::args().skip(1) {
        let bytes = std::fs::read(&path).unwrap();
        let data: Vec<C> = bytes
            .chunks_exact(2)
            .map(|s| C::new(s[0] as f32 - 127.5, s[1] as f32 - 127.5) / 128.)
            .collect();
        let mut f = Filter::new(65, 3800., 48000.);
        let mut decoder = Decoder::default();
        let mut analog = Analog::default();
        let (mut sync, mut pcm, mut protected, mut analog_blocks) = (0, 0, 0, 0);
        for x in data.chunks_exact(960) {
            if analog.decode(x, x, false).0 != Mode::Quiet {
                analog_blocks += 1
            }
            for e in decoder.push(&f.run(x, 1)) {
                sync += 1;
                match e {
                    Event::Protected => protected += 1,
                    Event::Voice(p) => pcm += p.iter().filter(|&&a| a != 0).count(),
                    _ => {}
                }
            }
        }
        println!("{path}: sync {sync} audio {pcm} protected {protected} analog {analog_blocks}");
    }
}

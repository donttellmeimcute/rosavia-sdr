//! Prueba directa acotada. Solo imprime contadores, sin muestras ni identificadores.
use rosavia::engine::{run, FREQ};
use std::sync::atomic::Ordering;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    anyhow::ensure!(a.len() >= 4, "receiver <IPv4> <Hz> <segundos> [--audio]");
    FREQ.store(a[2].parse()?, Ordering::Relaxed);
    let mut n = 0;
    let mut previous = String::new();
    run(
        a[1].parse()?,
        |s| {
            let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
            v.as_object_mut().unwrap().remove("bins");
            n += 1;
            let mode = v["mode"].to_string();
            if mode != previous || n % 50 == 0 {
                println!("{v}");
            }
            previous = mode;
        },
        Some(a[3].parse::<u64>()? * 50),
        a.iter().any(|s| s == "--audio"),
    )
}

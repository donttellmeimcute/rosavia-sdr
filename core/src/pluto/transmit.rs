//! TX1 mediante IIOD clásico, sin búfer cíclico. Exclusivo del PTT.
use super::{device, sample_rate_matches, Link};
use anyhow::{ensure, Context, Result};
use std::{io::Write, net::Ipv4Addr, time::Duration};

const OFF: &str = "OUTPUT altvoltage1 powerdown";
const LO: &str = "OUTPUT altvoltage1 frequency";
const RATE: &str = "OUTPUT voltage0 sampling_frequency";
const BW: &str = "OUTPUT voltage0 rf_bandwidth";
const LEVEL: &str = "OUTPUT voltage0 hardwaregain";
const DDS: &str = "OUTPUT altvoltage0 raw";
pub(crate) const FS: usize = 2_400_000;
const BLOCK: usize = FS / 100;
pub(crate) struct TxRadio {
    control: Link,
    stream: Option<Link>,
    phy: String,
    dac: String,
    old: [i64; 3],
    closed: bool,
}
fn connect(ip: Ipv4Addr) -> Result<Link> {
    let link = Link::new(ip)?;
    let t = Some(Duration::from_millis(350));
    link.0.get_ref().set_write_timeout(t)?;
    link.0.get_ref().set_read_timeout(t)?;
    Ok(link)
}
impl TxRadio {
    fn set(&mut self, key: &str, v: i64) -> Result<()> {
        // Evitar volver a pedir al PLL un valor ya redondeado en cada PTT.
        if key == RATE && sample_rate_matches(v, self.control.value(&self.phy, RATE)?) {
            return Ok(());
        }
        self.control.set(&self.phy, key, v)?;
        let actual = self.control.value(&self.phy, key)?;
        if key == RATE {
            ensure!(sample_rate_matches(v,actual),
                "Muestreo TX incompatible. Se pidieron {v} muestras/s y el Pluto+ devolvió {actual}.");
        } else {
            ensure!(
                actual == v || (key == LO && actual.abs_diff(v) <= 100),
                "El Pluto+ no confirmó {key}. Se pidió {v} y devolvió {actual}."
            );
        }
        Ok(())
    }
    pub(crate) fn open(
        ip: Ipv4Addr,
        hz: i64,
        attenuation: i64,
        held: impl Fn() -> bool,
    ) -> Result<Self> {
        Self::configure(|| connect(ip), hz, attenuation, held)
    }
    fn configure(
        connect_link: impl Fn() -> Result<Link>,
        hz: i64,
        attenuation: i64,
        held: impl Fn() -> bool,
    ) -> Result<Self> {
        ensure!(
            (70_000_000..=6_000_000_000).contains(&hz) && (10..=80).contains(&attenuation),
            "Parámetros de TX no válidos"
        );
        let mut ctrl = connect_link()?;
        let xml = ctrl.get("PRINT")?;
        let phy = device(&xml, "ad9361-phy")?;
        let dac = device(&xml, "cf-ad9361-dds-core-lpc")?;
        let old = [
            ctrl.value(&phy, RATE)?,
            ctrl.value(&phy, BW)?,
            ctrl.value(&phy, LO)?,
        ];
        let mut stream = connect_link()?;
        ensure!(held(), "PTT liberado");
        let mut tx = Self {
            control: ctrl,
            stream: None,
            phy,
            dac,
            old,
            closed: false,
        };
        tx.set(OFF, 1)?;
        tx.control.write_attr(&tx.phy, LEVEL, "-89.75")?;
        // En cf_axi_dds, escribir raw=0 selecciona DATA_SEL_ZERO para
        // todos los canales. OPEN aplica la máscara de TX1 y selecciona
        // DATA_SEL_DMA. Invertir el orden silencia I/Q aun con el LO activo.
        tx.control.set(&tx.dac, DDS, 0)?;
        ensure!(
            tx.control.value(&tx.dac, DDS)? == 0,
            "El generador DDS sigue activo"
        );
        tx.set(RATE, FS as i64)?;
        tx.set(BW, 300000)?;
        tx.set(LO, hz)?;
        ensure!(held(), "PTT liberado");
        stream.send(&format!("OPEN {} {BLOCK} 00000003\r\n", tx.dac))?;
        ensure!(stream.num()? == 0, "TX1 ocupado");
        tx.stream = Some(stream);
        tx.control.set(&tx.phy, LEVEL, -attenuation)?;
        let level = tx.control.get(&format!("READ {} {LEVEL}", tx.phy))?;
        let db = level.trim_end_matches("dB").trim().parse::<f32>()?;
        ensure!(
            (db + attenuation as f32).abs() < 0.26,
            "Atenuación de TX sin confirmar"
        );
        // Activar solo tras confirmar el modo de datos, la atenuación y el PTT.
        tx.push(&vec![0; BLOCK * 4])?;
        ensure!(held(), "PTT liberado");
        tx.set(OFF, 0)?;
        ensure!(held(), "PTT liberado");
        Ok(tx)
    }
    pub(crate) fn push(&mut self, bytes: &[u8]) -> Result<()> {
        ensure!(bytes.len() == BLOCK * 4, "Bloque I/Q incompleto");
        let s = self.stream.as_mut().context("TX cerrado")?;
        s.send(&format!("WRITEBUF {} {}\r\n", self.dac, bytes.len()))?;
        s.num()?;
        s.0.get_mut().write_all(bytes)?;
        let count = s.num()?;
        ensure!(count == bytes.len() || count == 0, "Envío I/Q parcial");
        Ok(())
    }
    pub(crate) fn close(&mut self) -> Result<()> {
        if self.closed {
            return Ok(());
        }
        let off = self.set(OFF, 1);
        let mute = self.control.write_attr(&self.phy, LEVEL, "-89.75");
        self.stream.take();
        off.context("Verifica el apagado de TX1 en el Pluto+")?;
        mute.context("No se confirmó la atenuación al cerrar")?;
        self.closed = true;
        let mut restored = Ok(());
        for (key, value) in [RATE, BW, LO].into_iter().zip(self.old) {
            // Un error al recuperar el reloj no debe impedir los demás ajustes.
            restored = restored.and(self.set(key, value));
        }
        restored.context("No se pudieron restaurar todos los ajustes de TX")
    }
}
impl Drop for TxRadio {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        cell::Cell,
        collections::HashMap,
        io::{BufRead, BufReader, Read},
        net::{TcpListener, TcpStream},
        sync::{
            atomic::{AtomicU8, Ordering},
            Arc,
        },
        thread,
    };
    // Servidor exclusivamente local. No usa la dirección ni el puerto del Pluto.
    fn mock(
        socket: TcpStream,
        source: Arc<AtomicU8>,
        initial_rate: i64,
        offset: i64,
    ) -> Vec<String> {
        socket.set_nodelay(true).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut r = BufReader::new(socket);
        let mut state = HashMap::<String, String>::new();
        let rate = format!("iio:device0 {RATE}");
        state.insert(rate.clone(), initial_rate.to_string());
        let mut log = vec![];
        loop {
            let mut command = String::new();
            if r.read_line(&mut command).unwrap() == 0 {
                break;
            }
            let line = command.trim();
            let reply = |s: &str| format!("{}\n{s}\n", s.len());
            let answer = if line == "PRINT" {
                reply(
                    r#"<device id="iio:device0" name="ad9361-phy"><device id="iio:device2" name="cf-ad9361-dds-core-lpc">"#,
                )
            } else if line.starts_with("OPEN ") {
                assert_eq!(line, "OPEN iio:device2 24000 00000003");
                assert_eq!(
                    source.swap(2, Ordering::SeqCst),
                    1,
                    "DDS debe quedar apagado antes de OPEN"
                );
                "0\n".to_owned()
            } else if let Some(key) = line.strip_prefix("READ ") {
                reply(state.get(key).map(String::as_str).unwrap_or("3000000"))
            } else if let Some(cmd) = line.strip_prefix("WRITE ") {
                let (key, n) = cmd.rsplit_once(' ').unwrap();
                let mut data = vec![0; n.parse().unwrap()];
                r.read_exact(&mut data).unwrap();
                let v = String::from_utf8(data).unwrap();
                if key == format!("iio:device2 {DDS}") && v == "0" {
                    source.store(1, Ordering::SeqCst);
                }
                if key == format!("iio:device0 {OFF}") && v == "0" {
                    assert_eq!(source.load(Ordering::SeqCst), 2);
                }
                log.push(format!("{key} {v}"));
                let reported = if key == rate {
                    let requested = v.parse::<i64>().unwrap();
                    (requested + if requested == FS as i64 { offset } else { -2 }).to_string()
                } else {
                    v
                };
                state.insert(key.to_owned(), reported);
                format!("{n}\n")
            } else {
                assert_eq!(line, "WRITEBUF iio:device2 96000");
                assert_eq!(
                    source.load(Ordering::SeqCst),
                    2,
                    "I/Q sin seleccionar en el DAC"
                );
                r.get_mut().write_all(b"0\n").unwrap();
                let mut buf = vec![0; 96000];
                r.read_exact(&mut buf).unwrap();
                assert!(buf.iter().all(|b| *b == log.len() as u8));
                log.push(line.to_string());
                "96000\n".to_owned()
            };
            r.get_mut().write_all(answer.as_bytes()).unwrap();
        }
        log
    }

    #[test]
    fn clock_margin_is_small_and_symmetric() {
        for hz in [2_400_000, 6_000_000] {
            for delta in [-5, -2, 0, 2, 5] {
                assert!(sample_rate_matches(hz, hz + delta));
            }
            for delta in [-6, 6, 1000] {
                assert!(!sample_rate_matches(hz, hz + delta));
            }
            assert!(!sample_rate_matches(hz, 0));
        }
    }

    #[test]
    fn tx1_only_while_held_and_off_before_restoring_clock() {
        for (initial_rate, offset, released) in [
            (6_000_000, 0, false),
            (6_000_000, -2, false),
            (6_000_000, -2, true),
            (2_399_998, 0, false),
            (6_000_000, -96_000, false),
        ] {
            let mismatch = offset == -96_000;
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let addr = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let ctrl = listener.accept().unwrap().0;
                let source = Arc::new(AtomicU8::new(0));
                let control_source = Arc::clone(&source);
                let control =
                    thread::spawn(move || mock(ctrl, control_source, initial_rate, offset));
                let data = mock(listener.accept().unwrap().0, source, initial_rate, offset);
                (control.join().unwrap(), data)
            });
            let count = Cell::new(0);
            let result = TxRadio::configure(
                || {
                    let socket = TcpStream::connect(addr)?;
                    socket.set_nodelay(true)?;
                    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
                    Ok(Link(BufReader::new(socket)))
                },
                145_500_000,
                60,
                || {
                    count.set(count.get() + 1);
                    !released || count.get() <= 2
                },
            );
            match result {
                Ok(mut tx) => {
                    assert!(!released && !mismatch);
                    tx.push(&vec![1; BLOCK * 4]).unwrap();
                    tx.close().unwrap();
                }
                Err(e) if mismatch => {
                    assert!(
                        e.to_string().contains("2400000") && e.to_string().contains("2304000"),
                        "{e}"
                    );
                }
                Err(e) => assert!(released && e.to_string().contains("liberado"), "{e}"),
            }
            let (control, data) = server.join().unwrap();
            assert_eq!(
                data.len(),
                if mismatch {
                    0
                } else if released {
                    1
                } else {
                    2
                }
            );
            let power = |v| format!("iio:device0 {OFF} {v}");
            assert_eq!(control[0], power(1));
            assert_eq!(control.contains(&power(0)), !released && !mismatch);
            assert!(control.contains(&format!("iio:device2 {DDS} 0")));
            let clock_writes = control
                .iter()
                .filter(|cmd| cmd.starts_with(&format!("iio:device0 {RATE} ")))
                .count();
            assert_eq!(clock_writes, if initial_rate == 2_399_998 { 0 } else { 2 });
            let off = control.iter().rposition(|v| v == &power(1)).unwrap();
            assert!(off > 0);
            assert_eq!(control[off + 1], format!("iio:device0 {LEVEL} -89.75"));
            if clock_writes > 0 {
                assert_eq!(
                    control[off + 2],
                    format!("iio:device0 {RATE} {initial_rate}")
                );
            }
            assert_eq!(
                control.last().unwrap(),
                &format!("iio:device0 {LO} 3000000")
            );
        }
    }
}

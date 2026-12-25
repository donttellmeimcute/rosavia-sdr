//! Cliente IIOD clásico. RX1 y TX1 se abren por separado.
mod gain;
pub(crate) mod transmit;
use anyhow::{bail, ensure, Context, Result};
use gain::{Gain, Rx};
use rustfft::num_complex::Complex32 as C;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    time::Duration,
};

pub const RATE: i64 = 6_000_000;
pub const N: usize = RATE as usize / 50;
const LO: &str = "OUTPUT altvoltage0 frequency"; // RX_LO del AD9361
const BW: &str = "INPUT voltage0 rf_bandwidth";
const FS: &str = "INPUT voltage0 sampling_frequency";

// El Pluto+ puede devolver 2_399_998 al solicitar 2_400_000. Limitar el
// margen al reloj de muestras, tanto al configurarlo como al restaurarlo.
fn sample_rate_matches(requested: i64, reported: i64) -> bool {
    requested > 0 && reported > 0 && requested.abs_diff(reported) <= 5
}

struct Link(BufReader<TcpStream>);
impl Link {
    fn new(ip: Ipv4Addr) -> Result<Self> {
        let addr = SocketAddrV4::new(ip, 30431);
        let timeout = Some(Duration::from_secs(3));
        let s = TcpStream::connect_timeout(&addr.into(), timeout.unwrap())
            .context("El Pluto+ no responde. Revisa la IP y la conexión")?;
        s.set_nodelay(true)?;
        s.set_read_timeout(timeout)?;
        s.set_write_timeout(timeout)?;
        Ok(Self(BufReader::with_capacity(65536, s)))
    }
    fn send(&mut self, cmd: &str) -> Result<()> {
        self.0.get_mut().write_all(cmd.as_bytes())?;
        Ok(())
    }
    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        (&mut self.0).take(128).read_line(&mut line)?;
        ensure!(line.ends_with('\n'), "El Pluto+ interrumpió la respuesta");
        Ok(line.trim().to_owned())
    }
    fn num(&mut self) -> Result<usize> {
        let n = self.line()?.parse::<i64>()?;
        if n == -16 {
            bail!("Pluto+ ocupado. Detén el otro receptor y vuelve a conectar.")
        }
        ensure!(
            (0..=2_000_000).contains(&n),
            "Respuesta de IIOD fuera de rango ({n})"
        );
        Ok(n as usize)
    }
    fn get(&mut self, req: &str) -> Result<String> {
        self.send(&format!("{req}\r\n"))?;
        let n = self.num()?;
        let mut v = vec![0; n + 1];
        self.0.read_exact(&mut v)?;
        ensure!(v[n] == 10, "Respuesta incompleta de IIOD");
        Ok(String::from_utf8(v)?
            .trim_matches(&['\n', '\r', '\0', ' '][..])
            .to_owned())
    }
    fn value(&mut self, dev: &str, key: &str) -> Result<i64> {
        Ok(self.get(&format!("READ {dev} {key}"))?.parse()?)
    }
    fn set(&mut self, dev: &str, key: &str, v: i64) -> Result<()> {
        self.write_attr(dev, key, &v.to_string())
    }
    fn write_attr(&mut self, dev: &str, key: &str, v: &str) -> Result<()> {
        let n = v.len();
        self.send(&format!("WRITE {dev} {key} {n}\r\n{v}"))?;
        ensure!(self.num()? == n, "No se pudo ajustar {key}");
        Ok(())
    }
}
fn device(xml: &str, name: &str) -> Result<String> {
    for tag in xml
        .split("<device ")
        .skip(1)
        .filter_map(|s| s.split('>').next())
    {
        if !tag.contains(&format!("name=\"{name}\"")) {
            continue;
        }
        if let Some(id) = tag.split("id=\"").nth(1).and_then(|s| s.split('"').next()) {
            if id
                .strip_prefix("iio:device")
                .is_some_and(|n| n.parse::<u16>().is_ok())
            {
                return Ok(id.into());
            }
        }
    }
    bail!("El equipo no anuncia {name}")
}

pub struct Pluto {
    ctrl: Link,
    gain: Option<Gain>,
    stream: Option<Link>,
    dev: String,
    adc: String,
    original: [i64; 3],
    current: [i64; 3],
    request: String,
    raw: Vec<u8>,
    ip: Ipv4Addr,
}
impl Pluto {
    pub fn open(ip: Ipv4Addr, hz: i64) -> Result<Self> {
        let mut ctrl = Link::new(ip)?;
        let xml = ctrl.get("PRINT")?;
        let dev = device(&xml, "ad9361-phy")?;
        let adc = device(&xml, "cf-ad9361-lpc")?;
        let original = [
            ctrl.value(&dev, FS)?,
            ctrl.value(&dev, BW)?,
            ctrl.value(&dev, LO)?,
        ];
        let request = format!("READBUF {adc} {}\r\n", N * 4);
        let gain = if xml.contains("hardwaregain_available")
            && xml.contains("gain_control_mode_available")
        {
            Gain::probe(&mut Rx(&mut ctrl, &dev)).ok()
        } else {
            None
        };
        let mut p = Self {
            gain,
            ctrl,
            stream: None,
            dev,
            adc,
            original,
            current: original,
            request,
            raw: vec![0; N * 4],
            ip,
        };
        // Comprobar disponibilidad antes de modificar el sintonizador.
        p.start()?;
        if !sample_rate_matches(RATE, p.current[0]) || p.current[1] != RATE {
            p.stop_stream()?;
            p.configure(0, RATE)?;
            p.configure(1, RATE)?;
            p.start()?;
        }
        p.tune(hz)?;
        Ok(p)
    }
    fn configure(&mut self, i: usize, hz: i64) -> Result<()> {
        if self.current[i] == hz || (i == 0 && sample_rate_matches(hz, self.current[i])) {
            return Ok(());
        }
        let k = [FS, BW, LO][i];
        self.ctrl.set(&self.dev, k, hz)?;
        self.current[i] = hz;
        let actual = self.ctrl.value(&self.dev, k)?;
        self.current[i] = actual;
        if i == 0 {
            ensure!(sample_rate_matches(hz, actual),
              "Muestreo RX incompatible. Se pidieron {hz} muestras/s y el Pluto+ devolvió {actual}.");
        } else {
            ensure!(
                actual.abs_diff(hz) <= if i == 2 { 100 } else { 0 },
                "El Pluto+ devolvió {actual} para {k}"
            );
        }
        Ok(())
    }
    fn start(&mut self) -> Result<()> {
        let mut link = Link::new(self.ip)?;
        link.send(&format!("OPEN {} {N} 00000003\r\n", self.adc))?;
        ensure!(link.num()? == 0, "No se pudo iniciar RX1");
        self.stream = Some(link);
        Ok(())
    }
    fn stop_stream(&mut self) -> Result<()> {
        if let Some(mut link) = self.stream.take() {
            link.send(&format!("CLOSE {}\r\n", self.adc))?;
            link.num()?;
        }
        Ok(())
    }
    pub fn tune(&mut self, hz: i64) -> Result<()> {
        ensure!(
            (70_000_000..=6_000_000_000).contains(&hz),
            "Frecuencia de recepción fuera de rango"
        );
        if self.current[2] != hz {
            self.configure(2, hz)?;
            if let Some(g) = &mut self.gain {
                g.update(&mut Rx(&mut self.ctrl, &self.dev), true, None);
            }
        }
        Ok(())
    }
    pub(crate) fn update_gain(&mut self, request: Option<(i32, i32)>) {
        if let Some(g) = &mut self.gain {
            g.update(&mut Rx(&mut self.ctrl, &self.dev), false, request);
        }
    }
    pub(crate) fn gain_report(&self) -> Option<serde_json::Value> {
        self.gain.as_ref().map(Gain::report)
    }
    pub fn prime(&mut self) -> Result<()> {
        self.stream.as_mut().unwrap().send(&self.request.repeat(3))
    }
    pub fn read(&mut self, out: &mut [C]) -> Result<()> {
        let link = self.stream.as_mut().unwrap();
        let mut pos = 0;
        while pos < self.raw.len() {
            let n = link.num()?;
            ensure!(
                n > 0 && n % 4 == 0 && pos + n <= self.raw.len(),
                "Tamaño I/Q incorrecto"
            );
            if pos == 0 {
                ensure!(link.line()? == "00000003", "Máscara I/Q incorrecta")
            }
            link.0.read_exact(&mut self.raw[pos..pos + n])?;
            pos += n;
        }
        link.send(&self.request)?;
        let sample = |a, b| ((i16::from_le_bytes([a, b]) << 4) >> 4) as f32 / 2048.;
        for (x, b) in out.iter_mut().zip(self.raw.chunks_exact(4)) {
            *x = C::new(sample(b[0], b[1]), sample(b[2], b[3]));
        }
        Ok(())
    }
    pub fn restore(&mut self) -> Result<()> {
        // El cierre del socket descarta los READBUF pendientes.
        self.stream.take();
        let mut error = None;
        // Comparar antes de volver al LO inicial, que puede cambiar los límites.
        let checked = self
            .gain
            .as_mut()
            .map(|g| g.check_owner(&mut Rx(&mut self.ctrl, &self.dev)))
            .transpose();
        for i in [2, 0, 1] {
            if self.current[i] == self.original[i] {
                continue;
            }
            let key = [FS, BW, LO][i];
            if let Err(e) = (|| -> Result<()> {
                if self.ctrl.value(&self.dev, key)? == self.current[i] {
                    self.ctrl.set(&self.dev, key, self.original[i])?;
                    let restored = self.ctrl.value(&self.dev, key)?;
                    ensure!(
                        restored == self.original[i]
                            || (i == 0 && sample_rate_matches(self.original[i], restored)),
                        "Verifica el ajuste {key}. Se pidió {} y el Pluto+ devolvió {restored}.",
                        self.original[i]
                    );
                }
                self.current[i] = self.original[i];
                Ok(())
            })() {
                error = Some(e)
            }
        }
        if let Some(g) = &mut self.gain {
            if let Err(e) = checked.and_then(|_| g.restore(&mut Rx(&mut self.ctrl, &self.dev))) {
                error = Some(e.context("No se pudo restaurar la ganancia de RX1"));
            }
        }
        if let Some(e) = error {
            return Err(e.context("Comprueba los ajustes del Pluto+"));
        }
        Ok(())
    }
}
impl Drop for Pluto {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

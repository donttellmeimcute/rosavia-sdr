//! Control del amplificador de RX1. Los límites del AD936x dependen del LO.
use super::Link;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};

const MODE: &str = "INPUT voltage0 gain_control_mode";
const DB: &str = "INPUT voltage0 hardwaregain";
// Los índices forman parte de la interfaz con Flutter. -1 recupera el ajuste inicial.
const MODES: [&str; 4] = ["manual", "slow_attack", "fast_attack", "hybrid"];

pub(super) trait Attributes {
    fn get(&mut self, key: &str) -> Result<String>;
    fn set(&mut self, key: &str, value: &str) -> Result<()>;
}
pub(super) struct Rx<'a>(pub &'a mut Link, pub &'a str);
impl Attributes for Rx<'_> {
    fn get(&mut self, key: &str) -> Result<String> {
        self.0.get(&format!("READ {} {key}", self.1))
    }
    fn set(&mut self, key: &str, value: &str) -> Result<()> {
        self.0.write_attr(self.1, key, value)
    }
}

fn integer(s: &str) -> Result<i32> {
    let v = s.parse::<f64>()?;
    ensure!(
        v.fract() == 0. && (-150.0..=150.0).contains(&v),
        "Valor de ganancia no válido"
    );
    Ok(v as i32)
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Limits {
    min: i32,
    step: i32,
    max: i32,
}
impl Limits {
    fn read(port: &mut impl Attributes) -> Result<Self> {
        let s = port.get("INPUT voltage0 hardwaregain_available")?;
        let mut values = s.trim_matches(['[', ']']).split_whitespace();
        let mut next = || integer(values.next().context("Faltan límites de ganancia")?);
        let (min, step, max) = (next()?, next()?, next()?);
        ensure!(
            values.next().is_none() && min < max && step > 0 && (max - min) % step == 0,
            "Rango de ganancia no válido"
        );
        Ok(Self { min, step, max })
    }
    fn nearest(self, db: i32) -> i32 {
        self.min
            + ((db.clamp(self.min, self.max) - self.min + self.step / 2) / self.step) * self.step
    }
}

#[derive(Clone, Copy, Debug)]
struct Reading {
    mode: usize,
    db: i32,
}
impl Reading {
    fn read(port: &mut impl Attributes) -> Result<Self> {
        let name = port.get(MODE)?;
        let mode = MODES
            .iter()
            .position(|s| *s == name)
            .context("Modo de ganancia desconocido")?;
        let s = port.get(DB)?;
        let db = integer(s.trim_end_matches("dB").trim())?;
        Ok(Self { mode, db })
    }
    fn same_setting(self, other: Self) -> bool {
        self.mode == other.mode && (self.mode != 0 || self.db == other.db)
    }
}

pub(super) struct Gain {
    modes: Vec<usize>,
    initial: Reading,
    current: Reading,
    limits: Limits,
    owned: bool,
    manual: Option<i32>,
    warning: Option<String>,
}
impl Gain {
    pub(super) fn probe(port: &mut impl Attributes) -> Result<Self> {
        let available = port.get("INPUT voltage0 gain_control_mode_available")?;
        let modes = MODES
            .iter()
            .enumerate()
            .filter_map(|(i, name)| {
                available
                    .split_whitespace()
                    .any(|m| m == *name)
                    .then_some(i)
            })
            .collect::<Vec<_>>();
        let current = Reading::read(port)?;
        ensure!(
            modes.contains(&current.mode),
            "Modo de ganancia no anunciado"
        );
        Ok(Self {
            modes,
            initial: current,
            current,
            limits: Limits::read(port)?,
            owned: false,
            manual: None,
            warning: None,
        })
    }
    pub(super) fn report(&self) -> Value {
        json!({"mode":self.current.mode,"db":self.current.db,"modes":self.modes,
            "min":self.limits.min,"max":self.limits.max,"step":self.limits.step,
            "modified":self.owned,"warning":self.warning})
    }

    fn apply(&mut self, port: &mut impl Attributes, desired: Reading) -> Result<()> {
        ensure!(
            self.modes.contains(&desired.mode),
            "Modo de ganancia no disponible"
        );
        let target = Reading {
            db: self.limits.nearest(desired.db),
            ..desired
        };
        if self.current.mode != target.mode {
            port.set(MODE, MODES[target.mode])?;
            self.owned = true;
            self.current = Reading::read(port)?;
            ensure!(
                self.current.mode == target.mode,
                "El Pluto+ no confirmó el modo"
            );
        }
        if target.mode == 0 && self.current.db != target.db {
            port.set(DB, &target.db.to_string())?;
            self.owned = true;
            self.current = Reading::read(port)?;
        }
        ensure!(
            self.current.same_setting(target),
            "La ganancia confirmada difiere de la solicitada"
        );
        self.manual = (target.mode == 0).then_some(desired.db);
        Ok(())
    }

    fn refresh(
        &mut self,
        port: &mut impl Attributes,
        retuned: bool,
        request: Option<(i32, i32)>,
    ) -> Result<()> {
        if retuned || self.warning.is_some() {
            self.limits = Limits::read(port)?;
        }
        let actual = Reading::read(port)?;
        if self.owned
            && (actual.mode != self.current.mode
                || (!retuned && !actual.same_setting(self.current)))
        {
            // Otro controlador tomó el mando. No sobrescribirlo al cerrar.
            self.owned = false;
            self.manual = None;
        }
        self.current = actual;
        if let Some((mode, db)) = request {
            if mode == -1 {
                self.apply(port, self.initial)?;
                self.owned = !self.current.same_setting(self.initial);
                self.manual = None;
            } else {
                self.apply(
                    port,
                    Reading {
                        mode: mode as usize,
                        db,
                    },
                )?;
            }
        } else if retuned && self.owned {
            if let Some(db) = self.manual {
                self.apply(port, Reading { mode: 0, db })?;
            }
        }
        Ok(())
    }
    pub(super) fn update(
        &mut self,
        port: &mut impl Attributes,
        retuned: bool,
        request: Option<(i32, i32)>,
    ) {
        let result = self.refresh(port, retuned, request);
        if let Err(e) = result {
            self.manual = None;
            if let Ok(actual) = Reading::read(port) {
                self.current = actual;
            }
            self.warning = Some(format!("Ganancia RX · {e}"));
        } else if request.is_some() || retuned {
            self.warning = None;
        }
    }
    pub(super) fn check_owner(&mut self, port: &mut impl Attributes) -> Result<()> {
        if self.owned && !self.current.same_setting(Reading::read(port)?) {
            self.owned = false;
        }
        Ok(())
    }
    pub(super) fn restore(&mut self, port: &mut impl Attributes) -> Result<()> {
        if self.owned {
            self.limits = Limits::read(port)?;
            self.current = Reading::read(port)?;
            self.apply(port, self.initial)?;
            self.owned = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Radio {
        mode: String,
        db: i32,
        limits: &'static str,
        changes: Vec<String>,
        reject: bool,
    }
    impl Default for Radio {
        fn default() -> Self {
            Self {
                mode: "slow_attack".into(),
                db: 46,
                limits: "[-3 1 71]",
                changes: vec![],
                reject: false,
            }
        }
    }
    impl Attributes for Radio {
        fn get(&mut self, key: &str) -> Result<String> {
            Ok(match key {
                MODE => self.mode.clone(),
                DB => format!("{}.000000 dB", self.db),
                "INPUT voltage0 hardwaregain_available" => self.limits.into(),
                "INPUT voltage0 gain_control_mode_available" => {
                    "manual fast_attack slow_attack hybrid".into()
                }
                _ => panic!("atributo inesperado: {key}"),
            })
        }
        fn set(&mut self, key: &str, v: &str) -> Result<()> {
            ensure!(!self.reject, "Ajuste rechazado");
            match key {
                MODE => self.mode = v.to_string(),
                DB => {
                    assert_eq!(self.mode, "manual");
                    self.db = v.parse()?;
                }
                _ => panic!("escritura inesperada: {key}"),
            }
            self.changes.push(v.to_owned());
            Ok(())
        }
    }

    #[test]
    fn follows_real_limits_and_recovers_requested_db() {
        let mut p = Radio::default();
        let mut g = Gain::probe(&mut p).unwrap();
        g.update(&mut p, false, None);
        assert!(p.changes.is_empty());
        g.update(&mut p, false, Some((0, 71)));
        assert_eq!(p.changes, ["manual", "71"]);
        p.limits = "[-10 2 62]";
        g.update(&mut p, true, None);
        assert_eq!(p.db, 62);
        assert_eq!(g.report()["step"], 2);
        p.limits = "[-3 1 71]";
        g.update(&mut p, true, None);
        assert_eq!(p.db, 71);
        g.update(&mut p, false, Some((0, -100)));
        assert_eq!(p.db, -3);
        g.update(&mut p, false, Some((-1, 0)));
        assert_eq!(p.mode, "slow_attack");
        assert!(!g.owned);
    }

    #[test]
    fn auto_gain_and_external_edits() {
        let mut p = Radio {
            mode: "manual".into(),
            db: 39,
            ..Radio::default()
        };
        let mut g = Gain::probe(&mut p).unwrap();
        g.update(&mut p, false, Some((2, 99)));
        p.db = 51;
        g.update(&mut p, false, None);
        assert_eq!(g.report()["db"], 51);
        g.update(&mut p, false, Some((3, 10)));
        assert_eq!(p.changes, ["fast_attack", "hybrid"]);
        g.check_owner(&mut p).unwrap();
        g.restore(&mut p).unwrap();
        assert_eq!(p.mode, "manual");
        assert_eq!(p.db, 39);
        g.update(&mut p, false, Some((0, 48)));
        p.db = 30;
        g.check_owner(&mut p).unwrap();
        g.restore(&mut p).unwrap();
        assert_eq!(p.db, 30);
    }

    #[test]
    fn rejects_bad_range_and_reports_failure() {
        let mut p = Radio {
            limits: "[0 0 71]",
            ..Radio::default()
        };
        assert!(Gain::probe(&mut p).is_err());
        p.limits = "[0 1 71]";
        let mut g = Gain::probe(&mut p).unwrap();
        p.reject = true;
        g.update(&mut p, false, Some((0, 44)));
        assert!(g.report()["warning"].is_string());
        assert_eq!(g.report()["mode"], 1);
        assert!(!g.owned);
        assert!(p.changes.is_empty());
        p.reject = false;
        g.update(&mut p, false, Some((2, 0)));
        assert!(g.report()["warning"].is_null());
    }
}

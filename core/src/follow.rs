use p25::{
    field::ServiceOptions,
    frame::{IdenTable, TsbkKind},
};

#[derive(Default)]
pub struct Plan {
    iden: IdenTable,
    nac: Option<u16>,
    control: Option<u16>,
    denied: Vec<(u16, u16, u64)>,
    pub tdma_until: u64,
}
impl Plan {
    pub fn update(&mut self, nac: u16, k: TsbkKind, base: i64, now: u64) -> Option<i64> {
        use TsbkKind::*;
        if self.nac != Some(nac) {
            *self = Self::default();
            self.nac = Some(nac);
        }
        self.denied.retain(|x| x.2 > now);
        match k {
            IdenUp(s) | IdenUpVu(s) | IdenUpTdma(s) => self.iden.learn(s),
            NetStatus { chan, .. } | RfssStatus { chan, .. } => self.control = Some(chan),
            GroupVoiceGrant {
                svc, chan, group, ..
            } => return self.grant(chan, group, Some(ServiceOptions(svc)), base, now),
            GrpVChGrantUpdtExp {
                svc, chan_t, group, ..
            } => return self.grant(chan_t, group, Some(svc), base, now),
            GroupGrantUpdate {
                chan1,
                group1,
                chan2,
                group2,
            } => {
                return self
                    .grant(chan1, group1, None, base, now)
                    .or_else(|| self.grant(chan2, group2, None, base, now))
            }
            _ => {}
        }
        None
    }
    fn grant(
        &mut self,
        chan: u16,
        group: u16,
        options: Option<ServiceOptions>,
        base: i64,
        now: u64,
    ) -> Option<i64> {
        if group == 0 || chan == 0xffff {
            return None;
        }
        if let Some(s) = options {
            self.denied.retain(|x| x.0 != chan || x.1 != group);
            if s.protected() {
                self.denied.push((chan, group, now + 750));
                return None;
            }
        }
        if self.denied.iter().any(|x| x.0 == chan && x.1 == group) {
            return None;
        }
        let cc = self.iden.resolve(self.control?)?.rx_hz as i64;
        let hz = self.iden.resolve(chan)?.rx_hz as i64;
        if self.iden.timeslot(chan)?.1 {
            self.tdma_until = now + 75;
            return None;
        }
        // Trasladar la separación entre frecuencias a la sintonía local.
        // El error del oscilador del Pluto afecta a ambas por igual.
        if cc.abs_diff(base) > 12000 || hz == cc || hz.abs_diff(cc) > 50_000_000 {
            return None;
        }
        let target = base + hz - cc;
        (70_000_000..=6_000_000_000)
            .contains(&target)
            .then_some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p25::frame::Tsbk;
    #[test]
    fn only_voice_on_known_plan() {
        let mut p = Plan::default();
        let base = 450_002_000;
        let mut bytes = [0u8; 12];
        bytes[0] = 0x3d;
        bytes[4..6].copy_from_slice(&100u16.to_be_bytes());
        bytes[6..10].copy_from_slice(&90_000_000u32.to_be_bytes());
        let grant = |svc| TsbkKind::GroupVoiceGrant {
            svc,
            chan: 12,
            group: 1,
            src: 0,
        };
        assert_eq!(p.update(5, grant(0), base, 0), None);
        p.update(5, Tsbk::from_block(&bytes, true).parse(), base, 1);
        p.update(
            5,
            TsbkKind::NetStatus {
                chan: 0,
                wacn: 1,
                sysid: 2,
                svc: 0,
            },
            base,
            2,
        );
        assert_eq!(p.update(5, grant(0), base, 3), Some(base + 150000));
        assert_eq!(p.update(5, grant(0x40), base, 4), None);
        assert_eq!(
            p.update(
                5,
                TsbkKind::GroupGrantUpdate {
                    chan1: 12,
                    group1: 1,
                    chan2: 12,
                    group2: 1
                },
                base,
                5
            ),
            None
        );
        assert_eq!(p.update(7, grant(0), base, 6), None);
    }
}

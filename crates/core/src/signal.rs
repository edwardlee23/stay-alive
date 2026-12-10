//! 號誌時相：行人燈與各車流方向的車輛燈，皆由同一個循環時間 t 決定。

use serde::Deserialize;

/// 行人燈號。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PedLight {
    Green,
    Flashing,
    Red,
    /// 沒有行人號誌：不顯示燈號，也沒有倒數。
    Off,
}

/// 車輛燈號。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CarLight {
    Green,
    Yellow,
    Red,
}

/// 一個車流方向的時相：綠燈區間 [start, end)，之後黃燈 `yellow` 秒，其餘紅燈。
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CarPhase {
    pub green: (f32, f32),
    pub yellow: f32,
}

/// 一個路口的號誌計畫，時間單位為秒。
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SignalPlan {
    /// 循環總長。
    pub cycle: f32,
    /// 行人綠燈區間 [start, end)（含閃綠）。
    pub ped_green: (f32, f32),
    /// 行人綠燈區間最後幾秒為閃綠。
    pub ped_flash_last: f32,
    /// 路口有沒有行人號誌；沒有時行人燈恆為 `Off`，`ped_green` 不使用也不驗證。
    #[serde(default = "default_true")]
    pub ped_signal: bool,
    pub car_groups: Vec<CarPhase>,
}

fn default_true() -> bool {
    true
}

impl SignalPlan {
    fn wrap(&self, t: f32) -> f32 {
        t.rem_euclid(self.cycle)
    }

    pub fn ped(&self, t: f32) -> PedLight {
        if !self.ped_signal {
            return PedLight::Off;
        }
        let t = self.wrap(t);
        let (start, end) = self.ped_green;
        if t < start || t >= end {
            PedLight::Red
        } else if t >= end - self.ped_flash_last {
            PedLight::Flashing
        } else {
            PedLight::Green
        }
    }

    /// 行人綠燈（含閃綠）還剩幾秒；紅燈或沒有行人號誌時為 None。
    pub fn ped_remaining(&self, t: f32) -> Option<f32> {
        if !self.ped_signal {
            return None;
        }
        let t = self.wrap(t);
        let (start, end) = self.ped_green;
        (t >= start && t < end).then_some(end - t)
    }

    pub fn car(&self, group: usize, t: f32) -> CarLight {
        let t = self.wrap(t);
        let phase = &self.car_groups[group];
        let (start, end) = phase.green;
        if t >= start && t < end {
            CarLight::Green
        } else if t >= end && t < end + phase.yellow {
            CarLight::Yellow
        } else {
            CarLight::Red
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> SignalPlan {
        SignalPlan {
            cycle: 60.0,
            ped_green: (0.0, 20.0),
            ped_flash_last: 8.0,
            ped_signal: true,
            car_groups: vec![CarPhase {
                green: (0.0, 20.0),
                yellow: 3.0,
            }],
        }
    }

    #[test]
    fn ped_light_off_has_no_countdown() {
        let p = SignalPlan {
            ped_signal: false,
            ..plan()
        };
        for t in [0.0, 10.0, 59.0] {
            assert_eq!(p.ped(t), PedLight::Off, "t = {t}");
            assert_eq!(p.ped_remaining(t), None, "t = {t}");
        }
    }

    #[test]
    fn ped_signal_defaults_to_true() {
        let p: SignalPlan = ron::from_str(
            "(cycle: 60.0, ped_green: (0.0, 20.0), ped_flash_last: 8.0, car_groups: [])",
        )
        .unwrap();
        assert!(p.ped_signal);
    }

    #[test]
    fn ped_phases() {
        let p = plan();
        assert_eq!(p.ped(0.0), PedLight::Green);
        assert_eq!(p.ped(12.5), PedLight::Flashing);
        assert_eq!(p.ped(20.0), PedLight::Red);
        assert_eq!(p.ped(61.0), PedLight::Green);
        assert_eq!(p.ped_remaining(5.0), Some(15.0));
        assert_eq!(p.ped_remaining(30.0), None);
    }

    #[test]
    fn car_phases() {
        let p = plan();
        assert_eq!(p.car(0, 10.0), CarLight::Green);
        assert_eq!(p.car(0, 21.0), CarLight::Yellow);
        assert_eq!(p.car(0, 23.5), CarLight::Red);
    }
}

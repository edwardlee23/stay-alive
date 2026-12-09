//! 模擬世界：以固定步長推進行人、號誌與車輛，判定死亡或過關。

use crate::death::DeathKind;
use crate::geom::circle_hits_obb;
use crate::level::LevelDef;
use crate::pedestrian::{PedInput, Pedestrian, Profile};
use crate::rng::Rng;
use crate::signal::PedLight;
use crate::vehicle::{Vehicle, VehicleCtx};
use crate::vision::can_see;

/// 固定模擬步長（秒）。
pub const DT: f32 = 1.0 / 60.0;
/// advance 一次最多跑幾個步長；落後更多的時間直接丟掉。
pub const MAX_SUBSTEPS: u32 = 10;

/// 同一個產生器的上一台車，車尾要離開路線起點多遠才放下一台（公尺）。
const SPAWN_CLEARANCE: f32 = 2.0;
/// 速度低於此值（公尺/秒）視為停下，可以和駕駛對上眼。
const STOPPED_SPEED: f32 = 0.5;

/// 一局的結果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Running,
    Cleared { time: f32 },
    Dead { kind: DeathKind, time: f32 },
}

/// 一局進行中的完整狀態。
#[derive(Clone, Debug)]
pub struct World {
    pub level: LevelDef,
    /// 開局後經過的模擬時間（秒），也是號誌的循環時間。
    pub time: f32,
    pub ped: Pedestrian,
    pub vehicles: Vec<Vehicle>,
    pub outcome: Outcome,
    rng: Rng,
    /// 每個產生器下一次放車的時間。
    next_spawn: Vec<f32>,
    /// vehicles\[i\] 來自哪個產生器。
    vehicle_spawner: Vec<usize>,
    /// advance 尚未消化的時間。
    acc: f32,
}

impl World {
    pub fn new(level: LevelDef, profile: Profile) -> World {
        let mut rng = Rng::new(level.seed);
        let next_spawn = level
            .spawners
            .iter()
            .map(|sp| rng.range(sp.interval.0, sp.interval.1))
            .collect();
        let ped = Pedestrian::new(level.start, 0.0, profile);
        World {
            level,
            time: 0.0,
            ped,
            vehicles: Vec::new(),
            outcome: Outcome::Running,
            rng,
            next_spawn,
            vehicle_spawner: Vec::new(),
            acc: 0.0,
        }
    }

    /// 前進一個 DT；已分出結果就什麼都不做。
    pub fn step(&mut self, input: &PedInput) -> &Outcome {
        if self.outcome != Outcome::Running {
            return &self.outcome;
        }
        let lv = &self.level;
        self.ped.step(DT, input, lv.size, &lv.blocked);
        self.spawn();
        self.drive();

        let lv = &self.level;
        let r = self.ped.profile.radius;
        if let Some(v) = self
            .vehicles
            .iter()
            .find(|v| circle_hits_obb(self.ped.pos, r, &v.obb()))
        {
            self.outcome = Outcome::Dead {
                kind: v.death,
                time: self.time,
            };
        } else if lv.goal.contains(self.ped.pos) {
            self.outcome = Outcome::Cleared { time: self.time };
        }
        self.time += DT;
        &self.outcome
    }

    /// 累積實際經過的時間，以 DT 為單位推進，最多 MAX_SUBSTEPS 步；多的時間丟掉。
    pub fn advance(&mut self, elapsed: f32, input: &PedInput) -> &Outcome {
        self.acc += elapsed.max(0.0);
        let mut n = 0;
        while self.acc >= DT && n < MAX_SUBSTEPS {
            self.step(input);
            self.acc -= DT;
            n += 1;
        }
        if self.acc >= DT {
            self.acc = 0.0;
        }
        &self.outcome
    }

    pub fn ped_light(&self) -> PedLight {
        self.level.signal.ped(self.time)
    }

    pub fn ped_remaining(&self) -> Option<f32> {
        self.level.signal.ped_remaining(self.time)
    }

    /// 行人現在看不看得到第 i 台車。
    pub fn vehicle_visible(&self, i: usize) -> bool {
        can_see(
            self.ped.pos,
            self.ped.yaw,
            &self.vehicles[i].obb(),
            &self.level.occluders,
        )
    }

    /// 看得到第 i 台車，且它正在煞車或已停下：駕駛看見你了。
    pub fn eye_contact(&self, i: usize) -> bool {
        let v = &self.vehicles[i];
        self.vehicle_visible(i) && (v.braking || v.speed < STOPPED_SPEED)
    }

    /// 到時間的產生器放車；同產生器上一台還沒離開起點就延到下一步。
    fn spawn(&mut self) {
        for (i, sp) in self.level.spawners.iter().enumerate() {
            if self.time < self.next_spawn[i] {
                continue;
            }
            let last = self
                .vehicle_spawner
                .iter()
                .rposition(|&k| k == i)
                .map(|j| self.vehicles[j].back_s());
            if last.is_some_and(|b| b < SPAWN_CLEARANCE) {
                continue;
            }
            let yields = self.rng.next_f32() < sp.yield_chance;
            self.vehicles.push(Vehicle::from_spawner(sp, yields));
            self.vehicle_spawner.push(i);
            self.next_spawn[i] = self.time + self.rng.range(sp.interval.0, sp.interval.1);
        }
    }

    /// 每台車依自己的號誌群組與同產生器前車推進，再移除開完路線的車。
    fn drive(&mut self) {
        let lv = &self.level;
        let mut leader_back: Vec<Option<f32>> = vec![None; lv.spawners.len()];
        for (v, &k) in self.vehicles.iter_mut().zip(&self.vehicle_spawner) {
            let ctx = VehicleCtx {
                light: lv.signal.car(v.signal_group, self.time),
                ped_pos: self.ped.pos,
                crosswalks: &lv.crosswalks,
                leader_back: leader_back[k],
            };
            v.step(DT, &ctx);
            leader_back[k] = Some(v.back_s());
        }
        let mut keep = self.vehicles.iter().map(|v| !v.finished());
        self.vehicle_spawner.retain(|_| keep.next().unwrap_or(true));
        self.vehicles.retain(|v| !v.finished());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::death::DeathKind;
    use crate::geom::{Rect, V2};
    use crate::level::{LevelDef, Spawner, VehicleKind};
    use crate::pedestrian::{PedInput, Profile};
    use crate::signal::{CarPhase, SignalPlan};

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: V2::new(x0, y0),
            max: V2::new(x1, y1),
        }
    }

    /// 一條南北向車道 x = 17，起點 (10, 10) 面向東，車流號誌永遠綠燈。
    fn lane(yield_chance: f32) -> Spawner {
        Spawner {
            kind: VehicleKind::Car,
            route: vec![V2::new(17.0, -10.0), V2::new(17.0, 50.0)],
            speed: 9.0,
            interval: (1.0, 2.0),
            yield_chance,
            signal_group: 0,
            stop_line: 0.0,
            death: DeathKind::RightTurnNoYield,
        }
    }

    fn level(spawners: Vec<Spawner>, goal: Rect) -> LevelDef {
        LevelDef {
            id: "t".into(),
            title: "測試".into(),
            intro: "測試關".into(),
            size: V2::new(40.0, 40.0),
            start: V2::new(10.0, 10.0),
            goal,
            blocked: vec![],
            sidewalks: vec![],
            crosswalks: vec![rect(15.0, 8.0, 19.0, 12.0)],
            occluders: vec![],
            signal: SignalPlan {
                cycle: 60.0,
                ped_green: (0.0, 60.0),
                ped_flash_last: 8.0,
                car_groups: vec![CarPhase {
                    green: (0.0, 60.0),
                    yellow: 0.0,
                }],
            },
            spawners,
            seed: 42,
        }
    }

    fn far_goal() -> Rect {
        rect(34.0, 34.0, 38.0, 38.0)
    }

    const FWD: PedInput = PedInput {
        forward: 1.0,
        strafe: 0.0,
        turn: 0.0,
    };

    fn secs(s: f32) -> usize {
        (s / DT).round() as usize
    }

    /// 走到車道中央 x = 17 後站著不動。
    fn walk_into_lane(w: &mut World) {
        for _ in 0..secs(60.0) {
            let input = if w.ped.pos.x < 17.0 {
                FWD
            } else {
                PedInput::default()
            };
            if *w.step(&input) != Outcome::Running {
                break;
            }
        }
    }

    #[test]
    fn walking_into_non_yielding_car_dies() {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        walk_into_lane(&mut w);
        assert!(
            matches!(
                w.outcome,
                Outcome::Dead {
                    kind: DeathKind::RightTurnNoYield,
                    ..
                }
            ),
            "outcome = {:?}",
            w.outcome
        );
    }

    #[test]
    fn standing_on_sidewalk_survives() {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        for _ in 0..secs(60.0) {
            w.step(&PedInput::default());
        }
        assert_eq!(w.outcome, Outcome::Running);
        assert!(!w.vehicles.is_empty(), "應該有車經過");
    }

    #[test]
    fn reaching_goal_clears() {
        let mut w = World::new(level(vec![], rect(14.0, 9.0, 16.0, 11.0)), Profile::ADULT);
        for _ in 0..secs(10.0) {
            if *w.step(&FWD) != Outcome::Running {
                break;
            }
        }
        assert!(
            matches!(w.outcome, Outcome::Cleared { .. }),
            "outcome = {:?}",
            w.outcome
        );
    }

    #[test]
    fn terminal_outcome_is_sticky() {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        walk_into_lane(&mut w);
        let (outcome, time) = (w.outcome, w.time);
        assert!(matches!(outcome, Outcome::Dead { .. }));
        for _ in 0..100 {
            w.step(&FWD);
        }
        assert_eq!(w.outcome, outcome);
        assert_eq!(w.time, time);
    }

    #[test]
    fn same_seed_same_world() {
        let lv = level(vec![lane(0.5)], far_goal());
        let mut a = World::new(lv.clone(), Profile::ADULT);
        let mut b = World::new(lv, Profile::ADULT);
        for _ in 0..secs(30.0) {
            a.step(&PedInput::default());
            b.step(&PedInput::default());
        }
        assert!(!a.vehicles.is_empty());
        assert_eq!(a.vehicles.len(), b.vehicles.len());
        for (va, vb) in a.vehicles.iter().zip(&b.vehicles) {
            assert_eq!(va.s, vb.s);
        }
    }

    #[test]
    fn advance_caps_substeps() {
        let mut w = World::new(level(vec![], far_goal()), Profile::ADULT);
        w.advance(5.0, &PedInput::default());
        assert!(w.time <= 10.0 * DT + 1e-6, "time = {}", w.time);
        assert!(w.time > 0.0);
    }
}

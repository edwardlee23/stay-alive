#![allow(dead_code)]
//! 各關整合測試共用的機器人與統計。各測試檔用 `#[path = "support/robots.rs"] mod robots;` 引入，
//! 每個檔只用到其中一部分，所以整個模組允許 dead_code。

use std::collections::HashMap;
use std::ops::Range;

use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Obb, Rect, V2, angle_diff, circle_hits_obb, obb_hits_rect};
use stay_alive_core::level::LevelDef;
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{DT, Outcome, World};
use stay_alive_core::vehicle::point_at;

/// 難度標準（#9）：照該關安全提示玩的全知機器人，seed 1..=300 至少 99% 過關。
pub const ROBOT_SEEDS: std::ops::RangeInclusive<u64> = 1..=300;
/// ROBOT_SEEDS 裡至少要過關幾局（300 局的 99%）。
pub const ROBOT_MIN_CLEARED: usize = 297;

/// 全知機器人 ROBOT_SEEDS 每局的結果裡，沒過關的局數不能超過 1%。
pub fn assert_robot_clears(name: &str, outcomes: &[(u64, Outcome)]) {
    let failed: Vec<&(u64, Outcome)> = outcomes
        .iter()
        .filter(|(_, o)| !matches!(o, Outcome::Cleared { .. }))
        .collect();
    let cleared = outcomes.len() - failed.len();
    eprintln!(
        "{name}：{} 局過關 {cleared}，沒過關 {failed:?}",
        outcomes.len()
    );
    assert!(
        cleared >= ROBOT_MIN_CLEARED,
        "{name}：{} 局只過關 {cleared}：{failed:?}",
        outcomes.len()
    );
}

/// 粗心玩法 200 局的死亡率要落在 [lo, hi]（#9 的合理難度：約三到六成）。
pub fn assert_death_rate(name: &str, t: &Tally, lo: f32, hi: f32) {
    let n = t.cleared + t.total_deaths();
    let rate = t.total_deaths() as f32 / n as f32;
    assert!(
        (lo..=hi).contains(&rate),
        "{name}：死亡率 {:.1}%（{} / {n}），應在 {:.0}%–{:.0}%",
        rate * 100.0,
        t.total_deaths(),
        lo * 100.0,
        hi * 100.0
    );
}

/// 秒數換成步數。
pub fn steps(secs: f32) -> usize {
    (secs / DT).round() as usize
}

/// 一個機器人策略：每步看世界、給輸入。
pub type Policy = Box<dyn FnMut(&World) -> PedInput>;

/// 用 seed 開一局 level，每步問 policy 要輸入，最多跑 max_secs 秒（開局暖機之後算起）。
pub fn run_robot(
    level: &LevelDef,
    seed: u64,
    policy: &mut dyn FnMut(&World) -> PedInput,
    max_secs: f32,
) -> Outcome {
    let mut lv = level.clone();
    lv.seed = seed;
    let mut w = World::new(lv, Profile::ADULT);
    for _ in 0..steps(max_secs) {
        let input = policy(&w);
        if *w.step(&input) != Outcome::Running {
            break;
        }
    }
    w.outcome
}

/// 多局的統計。
#[derive(Debug, Default)]
pub struct Tally {
    pub cleared: u32,
    pub deaths: HashMap<DeathKind, u32>,
}

impl Tally {
    /// 某種死因死了幾局。
    pub fn dead(&self, kind: DeathKind) -> u32 {
        self.deaths.get(&kind).copied().unwrap_or(0)
    }

    /// 全部死亡局數。
    pub fn total_deaths(&self) -> u32 {
        self.deaths.values().sum()
    }

    /// 死因不在 kinds 裡的死亡局數。
    pub fn dead_other(&self, kinds: &[DeathKind]) -> u32 {
        self.deaths
            .iter()
            .filter(|(k, _)| !kinds.contains(k))
            .map(|(_, n)| n)
            .sum()
    }
}

/// 每個 seed 各用 make_policy() 做出的新策略跑一局，統計過關與各死因局數。
pub fn tally(
    level: &LevelDef,
    seeds: Range<u64>,
    make_policy: impl Fn() -> Policy,
    max_secs: f32,
) -> Tally {
    let mut t = Tally::default();
    for seed in seeds {
        let mut policy = make_policy();
        match run_robot(level, seed, &mut *policy, max_secs) {
            Outcome::Cleared { .. } => t.cleared += 1,
            Outcome::Dead { kind, .. } => *t.deaths.entry(kind).or_default() += 1,
            Outcome::Running => {}
        }
    }
    t
}

/// 起點指向終點中心的方向（弧度）。
fn goal_heading(lv: &LevelDef) -> f32 {
    (lv.goal.center() - lv.start).angle()
}

/// 只按前進：面向終點中心直直走，不看號誌也不看車。
pub fn forward_only() -> Policy {
    Box::new(|w: &World| PedInput {
        forward: 1.0,
        turn: angle_diff(goal_heading(w.level()), w.ped.yaw),
        ..PedInput::default()
    })
}

/// 等綠燈再走：行人燈轉綠前不動，轉綠後就只按前進，不看車。
pub fn walk_on_green() -> Policy {
    let mut go = false;
    let mut fwd = forward_only();
    Box::new(move |w: &World| {
        go |= w.ped_light() == PedLight::Green;
        if go { fwd(w) } else { PedInput::default() }
    })
}

/// 綠燈剩不到這麼多秒，還在人行道上就不出發。
const MIN_GREEN_LEFT: f32 = 12.0;
/// 預測車流與自己位置的時間範圍（秒）與間隔。
const DANGER_HORIZON: f32 = 2.0;
const DANGER_STEP: f32 = 0.1;
/// 預測時車身與行人之間至少留多少空隙（公尺）。
const DANGER_MARGIN: f32 = 0.7;

/// 行人沿 dir（單位向量，零向量表示站著不動）以步行速度走，接下來 DANGER_HORIZON 秒內，
/// 會不會碰到照目前速度沿路線開的不禮讓車（停著的車不算，留 DANGER_MARGIN 空隙）。
fn path_danger(w: &World, dir: V2) -> bool {
    let r = w.ped.profile.radius + DANGER_MARGIN;
    w.vehicles
        .iter()
        .filter(|v| v.speed > 0.5 && !v.yields)
        .any(|v| {
            let half = v.kind.half_extents();
            let mut t = 0.0;
            while t <= DANGER_HORIZON {
                let (center, angle) = point_at(&v.route, v.s + v.speed * t - half.x);
                let body = Obb {
                    center,
                    half,
                    angle,
                };
                let ped = w.ped.pos + dir * (w.ped.profile.walk_speed * t);
                if circle_hits_obb(ped, r, &body) {
                    return true;
                }
                t += DANGER_STEP;
            }
            false
        })
}

/// 全知機器人：開局後先空跑 warmup 秒；之後等到綠燈還夠久、斑馬線附近沒有行駛中的車才出發
/// （停在停止線等候的車不算），先到第一條斑馬線靠起點那一端的中點，再直走到終點中心；
/// 途中預測 2 秒內繼續走會被行駛中（speed > 0.5）的不禮讓車撞、且停下比較安全才停步，停著排隊的車不算；
/// 還在人行道上被車流擋住時，綠燈剩不到 12 秒就不踏上斑馬線，等下一個綠燈。
pub struct Omniscient {
    warmup: usize,
    tick: usize,
    started: bool,
    next: usize,
    waypoints: [V2; 2],
    zone: Rect,
    /// 斑馬線沿 x 方向（true）或 y 方向；行人沿這個軸前進。
    along_x: bool,
    /// 沿前進軸往終點是正向（1）或負向（-1）。
    sign: f32,
    /// 踏上斑馬線的那一端，沿前進軸的座標。
    entry: f32,
    /// 暖機結束到出發等了幾秒。
    pub waited: f32,
    /// 暖機後有沒有行駛中的車進過斑馬線 expand(4.0)。
    pub saw_moving_car: bool,
}

impl Omniscient {
    pub fn new(level: &LevelDef, warmup_secs: f32) -> Omniscient {
        let cw = level.crosswalks[0];
        let d = cw.max - cw.min;
        let along_x = d.x >= d.y;
        let to_goal = level.goal.center() - level.start;
        let (sign, entry, first) = if along_x {
            let sign = if to_goal.x >= 0.0 { 1.0 } else { -1.0 };
            let x = if sign > 0.0 { cw.min.x } else { cw.max.x };
            (sign, x, V2::new(x, cw.center().y))
        } else {
            let sign = if to_goal.y >= 0.0 { 1.0 } else { -1.0 };
            let y = if sign > 0.0 { cw.min.y } else { cw.max.y };
            (sign, y, V2::new(cw.center().x, y))
        };
        Omniscient {
            warmup: steps(warmup_secs),
            tick: 0,
            started: false,
            next: 0,
            waypoints: [first, level.goal.center()],
            zone: cw.expand(4.0),
            along_x,
            sign,
            entry,
            waited: 0.0,
            saw_moving_car: false,
        }
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        if self.tick < self.warmup {
            self.tick += 1;
            return PedInput::default();
        }
        let green_enough = w.ped_light() == PedLight::Green
            && w.ped_remaining().is_some_and(|r| r >= MIN_GREEN_LEFT);
        let moving_near = w
            .vehicles
            .iter()
            .any(|v| v.speed > 0.5 && obb_hits_rect(&v.obb(), &self.zone));
        self.saw_moving_car |= moving_near;
        if !self.started {
            self.started = green_enough && !moving_near;
            if !self.started {
                self.waited += DT;
            }
        }
        let mut input = PedInput::default();
        if !self.started {
            return input;
        }
        if self.next < self.waypoints.len() && (self.waypoints[self.next] - w.ped.pos).len() < 0.1 {
            self.next += 1;
        }
        let dir = self
            .waypoints
            .get(self.next)
            .map(|&t| (t - w.ped.pos).norm())
            .unwrap_or_default();
        let danger = path_danger(w, dir) && !path_danger(w, V2::default());
        // 還沒踏上斑馬線時，綠燈剩不到 12 秒就留在人行道等下一個綠燈。
        let along = if self.along_x {
            w.ped.pos.x
        } else {
            w.ped.pos.y
        };
        let on_crosswalk = self.sign * (along - self.entry) >= -0.05;
        let hold = !on_crosswalk && !green_enough;
        if let Some(&target) = self.waypoints.get(self.next) {
            let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
            input.turn = turn;
            if turn.abs() < 0.05 && !danger && !hold {
                input.forward = 1.0;
            }
        }
        input
    }
}

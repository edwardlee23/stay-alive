#![allow(dead_code)]
//! 各關整合測試共用的機器人與統計，以及各關照安全提示玩的全知機器人（`policy_for`）。各測試檔用 `#[path = "support/robots.rs"] mod robots;` 引入，
//! 每個檔只用到其中一部分，所以整個模組允許 dead_code。

use std::collections::HashMap;
use std::ops::Range;

use stay_alive_core::death::DeathKind;
use std::f32::consts::FRAC_PI_2;

use stay_alive_core::geom::{Obb, Rect, V2, angle_diff, circle_hits_obb, obb_hits_rect};
use stay_alive_core::level::{LevelDef, VehicleKind};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::score::Score;
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{DT, Outcome, World};
use stay_alive_core::vehicle::{Vehicle, point_at, route_len};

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

/// 用 seed 開一局 level，每步問 policy 要輸入，最多跑 max_secs 秒（開局暖機之後算起）。成年人、沒有手機。
pub fn run_robot(
    level: &LevelDef,
    seed: u64,
    policy: &mut dyn FnMut(&World) -> PedInput,
    max_secs: f32,
) -> Outcome {
    run_robot_as(level, seed, policy, max_secs, Profile::ADULT, false)
}

/// 同 run_robot，但行人用 profile，phone 為 true 時開手機分心（劇情模式）。
pub fn run_robot_as(
    level: &LevelDef,
    seed: u64,
    policy: &mut dyn FnMut(&World) -> PedInput,
    max_secs: f32,
    profile: Profile,
    phone: bool,
) -> Outcome {
    let mut lv = level.clone();
    lv.seed = seed;
    let mut w = World::new(lv, profile);
    if phone {
        w = w.with_phone();
    }
    for _ in 0..steps(max_secs) {
        let input = policy(&w);
        if *w.step(&input) != Outcome::Running {
            break;
        }
    }
    w.outcome
}

/// 同 run_robot，另外回這一局的安全評分（成年人、沒有手機）。
pub fn run_robot_scored(
    level: &LevelDef,
    seed: u64,
    policy: &mut dyn FnMut(&World) -> PedInput,
    max_secs: f32,
) -> (Outcome, Score) {
    let mut lv = level.clone();
    lv.seed = seed;
    let mut w = World::new(lv, Profile::ADULT);
    for _ in 0..steps(max_secs) {
        let input = policy(&w);
        if *w.step(&input) != Outcome::Running {
            break;
        }
    }
    (w.outcome, w.score())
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

/// 每個 seed 各用 make_policy() 做出的新策略跑一局，統計過關與各死因局數。成年人、沒有手機。
pub fn tally(
    level: &LevelDef,
    seeds: Range<u64>,
    make_policy: impl Fn() -> Policy,
    max_secs: f32,
) -> Tally {
    tally_as(level, seeds, make_policy, max_secs, Profile::ADULT, false)
}

/// 同 tally，但行人用 profile，phone 為 true 時開手機分心。
pub fn tally_as(
    level: &LevelDef,
    seeds: Range<u64>,
    make_policy: impl Fn() -> Policy,
    max_secs: f32,
    profile: Profile,
    phone: bool,
) -> Tally {
    let mut t = Tally::default();
    for seed in seeds {
        let mut policy = make_policy();
        match run_robot_as(level, seed, &mut *policy, max_secs, profile, phone) {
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

/// 第 1、2 關全知機器人在關卡暖機（45 秒）之後再空跑的秒數：補到 t = 60，下一個行人綠燈開始時才判斷出發。
pub const OMNISCIENT_WARMUP: f32 = 15.0;

/// 依關卡 id 回該關照安全提示玩的全知機器人（各關 level*.rs 的可過關測試用的同一個）。
pub fn policy_for(level: &LevelDef) -> Policy {
    policy_for_profile(level, Profile::ADULT)
}

/// 同 policy_for，但機器人照 profile 的身體大小規劃路線（第 3 關繞障礙要看身寬）。
pub fn policy_for_profile(level: &LevelDef, profile: Profile) -> Policy {
    match level.id.as_str() {
        "01-right-turn" | "02-left-turn" => {
            let mut bot = Omniscient::new(level, OMNISCIENT_WARMUP);
            Box::new(move |w: &World| bot.input(w))
        }
        "03-arcade" => Box::new(walker_as(level, true, profile)),
        "04-short-green" => {
            let mut bot = IslandHopper::new(level);
            Box::new(move |w: &World| bot.input(w))
        }
        "05-no-signal" => {
            let mut bot = Gapper::new(level);
            Box::new(move |w: &World| bot.input(w))
        }
        "06-big-vehicle" => {
            let mut bot = BusWaiter::new(level);
            Box::new(move |w: &World| bot.input(w))
        }
        "07-parked-van" => {
            let mut bot = Peeker::new(level);
            Box::new(move |w: &World| bot.input(w))
        }
        "08-no-sidewalk" => {
            let mut bot = EdgeWalker::new(level, true);
            Box::new(move |w: &World| bot.input(w))
        }
        "09-reversing" => {
            let mut bot = ReverseDodger::new(level);
            Box::new(move |w: &World| bot.input(w))
        }
        "10-night" => {
            let mut bot = Gapper::looking(level);
            Box::new(move |w: &World| bot.input(w))
        }
        id => panic!("關卡 {id} 沒有全知機器人策略"),
    }
}

/// policy_for 那個機器人在該關的過關時限（秒，含機器人自己的暖機），和各關可過關測試一樣。
pub fn limit_for(level: &LevelDef) -> f32 {
    match level.id.as_str() {
        "01-right-turn" | "02-left-turn" | "04-short-green" => OMNISCIENT_WARMUP + 180.0,
        "03-arcade" | "05-no-signal" => 180.0,
        "06-big-vehicle" => 300.0,
        "07-parked-van" | "08-no-sidewalk" | "09-reversing" | "10-night" => 180.0,
        id => panic!("關卡 {id} 沒有過關時限"),
    }
}

// ---- 第 3 關：騎樓被佔 ----

/// 機器人拿起手機後幾秒收起（劇情模式學生章節）。
pub const PHONE_REACTION: f32 = 0.5;

/// 包住 policy：手機拿起來 PHONE_REACTION 秒後送 put_phone_away；其餘照 policy。
pub fn put_phone_away_after(mut policy: Policy, secs: f32) -> Policy {
    let mut held = 0.0;
    Box::new(move |w: &World| {
        let mut input = policy(w);
        if w.phone_up() {
            held += DT;
            if held >= secs {
                input.put_phone_away = true;
                held = 0.0;
            }
        } else {
            held = 0.0;
        }
        input
    })
}

/// 繞行前後找得到橫移線（避開柱子、輪椅找斜坡）的最遠距離（公尺）。
const SIDEWAYS_SEARCH: f32 = 8.0;
/// 全知機器人（第 3 關）出去繞之前，後方多遠內不能有車（公尺）。
/// 原本 25 公尺：過得了關，但約一成的局在車道上時後方的車不到 1 秒就到，安全評分會扣「搶在車前」（#53）。
const BEHIND: f32 = 35.0;
/// 成年人的半徑（公尺）；walker、detours 預設用它。
const R: f32 = Profile::ADULT.radius;

/// 起點所在的人行道（騎樓）。
fn arcade(lv: &LevelDef) -> Rect {
    *lv.sidewalks
        .iter()
        .find(|s| s.contains(lv.start))
        .expect("起點應該在人行道上")
}

/// 一段要繞的障礙：沿 y 的範圍 [y0, y1]，繞行時行人中心的 x。
#[derive(Clone, Copy, Debug)]
pub struct Detour {
    pub y0: f32,
    pub y1: f32,
    pub x: f32,
    /// 繞行要走到騎樓外（車道上）。
    pub road: bool,
}

/// 沿騎樓中線（起點的 x）往北會撞到的道具，前後相距不到一個身寬的併成一段，
/// 每段從最靠路緣的道具外側再留 0.05 公尺繞過去。成年人的身寬。
pub fn detours(lv: &LevelDef) -> Vec<Detour> {
    detours_for(lv, R)
}

/// 同 detours，身體半徑 radius。
pub fn detours_for(lv: &LevelDef, radius: f32) -> Vec<Detour> {
    let a = arcade(lv);
    let cx = lv.start.x;
    let mut hits: Vec<Rect> = lv
        .props
        .iter()
        .map(|p| p.rect)
        .filter(|r| a.contains(r.center()) && r.min.x < cx + radius && r.max.x > cx - radius)
        .collect();
    hits.sort_by(|p, q| p.min.y.total_cmp(&q.min.y));
    let mut out: Vec<Detour> = Vec::new();
    for h in hits {
        let x = h.min.x - radius - 0.05;
        match out.last_mut() {
            Some(d) if h.min.y < d.y1 + 2.0 * radius => {
                d.y1 = d.y1.max(h.max.y);
                d.x = d.x.min(x);
            }
            _ => out.push(Detour {
                y0: h.min.y,
                y1: h.max.y,
                x,
                road: false,
            }),
        }
    }
    for d in &mut out {
        // 繞行時連同 y 範圍內所有道具（不只擋到中線的）都要避開。
        for p in &lv.props {
            let r = p.rect;
            if a.contains(r.center()) && r.min.y < d.y1 + radius && r.max.y > d.y0 - radius {
                d.x = d.x.min(r.min.x - radius - 0.05);
            }
        }
        d.road = d.x - radius < a.min.x;
    }
    out
}

/// 要走到車道上的一段繞行：繞的障礙與回到騎樓的 y。
#[derive(Clone, Copy, Debug)]
struct RoadLeg {
    detour: Detour,
    /// 回到騎樓的 y。
    after: f32,
}

/// 一個路徑點：走到 pos；wait 有值時，全知機器人在這裡等後方沒車再走下一段。
#[derive(Clone, Copy, Debug)]
struct Waypoint {
    pos: V2,
    wait: Option<RoadLeg>,
}

/// 沿騎樓中線往北，遇到障礙就往路緣外側繞，繞過就回中線，最後走到終點中心。
/// 要繞到車道上的那幾段，先在騎樓路緣邊（車道外）停一個等待點。
fn route(lv: &LevelDef, profile: Profile) -> Vec<Waypoint> {
    let radius = profile.radius;
    let a = arcade(lv);
    let cx = lv.start.x;
    let edge = a.min.x + radius + 0.05;
    let wp = |x: f32, y: f32| Waypoint {
        pos: V2::new(x, y),
        wait: None,
    };
    // 輪椅另把高低差當牆：橫移那條線要落在斜坡上。
    let blocked = lv.walk_blocked_for(&profile);
    // 在 y 這條線上從中線橫移到繞行線，身體會不會碰到障礙（騎樓柱子等）。
    let sideways_clear = |y: f32, x1: f32| {
        let (lo, hi) = (cx.min(x1), cx.max(x1));
        let mut x = lo;
        while x <= hi + 1e-3 {
            let c = V2::new(x, y);
            let hit = blocked.iter().any(|b| {
                let n = V2::new(c.x.clamp(b.min.x, b.max.x), c.y.clamp(b.min.y, b.max.y));
                (c - n).len() < radius
            });
            if hit {
                return false;
            }
            x += 0.05;
        }
        true
    };
    let mut out = Vec::new();
    for d in detours_for(lv, radius) {
        // 橫移的那條線碰到柱子（身體大，柱子和道具之間的縫擠不過去）或高低差（輪椅找斜坡）
        // 就提早出去、晚一點回來，最多找 SIDEWAYS_SEARCH 公尺。
        let mut before = d.y0 - radius - 0.05;
        while !sideways_clear(before, d.x) && before > d.y0 - SIDEWAYS_SEARCH {
            before -= 0.05;
        }
        let mut after = d.y1 + radius + 0.05;
        while !sideways_clear(after, d.x) && after < d.y1 + SIDEWAYS_SEARCH {
            after += 0.05;
        }
        out.push(wp(cx, before - 0.6));
        if d.road {
            out.push(Waypoint {
                pos: V2::new(edge, before),
                wait: Some(RoadLeg { detour: d, after }),
            });
        }
        out.push(wp(d.x, before));
        out.push(wp(d.x, after));
        if d.road {
            out.push(wp(edge, after));
        }
        out.push(wp(cx, after + 0.6));
    }
    out.push(wp(cx, lv.goal.center().y));
    out
}

/// 臉一直朝北，用前進與平移走向 target；快到時放慢，不會衝過頭。
fn walk_to(w: &World, target: V2) -> PedInput {
    let d = target - w.ped.pos;
    let len = d.len();
    let step = w.ped.profile.walk_speed * DT;
    let k = if len > step { 1.0 / len } else { 1.0 / step };
    PedInput {
        turn: angle_diff(FRAC_PI_2, w.ped.yaw),
        forward: d.y * k,
        strafe: d.x * k,
        ..PedInput::default()
    }
}

/// 繞行段的車道上有沒有會撞到的北上車：成年人身材看後方 BEHIND 公尺；走得較慢或較寬的看整條車道上看得見的北上車，到回騎樓的 y 為止。
/// 只看車身橫向會碰到繞行路線的車；車尾已經過了繞行段終點的不算。
fn lane_clear(w: &World, leg: &RoadLeg) -> bool {
    let d = &leg.detour;
    let p = w.ped.profile;
    let radius = p.radius;
    let adult_like = p.walk_speed >= Profile::ADULT.walk_speed && radius <= R;
    // 成年人看後方 BEHIND 公尺、到 d.y1 + 2R 為止；走得比成年人慢或身體比較寬的機器人看整條車道、到回騎樓的 y 為止。
    let (behind, end) = if adult_like {
        (BEHIND, d.y1 + 2.0 * radius)
    } else {
        (f32::INFINITY, (d.y1 + 2.0 * radius).max(leg.after + radius))
    };
    let a = arcade(w.level());
    let (lo, hi) = (d.x - radius, a.min.x);
    !w.vehicles.iter().any(|v| {
        let north = v.route[v.route.len() - 1].y > v.route[0].y;
        let (c, _) = v.pose();
        let half = v.kind.half_extents().y;
        if !north || c.x + half < lo || c.x - half > hi {
            return false;
        }
        let front = point_at(&v.route, v.s).0.y;
        let back = point_at(&v.route, v.back_s()).0.y;
        front > w.ped.pos.y - behind && back < end
    })
}

/// 沿路徑點走的機器人；look 為 true 時在等待點等後方沒車才出去繞。成年人的身寬。
pub fn walker(lv: &LevelDef, look: bool) -> impl FnMut(&World) -> PedInput + 'static {
    walker_for(lv, look, R)
}

/// 同 walker_for，照 profile 規劃：身體半徑之外，要斜坡的（輪椅）只從沒有高低差的地方進出騎樓。
pub fn walker_as(
    lv: &LevelDef,
    look: bool,
    profile: Profile,
) -> impl FnMut(&World) -> PedInput + 'static {
    walk_route(route(lv, profile), look)
}

/// 同 walker，照身體半徑 radius 規劃繞行路線。
///
/// 成年人身材的機器人在等待點只看後方 BEHIND 公尺（第 3 關的數字不變）。走得比較慢或身體比較寬的
/// （推嬰兒車會壓到機車道、在車道上待得久）改看整條車道：場上看得見的北上車，只要還沒開過這段繞行就等。
/// 只用玩家看得到的資訊，還沒開進畫面的車看不到。機器人臉朝北卻看得到後方的車：假設玩家倒退著走（S 鍵全速後退），一路看著後方來車。
pub fn walker_for(
    lv: &LevelDef,
    look: bool,
    radius: f32,
) -> impl FnMut(&World) -> PedInput + 'static {
    walk_route(
        route(
            lv,
            Profile {
                radius,
                ..Profile::ADULT
            },
        ),
        look,
    )
}

/// 沿 points 走；look 為 true 時在等待點等車道沒車才出去繞。
fn walk_route(points: Vec<Waypoint>, look: bool) -> impl FnMut(&World) -> PedInput + 'static {
    let mut next = 0;
    move |w: &World| {
        while next < points.len() && (points[next].pos - w.ped.pos).len() < 0.05 {
            if let (true, Some(leg)) = (look, points[next].wait)
                && !lane_clear(w, &leg)
            {
                return PedInput {
                    turn: angle_diff(FRAC_PI_2, w.ped.yaw),
                    ..PedInput::default()
                };
            }
            next += 1;
        }
        match points.get(next) {
            Some(p) => walk_to(w, p.pos),
            None => PedInput::default(),
        }
    }
}

// ---- 第 4 關：綠燈秒數過短 ----

/// 中央安全島：與兩條斑馬線都相鄰的人行道。
pub fn island(lv: &LevelDef) -> Rect {
    *lv.sidewalks
        .iter()
        .find(|s| lv.is_island(s))
        .expect("第 4 關應該有中央安全島")
}

/// 全知機器人：等綠燈一亮才出發走到安全島，在島上等到下一個綠燈亮起，再走到終點。
pub struct IslandHopper {
    /// 0：人行道上等綠燈；1：走到安全島；2：島上等下一個綠燈；3：走到終點。
    phase: u8,
    /// 上一步的行人燈。
    last: PedLight,
    /// 在島上看過紅燈了。
    saw_red: bool,
    island: V2,
    goal: V2,
}

impl IslandHopper {
    pub fn new(lv: &LevelDef) -> IslandHopper {
        IslandHopper {
            phase: 0,
            last: PedLight::Green,
            saw_red: false,
            island: V2::new(island(lv).center().x, lv.start.y),
            goal: lv.goal.center(),
        }
    }

    fn walk_to(w: &World, target: V2) -> PedInput {
        let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
        PedInput {
            turn,
            forward: if turn.abs() < 0.05 { 1.0 } else { 0.0 },
            ..PedInput::default()
        }
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        let light = w.ped_light();
        let turned_green = light == PedLight::Green && self.last == PedLight::Red;
        self.last = light;
        if self.phase == 0 && turned_green {
            self.phase = 1;
        }
        if self.phase == 1 && (self.island - w.ped.pos).len() < 0.1 {
            self.phase = 2;
        }
        if self.phase == 2 {
            self.saw_red |= light == PedLight::Red;
            if self.saw_red && turned_green {
                self.phase = 3;
            }
        }
        match self.phase {
            1 => Self::walk_to(w, self.island),
            3 => Self::walk_to(w, self.goal),
            _ => PedInput::default(),
        }
    }
}

// ---- 第 5 關：無號誌斑馬線 ----

/// 第 5 關判斷車道有沒有空檔時，往後看幾秒內會到斑馬線的車。
const LOOKAHEAD: f32 = 5.0;

/// 全知機器人：斑馬線在南北向道路上，路中線把兩個方向分開。先等南下車道有空檔
/// （沒有行駛中的車會在 LOOKAHEAD 秒內到斑馬線，也沒有車壓在斑馬線上）就走到路中線，
/// 站在中線等北上車道也有空檔，再走到終點。停著的車（為行人停下或排在停下的車後面）不算。
pub struct Gapper {
    /// 0：人行道上等南下空檔；1：走到中線；2：中線等北上空檔；3：走到終點。
    phase: u8,
    /// 只看看得到的車（第 10 關）：等的時候轉頭朝來車方向看，只算玩家畫面裡看得到的車
    /// （`World::vehicle_visible`：視角、距離與遮蔽，夜間看車燈 NIGHT_CAR_RANGE）。
    look: bool,
    mid: V2,
    goal: V2,
    /// 在人行道或中線為行駛中的車等了幾秒（只算還沒走的等待階段）。
    pub waited: f32,
}

impl Gapper {
    pub fn new(lv: &LevelDef) -> Gapper {
        let cw = lv.crosswalks[0];
        Gapper {
            phase: 0,
            look: false,
            mid: V2::new(cw.center().x, lv.start.y),
            goal: lv.goal.center(),
            waited: 0.0,
        }
    }

    /// 等南下空檔時臉朝的方向（弧度）：東北 60 度，看得到北邊遠處開來的車，也看得到已經快到斑馬線的車。
    pub const LOOK_SOUTHBOUND: f32 = std::f32::consts::FRAC_PI_3;
    /// 等北上空檔時臉朝的方向：東南 60 度。
    pub const LOOK_NORTHBOUND: f32 = -std::f32::consts::FRAC_PI_3;

    /// 同 new，但只看玩家看得到的車：等的時候先轉頭朝來車方向（LOOK_SOUTHBOUND／LOOK_NORTHBOUND），
    /// 臉轉到了才判斷空檔，而且只算這時畫面裡看得到的車（clear_seen）。視野外、太遠或被擋住的車看不到。
    pub fn looking(lv: &LevelDef) -> Gapper {
        Gapper {
            look: true,
            ..Gapper::new(lv)
        }
    }

    /// 同 clear，但只算行人現在的臉朝向看得到的車（`World::vehicle_visible`）。
    pub fn clear_seen(w: &World, dir: f32) -> bool {
        Self::clear_seen_within(w, dir, LOOKAHEAD)
    }

    /// 同 clear_seen，但看 secs 秒內會到斑馬線的車。
    fn clear_seen_within(w: &World, dir: f32, secs: f32) -> bool {
        Self::clear_if(w, dir, secs, |i| w.vehicle_visible(i))
    }

    /// 往 dir（+1 北上、-1 南下）的車道有沒有空檔。
    fn clear(w: &World, dir: f32) -> bool {
        Self::clear_within(w, dir, LOOKAHEAD)
    }

    /// 同 clear，但看 secs 秒內會到斑馬線的車。
    fn clear_within(w: &World, dir: f32, secs: f32) -> bool {
        Self::clear_if(w, dir, secs, |_| true)
    }

    /// 同 clear_within，只算 counts(i) 為 true 的車。
    fn clear_if(w: &World, dir: f32, secs: f32, counts: impl Fn(usize) -> bool) -> bool {
        let cw = w.level().crosswalks[0];
        !w.vehicles.iter().enumerate().any(|(i, v)| {
            if !counts(i) {
                return false;
            }
            let heading = (v.route[v.route.len() - 1] - v.route[0]).y.signum();
            if heading != dir || v.speed < 0.5 {
                return false;
            }
            let front = point_at(&v.route, v.s).0.y;
            let back = point_at(&v.route, v.back_s()).0.y;
            // 沿行進方向：車頭離斑馬線近端的距離、車尾有沒有過斑馬線遠端。
            let (near, far) = if dir > 0.0 {
                (cw.min.y - 0.5, cw.max.y + 0.5)
            } else {
                (cw.max.y + 0.5, cw.min.y - 0.5)
            };
            let gap = (near - front) * dir;
            let passed = (back - far) * dir > 0.0;
            !passed && gap < v.cruise * secs
        })
    }

    fn walk_to(w: &World, target: V2) -> PedInput {
        let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
        PedInput {
            turn,
            forward: if turn.abs() < 0.05 { 1.0 } else { 0.0 },
            ..PedInput::default()
        }
    }

    /// 往 dir 的車道有沒有空檔；look 為 true 時要先轉頭朝來車方向，轉到了才只算看得到的車。
    fn gap(&self, w: &World, dir: f32) -> bool {
        if self.look {
            let ok = (angle_diff(Self::look_for(dir), w.ped.yaw)).abs() < 0.05;
            ok && Self::clear_seen_within(w, dir, self.lookahead(w, dir))
        } else {
            Self::clear(w, dir)
        }
    }

    /// look 模式往後看幾秒的車：在中線等北上空檔時，看走完剩下全程（中線到終點）的秒數再多 1 秒內會到的車，
    /// 至少 LOOKAHEAD；走完最後一條車道之前，北上的車都還到不了（安全評分不搶在車前）。在人行道等南下空檔時是 LOOKAHEAD。
    fn lookahead(&self, w: &World, dir: f32) -> f32 {
        if dir > 0.0 {
            ((self.goal - self.mid).len() / w.ped.profile.walk_speed + 1.0).max(LOOKAHEAD)
        } else {
            LOOKAHEAD
        }
    }

    /// 等 dir 方向車道的空檔時臉朝哪裡。
    fn look_for(dir: f32) -> f32 {
        if dir < 0.0 {
            Self::LOOK_SOUTHBOUND
        } else {
            Self::LOOK_NORTHBOUND
        }
    }

    /// 等的時候轉頭朝來車方向（只有 look 模式）。
    fn look_input(&self, w: &World, dir: f32) -> PedInput {
        if !self.look {
            return PedInput::default();
        }
        PedInput {
            turn: angle_diff(Self::look_for(dir), w.ped.yaw),
            ..PedInput::default()
        }
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        if self.phase == 0 && self.gap(w, -1.0) {
            self.phase = 1;
        } else if self.phase == 0 {
            self.waited += DT;
        }
        if self.phase == 1 && (self.mid - w.ped.pos).len() < 0.1 {
            self.phase = 2;
        }
        if self.phase == 2 && self.gap(w, 1.0) {
            self.phase = 3;
        } else if self.phase == 2 {
            self.waited += DT;
        }
        match self.phase {
            0 => self.look_input(w, -1.0),
            1 => Self::walk_to(w, self.mid),
            2 => self.look_input(w, 1.0),
            3 => Self::walk_to(w, self.goal),
            _ => PedInput::default(),
        }
    }
}

// ---- 第 6 關：大車轉彎 ----

/// 起點正北方、離斑馬線那側路緣 d 公尺的人行道上一點。
pub fn behind_curb(lv: &LevelDef, d: f32) -> V2 {
    V2::new(lv.start.x, lv.crosswalks[0].min.y - d)
}

/// 第 6 關的等候點：起點正北方、離路緣 2 公尺。
const WAIT_BACK: f32 = 2.0;

/// 第 6 關全知機器人：先走到等候點；行人燈是綠燈（不閃），而且同路線的右轉車
/// （大客車、汽車、機車）都已經完全通過斑馬線或還沒出現，才往北走到終點中心。
pub struct BusWaiter {
    turn_route: Vec<V2>,
    /// 右轉路線離開斑馬線（含外擴 1 公尺）的位置。
    exit: f32,
    wait: V2,
    goal: V2,
    started: bool,
    /// 在等候點有沒有為還沒通過斑馬線的大客車等過。
    pub waited_for_bus: bool,
}

impl BusWaiter {
    pub fn new(lv: &LevelDef) -> BusWaiter {
        let cw = lv.crosswalks[0];
        let turn_route = lv
            .spawners
            .iter()
            .find(|sp| sp.kind == VehicleKind::Bus)
            .unwrap()
            .route
            .clone();
        let zone = cw.expand(1.0);
        let len = route_len(&turn_route);
        let mut exit = 0.0;
        let mut s = 0.0;
        while s <= len {
            if zone.contains(point_at(&turn_route, s).0) {
                exit = s;
            }
            s += 0.25;
        }
        BusWaiter {
            turn_route,
            exit,
            wait: behind_curb(lv, WAIT_BACK),
            goal: lv.goal.center(),
            started: false,
            waited_for_bus: false,
        }
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        let target = if self.started { self.goal } else { self.wait };
        let mut input = PedInput::default();
        let at_wait = (w.ped.pos - self.wait).len() < 0.1;
        if !self.started && at_wait {
            // 只在綠燈（不閃）時出發，而且走到斑馬線時還沒開始閃：閃綠燈時不再踏上斑馬線。
            let sig = &w.level().signal;
            let reach = WAIT_BACK / w.ped.profile.walk_speed + 0.5;
            let green = w.ped_light() == PedLight::Green
                && w.ped_remaining()
                    .is_some_and(|r| r - sig.ped_flash_last > reach);
            let pending: Vec<&Vehicle> = w
                .vehicles
                .iter()
                .filter(|v| v.route == self.turn_route && v.back_s() < self.exit)
                .collect();
            if green && !pending.is_empty() && pending.iter().any(|v| v.kind == VehicleKind::Bus) {
                self.waited_for_bus = true;
            }
            self.started = green && pending.is_empty();
            return input;
        }
        let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
        input.turn = turn;
        if turn.abs() < 0.05 && (self.started || !at_wait) {
            input.forward = 1.0;
        }
        input
    }
}

// ---- 第 7 關：違停擋視線 ----

/// 第 7 關的探頭點：違停廂型車車頭旁、斑馬線上的停車位置（北上機車碰不到）。
pub fn peek_point(lv: &LevelDef) -> V2 {
    let van = lv
        .props
        .iter()
        .find(|p| p.kind == stay_alive_core::level::PropKind::ParkedVan)
        .expect("第 7 關要有違停廂型車")
        .rect;
    V2::new(van.min.x + 0.3, lv.start.y)
}

/// 第 7 關全知機器人：先走到廂型車車頭旁的探頭點，等北上車道有空檔（同第 5 關，見 Gapper）
/// 走到路中線偏西、南下汽車道旁，在那裡等南下車道有空檔（所有行駛中的南下車（全知），在它走完全程之前都還到不了），再走到終點。
pub struct Peeker {
    /// 0：走到探頭點；1：探頭點等北上空檔；2：走到中線；3：中線等南下空檔；4：走到終點。
    phase: u8,
    peek: V2,
    mid: V2,
    goal: V2,
    /// 在探頭點或中線為行駛中的車等了幾秒。
    pub waited: f32,
}

impl Peeker {
    pub fn new(lv: &LevelDef) -> Peeker {
        let cw = lv.crosswalks[0];
        Peeker {
            phase: 0,
            peek: peek_point(lv),
            // 中線偏西 1.5 公尺（x 18.5）：南下汽車（x 17，車身到 17.9）碰不到，又離南下機車道近，
            // 從這裡走完機車道只要約 2.8 秒，比機車從畫面外騎到斑馬線（約 4.3 秒）快，不會搶在車前。
            mid: V2::new(cw.center().x - 1.5, lv.start.y),
            goal: lv.goal.center(),
            waited: 0.0,
        }
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        if self.phase == 0 && (self.peek - w.ped.pos).len() < 0.1 {
            self.phase = 1;
        }
        if self.phase == 1 {
            if Gapper::clear(w, 1.0) {
                self.phase = 2;
            } else {
                self.waited += DT;
            }
        }
        if self.phase == 2 && (self.mid - w.ped.pos).len() < 0.1 {
            self.phase = 3;
        }
        if self.phase == 3 {
            // 從中線走到終點要的秒數再多 1 秒：走完最後一條機車道之前，南下的車都還到不了（安全評分不搶在車前）。
            let walk = (self.goal - self.mid).len() / w.ped.profile.walk_speed + 1.0;
            if Gapper::clear_within(w, -1.0, walk.max(LOOKAHEAD)) {
                self.phase = 4;
            } else {
                self.waited += DT;
            }
        }
        match self.phase {
            0 => Gapper::walk_to(w, self.peek),
            2 => Gapper::walk_to(w, self.mid),
            4 => Gapper::walk_to(w, self.goal),
            _ => PedInput::default(),
        }
    }
}

// ---- 第 8 關：路口無人行道 ----

/// 第 8 關的路線點：(位置, 是不是出發前要確認的等候點)。起點出發走到路邊、貼著建築往北走到人行道接上處，
/// 走上人行道（騎樓柱子內側）往北到斑馬線東端（等候點），再過斑馬線到終點中心。
fn edge_route(lv: &LevelDef) -> Vec<(V2, bool)> {
    let r = Profile::ADULT.radius;
    // 蓋到路邊的建築：西緣 x 就是路邊。
    let wall = *lv
        .blocked
        .iter()
        .filter(|b| b.min.x > lv.start.x - 2.0 && b.min.x < lv.start.x)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .expect("第 8 關要有蓋到路邊的建築");
    let x = wall.min.x - r - 0.1;
    let cw = lv.crosswalks[0];
    // 人行道上走騎樓柱子內側（柱子排在人行道靠車道那一側）。
    let side = wall.min.x + 1.4;
    vec![
        (lv.start, true),
        (V2::new(x, wall.min.y - 0.5), false),
        (V2::new(x, wall.max.y + 0.5), false),
        (V2::new(side, wall.max.y + 1.2), false),
        (V2::new(side, cw.center().y), false),
        (V2::new(cw.max.x + 0.5, cw.center().y), true),
        (lv.goal.center(), false),
    ]
}

/// 第 8 關機器人：沿 edge_route 走。look 為 true 照安全提示玩、只看看得到的東西：
/// 在起點回頭看路邊（貼著建築那條線上）的機車，等一台剛騎過去、後面也還沒有下一台，馬上出發；
/// 過斑馬線看行人號誌，綠燈剩至少 MIN_GREEN_LEFT 秒才走。
/// look 為 false 是粗心玩法：不看後方就沿路邊走，只在斑馬線等綠燈。
pub struct EdgeWalker {
    points: Vec<(V2, bool)>,
    next: usize,
    look: bool,
    /// 路邊那條線：車身伸到這個 x 以東的車就是貼著路邊騎的。
    edge_x: f32,
    /// 在等候點等了幾秒。
    pub waited: f32,
}

/// 路邊機車騎過行人多遠之內算「剛騎過去」（公尺，車尾到行人）。
const JUST_PASSED: f32 = 8.0;

impl EdgeWalker {
    pub fn new(lv: &LevelDef, look: bool) -> EdgeWalker {
        let points = edge_route(lv);
        EdgeWalker {
            edge_x: points[1].0.x - Profile::ADULT.radius - 0.3,
            points,
            next: 0,
            look,
            waited: 0.0,
        }
    }

    /// 照路線走的下一步；到了路線點就換下一個，遇到等候點回 None（要決定要不要出發）。
    fn walk(&mut self, w: &World) -> Option<PedInput> {
        while self.next < self.points.len() && (self.points[self.next].0 - w.ped.pos).len() < 0.05 {
            if self.points[self.next].1 {
                return None;
            }
            self.next += 1;
        }
        Some(match self.points.get(self.next) {
            Some(&(p, _)) => walk_to(w, p),
            None => PedInput::default(),
        })
    }

    /// 回頭看路邊：有一台貼著路邊騎的車剛騎過去（車尾在前方 JUST_PASSED 公尺內），後面也沒有下一台。
    fn edge_just_cleared(&self, w: &World) -> bool {
        let y = w.ped.pos.y;
        let mut passed = false;
        for v in &w.vehicles {
            let body = v.obb();
            let east = body.corners().iter().map(|c| c.x).fold(f32::MIN, f32::max);
            if east < self.edge_x {
                continue;
            }
            let back = body.corners().iter().map(|c| c.y).fold(f32::MAX, f32::min);
            if back <= y {
                return false;
            }
            passed |= back - y < JUST_PASSED;
        }
        passed
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        if let Some(input) = self.walk(w) {
            return input;
        }
        // 在等候點：起點要等路邊機車剛過；過斑馬線要綠燈剩夠久。
        let go = if self.next == 0 {
            !self.look || self.edge_just_cleared(w)
        } else {
            w.ped_light() == PedLight::Green
                && w.ped_remaining().is_some_and(|r| r >= MIN_GREEN_LEFT)
        };
        if go {
            self.next += 1;
            return self.walk(w).unwrap_or_default();
        }
        self.waited += DT;
        PedInput::default()
    }
}

// ---- 第 9 關：倒車出停車格 ----

/// 第 9 關行人走的那條線上，一格停車格倒車時車身會掃到的範圍（沿 x，相對車位中心，含行人半徑與餘裕）。
const SWEEP: (f32, f32) = (-2.5, 1.8);

/// 第 9 關機器人：照安全提示玩、只看倒車燈。沿起點那條線往東走到終點；
/// 前面那一格的車亮著倒車燈（還沒倒出去開走）就停在它掃到的範圍外等；
/// 已經走進某一格的範圍時那台車亮倒車燈，往離範圍邊緣近的那一頭快走出去。
pub struct ReverseDodger {
    /// 每一格的車位中心 x 與那一格的車在倒車路線上的接點（沿路線的距離，用來認是哪一格的車）。
    spots: Vec<(f32, f32)>,
    goal: V2,
    /// 因為前面有倒車燈亮著而停下來等了幾秒（不含走路的時間）。
    pub waited: f32,
}

impl ReverseDodger {
    pub fn new(lv: &LevelDef) -> ReverseDodger {
        let spots = lv
            .spawners
            .iter()
            .filter_map(|sp| sp.reverse.as_ref())
            .map(|r| (r.path.last().unwrap().x, r.join))
            .collect();
        ReverseDodger {
            spots,
            goal: lv.goal.center(),
            waited: 0.0,
        }
    }

    /// 亮著倒車燈的那幾格掃到的範圍。
    fn danger(&self, w: &World) -> Vec<(f32, f32)> {
        w.vehicles
            .iter()
            .filter(|v| v.reversing())
            .filter_map(|v| self.spots.iter().find(|&&(_, j)| v.join() == Some(j)))
            .map(|&(xc, _)| (xc + SWEEP.0, xc + SWEEP.1))
            .collect()
    }

    pub fn input(&mut self, w: &World) -> PedInput {
        let x = w.ped.pos.x;
        let zones = self.danger(w);
        // 已經在亮倒車燈那一格的範圍裡：把相連的範圍併起來，往近的那一頭走出去。
        let (mut lo, mut hi) = (x, x);
        let mut inside = false;
        loop {
            let mut grew = false;
            for &(a, b) in &zones {
                if a <= hi && b >= lo && (a < lo || b > hi || !inside) {
                    if a < lo || b > hi {
                        grew = true;
                    }
                    lo = lo.min(a);
                    hi = hi.max(b);
                    inside = true;
                }
            }
            if !grew {
                break;
            }
        }
        if inside && lo < x && x < hi {
            let target = if hi - x <= x - lo {
                V2::new(hi + 0.2, w.ped.pos.y)
            } else {
                V2::new(lo - 0.2, w.ped.pos.y)
            };
            return walk_to(w, target);
        }
        // 往前一步會走進亮倒車燈那一格的範圍：先等。
        let step = w.ped.profile.walk_speed * DT * 2.0;
        if zones.iter().any(|&(a, b)| x < a && x + step >= a && b > x) {
            self.waited += DT;
            return PedInput::default();
        }
        walk_to(w, self.goal)
    }
}

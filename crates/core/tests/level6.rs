#[path = "support/robots.rs"]
mod robots;

use robots::{
    BusWaiter, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, behind_curb, forward_only,
    run_robot, steps, tally, walk_on_green,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Rect, V2, obb_hits_rect};
use stay_alive_core::level::{LEVEL6_RON, LevelDef, VehicleKind, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::signal::CarLight;
use stay_alive_core::sim::{DT, Outcome, World};
use stay_alive_core::vehicle::{Vehicle, VehicleCtx, point_at, route_len};

fn level6() -> LevelDef {
    load_level(LEVEL6_RON).expect("第 6 關應該能載入")
}

/// 東南角人行道：包含起點的那塊。
fn se_sidewalk(lv: &LevelDef) -> Rect {
    *lv.sidewalks
        .iter()
        .find(|s| s.contains(lv.start))
        .expect("起點應該在人行道上")
}

/// 行人一開局就站在 pos 不動，最多 secs 秒。
fn stand_still(lv: &LevelDef, seed: u64, pos: V2, secs: f32) -> Outcome {
    let mut lv = lv.clone();
    lv.seed = seed;
    let mut w = World::new(lv, Profile::ADULT);
    w.ped.pos = pos;
    for _ in 0..steps(secs) {
        if *w.step(&PedInput::default()) != Outcome::Running {
            break;
        }
    }
    w.outcome
}

#[test]
fn level6_basics() {
    let lv = level6();
    assert_eq!(lv.title, "第 6 關：大車轉彎");
    let bus = lv
        .spawners
        .iter()
        .find(|sp| sp.kind == VehicleKind::Bus)
        .expect("第 6 關要有大客車");
    assert_eq!(bus.yield_chance, 0.6);
    assert_eq!(bus.death, DeathKind::BlindSpot);
    for sp in lv.spawners.iter().filter(|sp| sp.kind != VehicleKind::Bus) {
        if sp.route == bus.route {
            assert_eq!(
                sp.death,
                DeathKind::RightTurnNoYield,
                "其他右轉車沿用右轉死因"
            );
        }
    }
    assert!(
        lv.spawners
            .iter()
            .any(|sp| sp.kind == VehicleKind::Scooter && sp.route == bus.route),
        "要有右轉機車"
    );
    assert!(
        lv.spawners
            .iter()
            .any(|sp| sp.kind == VehicleKind::Car && sp.route == bus.route),
        "要有右轉汽車"
    );
}

/// 三點的外接圓半徑；三點共線回無限大。
fn circumradius(a: V2, b: V2, c: V2) -> f32 {
    let (ab, bc, ca) = ((b - a).len(), (c - b).len(), (a - c).len());
    let cross = (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    if cross.abs() < 1e-6 {
        f32::INFINITY
    } else {
        ab * bc * ca / (2.0 * cross.abs())
    }
}

/// 大客車右轉弧線的半徑要比軸距大上兩成：前輪走的圓比軸距還小，真車轉不過去，
/// 畫面上車身會轉得太急。
#[test]
fn bus_turn_radius_is_drivable() {
    let lv = level6();
    let sp = lv
        .spawners
        .iter()
        .find(|sp| sp.kind == VehicleKind::Bus)
        .unwrap();
    let wb = sp.kind.wheelbase().unwrap();
    let min = sp
        .route
        .windows(3)
        .map(|w| circumradius(w[0], w[1], w[2]))
        .fold(f32::INFINITY, f32::min);
    assert!(min >= 1.2 * wb, "轉彎半徑 {min} 公尺，軸距 {wb} 公尺");
}

#[test]
fn bus_swept_area_reaches_sidewalk() {
    let lv = level6();
    let side = se_sidewalk(&lv);
    let cw = lv.crosswalks[0];
    let sp = lv
        .spawners
        .iter()
        .find(|sp| sp.kind == VehicleKind::Bus)
        .unwrap();
    // 路線本身（前軸走的線）不壓到人行道：掃進人行道的是內輪差。
    let len = route_len(&sp.route);
    let mut s = 0.0;
    while s <= len {
        assert!(
            !side.contains(point_at(&sp.route, s).0),
            "路線在 s = {s} 壓到人行道"
        );
        s += 0.25;
    }
    // 離兩條路緣都超過 1.5 公尺的人行道範圍：車身不該掃到。
    let deep = Rect {
        min: V2::new(side.min.x + 1.5, side.min.y),
        max: V2::new(side.max.x, cw.min.y - 1.5),
    };
    let mut v = Vehicle::from_spawner(sp, false);
    let ctx = VehicleCtx {
        light: CarLight::Green,
        ped_pos: V2::new(500.0, 500.0),
        ped_has_right_of_way: true,
        crosswalks: &[],
        leader_back: None,
        view_blocked: &[],
        reverse_clear: true,
        night: None,
    };
    let mut swept = false;
    let mut n = 0;
    while !v.finished() {
        v.step(DT, &ctx);
        swept |= obb_hits_rect(&v.obb(), &side);
        assert!(
            !obb_hits_rect(&v.obb(), &deep),
            "s = {}：車身掃進人行道超過 1.5 公尺",
            v.s
        );
        n += 1;
        assert!(n < 100_000, "沒開完路線");
    }
    assert!(swept, "大客車轉彎時車身應該掃過東南角人行道");
}

#[test]
fn standing_at_curb_edge_gets_swept() {
    let lv = level6();
    let pos = behind_curb(&lv, 0.5);
    let mut blind = 0;
    let mut other = 0;
    let mut alive = 0;
    for seed in 0..200 {
        match stand_still(&lv, seed, pos, 120.0) {
            Outcome::Dead {
                kind: DeathKind::BlindSpot,
                ..
            } => blind += 1,
            Outcome::Dead { .. } => other += 1,
            _ => alive += 1,
        }
    }
    eprintln!("站在路緣內 0.5 公尺 200 局：大車撞死 {blind}、其他死因 {other}、活著 {alive}");
    assert!(blind >= 30, "大車撞死只有 {blind} 局");
}

#[test]
fn standing_back_is_safe() {
    let lv = level6();
    let pos = behind_curb(&lv, 4.0);
    for seed in 0..50 {
        let outcome = stand_still(&lv, seed, pos, 120.0);
        assert_eq!(
            outcome,
            Outcome::Running,
            "seed {seed}：站在路緣內 4 公尺被撞"
        );
    }
}

/// 暖機後的過關時限（秒）。
const LIMIT: f32 = 300.0;

/// 機器人一局的紀錄。
struct Run {
    outcome: Outcome,
    /// 在等候點有沒有為還沒通過斑馬線的大客車等過。
    waited_for_bus: bool,
}

/// 全知機器人（見 robots::BusWaiter）玩一局第 6 關。
fn robot_plays(seed: u64) -> Run {
    let lv = level6();
    let mut bot = BusWaiter::new(&lv);
    let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), LIMIT);
    Run {
        outcome,
        waited_for_bus: bot.waited_for_bus,
    }
}

#[test]
fn level6_is_winnable_for_many_seeds() {
    let runs: Vec<Run> = ROBOT_SEEDS.map(robot_plays).collect();
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS.zip(runs.iter().map(|r| r.outcome)).collect();
    assert_robot_clears("第 6 關全知機器人", &outcomes);
    assert!(
        runs.iter().any(|r| r.waited_for_bus),
        "沒有任何 seed 在綠燈時為大客車等過"
    );
}

/// 只按前進：從起點直走到終點，不看號誌也不看車，不該每一局都過關
/// （開局是行人紅燈，多半被支道西行車撞死）。
#[test]
fn forward_only_meets_turning_traffic() {
    let lv = level6();
    let t = tally(&lv, 0..200, forward_only, 90.0);
    eprintln!(
        "只按前進 200 局：過關 {}、大車撞死 {}、右轉車撞死 {}、闖紅燈撞死 {}",
        t.cleared,
        t.dead(DeathKind::BlindSpot),
        t.dead(DeathKind::RightTurnNoYield),
        t.dead(DeathKind::Jaywalk)
    );
    assert!(t.total_deaths() > 0, "只按前進 200 局全部過關");
}

/// 右轉機車也會撞人：只留右轉機車（拉密車流），綠燈才走的機器人要有局被撞死。
/// 汽車與大客車都拿掉，所以死亡一定來自機車。
#[test]
fn right_turn_scooters_kill_too() {
    let mut lv = level6();
    let turn_route = lv
        .spawners
        .iter()
        .find(|sp| sp.kind == VehicleKind::Bus)
        .unwrap()
        .route
        .clone();
    lv.spawners
        .retain(|sp| sp.kind == VehicleKind::Scooter && sp.route == turn_route);
    assert!(!lv.spawners.is_empty(), "要有右轉機車");
    for sp in &mut lv.spawners {
        sp.interval = (4.0, 6.0);
        sp.yield_chance = 0.0;
    }
    let t = tally(&lv, 0..200, walk_on_green, 90.0);
    let right_turn = t.dead(DeathKind::RightTurnNoYield);
    eprintln!(
        "只有右轉機車、綠燈才走 200 局：過關 {}、右轉車撞死 {right_turn}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::RightTurnNoYield])
    );
    assert!(right_turn > 0, "右轉機車 200 局沒有撞死任何一局");
}

/// 右轉汽車也會撞人：只留右轉汽車（拉密車流），綠燈才走的機器人要有局被撞死。
/// 機車與大客車都拿掉，所以死亡一定來自汽車。
#[test]
fn right_turn_cars_kill_too() {
    let mut lv = level6();
    let turn_route = lv
        .spawners
        .iter()
        .find(|sp| sp.kind == VehicleKind::Bus)
        .unwrap()
        .route
        .clone();
    lv.spawners
        .retain(|sp| sp.kind == VehicleKind::Car && sp.route == turn_route);
    assert!(!lv.spawners.is_empty(), "要有右轉汽車");
    for sp in &mut lv.spawners {
        sp.interval = (4.0, 6.0);
        sp.yield_chance = 0.0;
    }
    let t = tally(&lv, 0..200, walk_on_green, 90.0);
    let right_turn = t.dead(DeathKind::RightTurnNoYield);
    eprintln!(
        "只有右轉汽車、綠燈才走 200 局：過關 {}、右轉車撞死 {right_turn}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::RightTurnNoYield])
    );
    assert!(right_turn > 0, "右轉汽車 200 局沒有撞死任何一局");
}

/// 綠燈一亮就直走：停止線排隊的大客車同時起步右轉，應該有局被大車撞死。
#[test]
fn walking_on_green_meets_bus() {
    let lv = level6();
    let t = tally(&lv, 0..200, walk_on_green, 90.0);
    let blind = t.dead(DeathKind::BlindSpot);
    eprintln!(
        "綠燈才走 200 局：過關 {}、大車撞死 {blind}、右轉車撞死 {}、其他 {}",
        t.cleared,
        t.dead(DeathKind::RightTurnNoYield),
        t.dead_other(&[DeathKind::BlindSpot, DeathKind::RightTurnNoYield])
    );
    assert!(blind > 0, "綠燈才走 200 局沒有任何一局被大車撞死");
    assert_death_rate("第 6 關綠燈才走", &t, 0.3, 0.6);
}

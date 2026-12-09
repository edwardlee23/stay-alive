use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{V2, angle_diff, circle_hits_obb, obb_hits_rect, segment_hits_rect};
use stay_alive_core::level::{LEVEL1_RON, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{DT, Outcome, World};

#[test]
fn level1_loads_and_right_turn_crosses_crosswalk() {
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    let cw = lv.crosswalks[0];
    let hit = lv.spawners.iter().any(|sp| {
        sp.death == DeathKind::RightTurnNoYield
            && sp
                .route
                .windows(2)
                .any(|w| segment_hits_rect(w[0], w[1], &cw))
    });
    assert!(hit, "至少一個右轉車路線要穿過第一個斑馬線");
}

#[test]
fn level1_matches_include_str_path() {
    let text = include_str!("../../../assets/levels/01-right-turn.ron");
    assert!(load_level(text).is_ok());
}

/// 關卡本身的暖機（warm_up 45 秒）之後再空跑的秒數：補到 t = 60，下一個行人綠燈開始時，
/// 機器人才開始判斷出發。
const WARMUP: f32 = 15.0;
/// 暖機後的過關時限（秒）。
const LIMIT: f32 = 180.0;

/// 機器人一局的紀錄。
struct Run {
    outcome: Outcome,
    /// 暖機結束到出發等了幾秒。
    waited: f32,
    /// 暖機後有沒有行駛中的車進過斑馬線 expand(4.0)。
    saw_moving_car: bool,
}

/// 全知機器人：暖機後，等到綠燈還夠久、斑馬線附近沒有行駛中的車才出發
/// （停在停止線等候的車不算），先到斑馬線西端再直走到終點中心；
/// 途中有行駛中（speed > 0.5）的不禮讓車離自己不到 6 公尺就停步，停著排隊的車不算；
/// 還在人行道上被右轉車流擋住時，綠燈剩不到 12 秒就不踏上斑馬線，等下一個綠燈。
fn robot_plays(seed: u64) -> Run {
    let mut lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    lv.seed = seed;
    let cw = lv.crosswalks[0];
    let zone = cw.expand(4.0);
    let waypoints = [V2::new(cw.min.x, cw.center().y), lv.goal.center()];
    let mut w = World::new(lv, Profile::ADULT);
    let steps = |s: f32| (s / DT).round() as usize;
    for _ in 0..steps(WARMUP) {
        w.step(&PedInput::default());
    }
    assert_eq!(w.outcome, Outcome::Running, "seed {seed}: 暖機時就結束了");

    let mut run = Run {
        outcome: Outcome::Running,
        waited: 0.0,
        saw_moving_car: false,
    };
    let mut started = false;
    let mut next = 0;
    for _ in 0..steps(LIMIT) {
        let moving_near = w
            .vehicles
            .iter()
            .any(|v| v.speed > 0.5 && obb_hits_rect(&v.obb(), &zone));
        run.saw_moving_car |= moving_near;
        if !started {
            started = w.ped_light() == PedLight::Green
                && w.ped_remaining().is_some_and(|r| r >= 12.0)
                && !moving_near;
            if !started {
                run.waited += DT;
            }
        }
        let mut input = PedInput::default();
        if started {
            if next < waypoints.len() && (waypoints[next] - w.ped.pos).len() < 0.1 {
                next += 1;
            }
            let danger = w
                .vehicles
                .iter()
                .any(|v| v.speed > 0.5 && !v.yields && circle_hits_obb(w.ped.pos, 6.0, &v.obb()));
            // 還沒踏上斑馬線時，綠燈剩不到 12 秒就留在人行道等下一個綠燈。
            let on_crosswalk = w.ped.pos.x >= cw.min.x - 0.05;
            let hold = !on_crosswalk
                && !(w.ped_light() == PedLight::Green
                    && w.ped_remaining().is_some_and(|r| r >= 12.0));
            if let Some(&target) = waypoints.get(next) {
                let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
                input.turn = turn;
                if turn.abs() < 0.05 && !danger && !hold {
                    input.forward = 1.0;
                }
            }
        }
        if *w.step(&input) != Outcome::Running {
            break;
        }
    }
    run.outcome = w.outcome;
    run
}

#[test]
fn level1_is_winnable_for_many_seeds() {
    let runs: Vec<Run> = (1..=20).map(robot_plays).collect();
    for (seed, run) in (1..=20).zip(&runs) {
        eprintln!("seed {seed}: {:?}，等候 {:.2} 秒", run.outcome, run.waited);
    }
    for (seed, run) in (1..=20).zip(&runs) {
        assert!(
            matches!(run.outcome, Outcome::Cleared { .. }),
            "seed {seed}: {:?}",
            run.outcome
        );
    }
    // 避免空轉：機器人真的要遇到車流。
    // 空跑剛結束時累加的時間可能略小於 60，行人燈會先紅一步，所以門檻取 1 秒而非 0。
    assert!(
        runs.iter().any(|r| r.waited > 1.0),
        "沒有任何 seed 在出發前等過"
    );
    assert!(
        runs.iter().all(|r| r.saw_moving_car),
        "有 seed 全程沒看到行駛中的車經過斑馬線附近"
    );
}

#[test]
fn level1_starts_after_warm_up_with_red_light_and_traffic() {
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    assert_eq!(lv.warm_up, 45.0);
    let start = lv.start;
    let w = World::new(lv, Profile::ADULT);
    assert_eq!(w.time, 45.0);
    assert_eq!(w.outcome, Outcome::Running);
    assert_eq!(w.ped_light(), PedLight::Red, "開局應該是行人紅燈");
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
    assert_eq!(w.ped.pos, start);
}

/// 回歸：開局只按前進（起點面向東，直直走向終點），不該每一局都過關。
/// 沒有暖機時，開局即行人綠燈且路上沒車，seed 0..200 全部在 12.85 秒過關、0 死。
#[test]
fn forward_only_does_not_always_clear() {
    let fwd = PedInput {
        forward: 1.0,
        ..PedInput::default()
    };
    let (mut cleared, mut dead_right_turn, mut dead_jaywalk, mut dead_other) = (0, 0, 0, 0);
    for seed in 0..200 {
        let mut lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
        lv.seed = seed;
        let mut w = World::new(lv, Profile::ADULT);
        for _ in 0..(60.0 / DT) as usize {
            if *w.step(&fwd) != Outcome::Running {
                break;
            }
        }
        match w.outcome {
            Outcome::Cleared { .. } => cleared += 1,
            Outcome::Dead {
                kind: DeathKind::RightTurnNoYield,
                ..
            } => dead_right_turn += 1,
            Outcome::Dead {
                kind: DeathKind::Jaywalk,
                ..
            } => dead_jaywalk += 1,
            Outcome::Dead { .. } => dead_other += 1,
            Outcome::Running => {}
        }
    }
    eprintln!(
        "只按前進 200 局：過關 {cleared}、右轉車撞死 {dead_right_turn}、闖紅燈撞死 {dead_jaywalk}、其他死因 {dead_other}"
    );
    assert_eq!(dead_other, 0, "主幹道撞死應該是 Jaywalk，不該有其他死因");
    assert!(
        dead_right_turn + dead_jaywalk > 0,
        "只按前進 200 局全部過關，開局沒有車流威脅"
    );
}

/// 回歸：第 1 關的核心情境是「等到綠燈就走」。機器人在行人燈轉綠前不動，轉綠後立刻只按前進；
/// 綠燈一亮，停止線排隊的右轉車同時起步轉進斑馬線，應該有局被不禮讓的右轉車撞死。
#[test]
fn walking_on_green_meets_right_turn_cars() {
    let fwd = PedInput {
        forward: 1.0,
        ..PedInput::default()
    };
    let (mut cleared, mut dead_right_turn, mut dead_other) = (0, 0, 0);
    for seed in 0..200 {
        let mut lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
        lv.seed = seed;
        let mut w = World::new(lv, Profile::ADULT);
        let mut go = false;
        for _ in 0..(90.0 / DT) as usize {
            go |= w.ped_light() == PedLight::Green;
            let input = if go { fwd } else { PedInput::default() };
            if *w.step(&input) != Outcome::Running {
                break;
            }
        }
        match w.outcome {
            Outcome::Cleared { .. } => cleared += 1,
            Outcome::Dead {
                kind: DeathKind::RightTurnNoYield,
                ..
            } => dead_right_turn += 1,
            Outcome::Dead { .. } => dead_other += 1,
            Outcome::Running => {}
        }
    }
    eprintln!(
        "綠燈才走 200 局：過關 {cleared}、右轉車撞死 {dead_right_turn}、其他死因 {dead_other}"
    );
    assert!(
        dead_right_turn > 0,
        "綠燈才走 200 局沒有任何一局被右轉車撞死"
    );
}

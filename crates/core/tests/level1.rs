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

/// 暖機秒數：先空跑讓車流建立，機器人才開始判斷出發。
const WARMUP: f32 = 60.0;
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
/// 途中有行駛中（speed > 0.5）的不禮讓車離自己不到 6 公尺就停步，停著排隊的車不算。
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
            if let Some(&target) = waypoints.get(next) {
                let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
                input.turn = turn;
                if turn.abs() < 0.05 && !danger {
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
    // 暖機剛結束時累加的時間略小於 60，行人燈會先紅一步，所以門檻取 1 秒而非 0。
    assert!(
        runs.iter().any(|r| r.waited > 1.0),
        "沒有任何 seed 在出發前等過"
    );
    assert!(
        runs.iter().all(|r| r.saw_moving_car),
        "有 seed 全程沒看到行駛中的車經過斑馬線附近"
    );
}

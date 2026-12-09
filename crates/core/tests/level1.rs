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

/// 全知機器人：等到綠燈還夠久、斑馬線附近沒車才出發，先到斑馬線西端再直走到終點中心；
/// 途中有不禮讓的車離自己不到 6 公尺就停步。
fn robot_plays(seed: u64) -> Outcome {
    let mut lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    lv.seed = seed;
    let cw = lv.crosswalks[0];
    let waypoints = [V2::new(cw.min.x, cw.center().y), lv.goal.center()];
    let mut w = World::new(lv, Profile::ADULT);
    let mut started = false;
    let mut next = 0;
    for _ in 0..(180.0 / DT).round() as usize {
        if !started {
            let zone = cw.expand(4.0);
            started = w.ped_light() == PedLight::Green
                && w.ped_remaining().is_some_and(|r| r >= 12.0)
                && !w.vehicles.iter().any(|v| obb_hits_rect(&v.obb(), &zone));
        }
        let mut input = PedInput::default();
        if started {
            if next < waypoints.len() && (waypoints[next] - w.ped.pos).len() < 0.1 {
                next += 1;
            }
            let danger = w
                .vehicles
                .iter()
                .any(|v| !v.yields && circle_hits_obb(w.ped.pos, 6.0, &v.obb()));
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
    w.outcome
}

#[test]
fn level1_is_winnable_for_many_seeds() {
    for seed in 1..=20 {
        let outcome = robot_plays(seed);
        assert!(
            matches!(outcome, Outcome::Cleared { .. }),
            "seed {seed}: {outcome:?}"
        );
    }
}

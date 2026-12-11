//! 安全評分：每一關照安全提示玩的全知機器人都拿得到滿分，粗心玩法會扣分。
//! 對 `level_count()` 裡的每一關都跑，不寫死關卡數。

#[path = "support/robots.rs"]
mod robots;

use robots::{forward_only, limit_for, policy_for, run_robot_scored};
use stay_alive_core::geom::V2;
use stay_alive_core::level::{LEVEL1_RON, level_count, load_level, load_level_at};
use stay_alive_core::score::{Score, in_road};
use stay_alive_core::sim::Outcome;

/// 每關跑幾個 seed。
const SEEDS: std::ops::RangeInclusive<u64> = 1..=40;

#[test]
fn omniscient_robot_scores_full_marks_on_every_level() {
    let mut failures = Vec::new();
    for i in 0..level_count() {
        let lv = load_level_at(i).expect("內嵌的關卡應該能載入");
        let mut cleared = 0;
        let mut imperfect = Vec::new();
        for seed in SEEDS {
            let mut policy = policy_for(&lv);
            let (outcome, score) = run_robot_scored(&lv, seed, &mut *policy, limit_for(&lv));
            if matches!(outcome, Outcome::Cleared { .. }) {
                cleared += 1;
                if !score.is_perfect() {
                    imperfect.push((seed, score));
                }
            }
        }
        eprintln!("{}：過關 {cleared}，沒拿滿分 {imperfect:?}", lv.id);
        assert!(cleared > 0, "{}：全知機器人一局都沒過", lv.id);
        if !imperfect.is_empty() {
            failures.push((lv.id, imperfect));
        }
    }
    assert!(
        failures.is_empty(),
        "全知機器人過關卻沒拿滿分：{failures:?}"
    );
}

/// 第 1 關開局是行人紅燈：不看號誌直直走，每局都扣「等綠燈」的分，不論死活。
#[test]
fn walking_on_red_loses_points() {
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    for seed in SEEDS {
        let mut policy = forward_only();
        let (_, score) = run_robot_scored(&lv, seed, &mut *policy, 60.0);
        assert!(score.red_light >= 1, "seed {seed}：{score:?}");
        assert!(score.points() < Score::MAX_POINTS, "seed {seed}：{score:?}");
    }
}

/// 第 9 關：退進空出來的停車格（y 14–18.8）閃倒車的車，是照設計能走的地方，不算走進車道。
#[test]
fn level9_empty_parking_bay_is_not_road() {
    let lv = (0..level_count())
        .map(|i| load_level_at(i).unwrap())
        .find(|lv| lv.id == "09-reversing")
        .expect("要有第 9 關");
    for p in [
        V2::new(10.0, 16.5),
        V2::new(28.2, 18.3),
        V2::new(20.0, 12.4),
    ] {
        assert!(
            !in_road(p, &lv.sidewalks, &lv.crosswalks, &lv.shoulders),
            "{p:?} 不該算車道"
        );
    }
    assert!(
        in_road(
            V2::new(20.0, 9.0),
            &lv.sidewalks,
            &lv.crosswalks,
            &lv.shoulders
        ),
        "車道中央仍算車道"
    );
}

/// 第 1 關：綠燈時只把腳尖踩上斑馬線（x 13.2），原地等到紅燈才走完全程：等於紅燈過馬路，
/// 每局都扣等綠燈的分；被撞的話判闖紅燈，不是綠燈秒數過短。
#[test]
fn toe_on_crosswalk_waiting_for_red_loses_points() {
    use stay_alive_core::death::DeathKind;
    use stay_alive_core::geom::angle_diff;
    use stay_alive_core::pedestrian::PedInput;
    use stay_alive_core::signal::PedLight;
    use stay_alive_core::sim::World;
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    for seed in 1..=10 {
        let (mut stepped, mut saw_green, mut go) = (false, false, false);
        let mut policy = move |w: &World| {
            let light = w.ped_light();
            saw_green |= light == PedLight::Green;
            let target = if !stepped {
                V2::new(13.2, w.level().start.y)
            } else {
                w.level().goal.center()
            };
            if !stepped && (target - w.ped.pos).len() < 0.05 {
                stepped = true;
            }
            go |= stepped && light == PedLight::Red;
            let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
            let walk = (saw_green && !stepped) || go;
            PedInput {
                turn,
                forward: if walk && turn.abs() < 0.05 { 1.0 } else { 0.0 },
                ..PedInput::default()
            }
        };
        let (outcome, score) = run_robot_scored(&lv, seed, &mut policy, 180.0);
        assert!(score.red_light >= 1, "seed {seed}：{score:?}，{outcome:?}");
        if let Outcome::Dead { kind, .. } = outcome {
            assert_eq!(kind, DeathKind::Jaywalk, "seed {seed}");
        }
    }
}

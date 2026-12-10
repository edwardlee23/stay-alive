#[path = "support/robots.rs"]
mod robots;

use robots::{Omniscient, forward_only, run_robot, tally, walk_on_green};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::segment_hits_rect;
use stay_alive_core::level::{LEVEL1_RON, load_level};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{Outcome, World};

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

/// 全知機器人（見 robots::Omniscient）玩一局第 1 關。
fn robot_plays(seed: u64) -> Run {
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    let mut bot = Omniscient::new(&lv, WARMUP);
    let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), WARMUP + LIMIT);
    Run {
        outcome,
        waited: bot.waited,
        saw_moving_car: bot.saw_moving_car,
    }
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
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    let t = tally(&lv, 0..200, forward_only, 60.0);
    let (right_turn, jaywalk) = (
        t.dead(DeathKind::RightTurnNoYield),
        t.dead(DeathKind::Jaywalk),
    );
    let other = t.dead_other(&[DeathKind::RightTurnNoYield, DeathKind::Jaywalk]);
    eprintln!(
        "只按前進 200 局：過關 {}、右轉車撞死 {right_turn}、闖紅燈撞死 {jaywalk}、其他死因 {other}",
        t.cleared
    );
    assert_eq!(other, 0, "主幹道撞死應該是 Jaywalk，不該有其他死因");
    assert!(
        jaywalk > 0,
        "只按前進 200 局沒有任何一局闖紅燈被撞死（右轉車撞死 {right_turn}）"
    );
    assert!(t.cleared < 200, "只按前進 200 局全部過關，開局沒有車流威脅");
}

/// 回歸：第 1 關的核心情境是「等到綠燈就走」。機器人在行人燈轉綠前不動，轉綠後立刻只按前進；
/// 綠燈一亮，停止線排隊的右轉車同時起步轉進斑馬線，應該有局被不禮讓的右轉車撞死。
#[test]
fn walking_on_green_meets_right_turn_cars() {
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    let t = tally(&lv, 0..200, walk_on_green, 90.0);
    let right_turn = t.dead(DeathKind::RightTurnNoYield);
    let other = t.dead_other(&[DeathKind::RightTurnNoYield]);
    eprintln!(
        "綠燈才走 200 局：過關 {}、右轉車撞死 {right_turn}、其他死因 {other}",
        t.cleared
    );
    assert!(right_turn > 0, "綠燈才走 200 局沒有任何一局被右轉車撞死");
}

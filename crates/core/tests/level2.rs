#[path = "support/robots.rs"]
mod robots;

use robots::{
    Omniscient, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, forward_only, run_robot,
    tally, walk_on_green,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::segment_hits_rect;
use stay_alive_core::level::{LEVEL2_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{Outcome, World};

/// 關卡暖機（45 秒）之後再空跑到 t = 60，下一個行人綠燈開始時機器人才開始判斷。
const WARMUP: f32 = 15.0;
/// 暖機後的過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level2() -> LevelDef {
    load_level(LEVEL2_RON).expect("第 2 關應該能載入")
}

#[test]
fn level2_matches_include_str_path() {
    let text = include_str!("../../../assets/levels/02-left-turn.ron");
    assert!(load_level(text).is_ok());
}

#[test]
fn left_turn_route_crosses_crosswalk() {
    let lv = level2();
    let cw = lv.crosswalks[0];
    let hit = lv.spawners.iter().any(|sp| {
        sp.death == DeathKind::LeftTurnNoYield
            && sp
                .route
                .windows(2)
                .any(|w| segment_hits_rect(w[0], w[1], &cw))
    });
    assert!(hit, "至少一個左轉車路線要穿過斑馬線");
}

#[test]
fn level2_starts_on_red_with_traffic() {
    let w = World::new(level2(), Profile::ADULT);
    assert_eq!(w.ped_light(), PedLight::Red, "開局應該是行人紅燈");
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
}

#[test]
fn level2_is_winnable_for_many_seeds() {
    let lv = level2();
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = Omniscient::new(&lv, WARMUP);
            (
                seed,
                run_robot(&lv, seed, &mut |w| bot.input(w), WARMUP + LIMIT),
            )
        })
        .collect();
    assert_robot_clears("第 2 關全知機器人", &outcomes);
}

/// 第 2 關的核心情境：綠燈一亮就走，對向停等的左轉車也同時起步切過斑馬線。
#[test]
fn walking_on_green_meets_left_turn_cars() {
    let t = tally(&level2(), 0..200, walk_on_green, 90.0);
    let left = t.dead(DeathKind::LeftTurnNoYield);
    let right = t.dead(DeathKind::RightTurnNoYield);
    eprintln!(
        "綠燈才走 200 局：過關 {}、左轉車撞死 {left}、右轉車撞死 {right}、闖紅燈撞死 {}、其他 {}",
        t.cleared,
        t.dead(DeathKind::Jaywalk),
        t.dead_other(&[
            DeathKind::LeftTurnNoYield,
            DeathKind::RightTurnNoYield,
            DeathKind::Jaywalk,
        ])
    );
    assert!(left >= 20, "綠燈才走 200 局只有 {left} 局被左轉車撞死");
    assert!(
        left > right,
        "第 2 關的主要死因應該是左轉車：左轉 {left}、右轉 {right}"
    );
    assert_death_rate("第 2 關綠燈才走", &t, 0.3, 0.6);
}

#[test]
fn forward_only_does_not_always_clear() {
    let t = tally(&level2(), 0..200, forward_only, 60.0);
    eprintln!(
        "只按前進 200 局：過關 {}、死亡 {}（{:?}）",
        t.cleared,
        t.total_deaths(),
        t.deaths
    );
    assert!(t.total_deaths() > 0, "只按前進 200 局全部過關");
}

#[path = "support/robots.rs"]
mod robots;

use robots::{
    Gapper, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, forward_only, run_robot, steps,
    tally,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::level::{LEVEL5_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{Outcome, World};

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level5() -> LevelDef {
    load_level(LEVEL5_RON).expect("第 5 關應該能載入")
}

#[test]
fn level5_matches_include_str_path() {
    let text = include_str!("../../../assets/levels/05-no-signal.ron");
    assert!(load_level(text).is_ok());
}

#[test]
fn level5_has_traffic_from_the_start() {
    let w = World::new(level5(), Profile::ADULT);
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
}

#[test]
fn level5_is_winnable_for_many_seeds() {
    let lv = level5();
    let mut waited_total = 0.0;
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = Gapper::new(&lv);
            let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), LIMIT);
            waited_total += bot.waited;
            (seed, outcome)
        })
        .collect();
    assert_robot_clears("第 5 關全知機器人", &outcomes);
    // 避免空轉：機器人真的要等過車（沒有號誌，等空檔就是這關的玩法）。
    assert!(
        waited_total > 1.0,
        "機器人加起來只等了 {waited_total} 秒，沒遇到車流"
    );
}

/// 開局就直走、不看車：沒有號誌也沒人讓，應該常常被撞。
#[test]
fn walking_without_looking_dies() {
    let t = tally(&level5(), 0..200, forward_only, 60.0);
    let n = t.dead(DeathKind::NoPedSignal);
    eprintln!(
        "開局直走 200 局：過關 {}、沒有號誌撞死 {n}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::NoPedSignal])
    );
    assert!(n >= 40, "開局直走 200 局只有 {n} 局被撞死");
    assert_death_rate("第 5 關開局直走", &t, 0.3, 0.6);
}

#[test]
fn hud_has_no_ped_light() {
    let mut w = World::new(level5(), Profile::ADULT);
    for _ in 0..steps(120.0) {
        assert_eq!(w.ped_light(), PedLight::Off, "t = {}", w.time);
        assert_eq!(w.ped_remaining(), None, "t = {}", w.time);
        w.step(&PedInput::default());
    }
}

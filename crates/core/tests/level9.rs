#[path = "support/robots.rs"]
mod robots;

use robots::{
    ROBOT_SEEDS, ReverseDodger, assert_death_rate, assert_robot_clears, forward_only, run_robot,
    tally,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Rect, V2, obb_hits_rect};
use stay_alive_core::level::{LEVEL9_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::sim::{DT, Outcome, World};
use stay_alive_core::vehicle::Phase;

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level9() -> LevelDef {
    load_level(LEVEL9_RON).expect("第 9 關應該能載入")
}

#[test]
fn level9_basics() {
    let lv = level9();
    assert_eq!(lv.title, "第 9 關：倒車出停車格");
    assert!(lv.spawners.len() >= 6, "要有一排停車格");
    for sp in &lv.spawners {
        assert!(sp.reverse.is_some(), "每一格都會倒車");
        assert_eq!(sp.death, DeathKind::Reversing);
    }
    let w = World::new(lv.clone(), Profile::ADULT);
    assert_eq!(w.vehicles.len(), lv.spawners.len(), "開局每一格停著一台車");
    assert!(
        w.vehicles
            .iter()
            .all(|v| matches!(v.phase, Phase::Parked { .. }))
    );
}

/// 沒有行人時每一台車最後都會倒出來開走，倒車中有亮倒車燈；行人走的那條線不會被往前開的車碰到。
#[test]
fn every_car_backs_out_and_leaves() {
    let lv = level9();
    for seed in 1..=10 {
        let mut lv = lv.clone();
        lv.seed = seed;
        // 行人留在起點（西側人行道上），不擋路。
        let mut w = World::new(lv, Profile::ADULT);
        // 行人走的那條線（y = 起點，左右各一個行人半徑）。
        let r = w.ped.profile.radius;
        let walk_line = Rect {
            min: V2::new(0.0, w.ped.pos.y - r),
            max: V2::new(w.level().size.x, w.ped.pos.y + r),
        };
        let mut saw_reversing = false;
        for _ in 0..(120.0 / DT) as usize {
            w.step(&PedInput::default());
            saw_reversing |= w.vehicles.iter().any(|v| v.reversing());
            for v in w.vehicles.iter().filter(|v| v.phase == Phase::Driving) {
                assert!(
                    !obb_hits_rect(&v.obb(), &walk_line),
                    "seed {seed}：往前開的車壓到行人走的那條線 {:?}",
                    v.obb()
                );
            }
        }
        assert_eq!(w.outcome, Outcome::Running, "seed {seed}：站在起點被撞");
        assert!(saw_reversing, "seed {seed}");
        assert!(w.vehicles.is_empty(), "seed {seed}：120 秒後還有車沒開走");
    }
}

#[test]
fn level9_is_winnable_for_many_seeds() {
    let lv = level9();
    let mut waited_total = 0.0;
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = ReverseDodger::new(&lv);
            let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), LIMIT);
            waited_total += bot.waited;
            (seed, outcome)
        })
        .collect();
    assert_robot_clears("第 9 關看倒車燈的機器人", &outcomes);
    assert!(waited_total > 1.0, "機器人加起來只等了 {waited_total} 秒");
}

/// 開局直接沿停好的車後面走過去、不看倒車燈：常常被倒出來的車撞。
#[test]
fn walking_behind_cars_without_looking_dies() {
    let t = tally(&level9(), 0..200, forward_only, 60.0);
    let n = t.dead(DeathKind::Reversing);
    eprintln!(
        "開局直走 200 局：過關 {}、倒車撞死 {n}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::Reversing])
    );
    assert!(n >= 40, "開局直走 200 局只有 {n} 局被倒車撞死");
    assert_death_rate("第 9 關開局直走", &t, 0.3, 0.6);
}

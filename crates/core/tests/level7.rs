#[path = "support/robots.rs"]
mod robots;

use robots::{
    Peeker, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, forward_only, peek_point,
    run_robot, tally,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::level::{LEVEL7_RON, LevelDef, PropKind, load_level};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::sim::{Outcome, World};

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level7() -> LevelDef {
    load_level(LEVEL7_RON).expect("第 7 關應該能載入")
}

#[test]
fn level7_basics() {
    let lv = level7();
    assert_eq!(lv.title, "第 7 關：違停擋視線");
    assert!(!lv.signal.ped_signal, "斑馬線沒有號誌");
    let van = lv
        .props
        .iter()
        .find(|p| p.kind == PropKind::ParkedVan)
        .expect("要有違停廂型車")
        .rect;
    let cw = lv.crosswalks[0];
    // 停在斑馬線南側不遠、正好擋住斑馬線旁的視線，車道上、不在人行道（畫面在它靠著的路緣畫紅線）。
    assert!(
        van.max.y < cw.min.y && cw.min.y - van.max.y < 10.0,
        "{van:?}"
    );
    assert!(lv.sight_blocked().contains(&van));
    assert_eq!(lv.driver_view_blocked(), vec![van]);
    // 北上（被擋住的那一側）的車撞到人算違停擋視線。
    assert!(
        lv.spawners
            .iter()
            .any(|sp| sp.death == DeathKind::ParkedBlocksView)
    );
    // 探頭點在斑馬線上、不壓到北上機車。
    let peek = peek_point(&lv);
    assert!(cw.contains(peek));
    let r = Profile::ADULT.radius;
    for sp in lv
        .spawners
        .iter()
        .filter(|sp| sp.death == DeathKind::ParkedBlocksView)
    {
        let half = sp.kind.half_extents().y;
        assert!(
            sp.route[0].x + half < peek.x - r,
            "探頭點會被北上車擦到：{:?}",
            sp.route[0]
        );
    }
}

#[test]
fn level7_has_traffic_from_the_start() {
    let w = World::new(level7(), Profile::ADULT);
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
}

#[test]
fn level7_is_winnable_for_many_seeds() {
    let lv = level7();
    let mut waited_total = 0.0;
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = Peeker::new(&lv);
            let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), LIMIT);
            waited_total += bot.waited;
            (seed, outcome)
        })
        .collect();
    assert_robot_clears("第 7 關全知機器人", &outcomes);
    assert!(
        waited_total > 1.0,
        "機器人加起來只等了 {waited_total} 秒，沒遇到車流"
    );
}

/// 開局就從廂型車旁直走過去、不探頭看：常常被北上的車撞。
#[test]
fn walking_out_from_behind_van_dies() {
    let t = tally(&level7(), 0..200, forward_only, 60.0);
    let n = t.dead(DeathKind::ParkedBlocksView);
    eprintln!(
        "開局直走 200 局：過關 {}、違停擋視線撞死 {n}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::ParkedBlocksView])
    );
    assert!(n >= 30, "開局直走 200 局只有 {n} 局被北上車撞死");
    assert_death_rate("第 7 關開局直走", &t, 0.3, 0.6);
}

/// 拿掉廂型車：北上的車看得到行人、會讓，直走死得比較少。
#[test]
fn van_makes_it_deadlier() {
    let with_van = tally(&level7(), 0..200, forward_only, 60.0);
    let mut lv = level7();
    lv.props.clear();
    let without = tally(&lv, 0..200, forward_only, 60.0);
    eprintln!(
        "開局直走 200 局：有違停 {} 局死、沒違停 {} 局死",
        with_van.total_deaths(),
        without.total_deaths()
    );
    assert!(
        with_van.dead(DeathKind::ParkedBlocksView) > without.dead(DeathKind::ParkedBlocksView),
        "違停沒讓北上車更容易撞到人"
    );
}

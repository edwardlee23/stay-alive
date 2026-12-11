#[path = "support/robots.rs"]
mod robots;

use robots::{EdgeWalker, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, run_robot, tally};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Rect, V2};
use stay_alive_core::level::{LEVEL8_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::sim::{Outcome, World};

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level8() -> LevelDef {
    load_level(LEVEL8_RON).expect("第 8 關應該能載入")
}

/// 包含 p 的人行道。
fn sidewalk_at(lv: &LevelDef, p: V2) -> Option<Rect> {
    lv.sidewalks.iter().copied().find(|s| s.contains(p))
}

#[test]
fn level8_basics() {
    let lv = level8();
    assert_eq!(lv.title, "第 8 關：路口無人行道");
    let start = sidewalk_at(&lv, lv.start).expect("起點在人行道上");
    // 起點那段人行道往北接不到下一段：中間是蓋到路邊的建築。
    let next = lv
        .sidewalks
        .iter()
        .find(|s| s.min.x == start.min.x && s.min.y > start.max.y)
        .expect("北邊要有接上的人行道");
    assert!(next.min.y - start.max.y >= 10.0, "人行道中斷至少 10 公尺");
    let gap = V2::new(start.center().x, (start.max.y + next.min.y) / 2.0);
    assert!(lv.blocked.iter().any(|b| b.contains(gap)), "中斷處是建築");
    // 路邊機車撞人算無人行道。
    let edge = lv
        .spawners
        .iter()
        .find(|sp| sp.death == DeathKind::NoSidewalk)
        .expect("要有路邊機車");
    // 貼著建築走（行人中心離牆一個身體半徑）也會被路邊機車擦到。
    let r = Profile::ADULT.radius;
    assert!(edge.route[0].x + edge.kind.half_extents().y > start.min.x - 2.0 * r);
    // 停止線排隊排不到中斷處：停止線離接上的人行道至少 16 公尺。
    let stop_y = stay_alive_core::vehicle::point_at(&edge.route, edge.stop_line)
        .0
        .y;
    assert!(stop_y - next.min.y >= 16.0, "停止線 y = {stop_y}");
}

#[test]
fn level8_is_winnable_for_many_seeds() {
    let lv = level8();
    let mut waited_total = 0.0;
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = EdgeWalker::new(&lv, true);
            let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), LIMIT);
            waited_total += bot.waited;
            (seed, outcome)
        })
        .collect();
    assert_robot_clears("第 8 關回頭看路邊的機器人", &outcomes);
    assert!(waited_total > 1.0, "機器人加起來只等了 {waited_total} 秒");
}

/// 不回頭看就沿路邊走（斑馬線還是等綠燈）：常常被路邊機車擦撞。
#[test]
fn walking_edge_without_looking_dies() {
    let lv = level8();
    let t = tally(
        &lv,
        0..200,
        || {
            let mut bot = EdgeWalker::new(&lv, false);
            Box::new(move |w: &World| bot.input(w))
        },
        120.0,
    );
    let n = t.dead(DeathKind::NoSidewalk);
    eprintln!(
        "不看後方沿路邊走 200 局：過關 {}、無人行道撞死 {n}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::NoSidewalk])
    );
    assert!(n >= 40, "200 局只有 {n} 局被路邊機車撞死");
    assert_death_rate("第 8 關不看後方", &t, 0.3, 0.6);
}

/// 站在起點那段人行道上不動：安全（危險只在中斷處的路邊）。
#[test]
fn standing_on_sidewalk_is_safe() {
    let lv = level8();
    for seed in 0..30 {
        let mut lv = lv.clone();
        lv.seed = seed;
        let mut w = World::new(lv, Profile::ADULT);
        for _ in 0..(120.0 / stay_alive_core::sim::DT) as usize {
            w.step(&Default::default());
        }
        assert_eq!(w.outcome, Outcome::Running, "seed {seed}");
    }
}

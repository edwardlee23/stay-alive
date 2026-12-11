#[path = "support/robots.rs"]
mod robots;

use robots::{
    Gapper, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, forward_only, run_robot, tally,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::V2;
use stay_alive_core::level::{LEVEL10_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::sim::{Outcome, World};
use stay_alive_core::vision::under_street_light;

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level10() -> LevelDef {
    load_level(LEVEL10_RON).expect("第 10 關應該能載入")
}

#[test]
fn level10_basics() {
    let lv = level10();
    assert_eq!(lv.title, "第 10 關：夜間無照明");
    assert!(!lv.signal.ped_signal, "斑馬線沒有號誌");
    let night = lv.night.as_ref().expect("第 10 關是夜間");
    let lights = &night.lights;
    assert!(lights.iter().any(|l| l.broken), "要有一盞壞掉的路燈");
    // 整條斑馬線與起點都是暗的：路燈壞了。
    let cw = lv.crosswalks[0];
    let y = lv.start.y;
    let mut x = cw.min.x - 1.5;
    while x <= cw.max.x + 1.0 {
        assert!(!under_street_light(V2::new(x, y), lights), "x = {x} 應該暗");
        x += 0.5;
    }
    assert!(!under_street_light(lv.start, lights));
    // 遠處還有亮著的路燈（只是氣氛）。
    assert!(lights.iter().filter(|l| !l.broken).count() >= 2);
    for sp in &lv.spawners {
        assert_eq!(sp.death, DeathKind::Unlit, "{:?}", sp.route);
    }
}

/// 機器人只算看得到的車：臉朝東（開局方向）時看不到從北邊開來的南下車，算成有空檔；
/// 轉頭朝東北看才看得到，空檔就沒了。
#[test]
fn robot_counts_only_cars_in_view() {
    let mut w = World::new(level10(), Profile::ADULT);
    let cw = w.level().crosswalks[0];
    let approaching = |w: &World| {
        w.vehicles.iter().any(|v| {
            let south = v.route[v.route.len() - 1].y < v.route[0].y;
            let front = v.obb().center.y;
            south && v.speed > 0.5 && front > cw.max.y + 15.0 && front < cw.max.y + 50.0
        })
    };
    let mut steps = 0;
    while !approaching(&w) {
        w.step(&stay_alive_core::pedestrian::PedInput::default());
        steps += 1;
        assert!(steps < 60 * 120, "等不到從北邊開來的南下車");
    }
    w.ped.yaw = 0.0;
    assert!(Gapper::clear_seen(&w, -1.0), "臉朝東看不到北邊的車");
    w.ped.yaw = Gapper::LOOK_SOUTHBOUND;
    assert!(!Gapper::clear_seen(&w, -1.0), "轉頭朝東北就看得到");
}

#[test]
fn level10_has_traffic_from_the_start() {
    let w = World::new(level10(), Profile::ADULT);
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
}

/// 照安全提示玩：只看看得到的車燈，先等南下空檔走到路中線，再等北上空檔走完；停下來讓的車也算數（駕駛看過你會記得）。
#[test]
fn level10_is_winnable_for_many_seeds() {
    let lv = level10();
    let mut waited_total = 0.0;
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = Gapper::looking(&lv);
            let outcome = run_robot(&lv, seed, &mut |w| bot.input(w), LIMIT);
            waited_total += bot.waited;
            (seed, outcome)
        })
        .collect();
    assert_robot_clears("第 10 關全知機器人", &outcomes);
    assert!(
        waited_total > 1.0,
        "機器人加起來只等了 {waited_total} 秒，沒遇到車流"
    );
}

/// 開局就直走、不看車：走進暗處的車道，駕駛的車燈照到時已經停不住。
#[test]
fn walking_into_the_dark_dies() {
    let t = tally(&level10(), 0..200, forward_only, 60.0);
    let n = t.dead(DeathKind::Unlit);
    eprintln!(
        "開局直走 200 局：過關 {}、夜間無照明撞死 {n}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::Unlit])
    );
    assert!(n >= 30, "開局直走 200 局只有 {n} 局在暗處被撞死");
    assert_death_rate("第 10 關開局直走", &t, 0.3, 0.6);
}

/// 同一個路口改成白天：駕駛看得到人、多半會讓，直走死得比較少。
#[test]
fn darkness_makes_it_deadlier() {
    let night = tally(&level10(), 0..200, forward_only, 60.0);
    let mut lv = level10();
    lv.night = None;
    let day = tally(&lv, 0..200, forward_only, 60.0);
    eprintln!(
        "開局直走 200 局：夜間 {} 局死、白天 {} 局死",
        night.total_deaths(),
        day.total_deaths()
    );
    assert!(
        night.total_deaths() as f32 >= day.total_deaths() as f32 * 1.5,
        "夜晚沒讓同一個路口明顯更危險"
    );
}

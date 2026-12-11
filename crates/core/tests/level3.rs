#[path = "support/robots.rs"]
mod robots;

use robots::{
    Policy, ROBOT_SEEDS, assert_death_rate, assert_robot_clears, detours, run_robot, tally, walker,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Rect, V2};
use stay_alive_core::level::{LEVEL3_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::sim::{Outcome, World};
use std::collections::VecDeque;

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;
/// 行人半徑（公尺）。
const R: f32 = Profile::ADULT.radius;

fn level3() -> LevelDef {
    load_level(LEVEL3_RON).expect("第 3 關應該能載入")
}

#[test]
fn level3_matches_include_str_path() {
    let text = include_str!("../../../assets/levels/03-arcade.ron");
    assert!(load_level(text).is_ok());
}

#[test]
fn level3_has_traffic_from_the_start() {
    let w = World::new(level3(), Profile::ADULT);
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
}

#[test]
fn arcade_has_road_detours() {
    let n = detours(&level3()).iter().filter(|d| d.road).count();
    assert!(
        (2..=3).contains(&n),
        "騎樓應該有 2–3 段完全堵死，實際 {n} 段"
    );
}

/// 全知機器人：沿騎樓走，遇到堵死處先停在路緣邊，等後方 35 公尺內沒車再出去繞，繞完回騎樓。
#[test]
fn level3_is_winnable_for_many_seeds() {
    let lv = level3();
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| (seed, run_robot(&lv, seed, &mut walker(&lv, true), LIMIT)))
        .collect();
    assert_robot_clears("第 3 關全知機器人", &outcomes);
}

/// 沿騎樓中線往北、遇障礙就往外繞，從不回頭看後方：常常被擦撞。
#[test]
fn stepping_out_without_looking_dies() {
    let lv = level3();
    let make = || -> Policy { Box::new(walker(&lv, false)) };
    let t = tally(&lv, 0..200, make, LIMIT);
    let n = t.dead(DeathKind::ArcadeBlocked);
    eprintln!(
        "不看後方 200 局：過關 {}、騎樓被佔撞死 {n}、其他 {}",
        t.cleared,
        t.dead_other(&[DeathKind::ArcadeBlocked])
    );
    assert!(n >= 40, "不看後方 200 局只有 {n} 局被撞死");
    assert_death_rate("第 3 關不看後方", &t, 0.3, 0.6);
}

/// 只在人行道上、身體（半徑 R 的圓）不碰任何 walk_blocked，0.5 公尺格點能不能從起點走到終點。
fn sidewalk_path_exists(lv: &LevelDef, blocked: &[Rect]) -> bool {
    const CELL: f32 = 0.5;
    let (nx, ny) = ((lv.size.x / CELL) as i32 + 1, (lv.size.y / CELL) as i32 + 1);
    let at = |i: i32, j: i32| V2::new(i as f32 * CELL, j as f32 * CELL);
    let free = |p: V2| {
        lv.sidewalks.iter().any(|s| s.contains(p))
            && blocked.iter().all(|b| {
                let n = V2::new(p.x.clamp(b.min.x, b.max.x), p.y.clamp(b.min.y, b.max.y));
                (p - n).len() >= R
            })
    };
    let start = (
        (lv.start.x / CELL).round() as i32,
        (lv.start.y / CELL).round() as i32,
    );
    assert!(free(at(start.0, start.1)), "起點的格點應該可以站");
    let mut seen = vec![false; (nx * ny) as usize];
    let mut queue = VecDeque::from([start]);
    seen[(start.1 * nx + start.0) as usize] = true;
    while let Some((i, j)) = queue.pop_front() {
        if lv.goal.contains(at(i, j)) {
            return true;
        }
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= nx || b >= ny {
                continue;
            }
            let k = (b * nx + a) as usize;
            if !seen[k] && free(at(a, b)) {
                seen[k] = true;
                queue.push_back((a, b));
            }
        }
    }
    false
}

#[test]
fn arcade_is_actually_blocked() {
    let lv = level3();
    assert!(
        sidewalk_path_exists(&lv, &lv.blocked),
        "沒有道具時騎樓應該走得通（檢查方法本身沒問題）"
    );
    assert!(
        !sidewalk_path_exists(&lv, &lv.walk_blocked()),
        "騎樓不應該有一路只走人行道、不碰道具就到終點的路"
    );
}

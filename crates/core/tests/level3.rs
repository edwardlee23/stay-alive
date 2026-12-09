#[path = "support/robots.rs"]
mod robots;

use robots::{Policy, run_robot, tally};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Rect, V2, angle_diff};
use stay_alive_core::level::{LEVEL3_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::sim::{DT, Outcome, World};
use stay_alive_core::vehicle::point_at;
use std::collections::VecDeque;
use std::f32::consts::FRAC_PI_2;

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;
/// 全知機器人出去繞之前，後方多遠內不能有車（公尺）。
const BEHIND: f32 = 25.0;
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

/// 起點所在的人行道（騎樓）。
fn arcade(lv: &LevelDef) -> Rect {
    *lv.sidewalks
        .iter()
        .find(|s| s.contains(lv.start))
        .expect("起點應該在人行道上")
}

/// 一段要繞的障礙：沿 y 的範圍 [y0, y1]，繞行時行人中心的 x。
#[derive(Clone, Copy, Debug)]
struct Detour {
    y0: f32,
    y1: f32,
    x: f32,
    /// 繞行要走到騎樓外（車道上）。
    road: bool,
}

/// 沿騎樓中線（起點的 x）往北會撞到的道具，前後相距不到一個身寬的併成一段，
/// 每段從最靠路緣的道具外側再留 0.05 公尺繞過去。
fn detours(lv: &LevelDef) -> Vec<Detour> {
    let a = arcade(lv);
    let cx = lv.start.x;
    let mut hits: Vec<Rect> = lv
        .props
        .iter()
        .map(|p| p.rect)
        .filter(|r| a.contains(r.center()) && r.min.x < cx + R && r.max.x > cx - R)
        .collect();
    hits.sort_by(|p, q| p.min.y.total_cmp(&q.min.y));
    let mut out: Vec<Detour> = Vec::new();
    for h in hits {
        let x = h.min.x - R - 0.05;
        match out.last_mut() {
            Some(d) if h.min.y < d.y1 + 2.0 * R => {
                d.y1 = d.y1.max(h.max.y);
                d.x = d.x.min(x);
            }
            _ => out.push(Detour {
                y0: h.min.y,
                y1: h.max.y,
                x,
                road: false,
            }),
        }
    }
    for d in &mut out {
        // 繞行時連同 y 範圍內所有道具（不只擋到中線的）都要避開。
        for p in &lv.props {
            let r = p.rect;
            if a.contains(r.center()) && r.min.y < d.y1 + R && r.max.y > d.y0 - R {
                d.x = d.x.min(r.min.x - R - 0.05);
            }
        }
        d.road = d.x - R < a.min.x;
    }
    out
}

/// 一個路徑點：走到 pos；wait 為 true 時，全知機器人在這裡等後方沒車再走下一段。
#[derive(Clone, Copy, Debug)]
struct Waypoint {
    pos: V2,
    wait: Option<Detour>,
}

/// 沿騎樓中線往北，遇到障礙就往路緣外側繞，繞過就回中線，最後走到終點中心。
/// 要繞到車道上的那幾段，先在騎樓路緣邊（車道外）停一個等待點。
fn route(lv: &LevelDef) -> Vec<Waypoint> {
    let a = arcade(lv);
    let cx = lv.start.x;
    let edge = a.min.x + R + 0.05;
    let wp = |x: f32, y: f32| Waypoint {
        pos: V2::new(x, y),
        wait: None,
    };
    let mut out = Vec::new();
    for d in detours(lv) {
        let before = d.y0 - R - 0.05;
        let after = d.y1 + R + 0.05;
        out.push(wp(cx, before - 0.6));
        if d.road {
            out.push(Waypoint {
                pos: V2::new(edge, before),
                wait: Some(d),
            });
        }
        out.push(wp(d.x, before));
        out.push(wp(d.x, after));
        if d.road {
            out.push(wp(edge, after));
        }
        out.push(wp(cx, after + 0.6));
    }
    out.push(wp(cx, lv.goal.center().y));
    out
}

/// 臉一直朝北，用前進與平移走向 target；快到時放慢，不會衝過頭。
fn walk_to(w: &World, target: V2) -> PedInput {
    let d = target - w.ped.pos;
    let len = d.len();
    let step = w.ped.profile.walk_speed * DT;
    let k = if len > step { 1.0 / len } else { 1.0 / step };
    PedInput {
        turn: angle_diff(FRAC_PI_2, w.ped.yaw),
        forward: d.y * k,
        strafe: d.x * k,
    }
}

/// 繞行段 d 的車道上，後方 BEHIND 公尺內或旁邊有沒有北上的車。
/// 只看車身橫向會碰到繞行路線的車；車尾已經過了繞行段終點的不算。
fn lane_clear(w: &World, d: &Detour) -> bool {
    let a = arcade(w.level());
    let (lo, hi) = (d.x - R, a.min.x);
    !w.vehicles.iter().any(|v| {
        let north = v.route[v.route.len() - 1].y > v.route[0].y;
        let (c, _) = v.pose();
        let half = v.kind.half_extents().y;
        if !north || c.x + half < lo || c.x - half > hi {
            return false;
        }
        let front = point_at(&v.route, v.s).0.y;
        let back = point_at(&v.route, v.back_s()).0.y;
        front > w.ped.pos.y - BEHIND && back < d.y1 + 2.0 * R
    })
}

/// 沿路徑點走的機器人；look 為 true 時在等待點等後方沒車才出去繞。
fn walker(lv: &LevelDef, look: bool) -> impl FnMut(&World) -> PedInput + 'static {
    let points = route(lv);
    let mut next = 0;
    move |w: &World| {
        while next < points.len() && (points[next].pos - w.ped.pos).len() < 0.05 {
            if let (true, Some(d)) = (look, points[next].wait)
                && !lane_clear(w, &d)
            {
                return PedInput {
                    turn: angle_diff(FRAC_PI_2, w.ped.yaw),
                    ..PedInput::default()
                };
            }
            next += 1;
        }
        match points.get(next) {
            Some(p) => walk_to(w, p.pos),
            None => PedInput::default(),
        }
    }
}

#[test]
fn arcade_has_road_detours() {
    let n = detours(&level3()).iter().filter(|d| d.road).count();
    assert!(
        (2..=3).contains(&n),
        "騎樓應該有 2–3 段完全堵死，實際 {n} 段"
    );
}

/// 全知機器人：沿騎樓走，遇到堵死處先停在路緣邊，等後方 25 公尺內沒車再出去繞，繞完回騎樓。
#[test]
fn level3_is_winnable_for_many_seeds() {
    let lv = level3();
    let mut failed = Vec::new();
    for seed in 1..=100 {
        let mut bot = walker(&lv, true);
        let outcome = run_robot(&lv, seed, &mut bot, LIMIT);
        eprintln!("seed {seed}: {outcome:?}");
        if !matches!(outcome, Outcome::Cleared { .. }) {
            failed.push((seed, outcome));
        }
    }
    assert!(failed.is_empty(), "全知機器人沒過關：{failed:?}");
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

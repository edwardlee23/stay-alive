#[path = "support/robots.rs"]
mod robots;

use robots::{
    ROBOT_SEEDS, assert_death_rate, assert_robot_clears, forward_only, run_robot, steps, tally,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{V2, angle_diff};
use stay_alive_core::level::{LEVEL5_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{DT, Outcome, World};
use stay_alive_core::vehicle::point_at;

/// 過關時限（秒）。
const LIMIT: f32 = 180.0;
/// 判斷車道有沒有空檔時，往後看幾秒內會到斑馬線的車。
const LOOKAHEAD: f32 = 5.0;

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

/// 全知機器人：斑馬線在南北向道路上，路中線把兩個方向分開。先等南下車道有空檔
/// （沒有行駛中的車會在 LOOKAHEAD 秒內到斑馬線，也沒有車壓在斑馬線上）就走到路中線，
/// 站在中線等北上車道也有空檔，再走到終點。停著的車（為行人停下或排在停下的車後面）不算。
struct Gapper {
    /// 0：人行道上等南下空檔；1：走到中線；2：中線等北上空檔；3：走到終點。
    phase: u8,
    mid: V2,
    goal: V2,
    /// 在人行道或中線為行駛中的車等了幾秒（只算還沒走的等待階段）。
    waited: f32,
}

impl Gapper {
    fn new(lv: &LevelDef) -> Gapper {
        let cw = lv.crosswalks[0];
        Gapper {
            phase: 0,
            mid: V2::new(cw.center().x, lv.start.y),
            goal: lv.goal.center(),
            waited: 0.0,
        }
    }

    /// 往 dir（+1 北上、-1 南下）的車道有沒有空檔。
    fn clear(w: &World, dir: f32) -> bool {
        let cw = w.level().crosswalks[0];
        !w.vehicles.iter().any(|v| {
            let heading = (v.route[v.route.len() - 1] - v.route[0]).y.signum();
            if heading != dir || v.speed < 0.5 {
                return false;
            }
            let front = point_at(&v.route, v.s).0.y;
            let back = point_at(&v.route, v.back_s()).0.y;
            // 沿行進方向：車頭離斑馬線近端的距離、車尾有沒有過斑馬線遠端。
            let (near, far) = if dir > 0.0 {
                (cw.min.y - 0.5, cw.max.y + 0.5)
            } else {
                (cw.max.y + 0.5, cw.min.y - 0.5)
            };
            let gap = (near - front) * dir;
            let passed = (back - far) * dir > 0.0;
            !passed && gap < v.cruise * LOOKAHEAD
        })
    }

    fn walk_to(w: &World, target: V2) -> PedInput {
        let turn = angle_diff((target - w.ped.pos).angle(), w.ped.yaw);
        PedInput {
            turn,
            forward: if turn.abs() < 0.05 { 1.0 } else { 0.0 },
            ..PedInput::default()
        }
    }

    fn input(&mut self, w: &World) -> PedInput {
        if self.phase == 0 && Self::clear(w, -1.0) {
            self.phase = 1;
        } else if self.phase == 0 {
            self.waited += DT;
        }
        if self.phase == 1 && (self.mid - w.ped.pos).len() < 0.1 {
            self.phase = 2;
        }
        if self.phase == 2 && Self::clear(w, 1.0) {
            self.phase = 3;
        } else if self.phase == 2 {
            self.waited += DT;
        }
        match self.phase {
            1 => Self::walk_to(w, self.mid),
            3 => Self::walk_to(w, self.goal),
            _ => PedInput::default(),
        }
    }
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

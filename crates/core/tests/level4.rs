#[path = "support/robots.rs"]
mod robots;

use robots::{
    ROBOT_SEEDS, assert_death_rate, assert_robot_clears, run_robot, tally, walk_on_green,
};
use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::{Rect, V2, angle_diff};
use stay_alive_core::level::{LEVEL4_RON, LevelDef, load_level};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::{Outcome, World};

/// 關卡暖機（45 秒）之後再空跑到 t = 60，下一個行人綠燈開始時機器人才開始判斷。
const WARMUP: f32 = 15.0;
/// 暖機後的過關時限（秒）。
const LIMIT: f32 = 180.0;

fn level4() -> LevelDef {
    load_level(LEVEL4_RON).expect("第 4 關應該能載入")
}

/// 中央安全島：與兩條斑馬線都相鄰的人行道。
fn island(lv: &LevelDef) -> Rect {
    *lv.sidewalks
        .iter()
        .find(|s| lv.is_island(s))
        .expect("第 4 關應該有中央安全島")
}

#[test]
fn level4_matches_include_str_path() {
    let text = include_str!("../../../assets/levels/04-short-green.ron");
    assert!(load_level(text).is_ok());
}

#[test]
fn level4_geometry_fits_design() {
    let lv = level4();
    assert_eq!(lv.title, "第 4 關：大路口");
    assert_eq!(lv.crosswalks.len(), 2, "安全島把斑馬線分成兩段");
    let isl = island(&lv);
    // 綠燈加閃爍 L 秒：一般人（1.4 m/s）一次走不完 32 公尺，但走得到安全島（16 + 2 公尺）。
    let (g0, g1) = lv.signal.ped_green;
    let walk = (g1 - g0) * Profile::ADULT.walk_speed;
    assert!(walk < 32.0, "綠燈 {} 秒走得完全程", g1 - g0);
    assert!(walk > 16.0 + 2.0, "綠燈 {} 秒走不到安全島", g1 - g0);
    // 車輛路線不經過安全島。
    for (i, sp) in lv.spawners.iter().enumerate() {
        for p in &sp.route {
            let half = sp.kind.half_extents().y;
            assert!(
                p.x + half <= isl.min.x || p.x - half >= isl.max.x,
                "產生器 {i} 的路線壓到安全島"
            );
        }
    }
    let w = World::new(lv, Profile::ADULT);
    assert_eq!(w.ped_light(), PedLight::Red, "開局應該是行人紅燈");
    assert!(!w.vehicles.is_empty(), "開局應該已經有車流");
}

/// 安全島是斑馬線中間的行人庇護島，不是整條路的中央分隔帶：沿道路方向只比斑馬線各多出幾公尺，
/// 不碰到地圖邊緣（畫面上不會往外延伸成全長的分隔島）。
#[test]
fn island_is_refuge_not_full_median() {
    let lv = level4();
    let isl = island(&lv);
    let cw = lv.crosswalks[0];
    assert!(
        isl.min.y > 0.0 && isl.max.y < lv.size.y,
        "安全島 {isl:?} 碰到地圖邊緣"
    );
    let extra = (isl.max.y - isl.min.y) - (cw.max.y - cw.min.y);
    assert!(
        (2.0..=8.0).contains(&extra),
        "安全島比斑馬線長 {extra} 公尺"
    );
}

/// 綠燈第 0 秒起直走：一個綠燈走不完，紅燈時還在路上，常被起步的車流撞。
/// 本關的教學是結構性的，粗心玩法死亡率可以比其他關高（#9：上限 75%），但不該每局必死：
/// 最外側機車道剛好沒車排隊時，走得過去。
#[test]
fn cannot_cross_in_one_green() {
    let t = tally(&level4(), 0..200, walk_on_green, 90.0);
    let n = t.dead(DeathKind::ShortGreen);
    eprintln!(
        "綠燈起直走 200 局：過關 {}、綠燈太短撞死 {n}、其他 {}（{:?}）",
        t.cleared,
        t.dead_other(&[DeathKind::ShortGreen]),
        t.deaths
    );
    assert!(n >= 100, "綠燈起直走 200 局只有 {n} 局綠燈太短撞死");
    assert_eq!(
        t.dead_other(&[DeathKind::ShortGreen]),
        0,
        "死因都該是綠燈太短"
    );
    assert_death_rate("第 4 關綠燈起直走", &t, 0.5, 0.75);
}

/// 站在安全島中央 120 秒，兩側車流來來去去也不會被撞。
#[test]
fn refuge_island_is_safe() {
    let mut lv = level4();
    let isl = island(&lv);
    lv.start = V2::new(isl.center().x, lv.start.y);
    for seed in 0..50 {
        let outcome = run_robot(&lv, seed, &mut |_| PedInput::default(), 120.0);
        assert_eq!(outcome, Outcome::Running, "seed {seed}");
    }
}

/// 全知機器人：等綠燈一亮才出發走到安全島，在島上等到下一個綠燈亮起，再走到終點。
struct IslandHopper {
    /// 0：人行道上等綠燈；1：走到安全島；2：島上等下一個綠燈；3：走到終點。
    phase: u8,
    /// 上一步的行人燈。
    last: PedLight,
    /// 在島上看過紅燈了。
    saw_red: bool,
    island: V2,
    goal: V2,
}

impl IslandHopper {
    fn new(lv: &LevelDef) -> IslandHopper {
        IslandHopper {
            phase: 0,
            last: PedLight::Green,
            saw_red: false,
            island: V2::new(island(lv).center().x, lv.start.y),
            goal: lv.goal.center(),
        }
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
        let light = w.ped_light();
        let turned_green = light == PedLight::Green && self.last == PedLight::Red;
        self.last = light;
        if self.phase == 0 && turned_green {
            self.phase = 1;
        }
        if self.phase == 1 && (self.island - w.ped.pos).len() < 0.1 {
            self.phase = 2;
        }
        if self.phase == 2 {
            self.saw_red |= light == PedLight::Red;
            if self.saw_red && turned_green {
                self.phase = 3;
            }
        }
        match self.phase {
            1 => Self::walk_to(w, self.island),
            3 => Self::walk_to(w, self.goal),
            _ => PedInput::default(),
        }
    }
}

#[test]
fn level4_is_winnable_for_many_seeds() {
    let lv = level4();
    let outcomes: Vec<(u64, Outcome)> = ROBOT_SEEDS
        .map(|seed| {
            let mut bot = IslandHopper::new(&lv);
            (
                seed,
                run_robot(&lv, seed, &mut |w| bot.input(w), WARMUP + LIMIT),
            )
        })
        .collect();
    assert_robot_clears("第 4 關全知機器人", &outcomes);
}

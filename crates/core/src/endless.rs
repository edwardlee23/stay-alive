//! 無盡生存：逐日難度與每天兩段路（去程、回程）。
//!
//! 一天＝兩段路：去程（家 → 便利商店）與回程（便利商店 → 家），各重用一個現有關卡的路口。
//! 難度只調車流（間隔、禮讓機率、車速），不調號誌與幾何。

use crate::level::{LevelDef, level_count, load_level_at};
use crate::pedestrian::Profile;
use crate::rng::Rng;
use crate::sim::World;
use serde::Deserialize;

/// 車流間隔倍率每天減少多少。
const INTERVAL_STEP: f32 = 0.05;
/// 車流間隔倍率的下限（封頂，第 5 天起）。計畫初稿 0.6，封頂難度下全知機器人過不了，放寬到 0.8。
pub const INTERVAL_CAP: f32 = 0.8;
/// 禮讓機率倍率每天減少多少。
const YIELD_STEP: f32 = 0.05;
/// 禮讓機率倍率的下限（封頂，第 7 天起）。計畫初稿 0.5，放寬到 0.7。
pub const YIELD_CAP: f32 = 0.7;
/// 車速倍率每天增加多少。
const SPEED_STEP: f32 = 0.02;
/// 車速倍率的上限（封頂，第 9 天起）。計畫初稿 1.2，放寬到 1.15。
pub const SPEED_CAP: f32 = 1.15;

/// 一天的難度，三個欄位都是乘在關卡原值上的倍率。劇情模式的章節檔也用它調整某一段的車流。
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Difficulty {
    /// 車流間隔倍率（越小車越密）。
    pub interval: f32,
    /// 禮讓機率倍率（越小越少車讓）。
    pub yield_chance: f32,
    /// 車速倍率（越大車越快）。
    pub speed: f32,
}

/// 第 day 天（1 起算；0 視同 1）的難度：第 1 天三個倍率都是 1，之後逐日變難到封頂。
pub fn difficulty(day: u32) -> Difficulty {
    let d = day.max(1).saturating_sub(1) as f32;
    Difficulty {
        interval: (1.0 - INTERVAL_STEP * d).max(INTERVAL_CAP),
        yield_chance: (1.0 - YIELD_STEP * d).max(YIELD_CAP),
        speed: (1.0 + SPEED_STEP * d).min(SPEED_CAP),
    }
}

/// 把難度套到關卡：每個產生器的間隔、禮讓機率、車速乘上倍率；號誌、幾何與暖機不動。
pub fn apply(level: &mut LevelDef, d: Difficulty) {
    for sp in &mut level.spawners {
        sp.interval = (sp.interval.0 * d.interval, sp.interval.1 * d.interval);
        sp.yield_chance *= d.yield_chance;
        sp.speed *= d.speed;
    }
}

/// 一天裡的哪一段路。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leg {
    /// 去程：家 → 便利商店。
    Outbound,
    /// 回程：便利商店 → 家。
    Return,
}

impl Leg {
    fn bit(self) -> u64 {
        match self {
            Leg::Outbound => 0,
            Leg::Return => 1,
        }
    }
}

/// 一輪無盡生存目前走到哪：這一輪的種子、第幾天（1 起算）、去或回。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub seed: u64,
    pub day: u32,
    pub leg: Leg,
}

/// 把這一輪的種子、天數與段混成一個 64 位元值（splitmix64 的收尾），同樣輸入永遠同樣輸出。
fn mix(seed: u64, day: u32, leg: Leg, constant: u64) -> u64 {
    let mut z = seed
        ^ (day as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (leg.bit() + 1).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ constant;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 挑關卡的混合常數（不是密碼學用途）。
const PICK_MIX: u64 = 0x5049_434B;
/// 關卡亂數種子的混合常數（不是密碼學用途）。
const WORLD_MIX: u64 = 0x0057_4F52_4C44;

impl Run {
    /// 新的一輪：第 1 天去程。
    pub fn new(seed: u64) -> Run {
        Run {
            seed,
            day: 1,
            leg: Leg::Outbound,
        }
    }

    /// 這一段用第幾關（0 起算）。由種子、天數、去或回決定，可重現；
    /// 和上一段（同一天的去程，或前一天的回程）同一關時改取下一關，
    /// 所以只要有兩關以上，相鄰兩段一定不同。
    pub fn level_index(&self) -> usize {
        let n = level_count();
        let day = self.day.max(1);
        let mut prev: Option<usize> = None;
        for d in 1..=day {
            for leg in [Leg::Outbound, Leg::Return] {
                let mut i =
                    (Rng::new(mix(self.seed, d, leg, PICK_MIX)).next_u64() % n as u64) as usize;
                if prev == Some(i) {
                    i = (i + 1) % n;
                }
                if d == day && leg == self.leg {
                    return i;
                }
                prev = Some(i);
            }
        }
        unreachable!("迴圈一定會走到目前這一段")
    }

    /// 這一段的世界：載入 level_index 那一關，亂數種子混入這一段，套上當天難度。
    pub fn world(&self) -> World {
        let mut level = load_level_at(self.level_index()).expect("內建關卡應該都能載入");
        level.seed ^= mix(self.seed, self.day, self.leg, WORLD_MIX);
        apply(&mut level, difficulty(self.day));
        World::new(level, Profile::ADULT)
    }

    /// 過完這一段：去程 → 回程；回程 → 下一天去程。
    pub fn after_clear(&mut self) {
        match self.leg {
            Leg::Outbound => self.leg = Leg::Return,
            Leg::Return => {
                self.day += 1;
                self.leg = Leg::Outbound;
            }
        }
    }

    /// 已經平安到家的天數：不論在去程或回程，都不含今天。
    pub fn days_survived(&self) -> u32 {
        self.day.saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{LEVEL1_RON, load_level, load_level_at};

    const EPS: f32 = 1e-6;

    fn close(a: Difficulty, b: Difficulty) -> bool {
        (a.interval - b.interval).abs() < EPS
            && (a.yield_chance - b.yield_chance).abs() < EPS
            && (a.speed - b.speed).abs() < EPS
    }

    #[test]
    fn day_one_is_base() {
        let base = Difficulty {
            interval: 1.0,
            yield_chance: 1.0,
            speed: 1.0,
        };
        assert_eq!(difficulty(1), base);
        assert_eq!(difficulty(0), base, "第 0 天視同第 1 天");
    }

    #[test]
    fn difficulty_monotonic_and_capped() {
        for day in 1..40 {
            let (a, b) = (difficulty(day), difficulty(day + 1));
            assert!(b.interval <= a.interval, "第 {day} 天之後間隔變長");
            assert!(b.yield_chance <= a.yield_chance, "第 {day} 天之後禮讓變多");
            assert!(b.speed >= a.speed, "第 {day} 天之後車速變慢");
        }
        assert!(
            (difficulty(5).interval - 0.8).abs() < EPS,
            "{:?}",
            difficulty(5)
        );
        assert!(
            (difficulty(7).yield_chance - 0.7).abs() < EPS,
            "{:?}",
            difficulty(7)
        );
        assert!(
            (difficulty(9).speed - 1.15).abs() < EPS,
            "{:?}",
            difficulty(9)
        );
        assert!(
            (difficulty(8).speed - 1.14).abs() < EPS,
            "封頂前照公式：{:?}",
            difficulty(8)
        );
        assert!(close(difficulty(40), difficulty(9)), "第 9 天起封頂");
    }

    #[test]
    fn apply_scales_spawners_only() {
        let base = load_level(LEVEL1_RON).unwrap();
        let mut lv = base.clone();
        apply(
            &mut lv,
            Difficulty {
                interval: 0.5,
                yield_chance: 0.5,
                speed: 2.0,
            },
        );
        assert_eq!(lv.spawners.len(), base.spawners.len());
        for (a, b) in lv.spawners.iter().zip(&base.spawners) {
            assert_eq!(a.interval, (b.interval.0 * 0.5, b.interval.1 * 0.5));
            assert_eq!(a.yield_chance, b.yield_chance * 0.5);
            assert_eq!(a.speed, b.speed * 2.0);
            assert_eq!(a.route, b.route);
            assert_eq!(a.stop_line, b.stop_line);
        }
        assert_eq!(lv.signal, base.signal, "號誌不變");
        assert_eq!(lv.goal, base.goal, "終點不變");
        assert_eq!(lv.warm_up, base.warm_up, "暖機不變");
    }

    #[test]
    fn legs_alternate_and_days_advance() {
        let mut run = Run::new(7);
        assert_eq!((run.day, run.leg), (1, Leg::Outbound));
        let mut survived = vec![run.days_survived()];
        for _ in 0..3 {
            run.after_clear();
            survived.push(run.days_survived());
        }
        assert_eq!((run.day, run.leg), (2, Leg::Return));
        assert_eq!(survived, vec![0, 0, 1, 1]);
    }

    /// 從第 1 天去程依序走到第 days 天回程，每一段的關卡索引。
    fn legs(seed: u64, days: u32) -> Vec<usize> {
        let mut run = Run::new(seed);
        let mut out = Vec::new();
        while run.day <= days {
            out.push(run.level_index());
            run.after_clear();
        }
        out
    }

    #[test]
    fn consecutive_legs_differ() {
        for seed in 1..=50 {
            let a = legs(seed, 20);
            assert_eq!(a.len(), 40);
            for w in a.windows(2) {
                assert_ne!(w[0], w[1], "seed {seed}：相鄰兩段同一關 {a:?}");
            }
            assert_eq!(a, legs(seed, 20), "seed {seed}：重跑結果不同");
        }
    }

    #[test]
    fn every_level_appears() {
        let mut seen = vec![false; level_count()];
        for seed in 1..=20 {
            for i in legs(seed, 20) {
                assert!(i < level_count());
                seen[i] = true;
            }
        }
        assert!(seen.iter().all(|&s| s), "有關卡沒出現過：{seen:?}");
    }

    #[test]
    fn world_uses_day_difficulty() {
        let run = Run {
            seed: 3,
            day: 5,
            leg: Leg::Outbound,
        };
        let base = load_level_at(run.level_index()).unwrap();
        let w = run.world();
        assert_eq!(w.level().id, base.id);
        assert_eq!(
            w.level().spawners[0].speed,
            base.spawners[0].speed * difficulty(5).speed
        );
    }
}

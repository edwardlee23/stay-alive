//! 無盡生存封頂難度的整合測試：車流封頂後，照安全提示玩的全知機器人每關仍過得去，
//! 粗心玩法也確實比第 1 天更容易死。

#[path = "support/robots.rs"]
mod robots;

use robots::{
    EdgeWalker, Policy, forward_only, limit_for, policy_for, run_robot, tally, walk_on_green,
    walker,
};
use stay_alive_core::endless::{apply, difficulty};
use stay_alive_core::level::{LevelDef, level_count, load_level_at};
use stay_alive_core::sim::Outcome;
use stay_alive_core::sim::World;

/// 封頂之後的任一天（第 9 天起三個倍率都封頂）。
const CAPPED_DAY: u32 = 40;
/// 封頂難度下全知機器人跑的 seed。
const SEEDS: std::ops::RangeInclusive<u64> = 1..=300;
/// 粗心玩法比較第 1 天與封頂難度的 seed。第 3 關兩者差得少，200 局會被亂數蓋過（107 比 104），
/// 600 局才看得出封頂比較難（316 比 349）。
const CARELESS_SEEDS: std::ops::Range<u64> = 0..600;
/// 封頂難度下至少要過關幾局（300 局的 95%，設計決定 3）。
const MIN_CLEARED: usize = 285;

/// 第 index 關套上第 day 天的難度。
fn level_on_day(index: usize, day: u32) -> LevelDef {
    let mut lv = load_level_at(index).unwrap();
    apply(&mut lv, difficulty(day));
    lv
}

#[test]
fn capped_difficulty_is_still_winnable() {
    let mut bad = Vec::new();
    for i in 0..level_count() {
        let lv = level_on_day(i, CAPPED_DAY);
        let limit = limit_for(&lv);
        let failed: Vec<(u64, Outcome)> = SEEDS
            .map(|seed| {
                let mut policy = policy_for(&lv);
                (seed, run_robot(&lv, seed, &mut *policy, limit))
            })
            .filter(|(_, o)| !matches!(o, Outcome::Cleared { .. }))
            .collect();
        let cleared = SEEDS.count() - failed.len();
        eprintln!(
            "{}：封頂難度 {} 局過關 {cleared}，沒過關 {failed:?}",
            lv.id,
            SEEDS.count()
        );
        if cleared < MIN_CLEARED {
            bad.push((lv.id.clone(), cleared));
        }
    }
    assert!(
        bad.is_empty(),
        "封頂難度下全知機器人過關不到 {MIN_CLEARED} 局的關卡（id, 過關數）：{bad:?}"
    );
}

/// 該關的粗心玩法與時限：第 5、7、9、10 關沒有號誌，用只按前進；第 3 關沒有號誌可等，用不看後方就往外繞；
/// 第 8 關不看後方就沿路邊走（斑馬線照樣等綠燈）；其他關綠燈就走。
fn careless(lv: &LevelDef) -> (Box<dyn Fn() -> Policy>, f32) {
    match lv.id.as_str() {
        "05-no-signal" | "07-parked-van" | "09-reversing" | "10-night" => {
            (Box::new(forward_only), 60.0)
        }
        "08-no-sidewalk" => {
            let lv = lv.clone();
            (
                Box::new(move || -> Policy {
                    let mut bot = EdgeWalker::new(&lv, false);
                    Box::new(move |w: &World| bot.input(w))
                }),
                120.0,
            )
        }
        "03-arcade" => {
            let lv = lv.clone();
            (
                Box::new(move || -> Policy { Box::new(walker(&lv, false)) }),
                180.0,
            )
        }
        _ => (Box::new(walk_on_green), 90.0),
    }
}

#[test]
fn capped_difficulty_is_harder() {
    let (mut sum_day1, mut sum_hard) = (0, 0);
    for i in 0..level_count() {
        let base = level_on_day(i, 1);
        let capped = level_on_day(i, CAPPED_DAY);
        let (make, secs) = careless(&base);
        let day1 = tally(&base, CARELESS_SEEDS, &make, secs).total_deaths();
        let (make, secs) = careless(&capped);
        let hard = tally(&capped, CARELESS_SEEDS, &make, secs).total_deaths();
        eprintln!(
            "{}：粗心玩法 {} 局死亡，第 1 天 {day1}、封頂 {hard}",
            base.id,
            CARELESS_SEEDS.count()
        );
        assert!(
            hard >= day1,
            "{}：封頂難度的死亡 {hard} 局少於第 1 天的 {day1} 局",
            base.id
        );
        sum_day1 += day1;
        sum_hard += hard;
    }
    // 個別關卡可能剛好持平，但全部關卡加總一定要更容易死，否則難度根本沒調。
    assert!(
        sum_hard > sum_day1,
        "全部關卡加總：封頂難度的死亡 {sum_hard} 局沒有多於第 1 天的 {sum_day1} 局"
    );
}

//! 劇情模式每章每段的難度測試：照角色的步速、轉頭與身體大小（學生另開手機），
//! 照安全提示玩的全知機器人每段仍過得去（設計決定 4）；粗心玩法下長輩與家長整章不比成年人安全。

#[path = "support/robots.rs"]
mod robots;

use robots::{
    PHONE_REACTION, Policy, forward_only, limit_for, policy_for_profile, put_phone_away_after,
    run_robot_as, tally_as, walk_on_green, walker_for,
};
use stay_alive_core::endless::apply;
use stay_alive_core::level::{LevelDef, level_count, load_level_at};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::sim::Outcome;
use stay_alive_core::story::{StoryLeg, load_story};

/// 全知機器人跑的 seed。
const SEEDS: std::ops::RangeInclusive<u64> = 1..=300;
/// 至少要過關幾局（300 局的 95%，同無盡生存封頂難度）。
const MIN_CLEARED: usize = 285;
/// 粗心玩法比較角色與成年人的 seed。
const CARELESS_SEEDS: std::ops::Range<u64> = 0..600;

/// 這一段的關卡：依 id 載入，套上這一段的車流倍率。
fn leg_level(leg: &StoryLeg) -> LevelDef {
    let mut lv = (0..level_count())
        .map(|i| load_level_at(i).unwrap())
        .find(|lv| lv.id == leg.level)
        .unwrap_or_else(|| panic!("沒有關卡 {}", leg.level));
    if let Some(t) = leg.traffic {
        apply(&mut lv, t);
    }
    lv
}

#[test]
fn every_story_leg_is_winnable() {
    let story = load_story().unwrap();
    let mut bad = Vec::new();
    for c in &story.chapters {
        let profile = c.role.profile();
        let phone = c.role.has_phone();
        for (j, leg) in c.legs.iter().enumerate() {
            let lv = leg_level(leg);
            let limit = limit_for(&lv);
            let failed: Vec<(u64, Outcome)> = SEEDS
                .map(|seed| {
                    let mut policy =
                        put_phone_away_after(policy_for_profile(&lv, profile), PHONE_REACTION);
                    (
                        seed,
                        run_robot_as(&lv, seed, &mut *policy, limit, profile, phone),
                    )
                })
                .filter(|(_, o)| !matches!(o, Outcome::Cleared { .. }))
                .collect();
            let cleared = SEEDS.count() - failed.len();
            eprintln!(
                "{} 第 {} 段（{}，{}）：{} 局過關 {cleared}，沒過關 {failed:?}",
                c.id,
                j + 1,
                lv.id,
                c.role.name(),
                SEEDS.count()
            );
            if cleared < MIN_CLEARED {
                bad.push((c.id.clone(), j + 1, cleared));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "全知機器人過關不到 {MIN_CLEARED} 局的段落（章, 段, 過關數）：{bad:?}"
    );
}

/// 該關的粗心玩法與時限（同 endless.rs）：第 5 關只按前進；第 3 關不看後方就往外繞
/// （照身體半徑規劃路線）；其他關綠燈就走。粗心玩法不收手機。
fn careless(lv: &LevelDef, profile: Profile) -> (Box<dyn Fn() -> Policy>, f32) {
    match lv.id.as_str() {
        "05-no-signal" => (Box::new(forward_only), 60.0),
        "03-arcade" => {
            let lv = lv.clone();
            (
                Box::new(move || -> Policy { Box::new(walker_for(&lv, false, profile.radius)) }),
                180.0,
            )
        }
        _ => (Box::new(walk_on_green), 90.0),
    }
}

/// 粗心玩法下這一章這一段死了幾局。
fn careless_deaths(lv: &LevelDef, profile: Profile) -> u32 {
    let (make, secs) = careless(lv, profile);
    tally_as(lv, CARELESS_SEEDS, &make, secs, profile, false).total_deaths()
}

/// 粗心玩法下，長輩與推嬰兒車的家長整章（兩段加總）的死亡局數不少於成年人走同樣兩段。
///
/// 逐段比較不成立：第 1 關（右轉車）長輩走得慢，綠燈就走反而錯開了第一波右轉車（600 局死 98 比 229）；
/// 第 6 關家長與成年人差在亂數內（281 比 294）。所以比整章。學生不比：core 裡手機的代價是看不到駕駛
/// （eye_contact，只影響畫面）與走得慢，粗心機器人本來就不看駕駛，走得慢在第 2 關同樣錯開左轉車
/// （42 比 191），這個比較量不到手機的風險；手機的效果由 sim 的單元測試涵蓋。
#[test]
fn roles_are_harder() {
    let story = load_story().unwrap();
    let mut bad = Vec::new();
    for c in story.chapters.iter().filter(|c| !c.role.has_phone()) {
        let (mut adult, mut role) = (0, 0);
        for (j, leg) in c.legs.iter().enumerate() {
            let lv = leg_level(leg);
            let a = careless_deaths(&lv, Profile::ADULT);
            let r = careless_deaths(&lv, c.role.profile());
            eprintln!(
                "{} 第 {} 段（{}）：粗心玩法 {} 局死亡，成年人 {a}、{} {r}",
                c.id,
                j + 1,
                lv.id,
                CARELESS_SEEDS.count(),
                c.role.name()
            );
            adult += a;
            role += r;
        }
        eprintln!("{} 整章：成年人 {adult}、{} {role}", c.id, c.role.name());
        if role < adult {
            bad.push((c.id.clone(), adult, role));
        }
    }
    assert!(
        bad.is_empty(),
        "角色整章死亡比成年人少的章節（章, 成年人, 角色）：{bad:?}"
    );
}

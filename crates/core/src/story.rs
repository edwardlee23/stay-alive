//! 劇情模式：章節定義（RON）、角色與驗證。
//!
//! 每章用一個角色走兩段現有關卡的路，段落之前有串場文字，章末有反思與數據。
//! 章節檔是 `assets/story/chapters.ron`，以 `include_str!` 編進執行檔。

use crate::endless::Difficulty;
use crate::facts::{FACTS_TOML, load_factbook};
use crate::level::{level_count, load_level_at};
use crate::pedestrian::Profile;
use serde::Deserialize;
use std::fmt;

/// 章節檔原文，遊戲與測試共用。
pub const STORY_RON: &str = include_str!("../../../assets/story/chapters.ron");

/// 劇情角色。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Role {
    /// 長輩。
    Elder,
    /// 推嬰兒車的家長。
    Parent,
    /// 學生。
    Student,
    /// 輪椅使用者。
    Wheelchair,
}

impl Role {
    /// 這個角色的步速、轉頭速度、身體大小、眼睛高度與能不能上下高低差。
    pub fn profile(self) -> Profile {
        match self {
            Role::Elder => Profile::ELDER,
            Role::Parent => Profile::PARENT,
            Role::Student => Profile::STUDENT,
            Role::Wheelchair => Profile::WHEELCHAIR,
        }
    }

    /// 有沒有手機分心：只有學生。
    pub fn has_phone(self) -> bool {
        self == Role::Student
    }

    /// 畫面上顯示的角色名。
    pub fn name(self) -> &'static str {
        match self {
            Role::Elder => "長輩",
            Role::Parent => "推嬰兒車的家長",
            Role::Student => "學生",
            Role::Wheelchair => "輪椅使用者",
        }
    }
}

/// 一章裡的一段路：重用一個現有關卡。
#[derive(Clone, Debug, Deserialize)]
pub struct StoryLeg {
    /// 關卡 id，例如 "01-right-turn"。
    pub level: String,
    /// 走這一段之前的串場文字。
    pub before: String,
    /// 這一段的車流倍率（沿用無盡生存的 `Difficulty` 與 `endless::apply`）；沒寫就照關卡原樣。
    #[serde(default)]
    pub traffic: Option<Difficulty>,
}

/// 一章。
#[derive(Clone, Debug, Deserialize)]
pub struct Chapter {
    /// 章節 id，存檔記錄玩完的章節用。
    pub id: String,
    /// 章名。
    pub title: String,
    pub role: Role,
    /// 開場文字。
    pub intro: String,
    pub legs: Vec<StoryLeg>,
    /// 章末反思。
    pub ending: String,
    /// 章末顯示的數據，對應 facts.toml 的 id。
    pub fact_ids: Vec<String>,
}

/// 章節檔全部內容。
#[derive(Clone, Debug, Deserialize)]
pub struct Story {
    pub chapters: Vec<Chapter>,
    /// 學生章節手機輪流顯示的訊息。
    pub phone_messages: Vec<String>,
}

/// 載入章節檔失敗的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoryError {
    /// RON 語法或欄位錯誤。
    Parse(String),
    /// 語法正確但內容不合理。
    Invalid(String),
}

impl fmt::Display for StoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoryError::Parse(m) | StoryError::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for StoryError {}

/// 載入內嵌的章節檔並驗證。
pub fn load_story() -> Result<Story, StoryError> {
    parse_story(STORY_RON)
}

/// 解析章節檔 RON 並驗證：每章 id 唯一、至少一段、每段的關卡存在、每個數據 id 在 facts.toml、
/// 文字不空白、車流倍率合理（間隔與車速倍率 > 0、禮讓機率倍率 0..=1，劇情不讓車比原關卡更常禮讓）；有學生章節時手機訊息不能是空的。
pub fn parse_story(text: &str) -> Result<Story, StoryError> {
    let story: Story =
        ron::from_str(text).map_err(|e| StoryError::Parse(format!("章節檔解析失敗：{e}")))?;
    validate(&story)?;
    Ok(story)
}

fn invalid<T>(msg: String) -> Result<T, StoryError> {
    Err(StoryError::Invalid(msg))
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn validate(story: &Story) -> Result<(), StoryError> {
    let level_ids: Vec<String> = (0..level_count())
        .filter_map(|i| load_level_at(i).ok().map(|lv| lv.id))
        .collect();
    let book = load_factbook(FACTS_TOML)
        .map_err(|e| StoryError::Invalid(format!("數據檔載入失敗：{e}")))?;
    if story.chapters.is_empty() {
        return invalid("章節檔沒有任何一章".into());
    }
    for (i, c) in story.chapters.iter().enumerate() {
        if blank(&c.id) {
            return invalid(format!("第 {i} 章缺少 id"));
        }
        if story.chapters[..i].iter().any(|d| d.id == c.id) {
            return invalid(format!("章節 id「{}」重複", c.id));
        }
        if blank(&c.title) || blank(&c.intro) || blank(&c.ending) {
            return invalid(format!("章節「{}」的章名、開場與章末都不能空白", c.id));
        }
        if c.legs.is_empty() {
            return invalid(format!("章節「{}」至少要有一段", c.id));
        }
        for (j, leg) in c.legs.iter().enumerate() {
            if !level_ids.contains(&leg.level) {
                return invalid(format!(
                    "章節「{}」第 {} 段引用了不存在的關卡「{}」",
                    c.id,
                    j + 1,
                    leg.level
                ));
            }
            if blank(&leg.before) {
                return invalid(format!("章節「{}」第 {} 段的串場文字空白", c.id, j + 1));
            }
            if let Some(t) = leg.traffic
                && !(t.interval.is_finite()
                    && t.interval > 0.0
                    && t.speed.is_finite()
                    && t.speed > 0.0
                    && (0.0..=1.0).contains(&t.yield_chance))
            {
                return invalid(format!(
                    "章節「{}」第 {} 段的車流倍率不合理：間隔與車速要是大於 0 的有限數，禮讓機率要在 0 到 1 之間（{t:?}）",
                    c.id,
                    j + 1
                ));
            }
        }
        if let Some(id) = c.fact_ids.iter().find(|id| book.fact(id).is_none()) {
            return invalid(format!("章節「{}」引用了不存在的數據「{id}」", c.id));
        }
    }
    let needs_phone = story.chapters.iter().any(|c| c.role.has_phone());
    if needs_phone && story.phone_messages.is_empty() {
        return invalid("有學生章節，手機訊息不能是空的".into());
    }
    if story.phone_messages.iter().any(|m| blank(m)) {
        return invalid("手機訊息不能空白".into());
    }
    Ok(())
}

impl Story {
    /// 遊戲會顯示的全部劇情文字（含角色名），供字型覆蓋測試逐字檢查。
    pub fn all_strings(&self) -> Vec<&str> {
        let mut all = vec![
            Role::Elder.name(),
            Role::Parent.name(),
            Role::Student.name(),
            Role::Wheelchair.name(),
        ];
        for c in &self.chapters {
            all.extend([c.title.as_str(), &c.intro, &c.ending]);
            all.extend(c.legs.iter().map(|l| l.before.as_str()));
        }
        all.extend(self.phone_messages.iter().map(String::as_str));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pedestrian::Profile;

    /// 測試用章節檔：兩章，第二章的 id、第一段的關卡與章末數據可以換掉。
    fn sample(second_id: &str, level: &str, fact: &str) -> String {
        format!(
            r#"(
    chapters: [
        (
            id: "a",
            title: "第一章",
            role: Elder,
            intro: "開場",
            legs: [
                (level: "{level}", before: "第一段前"),
                (level: "04-short-green", before: "第二段前", traffic: Some((interval: 1.2, yield_chance: 1.0, speed: 1.0))),
            ],
            ending: "章末",
            fact_ids: ["{fact}"],
        ),
        (
            id: "{second_id}",
            title: "第二章",
            role: Student,
            intro: "開場",
            legs: [(level: "05-no-signal", before: "第一段前")],
            ending: "章末",
            fact_ids: [],
        ),
    ],
    phone_messages: ["媽：到哪了？"],
)"#
        )
    }

    #[test]
    fn sample_is_valid() {
        let s = parse_story(&sample("b", "01-right-turn", "elderly-ped-share-2024"))
            .expect("範例應該合法");
        assert_eq!(s.chapters.len(), 2);
        assert_eq!(
            s.chapters[0].legs[0].traffic, None,
            "沒寫 traffic 就是 None"
        );
        let t = s.chapters[0].legs[1].traffic.expect("第二段有 traffic");
        assert_eq!(t.interval, 1.2);
        assert_eq!(s.chapters[1].role, Role::Student);
    }

    #[test]
    fn story_file_loads() {
        let s = load_story().expect("chapters.ron 應該能載入");
        let got: Vec<(&str, Role, Vec<&str>)> = s
            .chapters
            .iter()
            .map(|c| {
                (
                    c.id.as_str(),
                    c.role,
                    c.legs.iter().map(|l| l.level.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "elder-market",
                    Role::Elder,
                    vec!["03-arcade", "04-short-green"]
                ),
                (
                    "parent-stroller",
                    Role::Parent,
                    vec!["03-arcade", "06-big-vehicle"]
                ),
                (
                    "student-home",
                    Role::Student,
                    vec!["01-right-turn", "02-left-turn"]
                ),
                (
                    "wheelchair-rehab",
                    Role::Wheelchair,
                    vec!["03-arcade", "06-big-vehicle"]
                ),
            ]
        );
        assert_eq!(s.phone_messages.len(), 5);
        for c in &s.chapters {
            assert!(!c.fact_ids.is_empty(), "{} 沒有章末數據", c.id);
        }
    }

    #[test]
    fn story_rejects_unknown_level() {
        let r = parse_story(&sample("b", "99-x", "elderly-ped-share-2024"));
        assert!(matches!(r, Err(StoryError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn story_rejects_unknown_fact() {
        let r = parse_story(&sample("b", "01-right-turn", "no-such-fact"));
        assert!(matches!(r, Err(StoryError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn story_rejects_duplicate_chapter() {
        let r = parse_story(&sample("a", "01-right-turn", "elderly-ped-share-2024"));
        assert!(matches!(r, Err(StoryError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn story_rejects_empty_legs_and_bad_syntax() {
        let empty = sample("b", "01-right-turn", "elderly-ped-share-2024").replace(
            r#"legs: [(level: "05-no-signal", before: "第一段前")]"#,
            "legs: []",
        );
        let r = parse_story(&empty);
        assert!(matches!(r, Err(StoryError::Invalid(_))), "{r:?}");
        let r = parse_story("亂碼");
        assert!(matches!(r, Err(StoryError::Parse(_))), "{r:?}");
    }

    #[test]
    fn story_rejects_bad_traffic() {
        let ok = "traffic: Some((interval: 1.2, yield_chance: 1.0, speed: 1.0))";
        for bad in [
            "traffic: Some((interval: 0.0, yield_chance: 1.0, speed: 1.0))",
            "traffic: Some((interval: -1.0, yield_chance: 1.0, speed: 1.0))",
            "traffic: Some((interval: 1.2, yield_chance: 1.0, speed: 0.0))",
            "traffic: Some((interval: 1.2, yield_chance: -0.1, speed: 1.0))",
            "traffic: Some((interval: 1.2, yield_chance: 1.1, speed: 1.0))",
            "traffic: Some((interval: NaN, yield_chance: 1.0, speed: 1.0))",
            "traffic: Some((interval: inf, yield_chance: 1.0, speed: 1.0))",
            "traffic: Some((interval: 1.2, yield_chance: 1.0, speed: inf))",
        ] {
            let t = sample("b", "01-right-turn", "elderly-ped-share-2024").replace(ok, bad);
            let r = parse_story(&t);
            assert!(matches!(r, Err(StoryError::Invalid(_))), "{bad}：{r:?}");
        }
    }

    #[test]
    fn story_rejects_student_without_phone_messages() {
        let t = sample("b", "01-right-turn", "elderly-ped-share-2024")
            .replace(r#"phone_messages: ["媽：到哪了？"]"#, "phone_messages: []");
        let r = parse_story(&t);
        assert!(matches!(r, Err(StoryError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn role_profiles() {
        let e = Role::Elder.profile();
        assert_eq!((e.walk_speed, e.turn_speed, e.radius), (0.8, 1.5, 0.3));
        let p = Role::Parent.profile();
        assert_eq!((p.walk_speed, p.turn_speed, p.radius), (1.1, 4.0, 0.4));
        let s = Role::Student.profile();
        let a = Profile::ADULT;
        assert_eq!(
            (s.walk_speed, s.turn_speed, s.radius),
            (a.walk_speed, a.turn_speed, a.radius)
        );
        let w = Role::Wheelchair.profile();
        assert_eq!(
            (w.walk_speed, w.turn_speed, w.radius, w.eye_height),
            (1.0, 2.0, 0.45, 1.2)
        );
        assert!(w.needs_ramp, "輪椅上下不了沒有斜坡的高低差");
        assert!(w.radius > p.radius, "輪椅比嬰兒車寬");
        for r in [Role::Elder, Role::Parent, Role::Student] {
            assert!(!r.profile().needs_ramp, "{r:?} 走得上路緣");
            assert_eq!(r.profile().eye_height, 1.6);
        }
        assert!(Role::Student.has_phone());
        assert!(!Role::Elder.has_phone() && !Role::Parent.has_phone());
        assert!(!Role::Wheelchair.has_phone());
        assert_eq!(Role::Wheelchair.name(), "輪椅使用者");
        assert_eq!(Role::Elder.name(), "長輩");
        assert_eq!(Role::Parent.name(), "推嬰兒車的家長");
        assert_eq!(Role::Student.name(), "學生");
    }

    #[test]
    fn all_strings_covers_story_text() {
        let s = load_story().unwrap();
        let all = s.all_strings();
        for c in &s.chapters {
            assert!(all.contains(&c.title.as_str()));
            assert!(all.contains(&c.intro.as_str()));
            assert!(all.contains(&c.ending.as_str()));
            for l in &c.legs {
                assert!(all.contains(&l.before.as_str()));
            }
        }
        for m in &s.phone_messages {
            assert!(all.contains(&m.as_str()));
        }
        for r in [Role::Elder, Role::Parent, Role::Student, Role::Wheelchair] {
            assert!(all.contains(&r.name()));
        }
    }
}

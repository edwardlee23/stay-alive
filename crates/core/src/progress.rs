//! 進度存檔：過過的關卡、無盡生存最佳天數、玩完的劇情章節，以及無盡生存的解鎖規則。
//!
//! 存檔是 RON：`(version: 1, cleared: ["01-right-turn", ...], best_days: 3, story_done: ["elder-market"])`。
//! `story_done` 是第 4 階段加的，舊存檔沒有這個欄位時當作空的，版本號維持 1。
//! `best_scores`（每關最佳安全評分）是之後加的，舊存檔沒有時當作空的。
//! `endless_unlocked` 是第 7–9 關加進來時加的：解鎖過無盡生存就記下來，之後新增關卡也不會重新上鎖。
//! 舊存檔沒有這個欄位時，當時的 6 關（`LEGACY_LEVEL_IDS`）都過過就算已解鎖，版本號維持 1。
//! 讀到空的、壞的或版本不認得的存檔一律當作沒有存檔，不 panic。
//! 外層讀得懂、只有某些欄位（或某幾筆評分）讀不懂時，只丟掉讀不懂的部分，其他欄位照樣保留；
//! `from_ron_checked` 另外回報內容是否完整，讓遊戲端在覆蓋原檔前先備份。

use crate::level::{level_count, load_level_at};
use crate::score::Score;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 目前的存檔格式版本。
pub const PROGRESS_VERSION: u32 = 1;

/// 存檔還沒有 `endless_unlocked` 欄位時（第 7 關加入前）的全部關卡：都過過的舊存檔當時已解鎖無盡生存。
pub const LEGACY_LEVEL_IDS: [&str; 6] = [
    "01-right-turn",
    "02-left-turn",
    "03-arcade",
    "04-short-green",
    "05-no-signal",
    "06-big-vehicle",
];

/// 玩家的進度。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// 關卡模式過過的關卡 id；可能含現在已經沒有的關卡，解鎖時只看目前的關卡。
    pub cleared: BTreeSet<String>,
    /// 無盡生存最佳紀錄（平安到家的天數）。
    pub best_days: u32,
    /// 玩完的劇情章節 id；劇情模式的過關不算進 cleared。
    #[serde(default)]
    pub story_done: BTreeSet<String>,
    /// 關卡模式每關的最佳安全評分（關卡 id → 評分）；可能含現在已經沒有的關卡。
    #[serde(default)]
    pub best_scores: BTreeMap<String, Score>,
    /// 曾經解鎖過無盡生存：之後新增的關卡沒過也不會重新上鎖。
    #[serde(default)]
    pub endless_kept: bool,
}

/// 讀存檔用的欄位：先讀成 RON 的值，之後再逐欄轉型，壞一欄不連帶毀掉整份。沒有這個欄位時是 None。
#[derive(Default)]
pub(crate) struct Field(Option<ron::Value>);

impl<'de> Deserialize<'de> for Field {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        ron::Value::deserialize(d).map(|v| Field(Some(v)))
    }
}

impl Field {
    /// 轉成 T：沒有這個欄位回 default；讀不懂也回 default，並把 intact 設成 false。
    pub(crate) fn take<T: DeserializeOwned>(self, default: T, intact: &mut bool) -> T {
        match self.0 {
            None => default,
            Some(v) => v.into_rust().unwrap_or_else(|_| {
                *intact = false;
                default
            }),
        }
    }
}

/// 讀檔用的外層：版本號一定要讀得懂，其他欄位逐欄轉型，缺的用預設值。
#[derive(Deserialize)]
struct RawFile {
    version: u32,
    #[serde(default)]
    cleared: Field,
    #[serde(default)]
    best_days: Field,
    #[serde(default)]
    story_done: Field,
    #[serde(default)]
    best_scores: Field,
    #[serde(default)]
    endless_unlocked: Field,
}

/// 存檔檔案的外層：多一個版本號。
#[derive(Serialize)]
struct SaveFile {
    version: u32,
    cleared: BTreeSet<String>,
    best_days: u32,
    #[serde(default)]
    story_done: BTreeSet<String>,
    #[serde(default)]
    best_scores: BTreeMap<String, Score>,
    /// 解鎖過無盡生存；舊存檔沒有這個欄位（None）。
    #[serde(default)]
    endless_unlocked: Option<bool>,
}

impl Progress {
    /// 從存檔文字讀進度；空的、壞的或版本不認得都回沒有進度，讀不懂的欄位用預設值。
    pub fn from_ron(s: &str) -> Progress {
        Progress::from_ron_checked(s).0
    }

    /// 從存檔文字讀進度，並回報內容是否完整：空白（沒有存檔）與全部讀得懂才算完整；
    /// 整份壞掉、版本不認得，或有欄位、評分讀不懂（已丟掉）都不算。
    pub fn from_ron_checked(s: &str) -> (Progress, bool) {
        let f = match ron::from_str::<RawFile>(s) {
            Ok(f) if f.version == PROGRESS_VERSION => f,
            _ => return (Progress::default(), s.trim().is_empty()),
        };
        let mut intact = true;
        let cleared: BTreeSet<String> = f.cleared.take(BTreeSet::new(), &mut intact);
        let best_days = f.best_days.take(0, &mut intact);
        let story_done = f.story_done.take(BTreeSet::new(), &mut intact);
        // 評分逐筆轉：壞一筆只丟那一筆。
        let raw_scores: BTreeMap<String, ron::Value> =
            f.best_scores.take(BTreeMap::new(), &mut intact);
        let best_scores = raw_scores
            .into_iter()
            .filter_map(|(id, v)| match v.into_rust::<Score>() {
                Ok(score) => Some((id, score)),
                Err(_) => {
                    intact = false;
                    None
                }
            })
            .collect();
        let endless_unlocked: Option<bool> = f.endless_unlocked.take(None, &mut intact);
        // 舊存檔沒記解鎖：當時的關卡都過過，就是當時已經解鎖了。
        let endless_kept = endless_unlocked
            .unwrap_or_else(|| LEGACY_LEVEL_IDS.iter().all(|id| cleared.contains(*id)));
        let p = Progress {
            cleared,
            best_days,
            story_done,
            best_scores,
            endless_kept,
        };
        (p, intact)
    }

    /// 存檔文字，外層帶版本號。
    pub fn to_ron(&self) -> String {
        let f = SaveFile {
            version: PROGRESS_VERSION,
            cleared: self.cleared.clone(),
            best_days: self.best_days,
            story_done: self.story_done.clone(),
            best_scores: self.best_scores.clone(),
            endless_unlocked: Some(self.endless_unlocked()),
        };
        ron::to_string(&f).expect("進度應該能序列化成 RON")
    }

    /// 記下過過這一關；第一次過才回 true。
    pub fn mark_cleared(&mut self, level_id: &str) -> bool {
        let new = self.cleared.insert(level_id.to_string());
        self.endless_kept = self.endless_unlocked();
        new
    }

    /// 記下這一關這次的安全評分；比之前最佳的好（或第一次有分數）才記下並回 true。
    pub fn record_score(&mut self, level_id: &str, score: Score) -> bool {
        match self.best_scores.get(level_id) {
            Some(best) if !score.better_than(best) => false,
            _ => {
                self.best_scores.insert(level_id.to_string(), score);
                true
            }
        }
    }

    /// 記下玩完這一章；第一次玩完才回 true。
    pub fn mark_story_done(&mut self, chapter_id: &str) -> bool {
        self.story_done.insert(chapter_id.to_string())
    }

    /// 無盡生存是否已解鎖：目前每一關都過過，或曾經解鎖過（之後新增的關卡沒過也不重新上鎖）。
    pub fn endless_unlocked(&self) -> bool {
        self.endless_kept
            || (0..level_count()).all(|i| {
                load_level_at(i)
                    .map(|lv| self.cleared.contains(&lv.id))
                    .unwrap_or(false)
            })
    }

    /// 記下無盡生存活了幾天；破紀錄才回 true。
    pub fn record_days(&mut self, days: u32) -> bool {
        if days > self.best_days {
            self.best_days = days;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{level_count, load_level_at};
    use crate::score::Score;

    fn all_ids() -> Vec<String> {
        (0..level_count())
            .map(|i| load_level_at(i).expect("內嵌的關卡應該能載入").id)
            .collect()
    }

    #[test]
    fn roundtrip() {
        let mut p = Progress::default();
        p.mark_cleared("01-right-turn");
        p.mark_cleared("02-left-turn");
        p.record_days(3);
        assert_eq!(Progress::from_ron(&p.to_ron()), p);
    }

    #[test]
    fn serialized_form_carries_version() {
        let mut p = Progress::default();
        p.mark_cleared("01-right-turn");
        p.record_days(3);
        let s = p.to_ron();
        assert!(s.contains("version:1") || s.contains("version: 1"), "{s}");
    }

    #[test]
    fn garbage_is_empty() {
        for s in ["", "亂碼", "(version: 2, cleared: [], best_days: 9)"] {
            assert_eq!(Progress::from_ron(s), Progress::default(), "輸入：{s:?}");
        }
    }

    #[test]
    fn unlock_needs_every_level() {
        let ids = all_ids();
        let mut p = Progress::default();
        for id in &ids[..ids.len() - 1] {
            p.mark_cleared(id);
        }
        assert!(!p.endless_unlocked());
        p.mark_cleared("99-x");
        assert!(!p.endless_unlocked(), "不存在的 id 不能補上缺的那一關");
        p.mark_cleared(ids.last().unwrap());
        assert!(p.endless_unlocked());
    }

    #[test]
    fn unlock_uses_current_levels() {
        let mut p = Progress::default();
        for id in [
            "01-right-turn",
            "02-left-turn",
            "03-arcade",
            "04-short-green",
            "05-no-signal",
            "99-x",
        ] {
            p.mark_cleared(id);
        }
        assert_eq!(p.cleared.len(), 6);
        assert!(!p.endless_unlocked(), "第 6 關沒過，不能解鎖");
    }

    /// 第 7–9 關加入前已經解鎖無盡生存的舊存檔（沒有 endless_unlocked 欄位、當時 6 關都過過）維持解鎖。
    #[test]
    fn old_unlocked_save_stays_unlocked() {
        let old = r#"(version: 1, cleared: ["01-right-turn", "02-left-turn", "03-arcade", "04-short-green", "05-no-signal", "06-big-vehicle"], best_days: 4)"#;
        let p = Progress::from_ron(old);
        assert!(
            level_count() > LEGACY_LEVEL_IDS.len(),
            "這個測試假設之後有新增關卡"
        );
        assert!(p.endless_unlocked(), "舊存檔已解鎖，新增關卡後不該重新上鎖");
        // 存回去再讀，仍然解鎖。
        let back = Progress::from_ron(&p.to_ron());
        assert!(back.endless_unlocked());
        assert_eq!(back.best_days, 4);
    }

    /// 舊存檔沒過完當時的 6 關：沒解鎖，之後也要破完目前全部關卡才解鎖。
    #[test]
    fn old_locked_save_needs_every_current_level() {
        let old = r#"(version: 1, cleared: ["01-right-turn", "02-left-turn", "03-arcade", "04-short-green", "05-no-signal"], best_days: 0)"#;
        let mut p = Progress::from_ron(old);
        assert!(!p.endless_unlocked());
        p.mark_cleared("06-big-vehicle");
        assert!(!p.endless_unlocked(), "新存檔規則：6 關不夠，要全部關卡");
        for id in all_ids() {
            p.mark_cleared(&id);
        }
        assert!(p.endless_unlocked());
    }

    /// 解鎖後記在存檔裡：就算存檔裡的關卡 id 之後對不上（關卡改名或新增），仍然解鎖。
    #[test]
    fn unlock_is_remembered_in_save() {
        let mut p = Progress::default();
        for id in all_ids() {
            p.mark_cleared(&id);
        }
        let s = p.to_ron();
        assert!(
            s.contains("endless_unlocked:Some(true)") || s.contains("endless_unlocked: Some(true)"),
            "{s}"
        );
        let mut back = Progress::from_ron(&s);
        back.cleared.clear();
        assert!(back.endless_unlocked());
        let fresh = Progress::default().to_ron();
        assert!(!Progress::from_ron(&fresh).endless_unlocked());
    }

    #[test]
    fn record_days_keeps_best() {
        let mut p = Progress::default();
        assert!(p.record_days(3));
        assert!(!p.record_days(2));
        assert_eq!(p.best_days, 3);
        assert!(p.record_days(5));
        assert_eq!(p.best_days, 5);
    }

    #[test]
    fn old_save_without_story_loads() {
        let p = Progress::from_ron(r#"(version: 1, cleared: ["01-right-turn"], best_days: 2)"#);
        assert!(p.cleared.contains("01-right-turn"));
        assert_eq!(p.best_days, 2);
        assert!(p.story_done.is_empty());
    }

    #[test]
    fn story_done_roundtrip() {
        let mut p = Progress::default();
        assert!(p.mark_story_done("elder-market"));
        assert!(!p.mark_story_done("elder-market"), "第二次不是新的");
        p.mark_cleared("01-right-turn");
        let back = Progress::from_ron(&p.to_ron());
        assert_eq!(back, p);
        assert!(back.story_done.contains("elder-market"));
        assert!(
            !back.cleared.contains("elder-market"),
            "劇情進度不算關卡過關"
        );
    }

    #[test]
    fn old_save_without_scores_loads() {
        // 第 5 階段的存檔：有 story_done、沒有 best_scores。
        let p = Progress::from_ron(
            r#"(version: 1, cleared: ["01-right-turn", "02-left-turn"], best_days: 4, story_done: ["elder-market"])"#,
        );
        assert_eq!(p.cleared.len(), 2);
        assert_eq!(p.best_days, 4);
        assert!(p.story_done.contains("elder-market"));
        assert!(p.best_scores.is_empty());
        // 更舊的存檔（沒有 story_done）也一樣。
        let p = Progress::from_ron(r#"(version: 1, cleared: [], best_days: 0)"#);
        assert!(p.best_scores.is_empty());
    }

    #[test]
    fn record_score_keeps_best() {
        let mut p = Progress::default();
        let bad = Score {
            red_light: 1,
            road: 2,
            close_calls: 0,
        };
        let ok = Score {
            road: 1,
            ..Score::default()
        };
        assert!(p.record_score("01-right-turn", bad), "第一次有分數就是最佳");
        assert!(!p.record_score("01-right-turn", bad), "一樣的不算破紀錄");
        assert!(p.record_score("01-right-turn", ok));
        assert!(!p.record_score("01-right-turn", bad), "比較差的不蓋掉最佳");
        assert_eq!(p.best_scores["01-right-turn"], ok);
        assert!(p.record_score("01-right-turn", Score::default()));
        assert!(p.best_scores["01-right-turn"].is_perfect());
        // 任意關卡 id 都能記，不限目前有的關卡。
        assert!(p.record_score("42-future", ok));
        assert_eq!(p.best_scores.len(), 2);
    }

    #[test]
    fn scores_roundtrip() {
        let mut p = Progress::default();
        p.mark_cleared("01-right-turn");
        p.record_score("01-right-turn", Score::default());
        p.record_score(
            "03-arcade",
            Score {
                red_light: 0,
                road: 1,
                close_calls: 2,
            },
        );
        let s = p.to_ron();
        assert!(s.contains("best_scores"), "{s}");
        assert_eq!(Progress::from_ron(&s), p);
    }

    /// 只壞一筆評分（負數）：其他欄位與其他評分照樣讀進來，並標記內容不完整。
    #[test]
    fn bad_score_keeps_other_fields() {
        let s = r#"(version: 1, cleared: ["01-right-turn"], best_days: 3, best_scores: {"01-right-turn": (red_light: -1), "02-left-turn": (road: 1)})"#;
        let (p, intact) = Progress::from_ron_checked(s);
        assert!(!intact, "有欄位讀不懂就不算完整");
        assert!(p.cleared.contains("01-right-turn"));
        assert_eq!(p.best_days, 3);
        assert_eq!(p.best_scores.len(), 1, "{:?}", p.best_scores);
        assert_eq!(p.best_scores["02-left-turn"].road, 1);
        assert_eq!(Progress::from_ron(s), p);
    }

    /// 某個欄位整個型別不對：只有那個欄位用預設值。
    #[test]
    fn bad_field_keeps_other_fields() {
        let (p, intact) = Progress::from_ron_checked(
            r#"(version: 1, cleared: ["01-right-turn"], best_days: "三", story_done: ["elder-market"])"#,
        );
        assert!(!intact);
        assert!(p.cleared.contains("01-right-turn"));
        assert_eq!(p.best_days, 0);
        assert!(p.story_done.contains("elder-market"));
    }

    /// 正常的存檔、空白與沒有存檔算完整；整份壞掉或版本不認得不算。
    #[test]
    fn intact_flag() {
        let mut p = Progress::default();
        p.mark_cleared("01-right-turn");
        p.record_score("01-right-turn", Score::default());
        assert!(Progress::from_ron_checked(&p.to_ron()).1);
        assert!(Progress::from_ron_checked(r#"(version: 1, cleared: [], best_days: 0)"#).1);
        assert!(Progress::from_ron_checked("").1);
        assert!(Progress::from_ron_checked(" \n").1);
        for s in [
            "亂碼",
            "(version: 2, cleared: [], best_days: 9)",
            "(cleared: [])",
        ] {
            assert!(!Progress::from_ron_checked(s).1, "輸入：{s:?}");
        }
    }

    #[test]
    fn mark_cleared_reports_new() {
        let mut p = Progress::default();
        assert!(p.mark_cleared("01-right-turn"));
        assert!(!p.mark_cleared("01-right-turn"));
    }
}

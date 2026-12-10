//! 進度存檔：過過的關卡、無盡生存最佳天數，以及無盡生存的解鎖規則。
//!
//! 存檔是 RON：`(version: 1, cleared: ["01-right-turn", ...], best_days: 3)`。
//! 讀到空的、壞的或版本不認得的存檔一律當作沒有存檔，不 panic。

use crate::level::{level_count, load_level_at};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// 目前的存檔格式版本。
pub const PROGRESS_VERSION: u32 = 1;

/// 玩家的進度。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// 關卡模式過過的關卡 id；可能含現在已經沒有的關卡，解鎖時只看目前的關卡。
    pub cleared: BTreeSet<String>,
    /// 無盡生存最佳紀錄（平安到家的天數）。
    pub best_days: u32,
}

/// 存檔檔案的外層：多一個版本號。
#[derive(Serialize, Deserialize)]
struct SaveFile {
    version: u32,
    cleared: BTreeSet<String>,
    best_days: u32,
}

impl Progress {
    /// 從存檔文字讀進度；空的、壞的或版本不認得都回沒有進度。
    pub fn from_ron(s: &str) -> Progress {
        match ron::from_str::<SaveFile>(s) {
            Ok(f) if f.version == PROGRESS_VERSION => Progress {
                cleared: f.cleared,
                best_days: f.best_days,
            },
            _ => Progress::default(),
        }
    }

    /// 存檔文字，外層帶版本號。
    pub fn to_ron(&self) -> String {
        let f = SaveFile {
            version: PROGRESS_VERSION,
            cleared: self.cleared.clone(),
            best_days: self.best_days,
        };
        ron::to_string(&f).expect("進度應該能序列化成 RON")
    }

    /// 記下過過這一關；第一次過才回 true。
    pub fn mark_cleared(&mut self, level_id: &str) -> bool {
        self.cleared.insert(level_id.to_string())
    }

    /// 無盡生存是否已解鎖：目前每一關都過過。後來新增的關卡沒過就重新鎖上。
    pub fn endless_unlocked(&self) -> bool {
        (0..level_count()).all(|i| {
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
    fn mark_cleared_reports_new() {
        let mut p = Progress::default();
        assert!(p.mark_cleared("01-right-turn"));
        assert!(!p.mark_cleared("01-right-turn"));
    }
}

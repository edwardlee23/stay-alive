//! 玩家設定：視野角、走路晃動、音量與滑鼠靈敏度。和進度分開存，壞設定不會連帶毀掉進度。
//!
//! 存檔是 RON：`(version: 1, fov_deg: 85, head_bob: false, volume: 70, mouse: 100)`。
//! 讀到空的、壞的或版本不認得的設定檔一律用預設值；缺的或讀不懂的欄位用預設值，其他欄位照樣保留；
//! 超出範圍的數值夾回範圍。都不 panic。

use crate::progress::Field;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// 目前的設定檔格式版本。
pub const SETTINGS_VERSION: u32 = 1;
/// 水平視野角（度）的範圍。
pub const FOV_RANGE: RangeInclusive<u32> = 70..=100;
/// 音量（百分比）的範圍。
pub const VOLUME_RANGE: RangeInclusive<u32> = 0..=100;
/// 滑鼠靈敏度（百分比）的範圍。
pub const MOUSE_RANGE: RangeInclusive<u32> = 50..=200;

/// 玩家設定。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// 水平視野角（度）。
    pub fov_deg: u32,
    /// 走路時鏡頭上下晃動。
    pub head_bob: bool,
    /// 音量（百分比）。
    pub volume: u32,
    /// 滑鼠靈敏度（百分比）。
    pub mouse: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            fov_deg: 85,
            head_bob: false,
            volume: 70,
            mouse: 100,
        }
    }
}

/// 讀檔用的外層：版本號一定要讀得懂，其他欄位逐欄轉型；每個欄位都可以缺，缺的或讀不懂的用預設值。
#[derive(Deserialize)]
struct RawFile {
    version: u32,
    #[serde(default)]
    fov_deg: Field,
    #[serde(default)]
    head_bob: Field,
    #[serde(default)]
    volume: Field,
    #[serde(default)]
    mouse: Field,
}

/// 寫檔用的外層：多一個版本號。
#[derive(Serialize)]
struct SaveFile {
    version: u32,
    fov_deg: u32,
    head_bob: bool,
    volume: u32,
    mouse: u32,
}

/// 把讀到的值夾進範圍。
fn clamp_to(v: i64, range: &RangeInclusive<u32>) -> u32 {
    v.clamp(i64::from(*range.start()), i64::from(*range.end())) as u32
}

impl Settings {
    /// 從設定檔文字讀設定；壞的回預設、缺或讀不懂的欄位用預設、超出範圍的夾回範圍。
    pub fn from_ron(s: &str) -> Settings {
        Settings::from_ron_checked(s).0
    }

    /// 從設定檔文字讀設定，並回報內容是否完整：空白（沒有設定檔）與全部讀得懂才算完整；
    /// 整份壞掉、版本不認得或有欄位讀不懂都不算。超出範圍只是夾回，仍算完整。
    pub fn from_ron_checked(s: &str) -> (Settings, bool) {
        let f = match ron::from_str::<RawFile>(s) {
            Ok(f) if f.version == SETTINGS_VERSION => f,
            _ => return (Settings::default(), s.trim().is_empty()),
        };
        let d = Settings::default();
        let mut intact = true;
        // 數值先用有號整數接，負數也能讀進來再夾回範圍。
        let fov_deg: i64 = f.fov_deg.take(d.fov_deg.into(), &mut intact);
        let head_bob = f.head_bob.take(d.head_bob, &mut intact);
        let volume: i64 = f.volume.take(d.volume.into(), &mut intact);
        let mouse: i64 = f.mouse.take(d.mouse.into(), &mut intact);
        let s = Settings {
            fov_deg: clamp_to(fov_deg, &FOV_RANGE),
            head_bob,
            volume: clamp_to(volume, &VOLUME_RANGE),
            mouse: clamp_to(mouse, &MOUSE_RANGE),
        };
        (s, intact)
    }

    /// 設定檔文字，外層帶版本號。
    pub fn to_ron(&self) -> String {
        let f = SaveFile {
            version: SETTINGS_VERSION,
            fov_deg: self.fov_deg,
            head_bob: self.head_bob,
            volume: self.volume,
            mouse: self.mouse,
        };
        ron::to_string(&f).expect("設定應該能序列化成 RON")
    }

    /// 水平視野角（弧度）。
    pub fn fov_rad(&self) -> f32 {
        (self.fov_deg as f32).to_radians()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip() {
        let s = Settings {
            fov_deg: 95,
            head_bob: true,
            volume: 30,
            mouse: 150,
        };
        assert_eq!(Settings::from_ron(&s.to_ron()), s);
        let text = s.to_ron();
        assert!(
            text.contains("version:1") || text.contains("version: 1"),
            "{text}"
        );
        assert!((s.fov_rad() - 95f32.to_radians()).abs() < 1e-6);
    }

    #[test]
    fn settings_clamp() {
        let s =
            Settings::from_ron("(version: 1, fov_deg: 300, head_bob: true, volume: -5, mouse: 10)");
        assert_eq!(
            s,
            Settings {
                fov_deg: 100,
                head_bob: true,
                volume: 0,
                mouse: 50,
            }
        );
        let s = Settings::from_ron("(version: 1, fov_deg: 0, volume: 999, mouse: 9999)");
        assert_eq!((s.fov_deg, s.volume, s.mouse), (70, 100, 200));
    }

    #[test]
    fn settings_missing_fields_use_default() {
        let s = Settings::from_ron("(version: 1, fov_deg: 90)");
        assert_eq!(
            s,
            Settings {
                fov_deg: 90,
                ..Settings::default()
            }
        );
    }

    /// 只壞一個欄位（視野角是小數）：其他欄位照樣讀進來，並標記內容不完整。
    #[test]
    fn settings_bad_field_keeps_others() {
        let (s, intact) =
            Settings::from_ron_checked("(version: 1, fov_deg: 90.5, volume: 30, mouse: 150)");
        assert!(!intact);
        assert_eq!(
            s,
            Settings {
                volume: 30,
                mouse: 150,
                ..Settings::default()
            }
        );
        let (s, intact) = Settings::from_ron_checked("(version: 1, head_bob: 1, volume: 20)");
        assert!(!intact);
        assert_eq!((s.head_bob, s.volume), (false, 20));
    }

    #[test]
    fn settings_intact_flag() {
        assert!(Settings::from_ron_checked(&Settings::default().to_ron()).1);
        assert!(
            Settings::from_ron_checked("(version: 1, fov_deg: 300)").1,
            "超出範圍只是夾回"
        );
        assert!(Settings::from_ron_checked("").1);
        for s in ["亂碼", "(version: 2, fov_deg: 90)", "(fov_deg: 90)"] {
            assert!(!Settings::from_ron_checked(s).1, "輸入：{s:?}");
        }
    }

    #[test]
    fn settings_garbage_default() {
        for s in [
            "",
            "亂碼",
            "(version: 2, fov_deg: 90)",
            "(fov_deg: 90)",
            "(version: 1, fov_deg: \"九十\")",
        ] {
            assert_eq!(Settings::from_ron(s), Settings::default(), "輸入：{s:?}");
        }
    }
}

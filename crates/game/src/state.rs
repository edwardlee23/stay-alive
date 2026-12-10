//! 遊戲的高層狀態。

use bevy::prelude::*;

/// 標題 → 關於數據、選關 → 遊玩 ⇄ 暫停；遊玩 → 死亡或過關 → 重來、下一關或回標題。
/// 劇情模式：標題 → 選章 → 開場 → 遊玩；過關畫面顯示下一段的串場或章末反思。
/// 設定：標題或暫停 → 設定 → 回到原來的畫面（記在 SettingsFrom）。
#[derive(States, Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Title,
    LevelSelect,
    /// 劇情模式的選章畫面。
    StorySelect,
    /// 劇情模式一章的開場（開場文字與第 1 段的串場），Enter 才開始走。
    StoryIntro,
    About,
    /// 設定選單；從標題或暫停進來，Esc 回原來的畫面。
    Settings,
    Playing,
    Paused,
    Dead,
    Cleared,
}

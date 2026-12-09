//! 遊戲的高層狀態。

use bevy::prelude::*;

/// 標題 → 關於數據、選關 → 遊玩 ⇄ 暫停；遊玩 → 死亡或過關 → 重來、下一關或回標題。
#[derive(States, Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Title,
    LevelSelect,
    About,
    Playing,
    Paused,
    Dead,
    Cleared,
}

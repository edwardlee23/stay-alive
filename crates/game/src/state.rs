//! 遊戲的高層狀態。

use bevy::prelude::*;

/// 標題 → 遊玩 ⇄ 暫停；遊玩 → 死亡或過關 → 重來或回標題。
#[derive(States, Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Title,
    Playing,
    Paused,
    Dead,
    Cleared,
}

//! 關卡切換：目前選的關卡、選關畫面與結束畫面的按鍵，以及換關時要重建的關卡實體。只放邏輯，不碰渲染。

use crate::state::AppState;
use bevy::prelude::*;
use stay_alive_core::level::level_count;

/// 目前選的關卡（0 起算）。選關畫面的游標也是它。
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentLevel(pub usize);

/// 場景目前建的是哪一關；開新一局時換了關卡才改，畫面層用 resource_changed::<LoadedLevel> 重建關卡實體。
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadedLevel(pub usize);

/// 依關卡產生的實體（道路、建築、號誌桿、HUD 關卡名）；換關時全部移除再依新關卡重建。
#[derive(Component)]
pub struct LevelScoped;

/// 數字鍵 1–9 對應第 1–9 關。
const DIGITS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<CurrentLevel>()
        .init_resource::<LoadedLevel>()
        .add_systems(
            Update,
            (
                title_keys.run_if(in_state(AppState::Title)),
                select_keys.run_if(in_state(AppState::LevelSelect)),
                dead_keys.run_if(in_state(AppState::Dead)),
                cleared_keys.run_if(in_state(AppState::Cleared)),
            ),
        );
}

/// 還有沒有下一關。
pub fn has_next_level(current: usize) -> bool {
    current + 1 < level_count()
}

fn enter_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
}

fn title_keys(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if enter_pressed(&keys) {
        next.set(AppState::LevelSelect);
    }
}

/// ↑↓（或 W/S）選、Enter 開始、數字鍵直接開始該關、Esc 回標題。
fn select_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut current: ResMut<CurrentLevel>,
    mut next: ResMut<NextState<AppState>>,
) {
    let count = level_count();
    if let Some(i) = DIGITS
        .iter()
        .position(|k| keys.just_pressed(*k))
        .filter(|&i| i < count)
    {
        current.set_if_neq(CurrentLevel(i));
        next.set(AppState::Playing);
    } else if enter_pressed(&keys) {
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Title);
    } else if keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::KeyW]) {
        current.set_if_neq(CurrentLevel(current.0.saturating_sub(1)));
    } else if keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::KeyS]) {
        current.set_if_neq(CurrentLevel((current.0 + 1).min(count.saturating_sub(1))));
    }
}

/// 死亡畫面：Enter 重玩同一關、Esc 回標題。
fn dead_keys(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if enter_pressed(&keys) {
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Title);
    }
}

/// 過關畫面：還有下一關時 Enter 進下一關、R 重玩；最後一關 Enter 也是重玩。Esc 回標題。
fn cleared_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut current: ResMut<CurrentLevel>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) {
        if has_next_level(current.0) {
            current.0 += 1;
        }
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::KeyR) {
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Title);
    }
}

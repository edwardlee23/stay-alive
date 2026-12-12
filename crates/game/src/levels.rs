//! 關卡切換：目前選的關卡、選關畫面與結束畫面的按鍵，以及換關時要重建的關卡實體。只放邏輯，不碰渲染。

use crate::audio::UiSound;
use crate::endless::is_levels;
use crate::screens::{DeathTimer, FALL_SECS};
use crate::state::AppState;
use bevy::prelude::*;
use stay_alive_core::level::{level_count, level_index_for_number};

/// 目前選的關卡（0 起算）。選關畫面的游標也是它。
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurrentLevel(pub usize);

/// 場景目前建的是哪一關；開新一局時換了關卡才改，畫面層用 resource_changed::<LoadedLevel> 重建關卡實體。
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadedLevel(pub usize);

/// 依關卡產生的實體（道路、建築、號誌桿、HUD 關卡名）；換關時全部移除再依新關卡重建。
#[derive(Component)]
pub struct LevelScoped;

/// 數字鍵 1–9 對應關卡 id 開頭的編號 1–9，0 對應第 10 關（不是第幾個選項；有的編號可能還沒有關卡）。
const DIGITS: [KeyCode; 10] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
    KeyCode::Digit0,
];

/// 小鍵盤的數字鍵，順序同 DIGITS：與上排數字鍵同義。
const NUMPAD: [KeyCode; 10] = [
    KeyCode::Numpad1,
    KeyCode::Numpad2,
    KeyCode::Numpad3,
    KeyCode::Numpad4,
    KeyCode::Numpad5,
    KeyCode::Numpad6,
    KeyCode::Numpad7,
    KeyCode::Numpad8,
    KeyCode::Numpad9,
    KeyCode::Numpad0,
];

/// 這一幀按下的數字鍵（上排或小鍵盤）代表的編號：1–9 是 1–9，0 是 10。
pub(crate) fn number_pressed(keys: &ButtonInput<KeyCode>) -> Option<u32> {
    DIGITS
        .iter()
        .zip(NUMPAD.iter())
        .position(|(d, n)| keys.just_pressed(*d) || keys.just_pressed(*n))
        .map(|i| i as u32 + 1)
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<CurrentLevel>()
        .init_resource::<LoadedLevel>()
        .init_resource::<DeathTimer>()
        .add_systems(OnEnter(AppState::Dead), reset_death_timer)
        .add_systems(
            Update,
            (
                tick_death_timer.run_if(in_state(AppState::Dead)),
                title_keys.run_if(in_state(AppState::Title)),
                select_keys.run_if(in_state(AppState::LevelSelect)),
                // 無盡生存的死亡與過關按鍵在 endless 外掛。
                dead_keys
                    .run_if(in_state(AppState::Dead))
                    .run_if(death_screen_ready)
                    .run_if(is_levels),
                cleared_keys
                    .run_if(in_state(AppState::Cleared))
                    .run_if(is_levels),
            ),
        );
}

fn reset_death_timer(mut timer: ResMut<DeathTimer>) {
    timer.0 = 0.0;
}

/// 死亡計時放在這裡（不在畫面層），沒有畫面外掛的無頭測試也照樣倒下、照樣擋按鍵。
pub(crate) fn tick_death_timer(time: Res<Time<Real>>, mut timer: ResMut<DeathTimer>) {
    timer.0 += time.delta_secs();
}

/// 倒下結束、死亡畫面的新聞、數據與提示出現了沒有；之前不接受死亡畫面的按鍵（含觸控按鈕送出的），
/// 連按 Enter 也不會跳過宣導內容。
pub(crate) fn death_screen_ready(timer: Res<DeathTimer>) -> bool {
    timer.0 >= FALL_SECS
}

/// 還有沒有下一關。
pub fn has_next_level(current: usize) -> bool {
    current + 1 < level_count()
}

pub(crate) fn enter_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
}

pub(crate) fn title_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) {
        ui.write(UiSound::Confirm);
        next.set(AppState::LevelSelect);
    }
}

/// ↑↓（或 W/S）選、Enter 開始、數字鍵（對應關卡編號）直接開始該關、Esc 回標題。
fn select_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut current: ResMut<CurrentLevel>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    let count = level_count();
    let digit_level = number_pressed(&keys).and_then(level_index_for_number);
    if let Some(i) = digit_level {
        current.set_if_neq(CurrentLevel(i));
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if enter_pressed(&keys) {
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    } else if keys.any_just_pressed([KeyCode::ArrowUp, KeyCode::KeyW]) {
        ui.write(UiSound::Move);
        current.set_if_neq(CurrentLevel(current.0.saturating_sub(1)));
    } else if keys.any_just_pressed([KeyCode::ArrowDown, KeyCode::KeyS]) {
        ui.write(UiSound::Move);
        current.set_if_neq(CurrentLevel((current.0 + 1).min(count.saturating_sub(1))));
    }
}

/// 死亡畫面：Enter 重玩同一關、Esc 回標題。
fn dead_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) {
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    }
}

/// 過關畫面：還有下一關時 Enter 進下一關、R 重玩；最後一關 Enter 也是重玩。Esc 回標題。
fn cleared_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut current: ResMut<CurrentLevel>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) {
        if has_next_level(current.0) {
            current.0 += 1;
        }
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::KeyR) {
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    }
}

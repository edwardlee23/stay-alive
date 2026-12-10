//! 設定選單：標題或暫停畫面放開 O 開啟，↑↓ 選項、←→ 調值（即時生效、每次調整都存檔），Esc 回原來的畫面。
//!
//! 按鍵邏輯（plugin）由 SimPlugin 加入，無頭測試也會跑；畫面（ui_plugin）由畫面外掛加入。

use crate::UiFont;
use crate::audio::UiSound;
use crate::endless::GameMode;
use crate::save::{SettingsRes, SettingsStore, save_settings};
use crate::screens::{line, overlay};
use crate::state::AppState;
use crate::text;
use bevy::prelude::*;
use stay_alive_core::settings::{FOV_RANGE, MOUSE_RANGE, Settings, VOLUME_RANGE};
use std::ops::RangeInclusive;

/// 設定畫面是從哪個畫面進來的；Esc 回到這裡。
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsFrom(pub AppState);

impl Default for SettingsFrom {
    fn default() -> Self {
        SettingsFrom(AppState::Title)
    }
}

/// 設定畫面目前選到第幾項（0 起算）；離開設定畫面時回到第一項。
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsCursor(pub usize);

/// O 是不是在目前的畫面（標題或暫停）按下的；離開這兩個畫面時清掉。
#[derive(Resource, Default)]
struct OPressed(bool);

/// 選項數：視野、走路晃動、音量、滑鼠靈敏度。
const ROWS: usize = 4;
/// 視野角每次調整幾度。
const FOV_STEP: i64 = 5;
/// 音量每次調整幾個百分點。
const VOLUME_STEP: i64 = 10;
/// 滑鼠靈敏度每次調整幾個百分點。
const MOUSE_STEP: i64 = 10;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SettingsFrom>()
        .init_resource::<SettingsCursor>()
        .init_resource::<OPressed>()
        .add_systems(OnExit(AppState::Title), forget_o)
        .add_systems(OnExit(AppState::Paused), forget_o)
        .add_systems(OnExit(AppState::Settings), reset_cursor)
        .add_systems(
            Update,
            (
                // 排在標題其他按鍵之後：同一幀放開 O 又按 Enter、放開 E 或 T 時，設定勝出。
                title_settings_key
                    .after(crate::story::title_story_key)
                    .run_if(in_state(AppState::Title)),
                // 排在暫停畫面的繼續鍵之後：同一幀放開 O 又按 Enter 時，設定勝出。
                pause_settings_key
                    .after(crate::input::paused_keys)
                    .run_if(in_state(AppState::Paused)),
                settings_keys.run_if(in_state(AppState::Settings)),
            ),
        );
}

fn forget_o(mut pressed: ResMut<OPressed>) {
    pressed.0 = false;
}

fn reset_cursor(mut cursor: ResMut<SettingsCursor>) {
    cursor.set_if_neq(SettingsCursor(0));
}

/// 這一幀放開了在目前畫面按下的 O。比照標題的 E、T：等放開才切換，
/// 只認在這個畫面按下的 O，別的畫面就按著、過來才放開的不算。
fn o_released(keys: &ButtonInput<KeyCode>, pressed: &mut OPressed) -> bool {
    if keys.just_pressed(KeyCode::KeyO) {
        pressed.0 = true;
    }
    keys.just_released(KeyCode::KeyO) && std::mem::take(&mut pressed.0)
}

/// 標題畫面放開 O：開設定。同一幀其他標題按鍵改過的模式改回關卡模式，回標題時才一致。
fn title_settings_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut pressed: ResMut<OPressed>,
    mut from: ResMut<SettingsFrom>,
    mut mode: ResMut<GameMode>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if o_released(&keys, &mut pressed) {
        ui.write(UiSound::Confirm);
        from.0 = AppState::Title;
        mode.set_if_neq(GameMode::Levels);
        next.set(AppState::Settings);
    }
}

/// 暫停畫面放開 O：開設定，Esc 回暫停；這一局留著。
fn pause_settings_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut pressed: ResMut<OPressed>,
    mut from: ResMut<SettingsFrom>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if o_released(&keys, &mut pressed) {
        ui.write(UiSound::Confirm);
        from.0 = AppState::Paused;
        next.set(AppState::Settings);
    }
}

/// 數值加上 dir 個 step，夾在範圍內。
fn step_in(v: u32, dir: i64, step: i64, range: &RangeInclusive<u32>) -> u32 {
    (i64::from(v) + dir * step).clamp(i64::from(*range.start()), i64::from(*range.end())) as u32
}

/// 調整第 row 項：dir 是 -1（←）或 1（→）。走路晃動不論方向都切換開關。
pub(crate) fn adjust(s: &mut Settings, row: usize, dir: i64) {
    match row {
        0 => s.fov_deg = step_in(s.fov_deg, dir, FOV_STEP, &FOV_RANGE),
        1 => s.head_bob = !s.head_bob,
        2 => s.volume = step_in(s.volume, dir, VOLUME_STEP, &VOLUME_RANGE),
        _ => s.mouse = step_in(s.mouse, dir, MOUSE_STEP, &MOUSE_RANGE),
    }
}

/// 設定畫面：↑↓ 選項、←→ 調值，值變了就存檔；Esc 回原來的畫面。
pub(crate) fn settings_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut cursor: ResMut<SettingsCursor>,
    mut settings: ResMut<SettingsRes>,
    store: Res<SettingsStore>,
    from: Res<SettingsFrom>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(from.0);
        return;
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        ui.write(UiSound::Move);
        cursor.set_if_neq(SettingsCursor(cursor.0.saturating_sub(1)));
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        ui.write(UiSound::Move);
        cursor.set_if_neq(SettingsCursor((cursor.0 + 1).min(ROWS - 1)));
    }
    let dir = i64::from(keys.just_pressed(KeyCode::ArrowRight))
        - i64::from(keys.just_pressed(KeyCode::ArrowLeft));
    if dir == 0 {
        return;
    }
    // 調整後的音量由音效外掛排在這之後讀，發聲用新的音量。
    ui.write(UiSound::Move);
    let mut s = settings.0;
    adjust(&mut s, cursor.0, dir);
    if s != settings.0 {
        settings.0 = s;
        save_settings(&store.0, &s);
    }
}

/// 設定畫面的一列：第幾項。
#[derive(Component)]
struct SettingsRow(usize);

const SELECTED: Color = Color::srgba(1.0, 0.85, 0.3, 0.25);
const UNSELECTED: Color = Color::NONE;
const KEYS_COLOR: Color = Color::srgb(1.0, 0.85, 0.3);

/// 第 row 項顯示的文字。
fn row_text(s: &Settings, row: usize) -> String {
    match row {
        0 => text::fill(text::SETTINGS_FOV, &[&s.fov_deg.to_string()]),
        1 => text::fill(
            text::SETTINGS_BOB,
            &[if s.head_bob {
                text::SETTINGS_ON
            } else {
                text::SETTINGS_OFF
            }],
        ),
        2 => text::fill(text::SETTINGS_VOLUME, &[&s.volume.to_string()]),
        _ => text::fill(text::SETTINGS_MOUSE, &[&s.mouse.to_string()]),
    }
}

/// 設定選單的畫面：進設定時建立，值或游標變了就更新文字與底色。
pub(crate) fn ui_plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Settings), spawn_settings)
        .add_systems(
            Update,
            refresh_settings.run_if(in_state(AppState::Settings)),
        );
}

fn spawn_settings(
    mut commands: Commands,
    font: Res<UiFont>,
    settings: Res<SettingsRes>,
    cursor: Res<SettingsCursor>,
) {
    // 比暫停畫面（0.6）暗：從暫停進來時背景是明亮的街景，文字要讀得清楚。
    let (mut node, bg) = overlay(0.85);
    node.row_gap = px(10);
    commands
        .spawn((DespawnOnExit(AppState::Settings), node, bg))
        .with_children(|p| {
            p.spawn(line(&font, text::SETTINGS_TITLE, 44.0, Color::WHITE));
            for row in 0..ROWS {
                p.spawn((
                    SettingsRow(row),
                    Text::new(row_text(&settings.0, row)),
                    font.at(28.0),
                    TextColor(Color::WHITE),
                    TextLayout::new(Justify::Center, LineBreak::default()),
                    Node {
                        padding: UiRect::axes(px(20), px(6)),
                        width: px(520),
                        max_width: percent(90),
                        border_radius: BorderRadius::all(px(8)),
                        ..default()
                    },
                    BackgroundColor(if row == cursor.0 {
                        SELECTED
                    } else {
                        UNSELECTED
                    }),
                ));
            }
            p.spawn(line(&font, text::SETTINGS_KEYS, 20.0, KEYS_COLOR));
        });
}

fn refresh_settings(
    settings: Res<SettingsRes>,
    cursor: Res<SettingsCursor>,
    mut rows: Query<(&SettingsRow, &mut Text, &mut BackgroundColor)>,
) {
    if !(settings.is_changed() || cursor.is_changed()) {
        return;
    }
    for (row, mut t, mut bg) in &mut rows {
        let s = row_text(&settings.0, row.0);
        if t.0 != s {
            t.0 = s;
        }
        bg.set_if_neq(BackgroundColor(if row.0 == cursor.0 {
            SELECTED
        } else {
            UNSELECTED
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjust_clamps_and_toggles() {
        let mut s = Settings::default();
        adjust(&mut s, 0, 1);
        assert_eq!(s.fov_deg, 90);
        adjust(&mut s, 1, -1);
        assert!(s.head_bob);
        adjust(&mut s, 2, 1);
        adjust(&mut s, 2, 1);
        adjust(&mut s, 2, 1);
        adjust(&mut s, 2, 1);
        assert_eq!(s.volume, 100);
        for _ in 0..20 {
            adjust(&mut s, 3, -1);
        }
        assert_eq!(s.mouse, 50);
    }

    #[test]
    fn row_text_uses_strings() {
        let s = Settings::default();
        assert_eq!(row_text(&s, 0), "視野 85°");
        assert_eq!(row_text(&s, 1), "走路晃動　關");
        assert_eq!(row_text(&s, 2), "音量 70%");
        assert_eq!(row_text(&s, 3), "滑鼠靈敏度 100%");
    }
}

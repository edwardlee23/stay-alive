//! 輸入：鍵盤與滑鼠（以及觸控的虛擬搖桿與拖曳，見 touch.rs）→ PedInputRes 與鏡頭仰角（靈敏度看滑鼠設定）；
//! 暫停畫面的按鍵；游標鎖定（用過觸控就不鎖）。
//! 標題、選關、選章、死亡與過關畫面的按鍵在 levels.rs、endless.rs 與 story.rs（無頭測試也會跑）。

use crate::audio::UiSound;
use crate::camera::CameraPitch;
use crate::save::SettingsRes;
use crate::sim_plugin::{PedInputRes, SimStep, SimWorld};
use crate::state::AppState;
use crate::touch::{TouchLook, TouchMove, TouchState, touch_inactive};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

/// 滑鼠靈敏度 100% 時，滑鼠每移動一像素轉多少（弧度）。
const MOUSE_SENSITIVITY: f32 = 0.003;
/// 鏡頭仰角上限（弧度），上下各 60 度。
const PITCH_LIMIT: f32 = 60.0 * std::f32::consts::PI / 180.0;

/// 輸入外掛；鏡頭仰角與滑鼠移動量的 resource 自己初始化，無頭測試也能單獨加。
pub fn plugin(app: &mut App) {
    app.init_resource::<CameraPitch>()
        .add_message::<UiSound>()
        .init_resource::<AccumulatedMouseMotion>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<TouchState>()
        .init_resource::<TouchMove>()
        .init_resource::<TouchLook>()
        .add_systems(
            Update,
            (
                walk_and_look
                    .before(SimStep)
                    .run_if(in_state(AppState::Playing)),
                paused_keys.run_if(in_state(AppState::Paused)),
            ),
        )
        // 觸控裝置沒有 pointer lock，也不需要藏游標。
        .add_systems(
            OnEnter(AppState::Playing),
            lock_cursor.run_if(touch_inactive),
        )
        .add_systems(OnExit(AppState::Playing), release_cursor);
    #[cfg(target_arch = "wasm32")]
    app.add_systems(
        Update,
        web::track_pointer_lock.run_if(in_state(AppState::Playing)),
    );
}

/// 網頁版：瀏覽器在玩家按 Esc 時會自己解除 pointer lock，這個按鍵不一定送到頁面，
/// Bevy 也不會更新 CursorOptions 或發失焦事件，所以直接看 document.pointerLockElement。
#[cfg(target_arch = "wasm32")]
mod web {
    use crate::sim_plugin::CursorLocked;
    use crate::state::AppState;
    use bevy::prelude::*;

    /// 鎖定是非同步的：進入遊玩後要先看到鎖上，之後變成沒鎖才算被解除。
    pub fn track_pointer_lock(
        mut locked: ResMut<CursorLocked>,
        mut seen_locked: Local<bool>,
        mut entered: MessageReader<StateTransitionEvent<AppState>>,
    ) {
        if entered.read().any(|t| t.entered == Some(AppState::Playing)) {
            *seen_locked = false;
        }
        let now = web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.pointer_lock_element().is_some());
        if now {
            *seen_locked = true;
        } else if *seen_locked {
            locked.0 = false;
        }
    }
}

/// 滑鼠靈敏度設定（百分比）對應的每像素轉動量（弧度）。
fn mouse_rad_per_px(percent: u32) -> f32 {
    MOUSE_SENSITIVITY * percent as f32 / 100.0
}

fn enter_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
}

#[allow(clippy::too_many_arguments)]
fn walk_and_look(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<AccumulatedMouseMotion>,
    touch_move: Res<TouchMove>,
    mut touch_look: ResMut<TouchLook>,
    touch: Res<TouchState>,
    time: Res<Time>,
    world: Res<SimWorld>,
    settings: Res<SettingsRes>,
    mut input: ResMut<PedInputRes>,
    mut pitch: ResMut<CameraPitch>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    let per_px = mouse_rad_per_px(settings.0.mouse);
    let axis = |pos: KeyCode, neg: KeyCode| {
        f32::from(u8::from(keys.pressed(pos))) - f32::from(u8::from(keys.pressed(neg)))
    };
    // 鍵盤與虛擬搖桿相加，夾在 -1 到 1；沒有觸控時搖桿是 0，和只有鍵盤一樣。
    input.0.forward = (axis(KeyCode::KeyW, KeyCode::KeyS) + touch_move.forward).clamp(-1.0, 1.0);
    input.0.strafe = (axis(KeyCode::KeyD, KeyCode::KeyA) + touch_move.strafe).clamp(-1.0, 1.0);
    // 觸控拖曳和滑鼠移動一樣算，用掉就歸零。網頁版 winit 會把觸控也送成滑鼠移動：
    // 有手指按著或剛觸控過時不採用滑鼠移動量，免得拖曳轉兩倍、推搖桿也轉頭。
    let mouse_delta = if touch.mouse_is_touch() {
        Vec2::ZERO
    } else {
        mouse.delta
    };
    let look = mouse_delta + std::mem::take(&mut touch_look.0);
    // 正值往左轉：Q 往左、E 往右；滑鼠往右（delta.x > 0）往右轉。
    let turn_speed = world.0.ped.profile.turn_speed;
    input.0.turn +=
        axis(KeyCode::KeyQ, KeyCode::KeyE) * turn_speed * time.delta_secs() - look.x * per_px;
    // 仰角只轉鏡頭，不進模擬。
    pitch.0 = (pitch.0 - look.y * per_px).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    // F 收起手機：記到模擬真的走了一步才清掉，畫面比模擬快時也不會漏掉。
    if keys.just_pressed(KeyCode::KeyF) {
        input.0.put_phone_away = true;
    }
    if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Paused);
    }
}

pub(crate) fn paused_keys(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) || buttons.just_pressed(MouseButton::Left) {
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    }
}

fn lock_cursor(mut cursors: Query<&mut CursorOptions>) {
    for mut c in &mut cursors {
        c.visible = false;
        c.grab_mode = CursorGrabMode::Locked;
    }
}

fn release_cursor(mut cursors: Query<&mut CursorOptions>) {
    for mut c in &mut cursors {
        c.visible = true;
        c.grab_mode = CursorGrabMode::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_setting_scales_turn() {
        assert!((mouse_rad_per_px(100) - MOUSE_SENSITIVITY).abs() < 1e-9);
        assert!((mouse_rad_per_px(200) - 2.0 * MOUSE_SENSITIVITY).abs() < 1e-9);
        assert!((mouse_rad_per_px(50) - 0.5 * MOUSE_SENSITIVITY).abs() < 1e-9);
    }
}

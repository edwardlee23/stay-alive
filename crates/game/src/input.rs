//! 輸入：鍵盤與滑鼠 → PedInputRes 與鏡頭仰角；各畫面的按鍵；游標鎖定。

use crate::camera::CameraPitch;
use crate::sim_plugin::{PedInputRes, SimStep, SimWorld};
use crate::state::AppState;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions};

/// 滑鼠每移動一像素轉多少（弧度）。
const MOUSE_SENSITIVITY: f32 = 0.003;
/// 鏡頭仰角上限（弧度），上下各 60 度。
const PITCH_LIMIT: f32 = 60.0 * std::f32::consts::PI / 180.0;

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            walk_and_look
                .before(SimStep)
                .run_if(in_state(AppState::Playing)),
            title_keys.run_if(in_state(AppState::Title)),
            paused_keys.run_if(in_state(AppState::Paused)),
            ending_keys.run_if(round_over),
        ),
    )
    .add_systems(OnEnter(AppState::Playing), lock_cursor)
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

fn round_over(state: Res<State<AppState>>) -> bool {
    matches!(state.get(), AppState::Dead | AppState::Cleared)
}

fn enter_pressed(keys: &ButtonInput<KeyCode>) -> bool {
    keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter])
}

fn walk_and_look(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<AccumulatedMouseMotion>,
    time: Res<Time>,
    world: Res<SimWorld>,
    mut input: ResMut<PedInputRes>,
    mut pitch: ResMut<CameraPitch>,
    mut next: ResMut<NextState<AppState>>,
) {
    let axis = |pos: KeyCode, neg: KeyCode| {
        f32::from(u8::from(keys.pressed(pos))) - f32::from(u8::from(keys.pressed(neg)))
    };
    input.0.forward = axis(KeyCode::KeyW, KeyCode::KeyS);
    input.0.strafe = axis(KeyCode::KeyD, KeyCode::KeyA);
    // 正值往左轉：Q 往左、E 往右；滑鼠往右（delta.x > 0）往右轉。
    let turn_speed = world.0.ped.profile.turn_speed;
    input.0.turn += axis(KeyCode::KeyQ, KeyCode::KeyE) * turn_speed * time.delta_secs()
        - mouse.delta.x * MOUSE_SENSITIVITY;
    // 仰角只轉鏡頭，不進模擬。
    pitch.0 = (pitch.0 - mouse.delta.y * MOUSE_SENSITIVITY).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Paused);
    }
}

fn title_keys(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if enter_pressed(&keys) {
        next.set(AppState::Playing);
    }
}

fn paused_keys(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) || buttons.just_pressed(MouseButton::Left) {
        next.set(AppState::Playing);
    }
}

fn ending_keys(keys: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if enter_pressed(&keys) {
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        next.set(AppState::Title);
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

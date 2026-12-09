//! 無頭整合測試：不開視窗、不渲染，只跑狀態切換與模擬。

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::WindowFocused;
use stay_alive::{AppState, CursorLocked, PedInputRes, Round, SimPlugin, SimWorld};
use stay_alive_core::geom::angle_diff;
use stay_alive_core::sim::{DT, Outcome};
use std::time::Duration;

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, SimPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            DT,
        )));
    app.update();
    app
}

fn state(app: &App) -> AppState {
    *app.world().resource::<State<AppState>>().get()
}

fn sim_time(app: &App) -> f32 {
    app.world().resource::<SimWorld>().0.time
}

fn enter_playing(app: &mut App) {
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Playing);
    app.update();
    assert_eq!(state(app), AppState::Playing);
}

#[test]
fn enters_playing_and_runs() {
    let mut app = app();
    enter_playing(&mut app);
    let start = sim_time(&app);
    for _ in 0..60 {
        app.update();
    }
    assert!(sim_time(&app) - start > 0.9, "time = {}", sim_time(&app));
}

/// 從遊玩中走到右轉車道上等著被撞，直到進入死亡狀態。
fn die(app: &mut App) {
    // 先轉向東（面對斑馬線），再往前走到右轉車道中央（x = 16.5）站著不動等車撞。
    // 開局是暖機後的行人紅燈，主幹道南行車也走 x = 16.5，站在車道上很快就會被撞。
    let yaw = app.world().resource::<SimWorld>().0.ped.yaw;
    app.world_mut().resource_mut::<PedInputRes>().0.turn = angle_diff(0.0, yaw);
    app.update();
    for _ in 0..600 {
        if state(app) != AppState::Playing {
            break;
        }
        let x = app.world().resource::<SimWorld>().0.ped.pos.x;
        app.world_mut().resource_mut::<PedInputRes>().0.forward = if x < 16.5 { 1.0 } else { 0.0 };
        app.update();
    }
    assert_eq!(state(app), AppState::Dead);
}

#[test]
fn walking_into_traffic_goes_to_dead() {
    let mut app = app();
    enter_playing(&mut app);
    die(&mut app);
}

#[test]
fn retry_after_death_starts_a_new_world() {
    let mut app = app();
    enter_playing(&mut app);
    die(&mut app);
    let warm_up = app.world().resource::<SimWorld>().0.level.warm_up;
    let died_at = sim_time(&app);
    assert!(died_at - warm_up > 1.0, "time = {died_at}");
    let round = app.world().resource::<Round>().0;
    enter_playing(&mut app);
    let w = &app.world().resource::<SimWorld>().0;
    assert_eq!(w.outcome, Outcome::Running);
    assert!(
        w.time - warm_up <= 2.0 * DT,
        "新的一局應該從暖機結束（{warm_up} 秒）開始，time = {}",
        w.time
    );
    assert_eq!(app.world().resource::<Round>().0, round + 1);
}

#[test]
fn focus_loss_pauses() {
    let mut app = app();
    enter_playing(&mut app);
    app.world_mut().write_message(WindowFocused {
        window: Entity::PLACEHOLDER,
        focused: false,
    });
    app.update();
    assert_eq!(state(&app), AppState::Paused);
    let t = sim_time(&app);
    for _ in 0..60 {
        app.update();
    }
    assert_eq!(sim_time(&app), t);
}

#[test]
fn cursor_unlock_pauses() {
    let mut app = app();
    enter_playing(&mut app);
    app.update();
    // 網頁版：瀏覽器自己解除了 pointer lock（玩家按 Esc），頁面不一定收到按鍵。
    app.world_mut().resource_mut::<CursorLocked>().0 = false;
    app.update();
    assert_eq!(state(&app), AppState::Paused);
    let t = sim_time(&app);
    for _ in 0..60 {
        app.update();
    }
    assert_eq!(sim_time(&app), t);
    // 繼續遊玩時視為重新鎖定，不會立刻又暫停。
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Playing);
    app.update();
    app.update();
    assert_eq!(state(&app), AppState::Playing);
}

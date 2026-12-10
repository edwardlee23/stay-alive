//! Stay Alive：台灣過馬路。3D 第一人稱遊戲層，負責輸入、畫面與狀態切換。

// Windows 的 release 版不開主控台視窗；debug 建置保留，方便看 log。
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::WindowResolution;
use stay_alive::{GamePlugin, SimPlugin};

fn main() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Stay Alive 台灣過馬路".into(),
                    resolution: WindowResolution::new(1280, 720),
                    // 網頁版讓 canvas 跟著父層（填滿可視區的 body）縮放，矮視窗也看得到上緣的 HUD。
                    // 原生版不受影響。
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                ..default()
            })
            // 素材旁不放 .meta 檔；網頁版不必為每個模型多發一次會 404 的請求。
            .set(AssetPlugin {
                meta_check: AssetMetaCheck::Never,
                ..default()
            }),
    )
    .add_plugins((SimPlugin, GamePlugin));
    #[cfg(debug_assertions)]
    app.add_plugins(debug::plugin);
    app.run();
}

/// 只在 debug 建置：用環境變數讓遊戲直接進入特定情境，方便截圖與手動測試。
///
/// - `STAY_ALIVE_DEBUG_START=1`：跳過標題直接開始。
/// - `STAY_ALIVE_DEBUG_ABOUT=1`：直接開關於數據頁。
/// - `STAY_ALIVE_DEBUG_LEVEL=n`：搭配 START，直接開始編號 n 的關卡（關卡 id 開頭的編號；沒有這關就忽略）。
/// - `STAY_ALIVE_DEBUG_POS=x,y`：開局時把行人放在地面座標 (x, y)。
/// - `STAY_ALIVE_DEBUG_YAW=度`：開局時的朝向（0 朝東、逆時針為正）。
/// - `STAY_ALIVE_DEBUG_WARMUP=秒`：開局前先讓車流跑這麼久（行人不動）。
#[cfg(debug_assertions)]
mod debug {
    use bevy::prelude::*;
    use stay_alive::{AppState, CurrentLevel, SimWorld};
    use stay_alive_core::geom::V2;
    use stay_alive_core::pedestrian::PedInput;

    fn var(name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    pub fn plugin(app: &mut App) {
        app.add_systems(Startup, auto_start)
            .add_systems(OnEnter(AppState::Playing), setup_round);
    }

    fn auto_start(mut next: ResMut<NextState<AppState>>, mut current: ResMut<CurrentLevel>) {
        if let Some(n) = var("STAY_ALIVE_DEBUG_LEVEL").and_then(|s| s.parse::<u32>().ok()) {
            match stay_alive_core::level::level_index_for_number(n) {
                Some(i) => current.0 = i,
                None => warn!("STAY_ALIVE_DEBUG_LEVEL={n}：沒有這個編號的關卡，忽略"),
            }
        }
        if var("STAY_ALIVE_DEBUG_START").is_some() {
            next.set(AppState::Playing);
        } else if var("STAY_ALIVE_DEBUG_ABOUT").is_some() {
            next.set(AppState::About);
        }
    }

    fn setup_round(mut world: ResMut<SimWorld>, mut done: Local<bool>) {
        if *done {
            return;
        }
        *done = true;
        let w = &mut world.0;
        if let Some(secs) = var("STAY_ALIVE_DEBUG_WARMUP").and_then(|s| s.parse::<f32>().ok()) {
            // 暖機時把行人移到地圖角落，免得被撞或擋到禮讓。
            let start = w.ped.pos;
            w.ped.pos = V2::new(1.0, 21.0);
            for _ in 0..(secs / stay_alive_core::sim::DT) as usize {
                w.step(&PedInput::default());
            }
            w.ped.pos = start;
        }
        if let Some((x, y)) = var("STAY_ALIVE_DEBUG_POS").and_then(|s| {
            let (x, y) = s.split_once(',')?;
            Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
        }) {
            w.ped.pos = V2::new(x, y);
        }
        if let Some(deg) = var("STAY_ALIVE_DEBUG_YAW").and_then(|s| s.parse::<f32>().ok()) {
            w.ped.yaw = deg.to_radians();
        }
    }
}

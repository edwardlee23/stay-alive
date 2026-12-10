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
/// - `STAY_ALIVE_DEBUG_ENDLESS=天數`：搭配 START，直接開始無盡生存的第 n 天去程（種子 1，不看解鎖）。
/// - `STAY_ALIVE_DEBUG_STORY=章,段`：搭配 START，直接開始劇情模式第 n 章第 m 段（都 1 起算，超出範圍就忽略）；
///   `select` 直接開選章畫面。
/// - `STAY_ALIVE_DEBUG_POS=x,y`：開局時把行人放在地面座標 (x, y)；`goal` 放在終點（馬上過關），
///   `car` 放在第一台車上（馬上被撞）。
/// - `STAY_ALIVE_DEBUG_YAW=度`：開局時的朝向（0 朝東、逆時針為正）。
/// - `STAY_ALIVE_DEBUG_WARMUP=秒`：開局前先讓車流跑這麼久（行人不動）。
/// - `STAY_ALIVE_DEBUG_PAUSE=1`：搭配 START，開局後直接暫停。
/// - `STAY_ALIVE_DEBUG_SETTINGS=1`：直接開設定畫面；搭配 START 時從暫停畫面進入，否則從標題進入。
#[cfg(debug_assertions)]
mod debug {
    use bevy::prelude::*;
    use stay_alive::{AppState, CurrentLevel, GameMode, SettingsFrom, SimWorld};
    use stay_alive_core::endless::{Leg, Run};
    use stay_alive_core::geom::V2;
    use stay_alive_core::pedestrian::PedInput;

    fn var(name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    /// auto_start 真的直接開始了第一局（START 生效）；setup_round 用掉。
    #[derive(Resource, Default)]
    struct AutoStarted(bool);

    /// 第一局開局後要從暫停畫面開設定；open_settings_from_pause 用掉。
    #[derive(Resource, Default)]
    struct OpenSettingsOnPause(bool);

    pub fn plugin(app: &mut App) {
        app.init_resource::<AutoStarted>()
            .init_resource::<OpenSettingsOnPause>()
            .add_systems(Startup, auto_start)
            .add_systems(OnEnter(AppState::Playing), setup_round)
            .add_systems(OnEnter(AppState::Paused), open_settings_from_pause);
    }

    /// START 直接開的第一局搭配 SETTINGS：那一局跳到暫停後開設定；玩家自己暫停的不算。
    fn open_settings_from_pause(
        mut next: ResMut<NextState<AppState>>,
        mut from: ResMut<SettingsFrom>,
        mut open: ResMut<OpenSettingsOnPause>,
    ) {
        if !std::mem::take(&mut open.0) {
            return;
        }
        from.0 = AppState::Paused;
        next.set(AppState::Settings);
    }

    fn auto_start(
        mut next: ResMut<NextState<AppState>>,
        mut current: ResMut<CurrentLevel>,
        mut mode: ResMut<GameMode>,
        mut from: ResMut<SettingsFrom>,
        mut started: ResMut<AutoStarted>,
    ) {
        if let Some(day) = var("STAY_ALIVE_DEBUG_ENDLESS").and_then(|s| s.parse::<u32>().ok()) {
            *mode = GameMode::Endless(Run {
                seed: 1,
                day: day.max(1),
                leg: Leg::Outbound,
            });
        }
        if let Some(n) = var("STAY_ALIVE_DEBUG_LEVEL").and_then(|s| s.parse::<u32>().ok()) {
            match stay_alive_core::level::level_index_for_number(n) {
                Some(i) => current.0 = i,
                None => warn!("STAY_ALIVE_DEBUG_LEVEL={n}：沒有這個編號的關卡，忽略"),
            }
        }
        match var("STAY_ALIVE_DEBUG_STORY").as_deref() {
            Some("select") => {
                next.set(AppState::StorySelect);
                return;
            }
            Some(s) => match story_leg(s) {
                Some((chapter, leg)) => *mode = GameMode::Story { chapter, leg },
                None => warn!("STAY_ALIVE_DEBUG_STORY={s}：沒有這一章或這一段，忽略"),
            },
            None => {}
        }
        if var("STAY_ALIVE_DEBUG_START").is_some() {
            next.set(AppState::Playing);
            started.0 = true;
        } else if var("STAY_ALIVE_DEBUG_ABOUT").is_some() {
            next.set(AppState::About);
        } else if var("STAY_ALIVE_DEBUG_SETTINGS").is_some() {
            from.0 = AppState::Title;
            next.set(AppState::Settings);
        }
    }

    /// 「章,段」（1 起算）換成 0 起算的章與段；章節檔沒有這一章或這一段就回 None。
    fn story_leg(s: &str) -> Option<(usize, usize)> {
        let (c, l) = s.split_once(',')?;
        let (c, l) = (
            c.trim().parse::<usize>().ok()?.checked_sub(1)?,
            l.trim().parse::<usize>().ok()?.checked_sub(1)?,
        );
        let story = stay_alive_core::story::load_story().ok()?;
        (l < story.chapters.get(c)?.legs.len()).then_some((c, l))
    }

    fn setup_round(
        mut world: ResMut<SimWorld>,
        mut next: ResMut<NextState<AppState>>,
        mut started: ResMut<AutoStarted>,
        mut open_settings: ResMut<OpenSettingsOnPause>,
        mut done: Local<bool>,
    ) {
        if *done {
            return;
        }
        *done = true;
        // 只有 auto_start 直接開的第一局才跳暫停或設定；從標題自己開始玩的不算。
        if std::mem::take(&mut started.0) {
            let settings = var("STAY_ALIVE_DEBUG_SETTINGS").is_some();
            if settings || var("STAY_ALIVE_DEBUG_PAUSE").is_some() {
                next.set(AppState::Paused);
                open_settings.0 = settings;
            }
        }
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
        match var("STAY_ALIVE_DEBUG_POS").as_deref() {
            Some("goal") => w.ped.pos = w.level().goal.center(),
            Some("car") => {
                if let Some(v) = w.vehicles.first() {
                    w.ped.pos = v.obb().center;
                }
            }
            Some(s) => {
                if let Some((x, y)) = s
                    .split_once(',')
                    .and_then(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
                {
                    w.ped.pos = V2::new(x, y);
                }
            }
            None => {}
        }
        if let Some(deg) = var("STAY_ALIVE_DEBUG_YAW").and_then(|s| s.parse::<f32>().ok()) {
            w.ped.yaw = deg.to_radians();
        }
    }
}

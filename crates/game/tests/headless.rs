//! 無頭整合測試：不開視窗、不渲染，只跑狀態切換與模擬。

use bevy::input::mouse::MouseMotion;
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::WindowFocused;
use stay_alive::save::{SettingsRes, SettingsStore, load, load_settings};
use stay_alive::{
    AboutPage, AppState, CurbStone, CurrentLevel, CursorLocked, Facts, GameMode, Headlight,
    LevelScenePlugin, LevelScoped, LoadedLevel, MAX_HEADLIGHTS, PedInputRes, PedSignalPost,
    ProgressRes, RampBand, ReverseLight, Round, SaveStore, SceneMaterials, SimPlugin, SimWorld,
    StreetLamp, StreetLampLight, TOUCH_FALLBACK_VIEWPORT, Tex, TouchButtonUi, TouchButtons,
    TouchState, VehicleTag, WheelchairHands, about_pages, camera_plugin, input_plugin,
    screens_plugin, touch_ui_plugin, vehicles_plugin, yaw_to_rotation,
};
use stay_alive_core::endless::{Leg, Run};
use stay_alive_core::geom::{V2, angle_diff};
use stay_alive_core::level::{level_count, level_number_at, load_level_at};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::progress::Progress;
use stay_alive_core::score::Score;
use stay_alive_core::settings::Settings;
use stay_alive_core::sim::{DT, Outcome};
use stay_alive_core::story::load_story;
use stay_alive_core::vehicle::Phase;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn app() -> App {
    let mut app = App::new();
    // 測試不碰玩家真正的存檔。
    app.insert_resource(SaveStore::Memory(Default::default()));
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
    let warm_up = app.world().resource::<SimWorld>().0.level().warm_up;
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

/// 按一下鍵再放開：第一幀 just_pressed，第二幀 just_released，第三幀套用狀態轉換。
/// 無頭 App 沒有 InputPlugin，每幀結束時自己清掉 just_pressed／just_released。
fn press(app: &mut App, key: KeyCode) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(key);
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(key);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.update();
}

fn current_level(app: &App) -> usize {
    app.world().resource::<CurrentLevel>().0
}

/// 有第 2 關時選第 2 關，否則選第 1 關；回傳 (按鍵, 關卡索引)。
fn other_level() -> (KeyCode, usize) {
    if level_count() >= 2 {
        (KeyCode::Digit2, 1)
    } else {
        (KeyCode::Digit1, 0)
    }
}

/// 關卡 id 開頭的數字編號（與遊戲同一套解析）。
fn number_of(index: usize) -> u32 {
    level_number_at(index).unwrap()
}

#[test]
fn title_enter_opens_level_select() {
    let mut app = app();
    assert_eq!(state(&app), AppState::Title);
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
}

#[test]
fn select_second_level_starts_it() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    let (key, index) = other_level();
    press(&mut app, key);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(current_level(&app), index);
    let expected = load_level_at(index).unwrap().id;
    assert_eq!(app.world().resource::<SimWorld>().0.level().id, expected);
}

#[test]
fn clearing_advances_to_next_level() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::Playing);
    // 把行人放進終點，下一步模擬就過關。
    {
        let mut world = app.world_mut().resource_mut::<SimWorld>();
        let goal = world.0.level().goal.center();
        world.0.ped.pos = goal;
    }
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(state(&app), AppState::Cleared);
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    let expected = if level_count() >= 2 { 1 } else { 0 };
    assert_eq!(current_level(&app), expected);
    let id = load_level_at(expected).unwrap().id;
    assert_eq!(app.world().resource::<SimWorld>().0.level().id, id);
}

/// 把行人放進終點，幾步內進入過關狀態。
fn clear_current(app: &mut App) {
    {
        let mut world = app.world_mut().resource_mut::<SimWorld>();
        let goal = world.0.level().goal.center();
        world.0.ped.pos = goal;
    }
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(state(app), AppState::Cleared);
}

#[test]
fn clearing_level_records_progress() {
    let mut app = app();
    assert!(app.world().resource::<ProgressRes>().0.cleared.is_empty());
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    clear_current(&mut app);
    let progress = &app.world().resource::<ProgressRes>().0;
    assert!(
        progress.cleared.contains("01-right-turn"),
        "{:?}",
        progress.cleared
    );
    let saved = load(app.world().resource::<SaveStore>());
    assert!(saved.cleared.contains("01-right-turn"), "{saved:?}");
}

/// 同一關過第二次不再寫入存檔。
#[test]
fn clearing_same_level_again_does_not_save() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    clear_current(&mut app);
    let SaveStore::Memory(slot) = app.world().resource::<SaveStore>().clone() else {
        panic!("測試應該用記憶體存檔");
    };
    assert!(slot.lock().unwrap().is_some(), "第一次過關要寫入");
    *slot.lock().unwrap() = None;
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    clear_current(&mut app);
    assert!(slot.lock().unwrap().is_none(), "已經過過的關不該再寫入");
}

/// 標題畫面的無盡生存提示要跟著解鎖狀態變。
#[test]
fn title_shows_lock_state() {
    const LOCKED: &str = "無盡生存：破完全部關卡後解鎖";
    const HINT: &str = "E 無盡生存";
    let mut app = scene_app();
    app.init_resource::<UiScale>().add_plugins(screens_plugin);
    // 外掛加在第一次狀態轉換之後：重進一次標題，讓標題畫面重建。
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelSelect);
    app.update();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    let texts = all_texts(&mut app);
    assert!(texts.iter().any(|t| t == LOCKED), "{texts:?}");
    assert!(!texts.iter().any(|t| t == HINT), "{texts:?}");

    // 全部關卡都過過之後重進標題。
    {
        let mut progress = app.world_mut().resource_mut::<ProgressRes>();
        for i in 0..level_count() {
            progress.0.mark_cleared(&load_level_at(i).unwrap().id);
        }
    }
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    let texts = all_texts(&mut app);
    assert!(texts.iter().any(|t| t == HINT), "{texts:?}");
    assert!(!texts.iter().any(|t| t == LOCKED), "{texts:?}");
}

fn all_texts(app: &mut App) -> Vec<String> {
    let w = app.world_mut();
    w.query::<&Text>().iter(w).map(|t| t.0.clone()).collect()
}

#[test]
fn death_enter_retries_same_level() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    die(&mut app);
    wait_death_screen(&mut app);
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(current_level(&app), 0);
}

/// 倒下期間（死亡畫面的新聞、數據、提示出現前）按 Enter、Esc 都不離開死亡畫面；出現後才接受。
fn assert_dead_keys_wait_for_fall(app: &mut App) {
    press(app, KeyCode::Enter);
    assert_eq!(state(app), AppState::Dead, "倒下中按 Enter 不能跳走");
    press(app, KeyCode::Escape);
    assert_eq!(state(app), AppState::Dead, "倒下中按 Esc 不能跳走");
    wait_death_screen(app);
    press(app, KeyCode::Enter);
    assert_eq!(state(app), AppState::Playing);
}

#[test]
fn levels_death_keys_wait_for_fall() {
    let mut app = story_app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    die_under_car(&mut app);
    assert_dead_keys_wait_for_fall(&mut app);
}

#[test]
fn endless_death_keys_wait_for_fall() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    assert!(matches!(mode(&app), GameMode::Endless(_)));
    die_under_car(&mut app);
    assert_dead_keys_wait_for_fall(&mut app);
}

#[test]
fn story_death_keys_wait_for_fall() {
    let mut app = story_app();
    start_chapter(&mut app, 0);
    die_under_car(&mut app);
    assert_dead_keys_wait_for_fall(&mut app);
}

#[test]
fn about_opens_and_returns() {
    let mut app = app();
    press(&mut app, KeyCode::KeyI);
    assert_eq!(state(&app), AppState::About);
    assert_eq!(app.world().resource::<AboutPage>().0, 0);
    // 往左不會小於 0。
    press(&mut app, KeyCode::ArrowLeft);
    assert_eq!(app.world().resource::<AboutPage>().0, 0);
    // 一直往右翻，停在最後一頁。
    let n = app.world().resource::<Facts>().0.facts.len();
    let last = about_pages(n) - 1;
    for _ in 0..last + 3 {
        press(&mut app, KeyCode::ArrowRight);
    }
    assert_eq!(app.world().resource::<AboutPage>().0, last);
    press(&mut app, KeyCode::KeyA);
    assert_eq!(
        app.world().resource::<AboutPage>().0,
        last.saturating_sub(1)
    );
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    // 再進來從第 1 頁開始。
    press(&mut app, KeyCode::KeyI);
    assert_eq!(app.world().resource::<AboutPage>().0, 0);
}

/// 可以建場景的無頭 App：沒有渲染，但有素材容器，場景與 HUD 的關卡實體會真的產生。
fn scene_app() -> App {
    scene_app_at(None)
}

/// 帶場景的無頭 App；給 Some(i) 時開機就直接建第 i 個關卡，不經過換關。
fn scene_app_at(level: Option<usize>) -> App {
    scene_app_with(level, SaveStore::Memory(Default::default()))
}

/// 帶場景的無頭 App，存檔用指定的 store。
fn scene_app_with(level: Option<usize>, store: SaveStore) -> App {
    let mut app = App::new();
    app.insert_resource(store);
    app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Font>()
        .init_asset::<WorldAsset>()
        .add_plugins((SimPlugin, LevelScenePlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            DT,
        )));
    if let Some(i) = level {
        app.insert_resource(CurrentLevel(i))
            .insert_resource(LoadedLevel(i))
            .insert_resource(SimWorld(stay_alive::sim_plugin::new_world(i, 0)));
    }
    app.update();
    app
}

/// 同 story_app，另有第一人稱鏡頭（鏡頭外掛要在第一次 update 前加，開機時才會產生鏡頭）。
fn story_camera_app() -> App {
    let mut app = App::new();
    app.insert_resource(SaveStore::Memory(Default::default()));
    app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Font>()
        .init_asset::<WorldAsset>()
        .add_plugins((SimPlugin, LevelScenePlugin, camera_plugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            DT,
        )));
    app.update();
    app.init_resource::<UiScale>().add_plugins(screens_plugin);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelSelect);
    app.update();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    app
}

/// 輪椅的手（鏡頭底下的子實體）現在的可見性與零件數。
fn hands(app: &mut App) -> (Visibility, usize) {
    let w = app.world_mut();
    let (v, children) = w
        .query_filtered::<(&Visibility, Option<&Children>), With<WheelchairHands>>()
        .single(w)
        .expect("鏡頭底下要有一組輪椅的手");
    (*v, children.map_or(0, |c| c.len()))
}

fn scoped_count(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<Entity, With<LevelScoped>>()
        .iter(app.world())
        .count()
}

fn post_count(app: &mut App) -> usize {
    app.world_mut()
        .query_filtered::<Entity, With<PedSignalPost>>()
        .iter(app.world())
        .count()
}

fn hud_titles(app: &mut App) -> Vec<String> {
    // 標題文字是 LevelScoped 根實體的子物件。
    let w = app.world_mut();
    let roots: Vec<Entity> = w
        .query_filtered::<Entity, With<LevelScoped>>()
        .iter(w)
        .collect();
    let mut q = w.query::<(&Text, &ChildOf)>();
    q.iter(w)
        .filter(|(_, p)| roots.contains(&p.parent()))
        .map(|(t, _)| t.0.clone())
        .collect()
}

/// 第 1、2 關幾何相同，所以改成第 1 關換到第 5 關（無行人號誌）：實體數、號誌桿數與 HUD 關卡名都要跟著變。
#[test]
fn switching_level_rebuilds_scene() {
    let idx5 = (0..level_count())
        .find(|&i| number_of(i) == 5)
        .expect("要有第 5 關");
    let title5 = load_level_at(idx5).unwrap().title;
    // 開機就直接建第 5 關的 App 當基準（不經過換關，換關時從不重建的話兩邊才會不同）。
    let mut fresh = scene_app_at(Some(idx5));
    let expected = scoped_count(&mut fresh);
    assert!(expected > 0, "場景應該有關卡實體");
    assert_eq!(post_count(&mut fresh), 0, "第 5 關沒有行人號誌，不放號誌桿");

    // 先玩第 1 關，回標題再選第 5 關。
    let mut app = scene_app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    let first = scoped_count(&mut app);
    assert!(first > 0);
    assert!(post_count(&mut app) > 0, "第 1 關有行人號誌桿");
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit5);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(scoped_count(&mut app), expected);
    assert_ne!(expected, first, "第 5 關與第 1 關的實體數應該不同");
    assert_eq!(post_count(&mut app), 0);
    assert_eq!(hud_titles(&mut app), vec![title5]);
}

/// 選關數字鍵對應 id 開頭的編號：按 5 開 05-no-signal、按 9 開 09-reversing、按 0 開第 10 關。
#[test]
fn digit_matches_level_number() {
    for (key, want) in [
        (KeyCode::Digit5, "05-no-signal"),
        (KeyCode::Digit7, "07-parked-van"),
        (KeyCode::Digit8, "08-no-sidewalk"),
        (KeyCode::Digit9, "09-reversing"),
        (KeyCode::Digit0, "10-night"),
    ] {
        let mut app = app();
        press(&mut app, KeyCode::Enter);
        press(&mut app, key);
        assert_eq!(state(&app), AppState::Playing, "{want}");
        let id = app.world().resource::<SimWorld>().0.level().id.clone();
        assert_eq!(id, want);
    }
}

/// 小鍵盤的數字鍵與上排數字鍵同義（Numpad0 也是第 10 關）。
#[test]
fn numpad_digit_matches_level_number() {
    for (key, want) in [
        (KeyCode::Numpad3, "03-arcade"),
        (KeyCode::Numpad0, "10-night"),
    ] {
        let mut app = app();
        press(&mut app, KeyCode::Enter);
        press(&mut app, key);
        assert_eq!(state(&app), AppState::Playing, "{want}");
        let id = app.world().resource::<SimWorld>().0.level().id.clone();
        assert_eq!(id, want);
    }
}

/// 第 7–9 關加入前已經解鎖無盡生存的舊存檔：讀進來後標題畫面仍顯示無盡生存可玩。
#[test]
fn old_unlocked_save_keeps_endless() {
    const HINT: &str = "E 無盡生存";
    let old = r#"(version: 1, cleared: ["01-right-turn", "02-left-turn", "03-arcade", "04-short-green", "05-no-signal", "06-big-vehicle"], best_days: 3)"#;
    let store = SaveStore::Memory(Arc::new(Mutex::new(Some(old.to_string()))));
    let mut app = scene_app_with(None, store);
    assert!(
        app.world().resource::<ProgressRes>().0.endless_unlocked(),
        "舊存檔已解鎖，加了新關卡也不該重新上鎖"
    );
    app.init_resource::<UiScale>().add_plugins(screens_plugin);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelSelect);
    app.update();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    let texts = all_texts(&mut app);
    assert!(texts.iter().any(|t| t == HINT), "{texts:?}");
}

/// 選關畫面放得進設計解析度的 720 像素高：在支援的最窄視窗比例下，依內嵌字型的實際字寬
/// 估算每關標題與簡介折成幾行（中文逐字可斷、英數字連在一起不斷），目前全部關卡，
/// 以及每關再多一行字（例如最佳分數）時都要放得下。Bevy 無頭測試不排版，這是依版面數字的估算。
#[test]
fn level_select_fits_screen() {
    use stay_alive::select_layout as sl;
    assert!(level_count() >= 9);
    // 用遊戲實際內嵌的字型（之後換成子集也跟著換）。
    let face = ttf_parser::Face::parse(stay_alive::FONT, 0).expect("字型應該能解析");
    let em = face.units_per_em() as f32;
    let advance = |c: char, size: f32| {
        face.glyph_index(c)
            .and_then(|g| face.glyph_hor_advance(g))
            .unwrap_or_else(|| panic!("遊戲字型沒有 {c:?} 的字形，無法估算字寬")) as f32
            * size
            / em
    };
    // 貪婪折行：英數字連成一塊不斷，其他字元各自一塊。
    let lines = |s: &str, size: f32, width: f32| -> usize {
        let mut chunks: Vec<f32> = Vec::new();
        let mut word = false;
        for c in s.chars() {
            let w = advance(c, size);
            if c.is_ascii_alphanumeric() && word {
                *chunks.last_mut().unwrap() += w;
            } else {
                chunks.push(w);
            }
            word = c.is_ascii_alphanumeric();
        }
        let (mut n, mut x) = (1, 0.0);
        for w in chunks {
            if x > 0.0 && x + w > width {
                n += 1;
                x = 0.0;
            }
            x += w;
        }
        n
    };
    // 觸控啟用時右側是觸控按鈕直排，格子區只用左邊；兩種情況都要放得下。
    for touch in [false, true] {
        let screen = stay_alive::design_height() * sl::NARROWEST_ASPECT;
        let cell = sl::cell_text_width(screen, touch);
        let full = sl::full_text_width(screen, touch);
        let keys = lines(sl::KEYS_TEXT, sl::KEYS_SIZE, full);
        assert_eq!(lines(sl::TITLE_TEXT, sl::TITLE_SIZE, full), 1);
        for extra in [0, 1] {
            let cells: Vec<(usize, usize)> = (0..level_count())
                .map(|i| {
                    let lv = load_level_at(i).unwrap();
                    (
                        lines(&lv.title, sl::ROW_TITLE, cell),
                        lines(&lv.intro, sl::ROW_LINE, cell) + extra,
                    )
                })
                .collect();
            let h = sl::height(&cells, keys);
            assert!(
                h <= stay_alive::design_height(),
                "觸控 {touch}、{} 關、每關多 {extra} 行：選關畫面高 {h}（每關行數 {cells:?}、按鍵說明 {keys} 行），超過 {}",
                level_count(),
                stay_alive::design_height()
            );
        }
    }
}

/// 觸控啟用時，選關畫面右側讓出觸控按鈕直排的寬度：外框右邊 padding 是畫面寬的 TOUCH_RESERVED，
/// 每顆觸控按鈕都在那一段裡，不蓋到右邊那一欄（目前第 6–10 關）的文字；觸控關掉時恢復一般 padding。
#[test]
fn level_select_leaves_room_for_touch_buttons() {
    use stay_alive::select_layout as sl;
    let mut app = scene_app();
    app.init_resource::<UiScale>()
        .add_plugins((screens_plugin, touch_ui_plugin));
    app.world_mut().resource_mut::<TouchState>().active = true;
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    app.update();
    let right = |app: &mut App| {
        app.world_mut()
            .query_filtered::<&Node, With<stay_alive::LevelSelectRoot>>()
            .single(app.world())
            .expect("選關畫面的外框")
            .padding
            .right
    };
    assert_eq!(right(&mut app), Val::Percent(sl::TOUCH_RESERVED * 100.0));
    let buttons = &app.world().resource::<TouchButtons>().0;
    assert!(!buttons.is_empty());
    for b in buttons {
        assert!(
            b.rect.min.x >= 1.0 - sl::TOUCH_RESERVED,
            "觸控按鈕 {} 在 x {} 起，伸進選關格子區",
            b.label,
            b.rect.min.x
        );
    }
    app.world_mut().resource_mut::<TouchState>().active = false;
    app.update();
    assert_eq!(right(&mut app), Val::Px(sl::OVERLAY_PAD));
}

/// 第 9 關：倒車中的車亮倒車燈，停在格子裡的車不亮。
#[test]
fn reversing_car_shows_reverse_lights() {
    let idx9 = (0..level_count())
        .find(|&i| number_of(i) == 9)
        .expect("要有第 9 關");
    let mut app = scene_app_at(Some(idx9));
    app.add_plugins(vehicles_plugin);
    app.world_mut().run_schedule(Startup);
    app.update();
    let lit = |app: &mut App| {
        let w = app.world_mut();
        let mut q = w.query_filtered::<&Visibility, With<ReverseLight>>();
        let all: Vec<Visibility> = q.iter(w).copied().collect();
        (
            all.len(),
            all.iter().filter(|v| **v != Visibility::Hidden).count(),
        )
    };
    let cars = app.world().resource::<SimWorld>().0.vehicles.len();
    assert!(cars > 0);
    assert_eq!(lit(&mut app), (cars, 0), "停著的車不亮倒車燈");
    app.world_mut().resource_mut::<SimWorld>().0.vehicles[0].phase = Phase::Reversing { hold: 1.0 };
    app.update();
    assert_eq!(lit(&mut app), (cars, 1), "倒車中的那一台要亮");
}

fn level_index(number: u32) -> usize {
    (0..level_count())
        .find(|&i| number_of(i) == number)
        .unwrap_or_else(|| panic!("要有第 {number} 關"))
}

fn count_with<T: Component>(app: &mut App) -> usize {
    let w = app.world_mut();
    w.query_filtered::<Entity, With<T>>().iter(w).count()
}

/// 天空夠不夠暗：sRGB 三個分量加起來。
fn sky_brightness(app: &App) -> f32 {
    let c = app.world().resource::<ClearColor>().0.to_srgba();
    c.red + c.green + c.blue
}

/// 第 10 關是夜間：每盞路燈都有燈桿，只有沒壞的有光源；天空是夜色。換回白天的關卡，天空與路燈都換回來。
#[test]
fn night_level_has_street_lamps_and_dark_sky() {
    let idx = level_index(10);
    let mut app = scene_app_at(Some(idx));
    let lights = load_level_at(idx).unwrap().night.unwrap().lights;
    let working = lights.iter().filter(|l| !l.broken).count();
    assert!(working < lights.len(), "要有壞掉的路燈");
    assert_eq!(count_with::<StreetLamp>(&mut app), lights.len());
    assert_eq!(count_with::<StreetLampLight>(&mut app), working);
    assert!(sky_brightness(&app) < 0.5, "夜間天空要暗");
    // 從選關畫面換到白天的第 1 關：重建場景。
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(app.world().resource::<LoadedLevel>().0, 0);
    assert_eq!(count_with::<StreetLamp>(&mut app), 0);
    assert_eq!(count_with::<StreetLampLight>(&mut app), 0);
    assert!(sky_brightness(&app) > 1.5, "白天天空要亮");
}

/// 路燈光源照到地面的範圍和 core 的照亮半徑一致（差不到半公尺）：畫面亮的地方就是駕駛看得到人的地方。
#[test]
fn street_lamp_light_matches_core_radius() {
    let idx = level_index(10);
    let mut app = scene_app_at(Some(idx));
    let radius = load_level_at(idx)
        .unwrap()
        .night
        .unwrap()
        .lights
        .iter()
        .map(|l| l.radius)
        .fold(0.0_f32, f32::max);
    let w = app.world_mut();
    let mut q = w.query_filtered::<(&PointLight, &Transform), With<StreetLampLight>>();
    let lights: Vec<(PointLight, Transform)> = q.iter(w).map(|(l, t)| (*l, *t)).collect();
    assert!(!lights.is_empty());
    for (l, t) in lights {
        let h = t.translation.y;
        let reach = (l.range * l.range - h * h).max(0.0).sqrt();
        assert!(
            (reach - radius).abs() <= 0.5,
            "路燈照到地面 {reach} 公尺，core 的照亮半徑 {radius} 公尺"
        );
    }
}

/// 選關的按鍵說明告訴玩家數字鍵 0 是第 10 關。
#[test]
fn level_select_keys_explain_zero() {
    assert!(level_count() >= 10);
    assert!(
        stay_alive::select_layout::KEYS_TEXT.contains("0：第 10 關"),
        "{}",
        stay_alive::select_layout::KEYS_TEXT
    );
}

/// 夜間每台車都有車燈，但真的照亮路面的聚光燈最多只開 MAX_HEADLIGHTS 個（網頁版 WebGL2 的燈數預算）；
/// 白天的車沒有車燈。
#[test]
fn night_headlights_are_capped() {
    let lit = |app: &mut App| {
        let w = app.world_mut();
        let mut q = w.query_filtered::<&Visibility, With<Headlight>>();
        let all: Vec<Visibility> = q.iter(w).copied().collect();
        (
            all.len(),
            all.iter().filter(|v| **v != Visibility::Hidden).count(),
        )
    };
    let mut app = scene_app_at(Some(level_index(10)));
    app.add_plugins(vehicles_plugin);
    app.world_mut().run_schedule(Startup);
    app.update();
    // 讓車流跑到場上的車比上限多。
    for _ in 0..3600 {
        if app.world().resource::<SimWorld>().0.vehicles.len() > MAX_HEADLIGHTS {
            break;
        }
        app.world_mut()
            .resource_mut::<SimWorld>()
            .0
            .step(&Default::default());
    }
    app.update();
    let cars = app.world().resource::<SimWorld>().0.vehicles.len();
    assert!(
        cars > MAX_HEADLIGHTS,
        "要有比上限多的車才測得出上限（{cars} 台）"
    );
    assert_eq!(lit(&mut app), (cars, MAX_HEADLIGHTS));

    let mut day = scene_app_at(Some(0));
    day.add_plugins(vehicles_plugin);
    day.world_mut().run_schedule(Startup);
    day.update();
    assert!(!day.world().resource::<SimWorld>().0.vehicles.is_empty());
    assert_eq!(lit(&mut day), (0, 0), "白天不開車燈");
}

/// 換關時舊關卡的實體要先移除：假裝場景建的是別關，再進第 1 關，數量不能變成兩份。
#[test]
fn rebuild_does_not_duplicate_level_entities() {
    let mut app = scene_app();
    let expected = scoped_count(&mut app);
    assert!(expected > 0, "開機時就該建好目前關卡的場景");
    app.world_mut().resource_mut::<LoadedLevel>().0 = usize::MAX;
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(app.world().resource::<LoadedLevel>().0, 0);
    assert_eq!(scoped_count(&mut app), expected);
}

/// 只有一條轉彎大客車路線的測試關卡：右轉半徑 8 公尺的弧線，綠燈一直亮。
const BUS_TURN_LEVEL: &str = r#"(
    id: "99-bus-turn",
    title: "測試：大客車轉彎",
    intro: "測試",
    size: (x: 40, y: 40),
    start: (x: 2, y: 38),
    goal: (min: (x: 36, y: 36), max: (x: 40, y: 40)),
    blocked: [],
    sidewalks: [],
    crosswalks: [],
    occluders: [],
    signal: (
        cycle: 60.0,
        ped_green: (0.0, 20.0),
        ped_flash_last: 8.0,
        car_groups: [(green: (0.0, 60.0), yellow: 0.0)],
    ),
    spawners: [
        (
            kind: bus,
            route: [(x: -30, y: 10), (x: 15, y: 10), (x: 17.07, y: 10.27), (x: 19, y: 11.07), (x: 20.66, y: 12.34), (x: 21.93, y: 14), (x: 22.73, y: 15.93), (x: 23, y: 18), (x: 23, y: 70)],
            speed: 8.0,
            interval: (3.0, 3.0),
            yield_chance: 0.0,
            signal_group: 0,
            stop_line: 100.0,
            death: jaywalk,
        ),
    ],
    seed: 1,
)"#;

/// 大客車的畫面（位置與朝向）要等於 core 的 obb()，轉彎時車身才會跟著內輪差掃過去。
#[test]
fn bus_mesh_follows_obb() {
    let mut app = scene_app();
    // Startup 已經跑過了，外掛的素材要手動補載入。
    app.add_plugins(vehicles_plugin);
    app.world_mut().run_schedule(Startup);
    let level = stay_alive_core::level::load_level(BUS_TURN_LEVEL).expect("測試關卡應該合法");
    app.world_mut().resource_mut::<SimWorld>().0 =
        stay_alive_core::sim::World::new(level, stay_alive_core::pedestrian::Profile::ADULT);
    let mut checked = 0;
    for _ in 0..2400 {
        app.world_mut()
            .resource_mut::<SimWorld>()
            .0
            .step(&Default::default());
        app.update();
        let bodies: Vec<(u64, stay_alive_core::geom::Obb)> = app
            .world()
            .resource::<SimWorld>()
            .0
            .vehicles
            .iter()
            .map(|v| (v.id, v.obb()))
            .collect();
        let mut q = app.world_mut().query::<(Entity, &VehicleTag, &Transform)>();
        let tagged: Vec<(Entity, u64, Transform)> = q
            .iter(app.world())
            .map(|(e, tag, tf)| (e, tag.id(), *tf))
            .collect();
        for (entity, id, tf) in tagged {
            let Some((_, obb)) = bodies.iter().find(|(bid, _)| *bid == id) else {
                continue;
            };
            // 車身轉到一半：朝向在東（0）與北（π/2）之間。
            if !(0.3..1.2).contains(&obb.angle) {
                continue;
            }
            let ground = V2::new(tf.translation.x, -tf.translation.z);
            assert!(
                (ground.x - obb.center.x).abs() < 0.01 && (ground.y - obb.center.y).abs() < 0.01,
                "位置 {ground:?} 與 obb 中心 {:?} 不同",
                obb.center
            );
            assert!(tf.rotation.angle_between(yaw_to_rotation(obb.angle)) < 0.001);
            // 大客車的子實體就是 vehicle_parts(Bus) 的零件：數量相同，而且有路線牌的材質。
            assert_model(&mut app, entity, VehicleKind::Bus, id, Mat::RouteSign);
            checked += 1;
        }
    }
    assert!(checked > 10, "轉彎途中只檢查到 {checked} 幀");
}

/// 全部關卡都過過的記憶體存檔（無盡生存已解鎖）。
fn unlocked_store() -> SaveStore {
    let mut p = Progress::default();
    for i in 0..level_count() {
        p.mark_cleared(&load_level_at(i).unwrap().id);
    }
    SaveStore::Memory(Arc::new(Mutex::new(Some(p.to_ron()))))
}

/// 無盡生存已解鎖、有場景與畫面文字的無頭 App，停在標題。
fn endless_app() -> App {
    let mut app = scene_app_with(None, unlocked_store());
    app.init_resource::<UiScale>().add_plugins(screens_plugin);
    // 外掛加在第一次狀態轉換之後：重進一次標題，讓標題畫面重建。
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelSelect);
    app.update();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    assert!(app.world().resource::<ProgressRes>().0.endless_unlocked());
    app
}

fn mode(app: &App) -> GameMode {
    *app.world().resource::<GameMode>()
}

fn run_of(app: &App) -> Run {
    match mode(app) {
        GameMode::Endless(run) => run,
        m => panic!("應該在無盡生存，實際是 {m:?}"),
    }
}

fn level_id(app: &App) -> String {
    app.world().resource::<SimWorld>().0.level().id.clone()
}

/// 世界與場景是不是這一段該走的那一關。
fn assert_on_run_level(app: &App) {
    let run = run_of(app);
    assert_eq!(level_id(app), load_level_at(run.level_index()).unwrap().id);
    assert_eq!(app.world().resource::<LoadedLevel>().0, run.level_index());
}

fn has_text(app: &mut App, s: &str) -> bool {
    all_texts(app).iter().any(|t| t.contains(s))
}

/// 等死亡畫面的文字出現（倒下淡出之後）。
fn wait_death_screen(app: &mut App) {
    for _ in 0..120 {
        app.update();
    }
}

/// 把行人放到一台車上，幾步內進入死亡狀態。
fn die_under_car(app: &mut App) {
    for _ in 0..600 {
        if !app.world().resource::<SimWorld>().0.vehicles.is_empty() {
            break;
        }
        app.update();
    }
    {
        let mut world = app.world_mut().resource_mut::<SimWorld>();
        let car = world.0.vehicles.first().expect("要有車").obb().center;
        world.0.ped.pos = car;
    }
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(state(app), AppState::Dead);
}

#[test]
fn endless_locked_ignores_e() {
    let mut app = app();
    assert!(!app.world().resource::<ProgressRes>().0.endless_unlocked());
    press(&mut app, KeyCode::KeyE);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
}

#[test]
fn endless_starts_day_one_outbound() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    assert_eq!(state(&app), AppState::Playing);
    let run = run_of(&app);
    assert_eq!((run.day, run.leg), (1, Leg::Outbound));
    assert_on_run_level(&app);
    let title = load_level_at(run.level_index()).unwrap().title;
    assert_eq!(
        hud_titles(&mut app),
        vec![format!("無盡生存　第 1 天　去程　{title}")]
    );
}

#[test]
fn clearing_both_legs_counts_a_day() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    clear_current(&mut app);
    assert!(has_text(&mut app, "到便利商店了。買完了，該回家了。"));
    assert!(has_text(&mut app, "Enter 繼續走　　Esc 回標題"));
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    let run = run_of(&app);
    assert_eq!((run.day, run.leg), (1, Leg::Return));
    assert_on_run_level(&app);
    let title = load_level_at(run.level_index()).unwrap().title;
    assert_eq!(
        hud_titles(&mut app),
        vec![format!("無盡生存　第 1 天　回程　{title}")]
    );

    clear_current(&mut app);
    assert!(has_text(&mut app, "第 1 天，平安到家。"));
    assert_eq!(app.world().resource::<ProgressRes>().0.best_days, 1);
    let saved = load(app.world().resource::<SaveStore>());
    assert_eq!(saved.best_days, 1, "破紀錄要寫進存檔");

    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    let run = run_of(&app);
    assert_eq!((run.day, run.leg), (2, Leg::Outbound));
    assert_on_run_level(&app);
}

#[test]
fn death_on_return_counts_completed_days() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    let seed = run_of(&app).seed;
    // 第 1 天去回、第 2 天去程都過，走到第 2 天回程。
    for _ in 0..3 {
        clear_current(&mut app);
        press(&mut app, KeyCode::Enter);
    }
    let run = run_of(&app);
    assert_eq!((run.day, run.leg), (2, Leg::Return));
    die_under_car(&mut app);
    wait_death_screen(&mut app);
    assert!(
        has_text(&mut app, "你活了 1 天。"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(has_text(&mut app, "最佳紀錄：1 天"));
    assert!(has_text(&mut app, "Enter 從第 1 天重來　　Esc 回標題"));
    assert!(!has_text(&mut app, "Enter 再試一次"));
    assert_eq!(app.world().resource::<ProgressRes>().0.best_days, 1);

    // Enter：新的一輪，從第 1 天去程重來，種子不同。
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    let run = run_of(&app);
    assert_eq!((run.day, run.leg), (1, Leg::Outbound));
    assert_ne!(run.seed, seed, "重來要換新種子");
    assert_on_run_level(&app);
}

#[test]
fn endless_death_on_day_one_survives_zero_days() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    die_under_car(&mut app);
    wait_death_screen(&mut app);
    assert!(
        has_text(&mut app, "你活了 0 天。"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(has_text(&mut app, "最佳紀錄：0 天"));
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
}

#[test]
fn endless_does_not_mark_levels() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    // 清掉過關紀錄（無盡生存已經在進行中），看無盡模式過關會不會記進去。
    app.world_mut()
        .resource_mut::<ProgressRes>()
        .0
        .cleared
        .clear();
    clear_current(&mut app);
    assert!(
        app.world().resource::<ProgressRes>().0.cleared.is_empty(),
        "無盡模式過關不能算關卡模式過關"
    );
    // 走完去程，在過關畫面按 Esc 回標題：這一輪結束，回到關卡模式。
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
    assert_eq!(app.world().resource::<ProgressRes>().0.best_days, 0);

    // 關卡模式玩第 1 關：過關畫面是關卡模式的文字，不動最佳天數。
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    assert_eq!(level_id(&app), "01-right-turn");
    let title = load_level_at(0).unwrap().title;
    assert_eq!(hud_titles(&mut app), vec![title]);
    clear_current(&mut app);
    let progress = &app.world().resource::<ProgressRes>().0;
    assert!(progress.cleared.contains("01-right-turn"));
    assert_eq!(progress.best_days, 0);
    assert!(has_text(&mut app, "過關！"));
    assert!(!has_text(&mut app, "便利商店"));
    assert!(!has_text(&mut app, "平安到家"));
    assert!(!has_text(&mut app, "Enter 繼續走"));
    // Enter 進下一關（關卡模式的按鍵）。
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(current_level(&app), 1);
}

/// 標題按住 E 跨過狀態切換：E 在遊戲中是右轉頭，按住的 E 不能讓開局就轉向。
#[test]
fn holding_e_into_endless_does_not_turn() {
    let mut app = endless_app();
    app.add_plugins(input_plugin);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    for _ in 0..6 {
        app.update();
        // 模擬 InputPlugin：just_pressed 只維持一幀，按住的鍵仍是 pressed。
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyE);
    }
    for _ in 0..3 {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    assert_eq!(state(&app), AppState::Playing);
    let start_yaw = run_of(&app).world().ped.yaw;
    let yaw = app.world().resource::<SimWorld>().0.ped.yaw;
    assert!(
        angle_diff(yaw, start_yaw).abs() < 1e-4,
        "開局朝向 {start_yaw}，實際 {yaw}"
    );
}

/// 新一輪的種子不只看局數：開機後經過的時間不同，第一輪就不同。
#[test]
fn first_run_seed_depends_on_time() {
    let mut a = endless_app();
    let mut b = endless_app();
    for _ in 0..10 {
        b.update();
    }
    assert_eq!(
        a.world().resource::<Round>().0,
        b.world().resource::<Round>().0
    );
    press(&mut a, KeyCode::KeyE);
    press(&mut b, KeyCode::KeyE);
    assert_ne!(
        run_of(&a).seed,
        run_of(&b).seed,
        "開機後第一輪不該永遠同一套"
    );
}

/// 在死亡畫面就按著 E、按 Esc 回標題後才放開：不是在標題按的 E，不能開始無盡生存。
#[test]
fn e_held_from_death_screen_does_not_start_endless() {
    let mut app = endless_app();
    press(&mut app, KeyCode::KeyE);
    die_under_car(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    wait_death_screen(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyE);
    for _ in 0..3 {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
}

/// 同一幀放開 E 又按 Enter：無盡生存勝出，狀態與模式要一致，不能進選關卻留在無盡模式。
#[test]
fn release_e_and_enter_same_frame_is_consistent() {
    let mut app = endless_app();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyE);
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::KeyE);
        keys.press(KeyCode::Enter);
    }
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::Enter);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    assert_eq!(state(&app), AppState::Playing);
    let run = run_of(&app);
    assert_eq!((run.day, run.leg), (1, Leg::Outbound));
    assert_on_run_level(&app);
}

/// 進選關畫面時模式一定是關卡模式。
#[test]
fn level_select_resets_mode() {
    let mut app = endless_app();
    *app.world_mut().resource_mut::<GameMode>() = GameMode::Endless(Run::new(1));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelSelect);
    app.update();
    assert_eq!(mode(&app), GameMode::Levels);
}

// ---- 劇情模式 ----

/// 有場景與畫面文字的無頭 App（沒有存檔），停在標題。
fn story_app() -> App {
    let mut app = scene_app();
    app.init_resource::<UiScale>().add_plugins(screens_plugin);
    // 外掛加在第一次狀態轉換之後：重進一次標題，讓標題畫面重建。
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::LevelSelect);
    app.update();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Title);
    app.update();
    app
}

const CHAPTER_KEYS: [KeyCode; 4] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
];

/// 標題按 T 進選章、按數字鍵選第 n 章（0 起算）看開場、Enter 開始走第 1 段。
fn start_chapter(app: &mut App, n: usize) {
    press(app, KeyCode::KeyT);
    assert_eq!(state(app), AppState::StorySelect);
    press(app, CHAPTER_KEYS[n]);
    assert_eq!(state(app), AppState::StoryIntro);
    press(app, KeyCode::Enter);
    assert_eq!(state(app), AppState::Playing);
}

fn profile_of(app: &App) -> (f32, f32, f32) {
    let p = app.world().resource::<SimWorld>().0.ped.profile;
    (p.walk_speed, p.turn_speed, p.radius)
}

fn tuple(p: Profile) -> (f32, f32, f32) {
    (p.walk_speed, p.turn_speed, p.radius)
}

/// 複製目前的世界、行人不動跑 secs 秒，期間手機有沒有拿起來過。
fn phone_rings_within(app: &App, secs: f32) -> bool {
    let mut w = app.world().resource::<SimWorld>().0.clone();
    let mut rang = false;
    for _ in 0..(secs / DT) as usize {
        w.step(&Default::default());
        rang |= w.phone_up();
    }
    rang
}

#[test]
fn title_t_opens_story_select() {
    let mut app = story_app();
    press(&mut app, KeyCode::KeyT);
    assert_eq!(state(&app), AppState::StorySelect);
    let story = load_story().unwrap();
    assert!(has_text(&mut app, "劇情模式"));
    assert!(has_text(&mut app, "1–4 選章　　Esc 回標題"));
    for c in &story.chapters {
        assert!(has_text(&mut app, &c.title), "{:?}", all_texts(&mut app));
        assert!(has_text(&mut app, c.role.name()));
    }
    assert!(!has_text(&mut app, "已完成"), "還沒玩過的章節不該標已完成");
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
}

/// 選章畫面：小鍵盤的數字鍵與上排數字鍵同義。
#[test]
fn story_select_accepts_numpad() {
    let mut app = story_app();
    press(&mut app, KeyCode::KeyT);
    assert_eq!(state(&app), AppState::StorySelect);
    press(&mut app, KeyCode::Numpad2);
    assert_eq!(state(&app), AppState::StoryIntro);
    assert_eq!(mode(&app), GameMode::Story { chapter: 1, leg: 0 });
}

#[test]
fn title_shows_story_hint() {
    let mut app = story_app();
    assert!(
        has_text(&mut app, "T 劇情模式"),
        "{:?}",
        all_texts(&mut app)
    );
}

#[test]
fn story_chapter_uses_role_profile() {
    let mut app = story_app();
    press(&mut app, KeyCode::KeyT);
    press(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::StoryIntro);
    // 開場畫面：章名、開場與第 1 段的串場文字。
    let story = load_story().unwrap();
    let c = &story.chapters[0];
    assert!(has_text(&mut app, &c.intro), "{:?}", all_texts(&mut app));
    assert!(has_text(&mut app, &c.legs[0].before));
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(mode(&app), GameMode::Story { chapter: 0, leg: 0 });
    assert_eq!(level_id(&app), "03-arcade");
    assert_eq!(profile_of(&app), tuple(Profile::ELDER));
    let titles = hud_titles(&mut app).join("\n");
    assert!(titles.contains("阿嬤去市場　1／2"), "{titles}");
    assert!(titles.contains("長輩"), "{titles}");
}

#[test]
fn story_phone_only_for_student() {
    for n in 0..4 {
        let mut app = story_app();
        start_chapter(&mut app, n);
        let rang = phone_rings_within(&app, 13.0);
        assert_eq!(rang, n == 2, "第 {} 章手機響了沒：{rang}", n + 1);
    }
}

/// 學生章節：手機拿起來時按 F 收起。
#[test]
fn story_f_puts_phone_away() {
    let mut app = story_app();
    app.add_plugins(input_plugin);
    start_chapter(&mut app, 2);
    let mut up = false;
    for _ in 0..(13.0 / DT) as usize {
        app.update();
        if app.world().resource::<SimWorld>().0.phone_up() {
            up = true;
            break;
        }
    }
    assert!(up, "12 秒內手機應該響");
    assert_eq!(state(&app), AppState::Playing);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyF);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyF);
    for _ in 0..3 {
        app.update();
    }
    assert!(
        !app.world().resource::<SimWorld>().0.phone_up(),
        "按 F 應該收起手機"
    );
}

#[test]
fn story_leg_applies_traffic() {
    let mut app = story_app();
    start_chapter(&mut app, 1);
    let base = load_level_at((0..level_count()).find(|&i| number_of(i) == 3).unwrap()).unwrap();
    let w = &app.world().resource::<SimWorld>().0;
    assert_eq!(w.level().id, "03-arcade");
    for (got, orig) in w.level().spawners.iter().zip(&base.spawners) {
        assert!((got.interval.0 - orig.interval.0 * 1.5).abs() < 1e-4);
        assert!((got.interval.1 - orig.interval.1 * 1.5).abs() < 1e-4);
    }
    assert_eq!(profile_of(&app), tuple(Profile::PARENT));
}

#[test]
fn story_death_retries_same_leg() {
    let mut app = story_app();
    start_chapter(&mut app, 0);
    clear_current(&mut app);
    press(&mut app, KeyCode::Enter);
    assert_eq!(mode(&app), GameMode::Story { chapter: 0, leg: 1 });
    die_under_car(&mut app);
    wait_death_screen(&mut app);
    assert!(
        has_text(&mut app, "Enter 重走這一段　　Esc 回標題"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(!has_text(&mut app, "Enter 再試一次"));
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(mode(&app), GameMode::Story { chapter: 0, leg: 1 });
    assert_eq!(level_id(&app), "04-short-green");
    assert_eq!(profile_of(&app), tuple(Profile::ELDER));
}

#[test]
fn story_clear_advances_leg() {
    let mut app = story_app();
    start_chapter(&mut app, 1);
    clear_current(&mut app);
    let story = load_story().unwrap();
    assert!(
        has_text(&mut app, &story.chapters[1].legs[1].before),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(has_text(&mut app, "Enter 繼續　　Esc 回標題"));
    assert!(!has_text(&mut app, "Enter 下一關"));
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(mode(&app), GameMode::Story { chapter: 1, leg: 1 });
    assert_eq!(level_id(&app), "06-big-vehicle");
    let idx6 = (0..level_count()).find(|&i| number_of(i) == 6).unwrap();
    assert_eq!(app.world().resource::<LoadedLevel>().0, idx6);
    assert_eq!(profile_of(&app), tuple(Profile::PARENT));
    let titles = hud_titles(&mut app).join("\n");
    assert!(titles.contains("推嬰兒車去打預防針　2／2"), "{titles}");
}

#[test]
fn story_end_marks_done_and_saves() {
    let mut app = story_app();
    start_chapter(&mut app, 2);
    clear_current(&mut app);
    press(&mut app, KeyCode::Enter);
    assert_eq!(mode(&app), GameMode::Story { chapter: 2, leg: 1 });
    assert!(
        app.world()
            .resource::<ProgressRes>()
            .0
            .story_done
            .is_empty()
    );
    clear_current(&mut app);
    let story = load_story().unwrap();
    let c = &story.chapters[2];
    assert!(has_text(&mut app, &c.ending), "{:?}", all_texts(&mut app));
    assert!(has_text(&mut app, "Enter 回劇情選單"));
    let book = &app.world().resource::<Facts>().0;
    let first_fact = book.fact(&c.fact_ids[0]).unwrap().text.clone();
    assert!(has_text(&mut app, &first_fact));
    let progress = &app.world().resource::<ProgressRes>().0;
    assert!(progress.story_done.contains("student-home"), "{progress:?}");
    let saved = load(app.world().resource::<SaveStore>());
    assert!(saved.story_done.contains("student-home"), "{saved:?}");
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::StorySelect);
    assert!(has_text(&mut app, "已完成"));
}

#[test]
fn story_esc_returns_to_levels_mode() {
    let mut app = story_app();
    start_chapter(&mut app, 2);
    die_under_car(&mut app);
    wait_death_screen(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
    // 再進關卡模式：成年人、沒有手機。
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(mode(&app), GameMode::Levels);
    assert_eq!(profile_of(&app), tuple(Profile::ADULT));
    assert!(!phone_rings_within(&app, 13.0), "關卡模式不該有手機");
    let title = load_level_at(0).unwrap().title;
    assert_eq!(hud_titles(&mut app), vec![title]);

    // 過關畫面按 Esc 也回關卡模式。
    let mut app = story_app();
    start_chapter(&mut app, 0);
    clear_current(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
}

#[test]
fn story_clear_does_not_mark_levels() {
    let mut app = story_app();
    start_chapter(&mut app, 2);
    clear_current(&mut app);
    let progress = &app.world().resource::<ProgressRes>().0;
    assert!(
        progress.cleared.is_empty(),
        "劇情模式過關不能算關卡模式過關"
    );
    assert!(has_text(&mut app, "過關！"));
}

/// 在死亡畫面就按著 T、按 Esc 回標題後才放開：不是在標題按的 T，不開選章。
#[test]
fn t_held_from_death_screen_does_not_open_story() {
    let mut app = story_app();
    start_chapter(&mut app, 0);
    die_under_car(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyT);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    wait_death_screen(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyT);
    for _ in 0..3 {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    assert_eq!(state(&app), AppState::Title);
}

/// 開場畫面按 Esc 回標題，模式回到關卡模式。
#[test]
fn story_intro_esc_returns_to_title() {
    let mut app = story_app();
    press(&mut app, KeyCode::KeyT);
    press(&mut app, KeyCode::Digit2);
    assert_eq!(state(&app), AppState::StoryIntro);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
}

/// 同一幀放開 T、按 Enter、放開 E：劇情模式勝出，進選章畫面且模式是關卡模式。
#[test]
fn release_t_and_enter_same_frame_is_consistent() {
    let mut app = endless_app();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyT);
        keys.press(KeyCode::KeyE);
    }
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::KeyT);
        keys.release(KeyCode::KeyE);
        keys.press(KeyCode::Enter);
    }
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::Enter);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    assert_eq!(state(&app), AppState::StorySelect);
    assert_eq!(mode(&app), GameMode::Levels);
}

// ---- 設定與標題畫面（第 5 階段 PR A） ----

fn settings_of(app: &App) -> Settings {
    app.world().resource::<SettingsRes>().0
}

fn world_fov_deg(app: &App) -> f32 {
    app.world().resource::<SimWorld>().0.fov().to_degrees()
}

/// 存檔用指定 store 的無頭 App，停在標題。
fn app_with_store(store: SaveStore) -> App {
    let mut app = App::new();
    app.insert_resource(store);
    app.add_plugins((MinimalPlugins, StatesPlugin, SimPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            DT,
        )));
    app.update();
    app
}

/// 有第一人稱鏡頭的無頭 App（沒有渲染），停在標題。
fn camera_app() -> App {
    let mut app = App::new();
    app.insert_resource(SaveStore::Memory(Default::default()));
    app.add_plugins((MinimalPlugins, StatesPlugin, SimPlugin, camera_plugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            DT,
        )));
    app.update();
    app
}

fn camera_transform(app: &mut App) -> Transform {
    let w = app.world_mut();
    *w.query_filtered::<&Transform, With<Camera3d>>()
        .single(w)
        .expect("要有一台第一人稱鏡頭")
}

/// temp_dir 下每次都不同的子資料夾（還不存在）。
fn unique_dir(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "stay-alive-headless-{tag}-{}-{nanos}",
        std::process::id()
    ))
}

/// 設定的視野角會套到模擬世界：改了馬上生效，新的一局也沿用。
#[test]
fn fov_setting_changes_world() {
    let mut app = app();
    assert!((world_fov_deg(&app) - 85.0).abs() < 1e-3);
    app.world_mut().resource_mut::<SettingsRes>().0.fov_deg = 70;
    app.update();
    assert!(
        (world_fov_deg(&app) - 70.0).abs() < 1e-3,
        "{}",
        world_fov_deg(&app)
    );
    enter_playing(&mut app);
    assert!(
        (world_fov_deg(&app) - 70.0).abs() < 1e-3,
        "新的一局也要用設定的視野角"
    );
}

/// 設定和進度分開存：壞的設定檔不影響進度，改設定只寫設定檔，壞的進度檔也不影響設定。
#[test]
fn settings_saved_separately() {
    let dir = unique_dir("settings");
    std::fs::create_dir_all(&dir).unwrap();
    let progress_path = dir.join("progress.ron");
    let settings_path = dir.join("settings.ron");
    let mut p = Progress::default();
    p.mark_cleared("01-right-turn");
    std::fs::write(&progress_path, p.to_ron()).unwrap();
    std::fs::write(&settings_path, "亂碼").unwrap();

    let mut app = app_with_store(SaveStore::File(progress_path.clone()));
    assert_eq!(app.world().resource::<ProgressRes>().0, p);
    assert_eq!(settings_of(&app), Settings::default());
    let progress_text = std::fs::read_to_string(&progress_path).unwrap();
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    press(&mut app, KeyCode::ArrowRight);
    press(&mut app, KeyCode::Escape);
    assert_eq!(settings_of(&app).fov_deg, 90);
    assert_eq!(
        load_settings(&SaveStore::File(settings_path.clone())).fov_deg,
        90,
        "設定要寫進 settings.ron"
    );
    assert_eq!(
        std::fs::read_to_string(&progress_path).unwrap(),
        progress_text,
        "改設定不能動到進度檔"
    );

    // 進度檔壞掉：進度從頭開始，設定照樣讀得到。
    std::fs::write(&progress_path, "亂碼").unwrap();
    let app = app_with_store(SaveStore::File(progress_path.clone()));
    assert_eq!(app.world().resource::<ProgressRes>().0, Progress::default());
    assert_eq!(settings_of(&app).fov_deg, 90);
    assert!((world_fov_deg(&app) - 90.0).abs() < 1e-3);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn title_o_opens_settings_and_esc_returns() {
    let mut app = app();
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(state(&app), AppState::Title, "Esc 不能連退兩層");
    assert_eq!(mode(&app), GameMode::Levels);
}

/// 在別的畫面就按著 O、回標題後才放開：不是在標題按的 O，不開設定。
#[test]
fn o_held_from_other_screen_does_not_open_settings() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyO);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .release(KeyCode::KeyO);
    for _ in 0..3 {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }
    assert_eq!(state(&app), AppState::Title);
}

/// 同一幀放開 E、按 Enter、放開 O：設定勝出，模式維持關卡模式。
#[test]
fn release_o_and_enter_same_frame_opens_settings() {
    let mut app = endless_app();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyE);
        keys.press(KeyCode::KeyO);
    }
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::KeyE);
        keys.release(KeyCode::KeyO);
        keys.press(KeyCode::Enter);
    }
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::Enter);
    }
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .clear();
    assert_eq!(state(&app), AppState::Settings);
    assert_eq!(mode(&app), GameMode::Levels);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
}

/// 暫停畫面按 O 開設定、Esc 回暫停：設定畫面裡模擬不前進，回去還是同一局。
#[test]
fn pause_o_opens_settings_and_returns_to_pause() {
    let mut app = app();
    enter_playing(&mut app);
    for _ in 0..10 {
        app.update();
    }
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Paused);
    app.update();
    assert_eq!(state(&app), AppState::Paused);
    let t = sim_time(&app);
    let round = app.world().resource::<Round>().0;
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    for _ in 0..60 {
        app.update();
    }
    assert_eq!(sim_time(&app), t, "設定畫面裡模擬不能偷跑");
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(state(&app), AppState::Paused, "Esc 不能連退兩層");
    assert_eq!(sim_time(&app), t);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Playing);
    app.update();
    assert_eq!(app.world().resource::<Round>().0, round, "回到同一局");
    assert!(sim_time(&app) - t < 0.1, "從暫停的時間接著跑");
}

/// ↑↓ 選項、←→ 調值，範圍夾住，每次調整都寫進設定存檔。
#[test]
fn settings_keys_adjust_and_save() {
    let mut app = app();
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    press(&mut app, KeyCode::ArrowRight);
    assert_eq!(settings_of(&app).fov_deg, 90);
    for _ in 0..5 {
        press(&mut app, KeyCode::ArrowRight);
    }
    assert_eq!(settings_of(&app).fov_deg, 100, "視野角上限 100");
    press(&mut app, KeyCode::ArrowLeft);
    assert_eq!(settings_of(&app).fov_deg, 95);
    for _ in 0..10 {
        press(&mut app, KeyCode::ArrowLeft);
    }
    assert_eq!(settings_of(&app).fov_deg, 70, "視野角下限 70");
    // 走路晃動：←→ 都切換開關。
    press(&mut app, KeyCode::ArrowDown);
    press(&mut app, KeyCode::ArrowRight);
    assert!(settings_of(&app).head_bob);
    press(&mut app, KeyCode::ArrowLeft);
    assert!(!settings_of(&app).head_bob);
    press(&mut app, KeyCode::ArrowRight);
    // 音量每次 ±10。
    press(&mut app, KeyCode::ArrowDown);
    press(&mut app, KeyCode::ArrowLeft);
    assert_eq!(settings_of(&app).volume, 60);
    for _ in 0..8 {
        press(&mut app, KeyCode::ArrowLeft);
    }
    assert_eq!(settings_of(&app).volume, 0);
    // 滑鼠靈敏度每次 ±10；最下面一項再往下不動。
    press(&mut app, KeyCode::ArrowDown);
    press(&mut app, KeyCode::ArrowDown);
    press(&mut app, KeyCode::ArrowRight);
    assert_eq!(settings_of(&app).mouse, 110);
    // 最上面一項再往上不動。
    for _ in 0..6 {
        press(&mut app, KeyCode::ArrowUp);
    }
    press(&mut app, KeyCode::ArrowRight);
    assert_eq!(settings_of(&app).fov_deg, 75);
    let saved = load_settings(&app.world().resource::<SettingsStore>().0);
    assert_eq!(saved, settings_of(&app));
    assert_eq!(
        saved,
        Settings {
            fov_deg: 75,
            head_bob: true,
            volume: 0,
            mouse: 110,
        }
    );
}

/// 設定畫面的按鍵不穿透：←→ 不轉頭、Esc 只退一層回暫停，回到遊玩時朝向不變。
#[test]
fn settings_keys_do_not_leak() {
    let mut app = app();
    app.add_plugins(input_plugin);
    enter_playing(&mut app);
    app.update();
    let yaw = app.world().resource::<SimWorld>().0.ped.yaw;
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    for key in [
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::ArrowDown,
        KeyCode::ArrowRight,
        KeyCode::KeyQ,
        KeyCode::KeyE,
    ] {
        press(&mut app, key);
        assert_eq!(state(&app), AppState::Settings);
    }
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(state(&app), AppState::Paused, "Esc 不能連退兩層");
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    for _ in 0..5 {
        app.update();
    }
    let now = app.world().resource::<SimWorld>().0.ped.yaw;
    assert!(angle_diff(now, yaw).abs() < 1e-4, "朝向 {yaw} → {now}");
}

#[test]
fn settings_menu_shows_values() {
    let mut app = story_app();
    assert!(has_text(&mut app, "O 設定"), "{:?}", all_texts(&mut app));
    press(&mut app, KeyCode::KeyO);
    for s in [
        "設定",
        "視野 85°",
        "走路晃動　關",
        "音量 70%",
        "滑鼠靈敏度 100%",
        "↑↓ 選擇　←→ 調整　Esc 返回",
    ] {
        assert!(has_text(&mut app, s), "{s}：{:?}", all_texts(&mut app));
    }
    press(&mut app, KeyCode::ArrowRight);
    assert!(has_text(&mut app, "視野 90°"), "{:?}", all_texts(&mut app));
    press(&mut app, KeyCode::ArrowDown);
    press(&mut app, KeyCode::ArrowRight);
    assert!(
        has_text(&mut app, "走路晃動　開"),
        "{:?}",
        all_texts(&mut app)
    );
    press(&mut app, KeyCode::Escape);
    // 暫停畫面也有設定的提示。
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Paused);
    app.update();
    assert!(has_text(&mut app, "O 設定"), "{:?}", all_texts(&mut app));
}

#[test]
fn title_shows_subtitle() {
    let mut app = story_app();
    assert!(has_text(&mut app, "在台灣，過馬路是一種生存遊戲。"));
}

/// 標題畫面背景跑第 1 關的車流，沒有行人：車會動，不會死也不會過關。
#[test]
fn title_runs_traffic_without_pedestrian() {
    let mut app = app();
    assert_eq!(level_id(&app), load_level_at(0).unwrap().id);
    let t0 = sim_time(&app);
    let mut moved = false;
    let mut last: Vec<(u64, f32)> = Vec::new();
    for _ in 0..600 {
        app.update();
        assert_eq!(state(&app), AppState::Title);
        let w = &app.world().resource::<SimWorld>().0;
        assert_eq!(w.outcome, Outcome::Running);
        let now: Vec<(u64, f32)> = w.vehicles.iter().map(|v| (v.id, v.s)).collect();
        moved |= now.iter().any(|(id, s)| {
            last.iter()
                .any(|(lid, ls)| lid == id && (s - ls).abs() > 1e-4)
        });
        last = now;
    }
    assert!(sim_time(&app) - t0 > 9.9, "標題畫面的車流要跑");
    assert!(moved, "車要動");
    let w = &app.world().resource::<SimWorld>().0;
    let size = w.level().size;
    let p = w.ped.pos;
    assert!(
        p.x < 0.0 || p.y < 0.0 || p.x > size.x || p.y > size.y,
        "標題畫面不放行人：{p:?}"
    );
}

/// 從別關死掉回標題：標題背景換回第 1 關的路口與車流。
#[test]
fn title_after_death_shows_first_level() {
    let mut app = scene_app();
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit5);
    assert_eq!(level_id(&app), "05-no-signal");
    die_under_car(&mut app);
    wait_death_screen(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(level_id(&app), load_level_at(0).unwrap().id);
    assert_eq!(app.world().resource::<LoadedLevel>().0, 0);
    let t = sim_time(&app);
    for _ in 0..60 {
        app.update();
    }
    assert_eq!(
        app.world().resource::<SimWorld>().0.outcome,
        Outcome::Running
    );
    assert!(sim_time(&app) > t);
}

/// 標題畫面的鏡頭在路口上空 6 公尺繞圈，看著路口；從標題進設定時也一樣。
#[test]
fn title_camera_orbits() {
    let mut app = camera_app();
    app.update();
    let a = camera_transform(&mut app);
    assert!((a.translation.y - 6.0).abs() < 1e-3, "{a:?}");
    for _ in 0..300 {
        app.update();
    }
    let b = camera_transform(&mut app);
    assert!((b.translation.y - 6.0).abs() < 1e-3, "{b:?}");
    assert!(
        a.translation.distance(b.translation) > 1.0,
        "鏡頭要移動：{a:?} → {b:?}"
    );
    let center = stay_alive::ground_to_world(stay_alive::TITLE_ORBIT_CENTER, 0.0);
    let ra = (a.translation - center).with_y(0.0).length();
    let rb = (b.translation - center).with_y(0.0).length();
    assert!((ra - rb).abs() < 1e-3, "繞圈半徑要固定：{ra} {rb}");
    // 看向路口：前方往下、朝著中心。
    let fwd = b.rotation * Vec3::NEG_Z;
    assert!(fwd.y < 0.0, "{fwd:?}");
    let to_center = (center - b.translation).with_y(0.0).normalize();
    assert!(fwd.with_y(0.0).normalize().dot(to_center) > 0.99);
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    let c = camera_transform(&mut app);
    assert!(
        (c.translation.y - 6.0).abs() < 1e-3,
        "從標題進設定仍是標題鏡頭：{c:?}"
    );
}

/// 離開標題開始遊玩：鏡頭回到行人眼睛的位置與朝向。
#[test]
fn leaving_title_restores_player_camera() {
    let mut app = camera_app();
    for _ in 0..30 {
        app.update();
    }
    enter_playing(&mut app);
    app.update();
    let t = camera_transform(&mut app);
    let ped = app.world().resource::<SimWorld>().0.ped.clone();
    let eye = stay_alive::ground_to_world(ped.pos, 1.6);
    assert!(t.translation.distance(eye) < 1e-3, "{t:?} vs {eye}");
    assert!(t.rotation.angle_between(yaw_to_rotation(ped.yaw)) < 1e-3);
}

/// 車流有沒有在動：跑 frames 幀，有同一台車的路程變了就算。
fn traffic_moves(app: &mut App, frames: usize) -> bool {
    let snapshot = |app: &App| -> Vec<(u64, f32)> {
        app.world()
            .resource::<SimWorld>()
            .0
            .vehicles
            .iter()
            .map(|v| (v.id, v.s))
            .collect()
    };
    let mut last = snapshot(app);
    let mut moved = false;
    for _ in 0..frames {
        app.update();
        let now = snapshot(app);
        moved |= now.iter().any(|(id, s)| {
            last.iter()
                .any(|(lid, ls)| lid == id && (s - ls).abs() > 1e-4)
        });
        last = now;
    }
    moved
}

/// 劇情章末 → 選章 → Esc 回標題：標題背景換回第 1 關的新車流，車要動。
#[test]
fn title_after_story_end_shows_first_level() {
    let mut app = story_app();
    start_chapter(&mut app, 2);
    clear_current(&mut app);
    press(&mut app, KeyCode::Enter);
    clear_current(&mut app);
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::StorySelect);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(level_id(&app), load_level_at(0).unwrap().id);
    assert_eq!(app.world().resource::<LoadedLevel>().0, 0);
    assert_eq!(
        app.world().resource::<SimWorld>().0.outcome,
        Outcome::Running
    );
    assert!(traffic_moves(&mut app, 600), "標題背景的車要動");
}

/// 停好行人的背景（標題那種）：行人在地圖外、看不到輪椅的手、鏡頭在路口上空繞圈、車流在動。
fn assert_parked_background(app: &mut App, screen: &str) {
    app.update();
    assert_eq!(
        app.world().resource::<SimWorld>().0.ped.pos,
        stay_alive::sim_plugin::PARKED,
        "{screen}：行人要放在地圖外"
    );
    assert_eq!(hands(app).0, Visibility::Hidden, "{screen}：看不到輪椅的手");
    let y = camera_transform(app).translation.y;
    assert!(
        (y - 6.0).abs() < 1e-3,
        "{screen}：鏡頭要在上空繞圈，y = {y}"
    );
    assert!(traffic_moves(app, 600), "{screen}：背景的車要動");
}

/// 輪椅章節走完、章末按 Enter 回選章：背景換回停好行人的世界，不是定格在終點；接著選章進開場也一樣。
#[test]
fn story_select_after_chapter_end_parks_pedestrian() {
    let story = load_story().unwrap();
    let n = story
        .chapters
        .iter()
        .position(|c| c.id == "wheelchair-rehab")
        .expect("要有輪椅章節");
    let mut app = story_camera_app();
    start_chapter(&mut app, n);
    for _ in 0..story.chapters[n].legs.len() {
        clear_current(&mut app);
        press(&mut app, KeyCode::Enter);
    }
    assert_eq!(state(&app), AppState::StorySelect);
    assert_parked_background(&mut app, "選章畫面");
    press(&mut app, CHAPTER_KEYS[n]);
    assert_eq!(state(&app), AppState::StoryIntro);
    assert_parked_background(&mut app, "開場畫面");
}

/// 走路晃動看輸入判斷移動：更新率比模擬快（144 Hz）時，有些幀模擬沒走，晃動也不能歸零。
#[test]
fn head_bob_follows_input_at_high_frame_rate() {
    let mut app = camera_app();
    app.add_plugins(input_plugin);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        1.0 / 144.0,
    )));
    app.world_mut().resource_mut::<SettingsRes>().0.head_bob = true;
    enter_playing(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    let mut peak: f32 = 0.0;
    for _ in 0..288 {
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        let y = camera_transform(&mut app).translation.y;
        peak = peak.max((y - 1.6).abs());
    }
    assert!((peak - 0.03).abs() < 3e-3, "晃動振幅 {peak}");
}

/// 選關畫面（行人放在地圖外）時鏡頭仍是繞圈鏡頭，不會跟著行人跑到地圖外。
#[test]
fn level_select_keeps_title_camera() {
    let mut app = camera_app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    app.update();
    let t = camera_transform(&mut app);
    let size = app.world().resource::<SimWorld>().0.level().size;
    let g = stay_alive_core::geom::V2::new(t.translation.x, -t.translation.z);
    assert!(
        g.x >= 0.0 && g.y >= 0.0 && g.x <= size.x && g.y <= size.y,
        "鏡頭跑到地圖外：{g:?}"
    );
    assert!((t.translation.y - 6.0).abs() < 1e-3, "{t:?}");
}

/// 根疊層（畫面切換時移除的那一層）的不透明度。
fn overlay_alpha(app: &mut App) -> f32 {
    let w = app.world_mut();
    w.query_filtered::<&BackgroundColor, With<DespawnOnExit<AppState>>>()
        .iter(w)
        .map(|bg| bg.0.alpha())
        .fold(0.0, f32::max)
}

/// 設定畫面不論從標題或暫停進來，疊層都至少和暫停畫面一樣暗。
#[test]
fn settings_overlay_at_least_as_dark_as_pause() {
    let mut app = story_app();
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    let from_title = overlay_alpha(&mut app);
    press(&mut app, KeyCode::Escape);
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Digit1);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Paused);
    app.update();
    let paused = overlay_alpha(&mut app);
    assert!(paused > 0.0);
    press(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    let from_pause = overlay_alpha(&mut app);
    assert!(
        from_title >= paused,
        "標題進入 {from_title} < 暫停 {paused}"
    );
    assert!(
        from_pause > paused,
        "暫停進入 {from_pause} 要比暫停 {paused} 更暗"
    );
    // 設定的文字壓在明亮街景上，疊層要夠暗才讀得清楚。
    assert!(from_pause >= 0.85, "暫停進入的設定疊層 {from_pause} 太淡");
}

/// 選關畫面（行人放在地圖外）背景的車流也要動。
#[test]
fn level_select_runs_title_traffic() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    let t = sim_time(&app);
    assert!(traffic_moves(&mut app, 180), "選關畫面背景的車要動");
    assert!(sim_time(&app) - t > 2.9);
    assert_eq!(state(&app), AppState::LevelSelect);
}

// ---- 音效 ----

use stay_alive::{DriverShout, ENGINE_VOICES, EngineSlot, Sfx, SoundKind, audio_plugin};

/// 有音效外掛、但沒有 Bevy AudioPlugin（不開音效裝置）的無頭 App，停在標題。
fn audio_app() -> App {
    let mut app = App::new();
    app.insert_resource(SaveStore::Memory(Default::default()));
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        AssetPlugin::default(),
        SimPlugin,
    ))
    .add_plugins(audio_plugin)
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        DT,
    )));
    app.update();
    app
}

fn sfx_count(app: &mut App, kind: SoundKind) -> usize {
    let w = app.world_mut();
    w.query::<&Sfx>().iter(w).filter(|s| s.0 == kind).count()
}

fn all_sfx(app: &mut App) -> usize {
    let w = app.world_mut();
    w.query::<&Sfx>().iter(w).count()
}

#[test]
fn horn_on_driver_shout() {
    let mut app = audio_app();
    enter_playing(&mut app);
    assert_eq!(sfx_count(&mut app, SoundKind::Horn), 0);
    app.world_mut().write_message(DriverShout { vehicle: 1 });
    app.update();
    assert_eq!(sfx_count(&mut app, SoundKind::Horn), 1);
}

#[test]
fn crash_sound_on_death_once() {
    let mut app = audio_app();
    enter_playing(&mut app);
    assert_eq!(sfx_count(&mut app, SoundKind::Crash), 0);
    die(&mut app);
    assert_eq!(sfx_count(&mut app, SoundKind::Crash), 1);
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(
        sfx_count(&mut app, SoundKind::Crash),
        1,
        "死亡畫面不能一直重播"
    );
}

#[test]
fn volume_zero_spawns_nothing() {
    let mut app = audio_app();
    app.world_mut().resource_mut::<SettingsRes>().0.volume = 0;
    app.update();
    enter_playing(&mut app);
    for _ in 0..30 {
        app.update();
    }
    app.world_mut().write_message(DriverShout { vehicle: 1 });
    app.update();
    die(&mut app);
    assert_eq!(all_sfx(&mut app), 0);
}

#[test]
fn volume_to_zero_stops_playing_sounds() {
    let mut app = audio_app();
    enter_playing(&mut app);
    app.update();
    assert!(all_sfx(&mut app) > 0);
    app.world_mut().resource_mut::<SettingsRes>().0.volume = 0;
    app.update();
    assert_eq!(all_sfx(&mut app), 0);
}

#[test]
fn no_audio_in_headless_without_plugin() {
    // 沒有 Bevy 的 AudioPlugin：音效實體照常產生、到時移除，不 panic。
    let mut app = audio_app();
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(sfx_count(&mut app, SoundKind::Ambience), 1);
    enter_playing(&mut app);
    app.world_mut().write_message(DriverShout { vehicle: 1 });
    app.update();
    assert_eq!(sfx_count(&mut app, SoundKind::Horn), 1, "喇叭還沒播完");
    die(&mut app);
    assert_eq!(sfx_count(&mut app, SoundKind::Crash), 1, "撞擊聲還沒播完");
    for _ in 0..180 {
        app.update();
    }
    assert_eq!(sfx_count(&mut app, SoundKind::Horn), 0, "播完的音效要移除");
    assert_eq!(sfx_count(&mut app, SoundKind::Crash), 0, "播完的音效要移除");
    assert_eq!(sfx_count(&mut app, SoundKind::Ambience), 1);
}

fn engine_assignment(app: &mut App) -> Vec<Option<u64>> {
    let w = app.world_mut();
    w.query::<&EngineSlot>().iter(w).map(|s| s.0).collect()
}

/// 離行人（沒有鏡頭時的聽者）最近的 n 台車，編號排序。
fn nearest_vehicles(app: &App, n: usize) -> Vec<u64> {
    let w = &app.world().resource::<SimWorld>().0;
    let mut d: Vec<(f32, u64)> = w
        .vehicles
        .iter()
        .map(|v| ((v.obb().center - w.ped.pos).len(), v.id))
        .collect();
    d.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ids: Vec<u64> = d.iter().take(n).map(|(_, id)| *id).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn engine_voices_follow_nearest_vehicles() {
    let mut app = audio_app();
    enter_playing(&mut app);
    for check in 0..6 {
        for _ in 0..40 {
            app.update();
        }
        let cars = app.world().resource::<SimWorld>().0.vehicles.len();
        assert!(cars > ENGINE_VOICES, "需要比音源多的車，現在 {cars} 台");
        let mut got: Vec<u64> = engine_assignment(&mut app).into_iter().flatten().collect();
        got.sort_unstable();
        assert_eq!(
            got,
            nearest_vehicles(&app, ENGINE_VOICES),
            "第 {check} 次檢查"
        );
    }
}

#[test]
fn paused_engines_have_no_vehicle() {
    let mut app = audio_app();
    enter_playing(&mut app);
    for _ in 0..60 {
        app.update();
    }
    assert!(engine_assignment(&mut app).iter().any(Option::is_some));
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Paused);
    app.update();
    app.update();
    assert_eq!(state(&app), AppState::Paused);
    let slots = engine_assignment(&mut app);
    assert_eq!(slots.len(), ENGINE_VOICES);
    assert!(
        slots.iter().all(Option::is_none),
        "暫停時引擎要靜音：{slots:?}"
    );
}

#[test]
fn engine_voices_are_capped() {
    let mut app = audio_app();
    enter_playing(&mut app);
    for _ in 0..120 {
        app.update();
    }
    let cars = app.world().resource::<SimWorld>().0.vehicles.len();
    assert!(
        cars > ENGINE_VOICES,
        "這個測試需要比音源多的車，現在 {cars} 台"
    );
    assert_eq!(sfx_count(&mut app, SoundKind::Engine), ENGINE_VOICES);
}

/// 有按鍵處理的音效 App，停在標題。
fn ui_app() -> App {
    let mut app = audio_app();
    app.add_plugins(input_plugin);
    app.update();
    app
}

fn ui_clicks(app: &mut App) -> usize {
    sfx_count(app, SoundKind::UiMove) + sfx_count(app, SoundKind::UiConfirm)
}

/// 等到播完的介面音都移除（介面音都不到 0.4 秒）。
fn wait_clicks_gone(app: &mut App) {
    for _ in 0..40 {
        app.update();
    }
    assert_eq!(ui_clicks(app), 0);
}

#[test]
fn menu_keys_click() {
    let mut app = ui_app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    assert_eq!(sfx_count(&mut app, SoundKind::UiConfirm), 1);
    press(&mut app, KeyCode::ArrowDown);
    assert_eq!(sfx_count(&mut app, SoundKind::UiMove), 1);
}

#[test]
fn title_ignores_unhandled_keys_silently() {
    // 標題不處理數字鍵與方向鍵：不響。
    let mut app = ui_app();
    for key in [
        KeyCode::Digit1,
        KeyCode::Digit3,
        KeyCode::ArrowDown,
        KeyCode::KeyS,
    ] {
        press(&mut app, key);
        assert_eq!(state(&app), AppState::Title);
        assert_eq!(ui_clicks(&mut app), 0, "{key:?} 在標題不該響");
    }
}

#[test]
fn level_select_digit_clicks() {
    let mut app = ui_app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    wait_clicks_gone(&mut app);
    press(&mut app, KeyCode::Digit2);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(sfx_count(&mut app, SoundKind::UiConfirm), 1);
}

#[test]
fn cleared_r_clicks() {
    let mut app = ui_app();
    enter_playing(&mut app);
    clear_current(&mut app);
    wait_clicks_gone(&mut app);
    press(&mut app, KeyCode::KeyR);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(sfx_count(&mut app, SoundKind::UiConfirm), 1);
}

#[test]
fn esc_and_cursor_unlock_together_click_once() {
    // 網頁版：Esc 送到頁面（這一幀要暫停），瀏覽器也同時解除了滑鼠鎖定；下一幀轉換前不能再響一次。
    let mut app = ui_app();
    enter_playing(&mut app);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.release(KeyCode::Escape);
    }
    app.world_mut().resource_mut::<CursorLocked>().0 = false;
    app.update();
    app.update();
    assert_eq!(state(&app), AppState::Paused);
    assert_eq!(sfx_count(&mut app, SoundKind::UiMove), 1, "只能響一次");
}

#[test]
fn esc_pause_and_esc_back_both_click() {
    let mut app = ui_app();
    enter_playing(&mut app);
    app.update();
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    assert_eq!(sfx_count(&mut app, SoundKind::UiMove), 1, "Esc 暫停要響");
    wait_clicks_gone(&mut app);
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(sfx_count(&mut app, SoundKind::UiConfirm), 1, "繼續要響");
    // 選關按 Esc 回標題，和 Esc 暫停一樣響。
    let mut app = ui_app();
    press(&mut app, KeyCode::Enter);
    wait_clicks_gone(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(sfx_count(&mut app, SoundKind::UiMove), 1, "Esc 回去要響");
}

// ---- 街景與車輛模型 ----

use stay_alive::{Decor, Mat, Prim, PropAssets, vehicle_parts};
use stay_alive_core::level::VehicleKind;

fn decor_count(app: &mut App) -> usize {
    let w = app.world_mut();
    w.query_filtered::<Entity, With<Decor>>().iter(w).count()
}

/// 網頁版效能：每關的道具模型與街景裝飾實體有上限，一次生成。
#[test]
fn decor_entity_budget() {
    for i in 0..level_count() {
        let mut app = scene_app_at(Some(i));
        let n = decor_count(&mut app);
        let id = load_level_at(i).unwrap().id;
        assert!(n > 100, "{id}：裝飾實體只有 {n} 個");
        assert!(n <= 800, "{id}：裝飾實體 {n} 個，超過 800");
        // 不是每幀生成：再跑一秒，數量不變。
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(decor_count(&mut app), n, "{id}：裝飾實體數量會變");
    }
}

/// 道具、裝飾、機車與公車模型共用網格與材質：車流一直產生新車，網格與材質數量也不增加。
#[test]
#[allow(clippy::type_complexity)]
fn models_share_handles() {
    // 第 3 關：違停機車、攤販、紙箱堆、汽機車車流；第 6 關：公車。
    for level in [2, 5] {
        let mut app = scene_app_at(Some(level));
        app.add_plugins(vehicles_plugin);
        app.world_mut().run_schedule(Startup);
        app.update();
        let assets = |app: &App| {
            (
                app.world().resource::<Assets<Mesh>>().len(),
                app.world().resource::<Assets<StandardMaterial>>().len(),
            )
        };
        let before = assets(&app);
        let mut kinds = std::collections::HashSet::new();
        for _ in 0..1800 {
            app.world_mut()
                .resource_mut::<SimWorld>()
                .0
                .step(&Default::default());
            app.update();
            for v in &app.world().resource::<SimWorld>().0.vehicles {
                kinds.insert(format!("{:?}", v.kind));
            }
        }
        assert!(kinds.len() >= 2, "第 {} 關只看到 {kinds:?}", level + 1);
        assert_eq!(
            assets(&app),
            before,
            "第 {} 關產生新車時多了網格或材質",
            level + 1
        );

        // 道具與裝飾、機車與公車的零件：網格只用 Prim 那幾個，材質只用 Mat 那一組。
        let w = app.world_mut();
        let mut meshes = std::collections::HashSet::new();
        let mut mats = std::collections::HashSet::new();
        let mut parts = 0;
        let mut q = w.query::<(
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            Option<&ChildOf>,
            Has<Decor>,
        )>();
        let rows: Vec<(
            AssetId<Mesh>,
            AssetId<StandardMaterial>,
            Option<Entity>,
            bool,
        )> = q
            .iter(w)
            .map(|(m, mat, parent, decor)| (m.id(), mat.id(), parent.map(|p| p.parent()), decor))
            .collect();
        for (mesh, mat, parent, decor) in rows {
            let vehicle_part = parent.is_some_and(|p| w.get::<VehicleTag>(p).is_some());
            if decor || vehicle_part {
                parts += 1;
                meshes.insert(mesh);
                mats.insert(mat);
            }
        }
        assert!(parts > 100, "第 {} 關只有 {parts} 個模型零件", level + 1);
        assert!(meshes.len() <= Prim::COUNT, "網格 {} 種", meshes.len());
        assert!(mats.len() <= Mat::ALL.len(), "材質 {} 種", mats.len());
    }
}

/// 車輛根實體 entity 的網格子實體就是 vehicle_parts(kind, id) 的零件：數量相同，且用到 marker 材質。
fn assert_model(app: &mut App, entity: Entity, kind: VehicleKind, id: u64, marker: Mat) {
    let w = app.world();
    let children = w.get::<Children>(entity).expect("車要有子物件");
    let mats: Vec<AssetId<StandardMaterial>> = children
        .iter()
        .filter(|c| w.get::<Mesh3d>(*c).is_some())
        .filter_map(|c| w.get::<MeshMaterial3d<StandardMaterial>>(c).map(|m| m.id()))
        .collect();
    assert_eq!(
        mats.len(),
        vehicle_parts(kind, id).len(),
        "{kind:?} {id} 的零件數和 vehicle_parts 不同"
    );
    let want = w.resource::<PropAssets>().mat(marker).id();
    assert!(mats.contains(&want), "{kind:?} {id} 沒有 {marker:?} 材質");
}

/// 機車的子實體就是 vehicle_parts(Scooter) 的零件（有騎士，所以有安全帽面罩的材質）。
#[test]
fn scooter_model_matches_parts() {
    let mut app = scene_app_at(Some(2));
    app.add_plugins(vehicles_plugin);
    app.world_mut().run_schedule(Startup);
    let mut checked = 0;
    for _ in 0..1200 {
        app.world_mut()
            .resource_mut::<SimWorld>()
            .0
            .step(&Default::default());
        app.update();
        let scooters: Vec<u64> = app
            .world()
            .resource::<SimWorld>()
            .0
            .vehicles
            .iter()
            .filter(|v| v.kind == VehicleKind::Scooter)
            .map(|v| v.id)
            .collect();
        let mut q = app.world_mut().query::<(Entity, &VehicleTag)>();
        let tagged: Vec<(Entity, u64)> = q
            .iter(app.world())
            .map(|(e, t)| (e, t.id()))
            .filter(|(_, id)| scooters.contains(id))
            .collect();
        for (e, id) in tagged {
            assert_model(&mut app, e, VehicleKind::Scooter, id, Mat::Visor);
            checked += 1;
        }
    }
    assert!(checked > 10, "只檢查到 {checked} 次機車");
}

// ---- 安全評分 ----

/// 有場景、畫面文字與記憶體存檔的無頭 App，停在選關畫面。
fn score_app() -> App {
    let mut app = story_app();
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    app
}

#[test]
fn clearing_shows_and_records_perfect_score() {
    let mut app = score_app();
    press(&mut app, KeyCode::Digit1);
    clear_current(&mut app);
    assert!(
        has_text(&mut app, "安全評分 3／3"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(has_text(&mut app, "○　等綠燈才踏上斑馬線"));
    assert!(has_text(&mut app, "○　不走進車道"));
    assert!(has_text(&mut app, "○　不搶在行駛中的車前面"));
    let best = app.world().resource::<ProgressRes>().0.best_scores["01-right-turn"];
    assert!(best.is_perfect(), "{best:?}");
    let saved = load(app.world().resource::<SaveStore>());
    assert_eq!(saved.best_scores.get("01-right-turn"), Some(&best));
}

#[test]
fn cleared_screen_lists_violations() {
    let mut app = score_app();
    press(&mut app, KeyCode::Digit1);
    // 第 1 關開局是行人紅燈：直接站上斑馬線，再放進終點。
    step_on_crosswalk(&mut app);
    clear_current(&mut app);
    assert!(
        has_text(&mut app, "安全評分 2／3"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(has_text(&mut app, "×　等綠燈才踏上斑馬線（1 次）"));
    assert!(has_text(&mut app, "○　不走進車道"));
    assert_eq!(
        app.world().resource::<ProgressRes>().0.best_scores["01-right-turn"].red_light,
        1
    );
}

/// 已經過過的關，分數比之前好才寫檔；一樣好或比較差都不寫，最佳紀錄不變。
#[test]
fn better_score_is_saved_worse_is_not() {
    let mut app = score_app();
    let id = load_level_at(0).unwrap().id;
    let old = Score {
        road: 2,
        ..Score::default()
    };
    {
        let mut progress = app.world_mut().resource_mut::<ProgressRes>();
        progress.0.mark_cleared(&id);
        progress.0.record_score(&id, old);
    }
    let SaveStore::Memory(slot) = app.world().resource::<SaveStore>().clone() else {
        panic!("測試應該用記憶體存檔");
    };
    *slot.lock().unwrap() = None;
    press(&mut app, KeyCode::Digit1);
    clear_current(&mut app);
    assert!(slot.lock().unwrap().is_some(), "破紀錄要寫入");
    assert!(app.world().resource::<ProgressRes>().0.best_scores[&id].is_perfect());
    assert!(has_text(&mut app, "最佳安全評分 3／3"));

    // 再過一次，一樣滿分：不再寫入。
    *slot.lock().unwrap() = None;
    press(&mut app, KeyCode::KeyR);
    assert_eq!(state(&app), AppState::Playing);
    clear_current(&mut app);
    assert!(slot.lock().unwrap().is_none(), "沒破紀錄不該寫入");

    // 再過一次，紅燈站上斑馬線（比較差）：不寫入，最佳紀錄仍是滿分。
    press(&mut app, KeyCode::KeyR);
    assert_eq!(state(&app), AppState::Playing);
    step_on_crosswalk(&mut app);
    clear_current(&mut app);
    assert!(
        has_text(&mut app, "安全評分 2／3"),
        "{:?}",
        all_texts(&mut app)
    );
    assert!(slot.lock().unwrap().is_none(), "比較差的分數不該寫入");
    assert!(app.world().resource::<ProgressRes>().0.best_scores[&id].is_perfect());
    assert!(has_text(&mut app, "最佳安全評分 3／3"));
}

/// 第 1 關開局是行人紅燈：直接站上斑馬線，跑兩步讓評分記下。
fn step_on_crosswalk(app: &mut App) {
    {
        let mut world = app.world_mut().resource_mut::<SimWorld>();
        assert_eq!(
            world.0.ped_light(),
            stay_alive_core::signal::PedLight::Red,
            "第 1 關開局應該是行人紅燈"
        );
        let cw = world.0.level().crosswalks[0];
        // 站到斑馬線中間：離起點路緣超過 1 公尺，紅燈時才算踏上斑馬線。
        world.0.ped.pos = cw.center();
    }
    app.update();
    app.update();
}

#[test]
fn level_select_shows_best_scores() {
    let mut app = score_app();
    assert!(!has_text(&mut app, "最佳安全評分"), "還沒有分數就不顯示");
    let id = load_level_at(0).unwrap().id;
    app.world_mut()
        .resource_mut::<ProgressRes>()
        .0
        .record_score(
            &id,
            Score {
                close_calls: 1,
                ..Score::default()
            },
        );
    press(&mut app, KeyCode::Escape);
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    let texts = all_texts(&mut app);
    let shown: Vec<_> = texts
        .iter()
        .filter(|t| t.contains("最佳安全評分"))
        .collect();
    assert_eq!(shown, vec!["最佳安全評分 2／3"], "{texts:?}");
}

// ---- 輪椅使用者（#55） ----

/// 輪椅章節：用輪椅的身體走 03-arcade，鏡頭降到坐姿眼高，畫面下緣有輪椅的手；
/// 其他章節照常站著，看不到手。
#[test]
fn wheelchair_chapter_sits_lower_and_shows_hands() {
    let story = load_story().unwrap();
    let n = story
        .chapters
        .iter()
        .position(|c| c.id == "wheelchair-rehab")
        .expect("要有輪椅章節");
    let mut app = story_camera_app();
    start_chapter(&mut app, n);
    assert_eq!(level_id(&app), "03-arcade");
    assert_eq!(profile_of(&app), tuple(Profile::WHEELCHAIR));
    app.update();
    let y = camera_transform(&mut app).translation.y;
    assert!(
        (y - Profile::WHEELCHAIR.eye_height).abs() < 1e-4,
        "坐姿眼高：{y}"
    );
    let (v, parts) = hands(&mut app);
    assert_ne!(v, Visibility::Hidden, "輪椅章節要看得到手");
    assert!(parts >= 4, "兩段手輪圈加兩隻手，只有 {parts} 個零件");
    let titles = hud_titles(&mut app).join("\n");
    assert!(titles.contains("輪椅使用者"), "{titles}");

    let mut app = story_camera_app();
    start_chapter(&mut app, 0);
    app.update();
    let y = camera_transform(&mut app).translation.y;
    assert!((y - 1.6).abs() < 1e-4, "長輩站著：{y}");
    assert_eq!(
        hands(&mut app).0,
        Visibility::Hidden,
        "站著的角色看不到輪椅的手"
    );
}

/// 輪椅的手只在遊玩（含暫停）時看得到：被撞進死亡畫面就收起來，回標題也看不到。
#[test]
fn wheelchair_hands_hidden_when_dead_and_on_title() {
    let mut app = story_camera_app();
    assert_eq!(hands(&mut app).0, Visibility::Hidden, "開機的標題畫面");
    let story = load_story().unwrap();
    let n = story
        .chapters
        .iter()
        .position(|c| c.id == "wheelchair-rehab")
        .expect("要有輪椅章節");
    start_chapter(&mut app, n);
    app.update();
    assert_ne!(hands(&mut app).0, Visibility::Hidden, "遊玩中");
    // 站到北上內側車道（x 16.5）中央等車撞。
    for _ in 0..(120.0 / DT) as usize {
        if state(&app) != AppState::Playing {
            break;
        }
        app.world_mut().resource_mut::<SimWorld>().0.ped.pos = V2::new(16.5, 20.0);
        app.update();
    }
    assert_eq!(state(&app), AppState::Dead);
    app.update();
    assert!(
        app.world().resource::<SimWorld>().0.ped.profile.needs_ramp,
        "死亡畫面仍是輪椅的世界"
    );
    assert_eq!(hands(&mut app).0, Visibility::Hidden, "死亡畫面");
    wait_death_screen(&mut app);
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(hands(&mut app).0, Visibility::Hidden, "回到標題");
}

/// 斜坡畫成黃色警示帶：每個斜坡一個 RampBand。
#[test]
fn ramps_are_drawn() {
    for i in [2, 5] {
        let lv = load_level_at(i).unwrap();
        assert!(!lv.ramps.is_empty(), "{} 有斜坡", lv.id);
        let mut app = scene_app_at(Some(i));
        let n = app
            .world_mut()
            .query_filtered::<Entity, With<RampBand>>()
            .iter(app.world())
            .count();
        assert_eq!(n, lv.ramps.len(), "{}", lv.id);
    }
}

/// 關卡的高低差（路緣石）畫在場景裡：每一段一個 CurbStone。
#[test]
fn curbs_are_drawn() {
    let lv = load_level_at(2).unwrap();
    assert!(!lv.curbs.is_empty(), "第 3 關有高低差");
    let mut app = scene_app_at(Some(2));
    let n = app
        .world_mut()
        .query_filtered::<Entity, With<CurbStone>>()
        .iter(app.world())
        .count();
    assert_eq!(n, lv.curbs.len());
}

// ── 觸控（網頁版的手機與平板）──────────────────────────────

/// 有 Bevy InputPlugin 的無頭 App：鍵盤狀態每幀由 InputPlugin 清掉，觸控按鈕送出的按鍵跟真的視窗一樣。
/// 觸控一開始就啟用（像網頁版在手機上偵測到觸控為主），第一下點擊就有作用。
fn touch_app() -> App {
    let mut app = touch_app_inactive();
    app.world_mut().resource_mut::<TouchState>().active = true;
    app
}

/// 觸控還沒啟用的無頭 App（桌機，或還沒摸過螢幕）。
fn touch_app_inactive() -> App {
    let mut app = App::new();
    app.insert_resource(SaveStore::Memory(Default::default()));
    app.add_plugins((
        MinimalPlugins,
        StatesPlugin,
        bevy::input::InputPlugin,
        SimPlugin,
        input_plugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
        DT,
    )));
    app.update();
    app
}

fn finger(app: &mut App, id: u64, phase: TouchPhase, position: Vec2) {
    app.world_mut().write_message(TouchInput {
        phase,
        position,
        window: Entity::PLACEHOLDER,
        force: None,
        id,
    });
}

/// 目前畫面上送出 key 的觸控按鈕中心（無頭沒有視窗，用預設的視窗大小換成像素）。
fn button_center(app: &App, key: KeyCode) -> Vec2 {
    let buttons = &app.world().resource::<TouchButtons>().0;
    let b = buttons
        .iter()
        .find(|b| b.key == key)
        .unwrap_or_else(|| panic!("{:?} 畫面沒有 {key:?} 的觸控按鈕：{buttons:?}", state(app)));
    b.rect.center() * TOUCH_FALLBACK_VIEWPORT
}

/// 手指點一下 (x, y) 再放開，之後多跑兩幀讓狀態轉換生效。
fn tap_at(app: &mut App, p: Vec2) {
    finger(app, 9, TouchPhase::Started, p);
    app.update();
    finger(app, 9, TouchPhase::Ended, p);
    app.update();
    app.update();
    app.update();
}

fn tap(app: &mut App, key: KeyCode) {
    let p = button_center(app, key);
    tap_at(app, p);
}

#[test]
fn touch_buttons_walk_title_to_level_and_back() {
    let mut app = touch_app();
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    // 選關畫面每關一顆按鈕，直接點第 1 關就開始。
    tap(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(current_level(&app), 0);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Paused);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    clear_current(&mut app);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
}

/// 觸控選關：每一關（含第 7–10 關）都有自己的數字按鈕，點第 n 關的按鈕開始第 n 關（第 10 關是數字鍵 0）。
#[test]
fn touch_level_select_reaches_every_level() {
    for i in 0..level_count() {
        let n = number_of(i);
        let key = [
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
        ][n as usize - 1];
        let mut app = touch_app();
        tap(&mut app, KeyCode::Enter);
        assert_eq!(state(&app), AppState::LevelSelect);
        tap(&mut app, key);
        assert_eq!(state(&app), AppState::Playing, "第 {n} 關");
        assert_eq!(current_level(&app), i, "點 {n} 開的是第 {n} 關");
    }
}

#[test]
fn touch_tap_does_not_leak_to_next_screen() {
    let mut app = touch_app();
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    for _ in 0..10 {
        app.update();
    }
    // 標題的「開始」不會在選關畫面再按一次 Enter 開始第 1 關。
    assert_eq!(state(&app), AppState::LevelSelect);
    assert!(
        !app.world()
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::Enter)
    );
}

#[test]
fn touch_release_outside_button_cancels() {
    let mut app = touch_app();
    let p = button_center(&app, KeyCode::Enter);
    finger(&mut app, 9, TouchPhase::Started, p);
    app.update();
    finger(&mut app, 9, TouchPhase::Moved, Vec2::new(10.0, 10.0));
    app.update();
    finger(&mut app, 9, TouchPhase::Ended, Vec2::new(10.0, 10.0));
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(state(&app), AppState::Title);
    // 點在按鈕外也沒反應。
    tap_at(&mut app, Vec2::new(10.0, 10.0));
    assert_eq!(state(&app), AppState::Title);
}

#[test]
fn touch_stick_on_left_half_walks() {
    let mut app = touch_app();
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Digit1);
    let (start, yaw) = {
        let w = &app.world().resource::<SimWorld>().0;
        (w.ped.pos, w.ped.yaw)
    };
    // 左半邊按下往上推：往前走。
    let origin = Vec2::new(200.0, 500.0);
    finger(&mut app, 1, TouchPhase::Started, origin);
    app.update();
    finger(
        &mut app,
        1,
        TouchPhase::Moved,
        origin - Vec2::new(0.0, 200.0),
    );
    for _ in 0..30 {
        app.update();
    }
    assert!((app.world().resource::<PedInputRes>().0.forward - 1.0).abs() < 1e-6);
    let pos = app.world().resource::<SimWorld>().0.ped.pos;
    let moved = (pos.x - start.x) * yaw.cos() + (pos.y - start.y) * yaw.sin();
    assert!(moved > 0.3, "往前走了 {moved} 公尺");
    // 放開就停。
    finger(
        &mut app,
        1,
        TouchPhase::Ended,
        origin - Vec2::new(0.0, 200.0),
    );
    app.update();
    app.update();
    let input = &app.world().resource::<PedInputRes>().0;
    assert_eq!((input.forward, input.strafe), (0.0, 0.0));
}

#[test]
fn touch_drag_on_right_half_turns() {
    let mut app = touch_app();
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Digit1);
    let yaw = app.world().resource::<SimWorld>().0.ped.yaw;
    // 右半邊往右拖 100 像素：往右轉（yaw 變小），和滑鼠往右移 100 像素一樣多。
    let p = Vec2::new(1000.0, 300.0);
    finger(&mut app, 2, TouchPhase::Started, p);
    app.update();
    // 每幀拖 20 像素（0.06 弧度），不超過成年人一步的轉頭上限，總共和滑鼠移 100 像素一樣轉 0.3 弧度。
    for i in 1..=5 {
        finger(
            &mut app,
            2,
            TouchPhase::Moved,
            p + Vec2::new(20.0 * i as f32, 0.0),
        );
        app.update();
    }
    finger(&mut app, 2, TouchPhase::Ended, p + Vec2::new(100.0, 0.0));
    app.update();
    let turned = angle_diff(app.world().resource::<SimWorld>().0.ped.yaw, yaw);
    assert!((turned + 0.3).abs() < 0.02, "轉了 {turned} 弧度");
    // 轉頭不會走動。
    assert_eq!(app.world().resource::<PedInputRes>().0.forward, 0.0);
}

#[test]
fn touch_stick_ignored_outside_playing() {
    let mut app = touch_app();
    let origin = Vec2::new(200.0, 500.0);
    finger(&mut app, 1, TouchPhase::Started, origin);
    app.update();
    finger(
        &mut app,
        1,
        TouchPhase::Moved,
        origin - Vec2::new(0.0, 200.0),
    );
    app.update();
    app.update();
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(app.world().resource::<PedInputRes>().0.forward, 0.0);
}

/// 把行人放到第一台車上，幾步內被撞（遊玩中的輸入系統每幀改寫 PedInputRes，不能用 die 的走法）。
fn die_by_car(app: &mut App) {
    for _ in 0..600 {
        if !app.world().resource::<SimWorld>().0.vehicles.is_empty() {
            break;
        }
        app.update();
    }
    {
        let mut world = app.world_mut().resource_mut::<SimWorld>();
        let center = world.0.vehicles[0].obb().center;
        world.0.ped.pos = center;
    }
    for _ in 0..5 {
        app.update();
    }
    assert_eq!(state(app), AppState::Dead);
}

/// 倒下期間點觸控的「再試一次」「回標題」也不離開死亡畫面。
#[test]
fn touch_death_buttons_wait_for_fall() {
    let mut app = touch_app();
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Digit1);
    die_by_car(&mut app);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Dead);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Dead);
    for _ in 0..60 {
        app.update();
    }
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
}

#[test]
fn touch_menu_buttons_cover_every_screen() {
    let mut app = touch_app();
    // 設定：↑↓ 選、←→ 調、返回。
    tap(&mut app, KeyCode::KeyO);
    assert_eq!(state(&app), AppState::Settings);
    let fov = app.world().resource::<SettingsRes>().0.fov_deg;
    tap(&mut app, KeyCode::ArrowRight);
    assert_eq!(app.world().resource::<SettingsRes>().0.fov_deg, fov + 5);
    tap(&mut app, KeyCode::ArrowDown);
    assert_eq!(app.world().resource::<stay_alive::SettingsCursor>().0, 1);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    // 關於數據：翻頁與返回。
    tap(&mut app, KeyCode::KeyI);
    assert_eq!(state(&app), AppState::About);
    tap(&mut app, KeyCode::ArrowRight);
    assert_eq!(app.world().resource::<AboutPage>().0, 1);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    // 死亡畫面：再試一次與回標題。
    tap(&mut app, KeyCode::Enter);
    tap(&mut app, KeyCode::Digit1);
    die_by_car(&mut app);
    wait_death_screen(&mut app);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    die_by_car(&mut app);
    wait_death_screen(&mut app);
    tap(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    // 劇情：選章、開場、開始。
    tap(&mut app, KeyCode::KeyT);
    assert_eq!(state(&app), AppState::StorySelect);
    tap(&mut app, KeyCode::Digit1);
    assert_eq!(state(&app), AppState::StoryIntro);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
}

#[test]
fn touch_phone_button_only_when_phone_up() {
    let mut app = touch_app();
    enter_playing(&mut app);
    app.update();
    let has_f = |app: &App| {
        app.world()
            .resource::<TouchButtons>()
            .0
            .iter()
            .any(|b| b.key == KeyCode::KeyF)
    };
    assert!(!has_f(&app));
    {
        let mut world = app.world_mut().resource_mut::<SimWorld>();
        let w = std::mem::replace(&mut world.0, stay_alive::sim_plugin::new_world(0, 0));
        world.0 = w.with_phone();
    }
    for _ in 0..1200 {
        if app.world().resource::<SimWorld>().0.phone_up() {
            break;
        }
        app.update();
    }
    assert!(app.world().resource::<SimWorld>().0.phone_up());
    app.update();
    assert!(has_f(&app));
    tap(&mut app, KeyCode::KeyF);
    assert!(!app.world().resource::<SimWorld>().0.phone_up());
}

/// 只用鍵盤時不會出現觸控按鈕；第一次觸控後才出現。
#[test]
fn touch_buttons_appear_only_after_touch() {
    let mut app = scene_app();
    app.add_plugins(touch_ui_plugin);
    app.update();
    let count = |app: &mut App| {
        app.world_mut()
            .query_filtered::<Entity, With<TouchButtonUi>>()
            .iter(app.world())
            .count()
    };
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
    assert_eq!(count(&mut app), 0);
    finger(&mut app, 3, TouchPhase::Started, Vec2::new(10.0, 10.0));
    app.update();
    finger(&mut app, 3, TouchPhase::Ended, Vec2::new(10.0, 10.0));
    app.update();
    let n = app.world().resource::<TouchButtons>().0.len();
    assert!(n > 0);
    assert_eq!(count(&mut app), n);
    let texts = all_texts(&mut app);
    assert!(texts.iter().any(|t| t == "返回"), "{texts:?}");
}

/// 只用鍵盤：觸控沒啟用、不出按鈕狀態以外的任何改變，W 照樣往前走。
#[test]
fn keyboard_only_leaves_touch_inactive() {
    let mut app = touch_app_inactive();
    enter_playing(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyW);
    app.update();
    assert_eq!(app.world().resource::<PedInputRes>().0.forward, 1.0);
    assert!(!app.world().resource::<TouchState>().active);
}

fn mouse_motion(app: &mut App, delta: Vec2) {
    app.world_mut().write_message(MouseMotion { delta });
}

fn start_level_one_by_touch(app: &mut App) {
    tap(app, KeyCode::Enter);
    tap(app, KeyCode::Digit1);
    assert_eq!(state(app), AppState::Playing);
}

/// 網頁版的觸控拖曳同時會送滑鼠移動：轉頭只算一次。
#[test]
fn touch_drag_with_mouse_motion_turns_once() {
    let mut app = touch_app();
    start_level_one_by_touch(&mut app);
    let yaw = app.world().resource::<SimWorld>().0.ped.yaw;
    let p = Vec2::new(1000.0, 300.0);
    finger(&mut app, 2, TouchPhase::Started, p);
    app.update();
    for i in 1..=5 {
        finger(
            &mut app,
            2,
            TouchPhase::Moved,
            p + Vec2::new(20.0 * i as f32, 0.0),
        );
        mouse_motion(&mut app, Vec2::new(20.0, 0.0));
        app.update();
    }
    finger(&mut app, 2, TouchPhase::Ended, p + Vec2::new(100.0, 0.0));
    mouse_motion(&mut app, Vec2::new(0.0, 0.0));
    app.update();
    let turned = angle_diff(app.world().resource::<SimWorld>().0.ped.yaw, yaw);
    assert!((turned + 0.3).abs() < 0.02, "轉了 {turned} 弧度");
}

/// 推搖桿時瀏覽器送的滑鼠移動不會轉頭。
#[test]
fn touch_stick_with_mouse_motion_does_not_turn() {
    let mut app = touch_app();
    start_level_one_by_touch(&mut app);
    let yaw = app.world().resource::<SimWorld>().0.ped.yaw;
    let origin = Vec2::new(200.0, 500.0);
    finger(&mut app, 1, TouchPhase::Started, origin);
    app.update();
    for i in 1..=5 {
        finger(
            &mut app,
            1,
            TouchPhase::Moved,
            origin + Vec2::new(10.0 * i as f32, -30.0 * i as f32),
        );
        mouse_motion(&mut app, Vec2::new(10.0, -30.0));
        app.update();
    }
    let turned = angle_diff(app.world().resource::<SimWorld>().0.ped.yaw, yaw);
    assert!(turned.abs() < 1e-6, "轉了 {turned} 弧度");
}

/// 觸控還沒啟用時，第一下只把按鈕叫出來，不會按到看不見的按鈕。
#[test]
fn first_touch_only_enables_buttons() {
    let mut app = touch_app_inactive();
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Title);
    assert!(app.world().resource::<TouchState>().active);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::LevelSelect);
}

/// 混用裝置：摸過螢幕之後改用真的滑鼠，觸控就關掉（按鈕收起、遊玩時鎖游標）；
/// 手指按著或剛放開時瀏覽器跟著送的滑鼠事件不算。
#[test]
fn real_mouse_after_touch_disables_touch() {
    let mut app = touch_app();
    let p = Vec2::new(10.0, 10.0);
    finger(&mut app, 4, TouchPhase::Started, p);
    mouse_motion(&mut app, Vec2::new(1.0, 0.0));
    app.update();
    finger(&mut app, 4, TouchPhase::Ended, p);
    mouse_motion(&mut app, Vec2::new(1.0, 0.0));
    app.update();
    mouse_motion(&mut app, Vec2::new(1.0, 0.0));
    app.update();
    assert!(app.world().resource::<TouchState>().active);
    for _ in 0..60 {
        app.update();
    }
    mouse_motion(&mut app, Vec2::new(5.0, 0.0));
    app.update();
    assert!(!app.world().resource::<TouchState>().active);
}

/// 觸控還沒啟用時，同一幀兩根手指一起摸下去也只是啟用，第二根不會按到看不見的按鈕。
#[test]
fn first_touch_with_two_fingers_only_enables_buttons() {
    let mut app = touch_app_inactive();
    let enter = button_center(&app, KeyCode::Enter);
    let blank = Vec2::new(10.0, 10.0);
    finger(&mut app, 1, TouchPhase::Started, blank);
    finger(&mut app, 2, TouchPhase::Started, enter);
    app.update();
    finger(&mut app, 1, TouchPhase::Ended, blank);
    finger(&mut app, 2, TouchPhase::Ended, enter);
    app.update();
    app.update();
    app.update();
    assert_eq!(state(&app), AppState::Title);
    assert!(app.world().resource::<TouchState>().active);
}

/// 觸控啟用時進遊玩不鎖游標；改用真的滑鼠關掉觸控後，再進遊玩照常鎖定。
#[test]
fn cursor_lock_follows_touch_state() {
    use bevy::window::{CursorGrabMode, CursorOptions};
    let mut app = touch_app();
    let cursor = app.world_mut().spawn(CursorOptions::default()).id();
    let grab = |app: &App| app.world().get::<CursorOptions>(cursor).unwrap().grab_mode;
    enter_playing(&mut app);
    assert_eq!(grab(&app), CursorGrabMode::None);
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::Paused);
    app.update();
    assert_eq!(state(&app), AppState::Paused);
    for _ in 0..60 {
        app.update();
    }
    mouse_motion(&mut app, Vec2::new(5.0, 0.0));
    app.update();
    assert!(!app.world().resource::<TouchState>().active);
    enter_playing(&mut app);
    assert_eq!(grab(&app), CursorGrabMode::Locked);
}

/// 網頁版主要指標是觸控（手機、平板）時，觸控筆等走滑鼠路徑的事件不會把觸控關掉。
#[test]
fn coarse_pointer_keeps_touch_on_mouse_events() {
    let mut app = touch_app();
    app.world_mut().resource_mut::<TouchState>().coarse_pointer = true;
    for _ in 0..60 {
        app.update();
    }
    mouse_motion(&mut app, Vec2::new(5.0, 0.0));
    app.update();
    assert!(app.world().resource::<TouchState>().active);
}

/// 選章畫面的觸控按鈕依章數產生：每章一顆數字鍵，點第 4 顆開輪椅使用者那一章。
#[test]
fn touch_story_select_has_button_per_chapter() {
    let mut app = touch_app();
    tap(&mut app, KeyCode::KeyT);
    assert_eq!(state(&app), AppState::StorySelect);
    let story = load_story().unwrap();
    let keys = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
    ];
    let buttons = app.world().resource::<TouchButtons>().0.clone();
    for (i, k) in keys.iter().enumerate() {
        let has = buttons.iter().any(|b| b.key == *k);
        assert_eq!(has, i < story.chapters.len(), "{k:?}：{buttons:?}");
    }
    let n = story
        .chapters
        .iter()
        .position(|c| c.id == "wheelchair-rehab")
        .expect("要有輪椅章節");
    tap(&mut app, keys[n]);
    assert_eq!(state(&app), AppState::StoryIntro);
    tap(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(mode(&app), GameMode::Story { chapter: n, leg: 0 });
    assert!(app.world().resource::<SimWorld>().0.ped.profile.needs_ramp);
}

/// 帶場景與 Image 素材容器的無頭 App（沒有圖片讀取器，所以讀貼圖一定失敗），開機就建第 i 個關卡。
fn textured_scene_app(i: usize) -> App {
    let mut app = App::new();
    app.insert_resource(SaveStore::Memory(Default::default()));
    app.add_plugins((MinimalPlugins, StatesPlugin, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Font>()
        .init_asset::<WorldAsset>()
        .init_asset::<Image>()
        .add_plugins((SimPlugin, LevelScenePlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            DT,
        )))
        .insert_resource(CurrentLevel(i))
        .insert_resource(LoadedLevel(i))
        .insert_resource(SimWorld(stay_alive::sim_plugin::new_world(i, 0)));
    app.update();
    app
}

fn scene_material(app: &App, t: Tex) -> StandardMaterial {
    let h = app.world().resource::<SceneMaterials>().material(t);
    app.world()
        .resource::<Assets<StandardMaterial>>()
        .get(&h)
        .expect("場景材質要在素材容器裡")
        .clone()
}

/// 用到 t 這個場景材質的實體數。
fn entities_with(app: &mut App, t: Tex) -> usize {
    let h = app.world().resource::<SceneMaterials>().material(t);
    let w = app.world_mut();
    w.query::<&MeshMaterial3d<StandardMaterial>>()
        .iter(w)
        .filter(|m| m.0 == h)
        .count()
}

#[test]
fn scene_uses_shared_textured_materials() {
    // 第 3 關有騎樓：路面、人行道、建築牆與騎樓柱都用共用的場景材質。
    let mut app = scene_app_at(Some(2));
    for t in Tex::ALL {
        assert!(entities_with(&mut app, t) > 0, "{t:?} 沒有實體使用");
    }
}

#[test]
fn scene_textures_skip_without_image_assets() {
    // 沒有 Image 素材容器（一般的無頭 App）：不讀貼圖、不 panic，材質維持純色。
    let mut app = scene_app_at(Some(0));
    for _ in 0..5 {
        app.update();
    }
    for t in Tex::ALL {
        assert!(app.world().resource::<SceneMaterials>().image(t).is_none());
        let m = scene_material(&app, t);
        assert!(m.base_color_texture.is_none(), "{t:?}");
        assert_eq!(m.base_color, t.fallback(), "{t:?}");
    }
}

#[test]
fn scene_textures_fall_back_when_load_fails() {
    // 有 Image 容器但讀不到（沒有圖片讀取器）：每種貼圖都有 handle，讀取失敗後材質仍是純色。
    let mut app = textured_scene_app(0);
    for t in Tex::ALL {
        let h = app
            .world()
            .resource::<SceneMaterials>()
            .image(t)
            .cloned()
            .unwrap_or_else(|| panic!("{t:?} 要有貼圖 handle"));
        let path = h
            .path()
            .map(|p| p.path().to_string_lossy().replace('\\', "/"));
        assert_eq!(path.as_deref(), Some(t.path()));
    }
    for _ in 0..30 {
        app.update();
    }
    for t in Tex::ALL {
        let m = scene_material(&app, t);
        assert!(m.base_color_texture.is_none(), "{t:?}");
        assert_eq!(m.base_color, t.fallback(), "{t:?}");
    }
}

#[test]
fn scene_textures_apply_once_loaded() {
    // 貼圖進到 Image 容器後：材質換成貼圖（底色白），貼圖補上 mipmap。
    let mut app = textured_scene_app(0);
    let handles: Vec<Handle<Image>> = Tex::ALL
        .iter()
        .map(|t| {
            app.world()
                .resource::<SceneMaterials>()
                .image(*t)
                .unwrap()
                .clone()
        })
        .collect();
    for h in &handles {
        let img = Image::new_fill(
            bevy::render::render_resource::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            bevy::render::render_resource::TextureDimension::D2,
            &[90, 90, 90, 255],
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            bevy::asset::RenderAssetUsages::default(),
        );
        app.world_mut()
            .resource_mut::<Assets<Image>>()
            .insert(h.id(), img)
            .unwrap();
    }
    app.update();
    for (t, h) in Tex::ALL.iter().zip(&handles) {
        let m = scene_material(&app, *t);
        assert_eq!(m.base_color_texture.as_ref(), Some(h), "{t:?}");
        assert_eq!(m.base_color, Color::WHITE, "{t:?}");
        let img = app.world().resource::<Assets<Image>>().get(h).unwrap();
        assert_eq!(
            img.texture_descriptor.mip_level_count, 3,
            "{t:?}：4×4、2×2、1×1"
        );
    }
}

//! 無頭整合測試：不開視窗、不渲染，只跑狀態切換與模擬。

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::WindowFocused;
use stay_alive::save::load;
use stay_alive::{
    AboutPage, AppState, CurrentLevel, CursorLocked, Facts, GameMode, LevelScenePlugin,
    LevelScoped, LoadedLevel, PedInputRes, PedSignalPost, ProgressRes, Round, SaveStore, SimPlugin,
    SimWorld, VehicleTag, about_pages, input_plugin, screens_plugin, vehicles_plugin,
    yaw_to_rotation,
};
use stay_alive_core::endless::{Leg, Run};
use stay_alive_core::geom::{V2, angle_diff};
use stay_alive_core::level::{level_count, level_number_at, load_level_at};
use stay_alive_core::pedestrian::Profile;
use stay_alive_core::progress::Progress;
use stay_alive_core::sim::{DT, Outcome};
use stay_alive_core::story::load_story;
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
    press(&mut app, KeyCode::Enter);
    assert_eq!(state(&app), AppState::Playing);
    assert_eq!(current_level(&app), 0);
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

/// 選關數字鍵對應 id 開頭的編號：按 5 開 05-no-signal，沒有的編號（9）沒反應。
#[test]
fn digit_matches_level_number() {
    let mut app = app();
    press(&mut app, KeyCode::Enter);
    assert!(
        (0..level_count()).all(|i| number_of(i) != 9),
        "這個測試假設第 9 關不存在"
    );
    press(&mut app, KeyCode::Digit9);
    assert_eq!(state(&app), AppState::LevelSelect);
    press(&mut app, KeyCode::Digit5);
    assert_eq!(state(&app), AppState::Playing);
    let id = app.world().resource::<SimWorld>().0.level().id.clone();
    assert_eq!(id, "05-no-signal");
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
            // 大客車子網格：抬高 1.6 m、依車寬車長縮放，不能偏離車身中心。
            let half = stay_alive_core::level::VehicleKind::Bus.half_extents();
            let children = app.world().get::<Children>(entity).expect("車要有子物件");
            let mesh = children
                .iter()
                .find_map(|c| {
                    let w = app.world();
                    w.get::<Mesh3d>(c).and(w.get::<Transform>(c))
                })
                .expect("大客車要有車身網格");
            assert_eq!(mesh.translation, Vec3::new(0.0, 1.6, 0.0));
            assert!(
                (mesh.scale.x - 2.0 * half.y / 2.5).abs() < 1e-4,
                "{:?}",
                mesh.scale
            );
            assert!(
                (mesh.scale.z - 2.0 * half.x / 12.0).abs() < 1e-4,
                "{:?}",
                mesh.scale
            );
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

const CHAPTER_KEYS: [KeyCode; 3] = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3];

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
    assert!(has_text(&mut app, "1–3 選章　　Esc 回標題"));
    for c in &story.chapters {
        assert!(has_text(&mut app, &c.title), "{:?}", all_texts(&mut app));
        assert!(has_text(&mut app, c.role.name()));
    }
    assert!(!has_text(&mut app, "已完成"), "還沒玩過的章節不該標已完成");
    press(&mut app, KeyCode::Escape);
    assert_eq!(state(&app), AppState::Title);
    assert_eq!(mode(&app), GameMode::Levels);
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
    for n in 0..3 {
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

//! 模擬層：持有 core 的 World，依 Bevy 的時間推進，切換死亡、過關與暫停。只放邏輯，不碰渲染。
//! 標題畫面（以及從標題進的設定畫面）背景跑第 1 關的車流，行人放在地圖外。

use crate::audio::UiSound;
use crate::endless::GameMode;
use crate::levels::{self, CurrentLevel, LevelScoped, LoadedLevel};
use crate::save::SettingsRes;
use crate::settings_menu::SettingsFrom;
use crate::state::AppState;
use bevy::prelude::*;
use bevy::window::WindowFocused;
use stay_alive_core::facts::{FACTS_TOML, FactBook, load_factbook};
use stay_alive_core::geom::V2;
use stay_alive_core::level::load_level_at;
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::sim::{Outcome, World};

/// 目前這一局的模擬世界。
#[derive(Resource)]
pub struct SimWorld(pub World);

/// 這一幀的行人操作輸入；turn 在模擬吃掉後歸零。
#[derive(Resource, Default)]
pub struct PedInputRes(pub PedInput);

/// 事故數據與死亡文案。
#[derive(Resource)]
pub struct Facts(pub FactBook);

/// 游標目前是否鎖定在遊戲裡。網頁版由畫面層依瀏覽器的 pointer lock 狀態更新；
/// 遊玩中變成 false（例如瀏覽器在玩家按 Esc 時自己解除鎖定）就暫停。
#[derive(Resource)]
pub struct CursorLocked(pub bool);

impl Default for CursorLocked {
    fn default() -> Self {
        CursorLocked(true)
    }
}

/// 推進模擬的系統；讀輸入的系統排在它前面，畫面同步排在它後面。
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SimStep;

/// 已經開過幾局；每局換一個亂數種子，重來時車流才不會一模一樣。
/// 開新一局時會改變，畫面層用 resource_changed::<Round> 重設自己的狀態。
#[derive(Resource, Default)]
pub struct Round(pub u64);

/// 模擬外掛：建立世界、推進時間、切換狀態。
pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        let book = load_factbook(FACTS_TOML).expect("內嵌的 facts.toml 應該能載入");
        app.init_state::<AppState>()
            .add_message::<WindowFocused>()
            .add_message::<UiSound>()
            .init_resource::<PedInputRes>()
            .init_resource::<CursorLocked>()
            .init_resource::<Round>()
            .insert_resource(SimWorld(new_world(0, 0)))
            .insert_resource(Facts(book))
            .add_plugins((
                levels::plugin,
                crate::about::plugin,
                crate::save::plugin,
                crate::endless::plugin,
                crate::story::plugin,
                crate::settings_menu::plugin,
                crate::touch::plugin,
            ))
            // 在 PreUpdate 讀焦點事件，同一幀的狀態轉換就會切到暫停。
            .add_systems(
                PreUpdate,
                (pause_on_focus_loss, pause_on_cursor_unlock).run_if(in_state(AppState::Playing)),
            )
            // 進入遊玩時游標會重新鎖定（網頁版要等瀏覽器回應），先視為已鎖定。
            .add_systems(OnEnter(AppState::Playing), assume_cursor_locked)
            .add_systems(
                Update,
                (
                    advance_world
                        .in_set(SimStep)
                        .run_if(in_state(AppState::Playing)),
                    advance_title.in_set(SimStep).run_if(parked_background),
                    apply_fov
                        .before(SimStep)
                        .run_if(resource_changed::<SettingsRes>),
                ),
            )
            // 標題畫面不放行人；回標題時場景不是第 1 關或這一局已經結束（死亡、過關），
            // 背景換回第 1 關的新車流。
            .add_systems(
                OnEnter(AppState::Title),
                (start_title_world, park_pedestrian).chain(),
            )
            // 劇情章末按 Enter 直接回選章，不經過標題：同樣換回停好行人的背景世界。
            .add_systems(
                OnTransition {
                    exited: AppState::Cleared,
                    entered: AppState::StorySelect,
                },
                (story_end_world, park_pedestrian).chain(),
            );
        // 從暫停回來沿用原本的世界，其他情況開新的一局。
        for from in [
            AppState::Title,
            AppState::LevelSelect,
            AppState::StoryIntro,
            AppState::Dead,
            AppState::Cleared,
        ] {
            app.add_systems(
                OnTransition {
                    exited: from,
                    entered: AppState::Playing,
                },
                start_new_round,
            );
        }
    }
}

/// 標題畫面背景時行人放的位置：地圖外很遠，車不會撞到、不會為他停，也不會過關。
pub const PARKED: V2 = V2::new(-1000.0, -1000.0);

/// 現在是不是在顯示標題畫面的背景：標題，或從標題進的設定畫面。
pub fn is_title_background(state: &AppState, from: &SettingsFrom) -> bool {
    match state {
        AppState::Title => true,
        AppState::Settings => from.0 == AppState::Title,
        _ => false,
    }
}

/// 背景車流要不要跑：行人放在地圖外（標題、選關、選章、開場、關於、從標題進的設定），
/// 而且不在遊玩或暫停中。
fn parked_background(state: Res<State<AppState>>, world: Res<SimWorld>) -> bool {
    world.0.ped.pos == PARKED && !matches!(state.get(), AppState::Playing | AppState::Paused)
}

/// 第 level 關（0 起算）的新世界；第幾局加在關卡種子上。
pub fn new_world(level: usize, attempt: u64) -> World {
    let mut level = load_level_at(level).expect("內嵌的關卡應該能載入");
    level.seed = level.seed.wrapping_add(attempt);
    World::new(level, Profile::ADULT)
}

/// 開新的一局；關卡換了就移除舊關卡的實體，畫面層看到 LoadedLevel 改變會依新關卡重建。
/// 關卡模式玩選的那一關；無盡生存玩這一段的關卡，套上當天難度；劇情模式玩這一段的關卡，用該章的角色。
/// 世界套用玩家設定的視野角。
#[allow(clippy::too_many_arguments)]
fn start_new_round(
    mut commands: Commands,
    mut world: ResMut<SimWorld>,
    mut input: ResMut<PedInputRes>,
    mut round: ResMut<Round>,
    current: Res<CurrentLevel>,
    mode: Res<GameMode>,
    settings: Res<SettingsRes>,
    mut loaded: ResMut<LoadedLevel>,
    scoped: Query<Entity, With<LevelScoped>>,
) {
    let (index, new) = match *mode {
        GameMode::Levels => (current.0, new_world(current.0, round.0)),
        GameMode::Endless(run) => (run.level_index(), run.world()),
        GameMode::Story { chapter, leg } => crate::story::world_for(chapter, leg, round.0),
    };
    switch_level(&mut commands, &mut loaded, &scoped, index);
    world.0 = new;
    world.0.set_fov(settings.0.fov_rad());
    round.0 += 1;
    input.0 = PedInput::default();
}

/// 關卡換了就移除舊關卡的實體，畫面層看到 LoadedLevel 改變會依新關卡重建。
/// 只在真的換關時才改 LoadedLevel，畫面層才不會重建同一關。
fn switch_level(
    commands: &mut Commands,
    loaded: &mut ResMut<LoadedLevel>,
    scoped: &Query<Entity, With<LevelScoped>>,
    index: usize,
) {
    if loaded.0 != index {
        for e in scoped {
            commands.entity(e).despawn();
        }
        loaded.0 = index;
    }
}

/// 回標題時場景不是第 1 關、或這一局已經結束：背景換成第 1 關的新車流（開局不同的種子），
/// 行人由 park_pedestrian 移走。開機第一次進標題不換（開機的世界就是第 1 關；測試也可能先放好別關）。
fn start_title_world(
    mut commands: Commands,
    mut world: ResMut<SimWorld>,
    mut round: ResMut<Round>,
    settings: Res<SettingsRes>,
    mut loaded: ResMut<LoadedLevel>,
    scoped: Query<Entity, With<LevelScoped>>,
    mut booted: Local<bool>,
) {
    if !std::mem::replace(&mut *booted, true) {
        return;
    }
    if loaded.0 == 0 && world.0.outcome == Outcome::Running {
        return;
    }
    reset_background_world(
        &mut commands,
        &mut world,
        &mut round,
        &settings,
        &mut loaded,
        &scoped,
    );
}

/// 劇情章末回選章：這一局已經過關結束，背景一律換成第 1 關的新車流，行人由 park_pedestrian 移走。
fn story_end_world(
    mut commands: Commands,
    mut world: ResMut<SimWorld>,
    mut round: ResMut<Round>,
    settings: Res<SettingsRes>,
    mut loaded: ResMut<LoadedLevel>,
    scoped: Query<Entity, With<LevelScoped>>,
) {
    reset_background_world(
        &mut commands,
        &mut world,
        &mut round,
        &settings,
        &mut loaded,
        &scoped,
    );
}

/// 背景世界換成第 1 關的新車流（開局不同的種子）。
fn reset_background_world(
    commands: &mut Commands,
    world: &mut ResMut<SimWorld>,
    round: &mut ResMut<Round>,
    settings: &SettingsRes,
    loaded: &mut ResMut<LoadedLevel>,
    scoped: &Query<Entity, With<LevelScoped>>,
) {
    switch_level(commands, loaded, scoped, 0);
    world.0 = new_world(0, round.0);
    world.0.set_fov(settings.0.fov_rad());
    // 換了世界，車輛編號從頭算；改 Round 讓畫面層清掉舊的車輛模型。
    round.0 += 1;
}

/// 標題畫面不放行人：移到地圖外。進遊玩時一定會開新的一局，不影響玩家的行人。
fn park_pedestrian(mut world: ResMut<SimWorld>) {
    world.0.ped.pos = PARKED;
}

/// 標題與其他選單畫面的背景車流：沒有行人輸入，不論結果都不切換狀態。
fn advance_title(time: Res<Time>, mut world: ResMut<SimWorld>) {
    world.0.advance(time.delta_secs(), &PedInput::default());
}

/// 設定的視野角改了：目前的世界馬上套用，看得到的範圍與畫面一致。
fn apply_fov(settings: Res<SettingsRes>, mut world: ResMut<SimWorld>) {
    let fov = settings.0.fov_rad();
    if world.0.fov() != fov {
        world.0.set_fov(fov);
    }
}

fn advance_world(
    time: Res<Time>,
    mut world: ResMut<SimWorld>,
    mut input: ResMut<PedInputRes>,
    mut next: ResMut<NextState<AppState>>,
) {
    let before = world.0.time;
    let outcome = *world.0.advance(time.delta_secs(), &input.0);
    // 這一幀真的走了模擬步才把轉頭量與收起手機用掉；畫面比模擬快時，留到下一幀。
    if world.0.time != before {
        input.0.turn = 0.0;
        input.0.put_phone_away = false;
    }
    match outcome {
        Outcome::Running => {}
        Outcome::Dead { .. } => next.set(AppState::Dead),
        Outcome::Cleared { .. } => next.set(AppState::Cleared),
    }
}

fn assume_cursor_locked(mut locked: ResMut<CursorLocked>) {
    locked.0 = true;
}

/// 網頁版玩家按 Esc 時，瀏覽器自己解除鎖定、按鍵不一定送到頁面：比照 Esc 暫停發出介面音。
fn pause_on_cursor_unlock(
    locked: Res<CursorLocked>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if !locked.0 {
        // 同一次 Esc 已經由遊玩中的按鍵處理要求暫停（還沒轉換）時不再響第二次。
        if !matches!(*next, NextState::Pending(_)) {
            ui.write(UiSound::Move);
        }
        next.set(AppState::Paused);
    }
}

fn pause_on_focus_loss(
    mut focus: MessageReader<WindowFocused>,
    mut next: ResMut<NextState<AppState>>,
) {
    if focus.read().any(|f| !f.focused) {
        next.set(AppState::Paused);
    }
}

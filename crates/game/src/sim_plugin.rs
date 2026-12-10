//! 模擬層：持有 core 的 World，依 Bevy 的時間推進，切換死亡、過關與暫停。只放邏輯，不碰渲染。

use crate::endless::GameMode;
use crate::levels::{self, CurrentLevel, LevelScoped, LoadedLevel};
use crate::state::AppState;
use bevy::prelude::*;
use bevy::window::WindowFocused;
use stay_alive_core::facts::{FACTS_TOML, FactBook, load_factbook};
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
                advance_world
                    .in_set(SimStep)
                    .run_if(in_state(AppState::Playing)),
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

/// 第 level 關（0 起算）的新世界；第幾局加在關卡種子上。
pub fn new_world(level: usize, attempt: u64) -> World {
    let mut level = load_level_at(level).expect("內嵌的關卡應該能載入");
    level.seed = level.seed.wrapping_add(attempt);
    World::new(level, Profile::ADULT)
}

/// 開新的一局；關卡換了就移除舊關卡的實體，畫面層看到 LoadedLevel 改變會依新關卡重建。
/// 關卡模式玩選的那一關；無盡生存玩這一段的關卡，套上當天難度；劇情模式玩這一段的關卡，用該章的角色。
#[allow(clippy::too_many_arguments)]
fn start_new_round(
    mut commands: Commands,
    mut world: ResMut<SimWorld>,
    mut input: ResMut<PedInputRes>,
    mut round: ResMut<Round>,
    current: Res<CurrentLevel>,
    mode: Res<GameMode>,
    mut loaded: ResMut<LoadedLevel>,
    scoped: Query<Entity, With<LevelScoped>>,
) {
    let (index, new) = match *mode {
        GameMode::Levels => (current.0, new_world(current.0, round.0)),
        GameMode::Endless(run) => (run.level_index(), run.world()),
        GameMode::Story { chapter, leg } => crate::story::world_for(chapter, leg, round.0),
    };
    if loaded.0 != index {
        for e in &scoped {
            commands.entity(e).despawn();
        }
        loaded.0 = index;
    }
    world.0 = new;
    round.0 += 1;
    input.0 = PedInput::default();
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

fn pause_on_cursor_unlock(locked: Res<CursorLocked>, mut next: ResMut<NextState<AppState>>) {
    if !locked.0 {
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

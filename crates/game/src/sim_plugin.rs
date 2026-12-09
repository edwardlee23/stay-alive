//! 模擬層：持有 core 的 World，依 Bevy 的時間推進，切換死亡、過關與暫停。只放邏輯，不碰渲染。

use crate::state::AppState;
use bevy::prelude::*;
use bevy::window::WindowFocused;
use stay_alive_core::facts::{FACTS_TOML, FactBook, load_factbook};
use stay_alive_core::level::{LEVEL1_RON, load_level};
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
            .init_resource::<Round>()
            .insert_resource(SimWorld(new_world(0)))
            .insert_resource(Facts(book))
            // 在 PreUpdate 讀焦點事件，同一幀的狀態轉換就會切到暫停。
            .add_systems(
                PreUpdate,
                pause_on_focus_loss.run_if(in_state(AppState::Playing)),
            )
            .add_systems(
                Update,
                advance_world
                    .in_set(SimStep)
                    .run_if(in_state(AppState::Playing)),
            );
        // 從暫停回來沿用原本的世界，其他情況開新的一局。
        for from in [AppState::Title, AppState::Dead, AppState::Cleared] {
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

/// 第 1 關的新世界；第幾局加在關卡種子上。
fn new_world(attempt: u64) -> World {
    let mut level = load_level(LEVEL1_RON).expect("內嵌的第 1 關應該能載入");
    level.seed = level.seed.wrapping_add(attempt);
    World::new(level, Profile::ADULT)
}

fn start_new_round(
    mut world: ResMut<SimWorld>,
    mut input: ResMut<PedInputRes>,
    mut round: ResMut<Round>,
) {
    world.0 = new_world(round.0);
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
    // 這一幀真的走了模擬步才把轉頭量用掉；畫面比模擬快時，滑鼠移動留到下一幀。
    if world.0.time != before {
        input.0.turn = 0.0;
    }
    match outcome {
        Outcome::Running => {}
        Outcome::Dead { .. } => next.set(AppState::Dead),
        Outcome::Cleared { .. } => next.set(AppState::Cleared),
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

//! 無盡生存模式：模式切換、一天兩段路的過關與死亡、最佳紀錄。只放邏輯，不碰渲染。
//!
//! 沿用關卡模式的 Playing／Dead／Cleared 狀態與死亡畫面，不另開模擬：
//! 開新一局時依 GameMode 建世界（sim_plugin），畫面文字依 GameMode 換（screens、hud）。

use crate::audio::UiSound;
use crate::levels::enter_pressed;
use crate::save::{ProgressRes, SaveStore, save};
use crate::sim_plugin::Round;
use crate::state::AppState;
use crate::text;
use bevy::prelude::*;
use stay_alive_core::endless::{Leg, Run};
use stay_alive_core::sim::World;

/// 目前玩的模式：關卡模式，或無盡生存的哪一輪、走到哪。
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GameMode {
    #[default]
    Levels,
    Endless(Run),
    /// 劇情模式：第幾章、第幾段（都 0 起算）。最後一段過完時 leg 等於段數（章末）。
    Story {
        chapter: usize,
        leg: usize,
    },
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<GameMode>()
        .init_resource::<TitleEPressed>()
        .add_systems(OnEnter(AppState::Title), back_to_levels)
        // 進選關一定是關卡模式（例如同一幀放開 E 又按 Enter 時的保險）。
        .add_systems(OnEnter(AppState::LevelSelect), back_to_levels)
        .add_systems(OnExit(AppState::Title), forget_title_e)
        .add_systems(OnEnter(AppState::Dead), record_death.run_if(is_endless))
        .add_systems(OnEnter(AppState::Cleared), finish_leg.run_if(is_endless))
        .add_systems(
            Update,
            (
                // 排在關卡模式的標題按鍵之後：同一幀放開 E 又按 Enter 時，無盡生存勝出。
                title_endless_key
                    .after(crate::levels::title_keys)
                    .run_if(in_state(AppState::Title)),
                dead_keys
                    .run_if(in_state(AppState::Dead))
                    .run_if(crate::levels::death_screen_ready)
                    .run_if(is_endless),
                cleared_keys
                    .run_if(in_state(AppState::Cleared))
                    .run_if(is_endless),
            ),
        );
}

/// 現在是不是無盡生存。
pub(crate) fn is_endless(mode: Res<GameMode>) -> bool {
    matches!(*mode, GameMode::Endless(_))
}

/// 現在是不是關卡模式。
pub(crate) fn is_levels(mode: Res<GameMode>) -> bool {
    *mode == GameMode::Levels
}

/// 新一輪的種子：混入已開過幾局（Round）與開機後經過的真實時間，開機後的第一輪也不會永遠同一套。
/// 無頭測試的時間是手動推進的，同樣的步數得到同樣的種子，測試仍可預期。
fn run_seed(round: &Round, time: &Time<Real>) -> u64 {
    new_seed(round.0 ^ (time.elapsed().as_nanos() as u64).rotate_left(32))
}

/// splitmix64 的收尾，讓相近的輸入得到差很多的種子。input 是 run_seed 把 Round 與時間混好的值。
fn new_seed(input: u64) -> u64 {
    let mut z = input.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// 回標題時這一輪就結束了，模式回到關卡模式。
pub(crate) fn back_to_levels(mut mode: ResMut<GameMode>) {
    mode.set_if_neq(GameMode::Levels);
}

/// E 是不是在標題畫面按下的；離開標題時清掉。
#[derive(Resource, Default)]
pub(crate) struct TitleEPressed(bool);

fn forget_title_e(mut pressed: ResMut<TitleEPressed>) {
    pressed.0 = false;
}

/// 標題畫面放開 E：解鎖了才開新的一輪，從第 1 天去程開始；沒解鎖沒反應。
/// E 在遊戲中是右轉頭，按下就開始的話，還按著的 E 會讓開局就轉向，所以等放開才開始。
/// 只認在標題畫面按下的 E：在死亡或過關畫面就按著、回標題後才放開的不算。
#[allow(clippy::too_many_arguments)]
pub(crate) fn title_endless_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut pressed: ResMut<TitleEPressed>,
    progress: Res<ProgressRes>,
    round: Res<Round>,
    time: Res<Time<Real>>,
    mut mode: ResMut<GameMode>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyE) {
        pressed.0 = true;
    }
    if keys.just_released(KeyCode::KeyE)
        && std::mem::take(&mut pressed.0)
        && progress.0.endless_unlocked()
    {
        ui.write(UiSound::Confirm);
        *mode = GameMode::Endless(Run::new(run_seed(&round, &time)));
        next.set(AppState::Playing);
    }
}

/// 記下活了幾天；破紀錄才寫存檔。
fn record_days(progress: &mut ProgressRes, store: &SaveStore, days: u32) {
    if progress.0.record_days(days) {
        save(store, &progress.0);
    }
}

/// 死了：已經平安到家的天數（不含今天）算進最佳紀錄。
fn record_death(mode: Res<GameMode>, mut progress: ResMut<ProgressRes>, store: Res<SaveStore>) {
    if let GameMode::Endless(run) = *mode {
        record_days(&mut progress, &store, run.days_survived());
    }
}

/// 過完一段：去程 → 回程；回程 → 下一天去程，剛到家的這一天算進最佳紀錄。
/// 過關畫面排在這之後，看推進後的 Run 決定文字。
pub(crate) fn finish_leg(
    mut mode: ResMut<GameMode>,
    mut progress: ResMut<ProgressRes>,
    store: Res<SaveStore>,
) {
    if let GameMode::Endless(run) = mode.as_mut() {
        run.after_clear();
        if run.leg == Leg::Outbound {
            record_days(&mut progress, &store, run.days_survived());
        }
    }
}

/// 死亡畫面：Enter 換新種子從第 1 天重來、Esc 回標題。
fn dead_keys(
    keys: Res<ButtonInput<KeyCode>>,
    round: Res<Round>,
    time: Res<Time<Real>>,
    mut mode: ResMut<GameMode>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) {
        *mode = GameMode::Endless(Run::new(run_seed(&round, &time)));
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    }
}

/// 過關畫面：Enter 走下一段（Run 在進過關畫面時已經推進）、Esc 回標題。
fn cleared_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if enter_pressed(&keys) {
        ui.write(UiSound::Confirm);
        next.set(AppState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    }
}

/// HUD 右上的關卡標題：無盡生存在原標題前加上第幾天與去程或回程。
pub(crate) fn hud_title(mode: &GameMode, world: &World) -> String {
    let title = &world.level().title;
    match mode {
        GameMode::Levels => title.clone(),
        GameMode::Endless(run) => {
            let leg = match run.leg {
                Leg::Outbound => text::ENDLESS_OUTBOUND,
                Leg::Return => text::ENDLESS_RETURN,
            };
            let head = text::fill(text::ENDLESS_HUD, &[&run.day.to_string(), leg]);
            format!("{head}　{title}")
        }
        GameMode::Story { chapter, leg } => crate::story::hud_title(*chapter, *leg),
    }
}

/// 過關畫面在無盡生存的文字：剛到便利商店，或第 N 天平安到家。run 是推進過後的。
pub(crate) fn cleared_line(run: &Run) -> String {
    match run.leg {
        // 推進後是回程：剛走完去程。
        Leg::Return => text::ENDLESS_AT_STORE.to_string(),
        // 推進後是下一天的去程：剛到家的那天就是已平安到家的天數。
        Leg::Outbound => text::fill(text::ENDLESS_HOME, &[&run.days_survived().to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_differ_by_round() {
        assert_eq!(new_seed(3), new_seed(3));
        assert_ne!(new_seed(0), new_seed(1));
    }

    #[test]
    fn cleared_line_follows_leg() {
        let mut run = Run::new(1);
        run.after_clear();
        assert_eq!(cleared_line(&run), text::ENDLESS_AT_STORE);
        run.after_clear();
        assert_eq!(cleared_line(&run), "第 1 天，平安到家。");
    }
}

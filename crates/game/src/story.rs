//! 劇情模式：選章、開場、段落之間的過關與死亡按鍵、章末記錄。只放邏輯，不碰渲染。
//!
//! 沿用關卡模式的 Playing／Dead／Cleared 狀態與死亡畫面，和無盡生存一樣以 GameMode 分流：
//! 開新一局時依 GameMode::Story 建世界（sim_plugin），畫面文字依 GameMode 換（screens、hud）。
//! 一章的第一段之前有開場畫面（StoryIntro）；之後每段的串場文字顯示在上一段的過關畫面上，
//! 最後一段過完的過關畫面就是章末反思。

use crate::audio::UiSound;
use crate::endless::{GameMode, back_to_levels};
use crate::levels::enter_pressed;
use crate::save::{ProgressRes, SaveStore, save};
use crate::state::AppState;
use crate::text;
use bevy::prelude::*;
use stay_alive_core::endless::apply;
use stay_alive_core::level::{level_count, load_level_at};
use stay_alive_core::sim::World;
use stay_alive_core::story::{Chapter, Story, load_story};
use std::sync::OnceLock;

/// 選章用的數字鍵：第 n 個鍵開第 n 章。
const CHAPTER_KEYS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// 內嵌的章節檔，第一次用到時解析一次。
pub(crate) fn story() -> &'static Story {
    static STORY: OnceLock<Story> = OnceLock::new();
    STORY.get_or_init(|| load_story().expect("內嵌的 chapters.ron 應該能載入"))
}

/// 第 chapter 章（0 起算）。
pub(crate) fn chapter(chapter: usize) -> &'static Chapter {
    &story().chapters[chapter]
}

/// 這一章的段都走完了沒：過完最後一段時 leg 會推進到段數。
pub(crate) fn finished(chapter_index: usize, leg: usize) -> bool {
    leg >= chapter(chapter_index).legs.len()
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<TitleTPressed>()
        // 選章畫面還沒選章，模式一定是關卡模式（章末按 Enter 回來時也是）。
        .add_systems(OnEnter(AppState::StorySelect), back_to_levels)
        .add_systems(OnExit(AppState::Title), forget_title_t)
        .add_systems(OnEnter(AppState::Cleared), finish_leg.run_if(is_story))
        .add_systems(
            Update,
            (
                // 排在關卡模式與無盡生存的標題按鍵之後：同一幀放開 T 又按 Enter 或放開 E 時，劇情模式勝出；
                // 進選章畫面時模式回到關卡模式，所以不論誰勝出，狀態與模式都一致。
                title_story_key
                    .after(crate::endless::title_endless_key)
                    .run_if(in_state(AppState::Title)),
                select_keys.run_if(in_state(AppState::StorySelect)),
                intro_keys.run_if(in_state(AppState::StoryIntro)),
                dead_keys
                    .run_if(in_state(AppState::Dead))
                    .run_if(crate::levels::death_screen_ready)
                    .run_if(is_story),
                cleared_keys
                    .run_if(in_state(AppState::Cleared))
                    .run_if(is_story),
            ),
        );
}

/// 現在是不是劇情模式。
pub(crate) fn is_story(mode: Res<GameMode>) -> bool {
    matches!(*mode, GameMode::Story { .. })
}

/// T 是不是在標題畫面按下的；離開標題時清掉。
#[derive(Resource, Default)]
pub(crate) struct TitleTPressed(bool);

fn forget_title_t(mut pressed: ResMut<TitleTPressed>) {
    pressed.0 = false;
}

/// 標題畫面放開 T：開選章畫面。比照無盡生存的 E，等放開才切換，
/// 只認在標題畫面按下的 T：在死亡或過關畫面就按著、回標題後才放開的不算。
pub(crate) fn title_story_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut pressed: ResMut<TitleTPressed>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    if keys.just_pressed(KeyCode::KeyT) {
        pressed.0 = true;
    }
    if keys.just_released(KeyCode::KeyT) && std::mem::take(&mut pressed.0) {
        ui.write(UiSound::Confirm);
        next.set(AppState::StorySelect);
    }
}

/// 選章畫面：數字鍵開始該章（先看開場）、Esc 回標題。
fn select_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut mode: ResMut<GameMode>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    let count = story().chapters.len();
    let picked = CHAPTER_KEYS
        .iter()
        .take(count)
        .position(|k| keys.just_pressed(*k));
    if let Some(c) = picked {
        *mode = GameMode::Story { chapter: c, leg: 0 };
        ui.write(UiSound::Confirm);
        next.set(AppState::StoryIntro);
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    }
}

/// 開場畫面：Enter 開始走第 1 段、Esc 回標題。
fn intro_keys(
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

/// 死亡畫面：Enter 重走同一段（同一個角色、同一段的車流）、Esc 回標題。
fn dead_keys(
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

/// 過關畫面：還有下一段時 Enter 走下一段（進過關畫面時已經推進）、Esc 回標題；
/// 章末 Enter 回選章畫面（Esc 也回標題）。
fn cleared_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<GameMode>,
    mut ui: MessageWriter<UiSound>,
    mut next: ResMut<NextState<AppState>>,
) {
    let GameMode::Story { chapter, leg } = *mode else {
        return;
    };
    if enter_pressed(&keys) {
        ui.write(UiSound::Confirm);
        next.set(if finished(chapter, leg) {
            AppState::StorySelect
        } else {
            AppState::Playing
        });
    } else if keys.just_pressed(KeyCode::Escape) {
        ui.write(UiSound::Move);
        next.set(AppState::Title);
    }
}

/// 過完一段：推進到下一段；最後一段過完就記下這章玩完了，第一次玩完才寫存檔。
/// 過關畫面排在這之後，看推進後的段決定顯示串場還是章末。劇情模式的過關不算關卡模式的過關。
pub(crate) fn finish_leg(
    mut mode: ResMut<GameMode>,
    mut progress: ResMut<ProgressRes>,
    store: Res<SaveStore>,
) {
    if let GameMode::Story { chapter: c, leg } = mode.as_mut() {
        *leg += 1;
        if finished(*c, *leg) && progress.0.mark_story_done(&chapter(*c).id) {
            save(&store, &progress.0);
        }
    }
}

/// 第 chapter 章第 leg 段（都 0 起算）的世界與關卡索引：載入該段的關卡，第幾局加在關卡種子上，
/// 套上該段的車流倍率，用該章角色的身體；學生章節開啟手機。
pub(crate) fn world_for(chapter_index: usize, leg: usize, attempt: u64) -> (usize, World) {
    let c = chapter(chapter_index);
    let l = &c.legs[leg.min(c.legs.len() - 1)];
    let index = (0..level_count())
        .find(|&i| load_level_at(i).is_ok_and(|lv| lv.id == l.level))
        .expect("章節檔驗證過，關卡一定存在");
    let mut level = load_level_at(index).expect("內嵌的關卡應該能載入");
    level.seed = level.seed.wrapping_add(attempt);
    if let Some(t) = l.traffic {
        apply(&mut level, t);
    }
    let world = World::new(level, c.role.profile());
    let world = if c.role.has_phone() {
        world.with_phone()
    } else {
        world
    };
    (index, world)
}

/// HUD 右上的標題：章名與第幾段（共幾段），下一行是角色名。
pub(crate) fn hud_title(chapter_index: usize, leg: usize) -> String {
    let c = chapter(chapter_index);
    let n = c.legs.len();
    let head = text::fill(
        text::STORY_HUD,
        &[&c.title, &(leg.min(n - 1) + 1).to_string(), &n.to_string()],
    );
    format!("{head}\n{}", c.role.name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use stay_alive_core::pedestrian::Profile;

    #[test]
    fn world_for_uses_role_and_phone() {
        let (_, w) = world_for(0, 0, 0);
        assert_eq!(w.ped.profile.walk_speed, Profile::ELDER.walk_speed);
        let (_, w) = world_for(2, 1, 0);
        assert_eq!(w.level().id, "02-left-turn");
    }

    #[test]
    fn hud_title_shows_leg_and_role() {
        assert_eq!(hud_title(0, 1), "阿嬤去市場　2／2\n長輩");
    }
}

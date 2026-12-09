//! 標題、暫停、死亡與過關畫面（UI 疊層）。

use crate::UiFont;
use crate::hud::pick;
use crate::sim_plugin::{Facts, SimWorld};
use crate::state::AppState;
use crate::text;
use bevy::prelude::*;
use stay_alive_core::death::DeathKind;
use stay_alive_core::sim::Outcome;

/// 死亡時鏡頭倒下並淡出成黑的秒數。
pub(crate) const FALL_SECS: f32 = 0.6;

/// 進入死亡狀態後經過的秒數。
#[derive(Resource, Default)]
pub(crate) struct DeathTimer(pub f32);

/// 死亡畫面的黑色疊層；倒下期間逐漸變黑。
#[derive(Component)]
struct DeathFade {
    shown: bool,
}

const PAPER: Color = Color::srgb(0.95, 0.92, 0.84);
const INK: Color = Color::srgb(0.1, 0.1, 0.1);
const DIM: Color = Color::srgb(0.7, 0.7, 0.7);

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<DeathTimer>()
        .add_systems(OnEnter(AppState::Title), spawn_title)
        .add_systems(OnEnter(AppState::Paused), spawn_paused)
        .add_systems(OnEnter(AppState::Dead), start_death)
        .add_systems(OnEnter(AppState::Cleared), spawn_cleared)
        .add_systems(Update, death_sequence.run_if(in_state(AppState::Dead)));
}

/// 置中的直排疊層。
fn overlay(alpha: f32) -> (Node, BackgroundColor) {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: px(18),
            padding: UiRect::all(px(32)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, alpha)),
    )
}

fn line(font: &UiFont, s: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s),
        font.at(size),
        TextColor(color),
        TextLayout::justify(Justify::Center),
        Node {
            max_width: percent(85),
            ..default()
        },
    )
}

fn spawn_title(mut commands: Commands, font: Res<UiFont>, world: Res<SimWorld>) {
    let lv = &world.0.level;
    commands
        .spawn((DespawnOnExit(AppState::Title), overlay(0.55)))
        .with_children(|p| {
            p.spawn(line(&font, text::GAME_TITLE, 56.0, Color::WHITE));
            p.spawn(line(&font, lv.title.clone(), 32.0, Color::WHITE));
            p.spawn(line(&font, lv.intro.clone(), 26.0, DIM));
            p.spawn(line(&font, text::CONTROLS, 20.0, DIM));
            p.spawn(line(
                &font,
                text::PRESS_START,
                30.0,
                Color::srgb(1.0, 0.85, 0.3),
            ));
        });
}

fn spawn_paused(mut commands: Commands, font: Res<UiFont>) {
    commands
        .spawn((DespawnOnExit(AppState::Paused), overlay(0.6)))
        .with_children(|p| {
            p.spawn(line(&font, text::PAUSED, 56.0, Color::WHITE));
            p.spawn(line(&font, text::RESUME, 26.0, DIM));
        });
}

fn start_death(mut commands: Commands, mut timer: ResMut<DeathTimer>) {
    timer.0 = 0.0;
    commands.spawn((
        DespawnOnExit(AppState::Dead),
        DeathFade { shown: false },
        overlay(0.0),
    ));
}

/// 倒下並淡出 FALL_SECS 秒後，顯示駕駛罵聲、新聞標題、真實數據與安全提示。不畫血。
fn death_sequence(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut timer: ResMut<DeathTimer>,
    font: Res<UiFont>,
    world: Res<SimWorld>,
    facts: Res<Facts>,
    mut fades: Query<(Entity, &mut DeathFade, &mut BackgroundColor)>,
) {
    timer.0 += time.delta_secs();
    let k = (timer.0 / FALL_SECS).min(1.0);
    for (e, mut fade, mut bg) in &mut fades {
        bg.0 = Color::srgba(0.0, 0.0, 0.0, k);
        if k < 1.0 || fade.shown {
            continue;
        }
        fade.shown = true;
        let kind = match world.0.outcome {
            Outcome::Dead { kind, .. } => kind,
            _ => DeathKind::RightTurnNoYield,
        };
        let book = &facts.0;
        let seed = time.elapsed().as_nanos() as u64;
        let copy = book.death(kind);
        commands.entity(e).with_children(|p| {
            if let Some(copy) = copy {
                if let Some(l) = pick(&copy.driver_lines, seed) {
                    p.spawn(line(
                        &font,
                        text::fill(text::DRIVER_QUOTE, &[l]),
                        60.0,
                        Color::srgb(1.0, 0.3, 0.25),
                    ));
                }
                if let Some(h) = pick(&copy.headlines, seed.rotate_left(17)) {
                    p.spawn((
                        Node {
                            padding: UiRect::axes(px(24), px(12)),
                            max_width: percent(85),
                            ..default()
                        },
                        BackgroundColor(PAPER),
                    ))
                    .with_child((
                        Text::new(format!("{}{h}", text::NEWS_PREFIX)),
                        font.at(32.0),
                        TextColor(INK),
                    ));
                }
                p.spawn(line(&font, text::FACTS_HEADING, 24.0, Color::WHITE));
                for f in copy.fact_ids.iter().filter_map(|id| book.fact(id)) {
                    p.spawn(line(&font, f.text.clone(), 22.0, Color::WHITE));
                    p.spawn(line(
                        &font,
                        text::fill(text::SOURCE, &[&f.source_name, &f.period, &f.verified_on]),
                        16.0,
                        DIM,
                    ));
                    p.spawn(line(&font, f.source_url.clone(), 14.0, DIM));
                }
                p.spawn(line(
                    &font,
                    text::fill(text::TIP, &[&copy.tip]),
                    24.0,
                    Color::srgb(0.6, 1.0, 0.6),
                ));
            }
            p.spawn(line(
                &font,
                text::DEAD_KEYS,
                22.0,
                Color::srgb(1.0, 0.85, 0.3),
            ));
        });
    }
}

fn spawn_cleared(mut commands: Commands, font: Res<UiFont>, world: Res<SimWorld>) {
    let time = match world.0.outcome {
        Outcome::Cleared { time } => time,
        _ => world.0.time,
    };
    commands
        .spawn((DespawnOnExit(AppState::Cleared), overlay(0.7)))
        .with_children(|p| {
            p.spawn(line(&font, text::CLEARED, 64.0, Color::srgb(0.5, 1.0, 0.5)));
            p.spawn(line(
                &font,
                text::fill(text::CLEAR_TIME, &[&format!("{time:.1}")]),
                28.0,
                Color::WHITE,
            ));
            p.spawn(line(&font, text::CLEARED_SUB, 24.0, DIM));
            p.spawn(line(
                &font,
                text::CLEARED_KEYS,
                22.0,
                Color::srgb(1.0, 0.85, 0.3),
            ));
        });
}

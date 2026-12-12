//! 標題、選關、暫停、死亡與過關畫面（UI 疊層）；設定選單的畫面在 settings_menu。

use crate::UiFont;
use crate::endless::{GameMode, cleared_line, finish_leg};
use crate::hud::pick;
use crate::levels::{CurrentLevel, has_next_level};
use crate::save::ProgressRes;
use crate::sim_plugin::{Facts, SimWorld};
use crate::state::AppState;
use crate::story::{chapter, finished, story};
use crate::text;
use crate::touch::TouchState;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use select_layout as sl;
use stay_alive_core::death::DeathKind;
use stay_alive_core::facts::FactBook;
use stay_alive_core::level::{level_count, load_level_at};
use stay_alive_core::score::Score;
use stay_alive_core::sim::Outcome;
use stay_alive_core::story::Chapter;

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

/// 介面以這個視窗高度（邏輯像素）設計；視窗更矮時整個 UI 等比縮小。
const DESIGN_HEIGHT: f32 = 720.0;

/// 全畫面疊層（overlay）四周的 padding（像素）。
pub const OVERLAY_PAD: f32 = 32.0;

const PAPER: Color = Color::srgb(0.95, 0.92, 0.84);
const INK: Color = Color::srgb(0.1, 0.1, 0.1);
pub(crate) const DIM: Color = Color::srgb(0.7, 0.7, 0.7);

pub fn plugin(app: &mut App) {
    app.init_resource::<DeathTimer>()
        .add_systems(OnEnter(AppState::Title), spawn_title)
        .add_systems(OnEnter(AppState::LevelSelect), spawn_level_select)
        .add_systems(OnEnter(AppState::StorySelect), spawn_story_select)
        .add_systems(OnEnter(AppState::StoryIntro), spawn_story_intro)
        .add_systems(
            Update,
            highlight_level
                .run_if(in_state(AppState::LevelSelect))
                .run_if(resource_changed::<CurrentLevel>),
        )
        .add_systems(
            Update,
            fit_level_select_to_touch.run_if(in_state(AppState::LevelSelect)),
        )
        .add_systems(OnEnter(AppState::Paused), spawn_paused)
        .add_systems(OnEnter(AppState::Dead), start_death)
        .add_systems(
            OnEnter(AppState::Cleared),
            spawn_cleared
                .after(finish_leg)
                .after(crate::story::finish_leg)
                .after(crate::save::record_clear),
        )
        .add_systems(Update, fit_ui_to_window)
        .add_systems(Update, death_sequence.run_if(in_state(AppState::Dead)))
        .add_plugins(crate::settings_menu::ui_plugin);
}

/// 視窗高度對應的 UI 縮放：不比設計高度矮就是 1，更矮就等比縮小。
fn ui_scale_for(height: f32) -> f32 {
    (height / DESIGN_HEIGHT).min(1.0)
}

/// 視窗大小改變時更新 UiScale，矮視窗（例如 150% 縮放的 1080p 筆電）也放得下死亡畫面。
fn fit_ui_to_window(
    windows: Query<&Window, (With<PrimaryWindow>, Changed<Window>)>,
    mut scale: ResMut<UiScale>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let s = ui_scale_for(window.height());
    if s > 0.0 && scale.0 != s {
        scale.0 = s;
    }
}

/// 置中的直排疊層。
pub(crate) fn overlay(alpha: f32) -> (Node, BackgroundColor) {
    (
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            row_gap: px(18),
            padding: UiRect::all(px(OVERLAY_PAD)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, alpha)),
    )
}

pub(crate) fn line(font: &UiFont, s: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    line_with(font, s, size, color, LineBreak::default())
}

pub(crate) fn line_with(
    font: &UiFont,
    s: impl Into<String>,
    size: f32,
    color: Color,
    linebreak: LineBreak,
) -> impl Bundle {
    (
        Text::new(s),
        font.at(size),
        TextColor(color),
        TextLayout::new(Justify::Center, linebreak),
        Node {
            max_width: percent(85),
            ..default()
        },
    )
}

fn spawn_title(mut commands: Commands, font: Res<UiFont>, progress: Res<ProgressRes>) {
    // 無盡生存破完全部關卡才解鎖；未解鎖時說明怎麼解鎖。
    let endless = if progress.0.endless_unlocked() {
        text::ENDLESS_HINT
    } else {
        text::ENDLESS_LOCKED
    };
    // 背景是路口上空繞圈的車流，疊層淡一點才看得到。
    commands
        .spawn((DespawnOnExit(AppState::Title), overlay(0.35)))
        .with_children(|p| {
            p.spawn(line(&font, text::GAME_TITLE, 56.0, Color::WHITE));
            p.spawn(line(
                &font,
                text::GAME_SUBTITLE,
                24.0,
                Color::srgb(0.9, 0.9, 0.9),
            ));
            p.spawn(line(
                &font,
                text::PRESS_START,
                30.0,
                Color::srgb(1.0, 0.85, 0.3),
            ));
            // 按鍵提示分兩欄：左邊是遊戲中的操作，右邊是其他模式與選單。
            p.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: px(64),
                    padding: UiRect::axes(px(28), px(14)),
                    border_radius: BorderRadius::all(px(8)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            ))
            .with_children(|row| {
                row.spawn(column()).with_children(|c| {
                    for s in text::CONTROLS.lines() {
                        c.spawn(left_line(&font, s));
                    }
                });
                row.spawn(column()).with_children(|c| {
                    for s in [
                        text::STORY_HINT,
                        endless,
                        text::ABOUT_HINT,
                        text::SETTINGS_HINT,
                    ] {
                        c.spawn(left_line(&font, s));
                    }
                });
            });
        });
}

/// 標題畫面按鍵提示的一欄：直排、靠左。
fn column() -> Node {
    Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FlexStart,
        row_gap: px(6),
        ..default()
    }
}

/// 標題畫面按鍵提示的一行：靠左對齊。
fn left_line(font: &UiFont, s: &str) -> impl Bundle {
    (
        Text::new(s),
        font.at(20.0),
        TextColor(DIM),
        TextLayout::new(Justify::Left, LineBreak::default()),
    )
}

/// 評分文字的顏色。
const SCORE_COLOR: Color = Color::srgb(0.6, 1.0, 0.6);

/// 「最佳安全評分 n／滿分」。
fn best_line(best: &Score) -> String {
    text::fill(
        text::SCORE_BEST,
        &[&best.points().to_string(), &Score::MAX_POINTS.to_string()],
    )
}

/// 過關畫面的評分各項：(做到了沒, 一行文字)。
fn score_rows(score: &Score) -> Vec<(bool, String)> {
    [
        (text::SCORE_RED_LIGHT, score.red_light),
        (text::SCORE_ROAD, score.road),
        (text::SCORE_CLOSE_CALL, score.close_calls),
    ]
    .into_iter()
    .map(|(name, n)| {
        if n == 0 {
            (true, text::fill(text::SCORE_OK, &[name]))
        } else {
            (false, text::fill(text::SCORE_MISS, &[name, &n.to_string()]))
        }
    })
    .collect()
}

/// 選關畫面的一列：第幾關（0 起算）。
#[derive(Component)]
struct LevelRow(usize);

const SELECTED: Color = Color::srgba(1.0, 0.85, 0.3, 0.25);
const UNSELECTED: Color = Color::NONE;

/// 選關畫面的外框；觸控啟用時右邊讓出觸控按鈕直排。
#[derive(Component)]
pub struct LevelSelectRoot;

fn touch_active(touch: &Option<Res<TouchState>>) -> bool {
    touch.as_ref().is_some_and(|t| t.active)
}

/// 觸控開關時調整選關畫面外框的右邊 padding（進畫面後才摸螢幕也會讓開）。
fn fit_level_select_to_touch(
    touch: Option<Res<TouchState>>,
    mut roots: Query<&mut Node, With<LevelSelectRoot>>,
) {
    let right = sl::right_padding(touch_active(&touch));
    for mut node in &mut roots {
        if node.padding.right != right {
            node.padding.right = right;
        }
    }
}

/// 選關畫面：列出每關的標題與簡介，目前選的那一列加底色。
/// 標題與簡介解析一次就存在 Local，之後每次進選關畫面不再重解析 RON。
fn spawn_level_select(
    mut commands: Commands,
    font: Res<UiFont>,
    current: Res<CurrentLevel>,
    progress: Res<ProgressRes>,
    touch: Option<Res<TouchState>>,
    mut levels: Local<Vec<(String, String, String)>>,
) {
    if levels.is_empty() {
        *levels = (0..level_count())
            .map(|i| {
                let lv = load_level_at(i).expect("內嵌的關卡應該能載入");
                (lv.id, lv.title, lv.intro)
            })
            .collect();
    }
    let (mut node, bg) = overlay(0.7);
    node.row_gap = px(sl::GAP);
    node.padding.right = sl::right_padding(touch_active(&touch));
    let rows = sl::rows(levels.len());
    commands
        .spawn((
            DespawnOnExit(AppState::LevelSelect),
            LevelSelectRoot,
            node,
            bg,
        ))
        .with_children(|p| {
            p.spawn(line(&font, sl::TITLE_TEXT, sl::TITLE_SIZE, Color::WHITE));
            // 兩欄：先排滿左欄再排右欄（目前 10 關：1–5 在左、6–10 在右），9 關以上也放得進 720 高的畫面。
            p.spawn(Node {
                display: Display::Grid,
                grid_template_columns: RepeatedGridTrack::flex(sl::COLUMNS as u16, 1.0),
                grid_template_rows: RepeatedGridTrack::auto(rows as u16),
                grid_auto_flow: GridAutoFlow::Column,
                column_gap: px(sl::COLUMN_GAP),
                row_gap: px(sl::GAP),
                width: px(sl::GRID_WIDTH),
                max_width: percent(sl::GRID_MAX_FRACTION * 100.0),
                ..default()
            })
            .with_children(|grid| {
                for (i, (id, title, intro)) in levels.iter().enumerate() {
                    let best = progress.0.best_scores.get(id).copied();
                    grid.spawn((
                        LevelRow(i),
                        Node {
                            flex_direction: FlexDirection::Column,
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(px(sl::ROW_PAD_X), px(sl::ROW_PAD)),
                            border_radius: BorderRadius::all(px(8)),
                            ..default()
                        },
                        BackgroundColor(if i == current.0 { SELECTED } else { UNSELECTED }),
                    ))
                    .with_children(|row| {
                        // 關卡標題以「第 n 關」開頭，n 就是關卡 id 開頭的編號；第 1–9 關的數字鍵就是 n，第 10 關是 0（按鍵說明有寫）。沒有的編號按了沒反應。
                        row.spawn(line(&font, title.clone(), sl::ROW_TITLE, Color::WHITE));
                        row.spawn(line(&font, intro.clone(), sl::ROW_LINE, DIM));
                        // 有最佳評分時多一行（版面估算的「每關多 1 行」）。
                        if let Some(best) = best {
                            row.spawn(line(&font, best_line(&best), sl::ROW_LINE, SCORE_COLOR));
                        }
                    });
                }
            });
            p.spawn(line(&font, sl::KEYS_TEXT, sl::KEYS_SIZE, KEYS_COLOR));
        });
}

/// 選關畫面的版面數字（字級與間距，像素，設計解析度 720 高）與依這些數字估算的高度。
/// 畫面（spawn_level_select）與無頭測試共用同一組數字。
pub mod select_layout {
    pub use super::OVERLAY_PAD;

    pub use crate::text::{LEVEL_SELECT as TITLE_TEXT, LEVEL_SELECT_KEYS as KEYS_TEXT};

    pub const TITLE_SIZE: f32 = 44.0;
    pub const ROW_TITLE: f32 = 26.0;
    pub const ROW_LINE: f32 = 18.0;
    pub const KEYS_SIZE: f32 = 20.0;
    pub(crate) const GAP: f32 = 8.0;
    /// 每關格子的上下、左右 padding。
    pub(crate) const ROW_PAD: f32 = 6.0;
    pub(crate) const ROW_PAD_X: f32 = 12.0;
    /// 欄數與欄距。
    pub(crate) const COLUMNS: usize = 2;
    pub(crate) const COLUMN_GAP: f32 = 12.0;
    /// 格子區的寬度：最寬 GRID_WIDTH，不超過可用寬度的 GRID_MAX_FRACTION。
    pub(crate) const GRID_WIDTH: f32 = 1100.0;
    pub(crate) const GRID_MAX_FRACTION: f32 = 0.96;
    /// 文字一行的高度是字級的幾倍（Bevy 預設行高）。
    const LINE_HEIGHT: f32 = 1.2;
    /// 支援的最窄視窗比例（寬 / 高）。UiScale 只依高度縮放，所以設計解析度下的畫面寬度
    /// 至少是 720 × 4/3 = 960 像素；更窄的視窗文字會折得更多，不保證放得下。
    pub const NARROWEST_ASPECT: f32 = 4.0 / 3.0;
    /// 觸控啟用時外框右邊 padding（畫面寬的比例）：讓出觸控按鈕直排（左緣在 touch::COLUMN_LEFT）再多 2%，
    /// 右邊那一欄（目前第 6–10 關）才不會被按鈕蓋住。
    pub const TOUCH_RESERVED: f32 = 1.0 - crate::touch::COLUMN_LEFT + 0.02;

    /// n 關排成 COLUMNS 欄時，每欄幾列。
    pub(crate) fn rows(n: usize) -> usize {
        n.div_ceil(COLUMNS).max(1)
    }

    /// 外框右邊的 padding：觸控啟用時讓出觸控按鈕直排。
    pub fn right_padding(touch: bool) -> bevy::ui::Val {
        if touch {
            bevy::ui::Val::Percent(TOUCH_RESERVED * 100.0)
        } else {
            bevy::ui::Val::Px(OVERLAY_PAD)
        }
    }

    /// 標題與按鍵說明可用的寬度（設計解析度的畫面寬 screen 減掉外框左右 padding；觸控時右邊讓出按鈕直排）。
    pub fn full_text_width(screen: f32, touch: bool) -> f32 {
        let right = if touch {
            TOUCH_RESERVED * screen
        } else {
            OVERLAY_PAD
        };
        screen - OVERLAY_PAD - right
    }

    /// 每關格子裡文字可用的寬度。
    pub fn cell_text_width(screen: f32, touch: bool) -> f32 {
        let grid = GRID_WIDTH.min(GRID_MAX_FRACTION * full_text_width(screen, touch));
        (grid - COLUMN_GAP * (COLUMNS - 1) as f32) / COLUMNS as f32 - 2.0 * ROW_PAD_X
    }

    /// 選關畫面的總高度（像素，設計解析度）：外框上下 padding、標題、關卡格子、按鍵說明與間距。
    /// cells\[i\] 是第 i 關的（標題行數, 標題下面小字的行數，含簡介折行與之後多加的行）；
    /// keys_lines 是按鍵說明的行數。同一列兩格取較高的一格。
    pub fn height(cells: &[(usize, usize)], keys_lines: usize) -> f32 {
        let rows = rows(cells.len());
        let cell = |&(title, small): &(usize, usize)| {
            2.0 * ROW_PAD + LINE_HEIGHT * (ROW_TITLE * title as f32 + ROW_LINE * small as f32)
        };
        let grid: f32 = (0..rows)
            .map(|r| {
                cells
                    .iter()
                    .skip(r)
                    .step_by(rows)
                    .map(cell)
                    .fold(0.0, f32::max)
            })
            .sum::<f32>()
            + (rows.saturating_sub(1)) as f32 * GAP;
        2.0 * OVERLAY_PAD
            + LINE_HEIGHT * TITLE_SIZE
            + grid
            + LINE_HEIGHT * KEYS_SIZE * keys_lines as f32
            + 2.0 * GAP
    }
}

/// 設計解析度的畫面高度（像素）。
pub fn design_height() -> f32 {
    DESIGN_HEIGHT
}

fn highlight_level(current: Res<CurrentLevel>, mut rows: Query<(&LevelRow, &mut BackgroundColor)>) {
    for (row, mut bg) in &mut rows {
        bg.set_if_neq(BackgroundColor(if row.0 == current.0 {
            SELECTED
        } else {
            UNSELECTED
        }));
    }
}

const KEYS_COLOR: Color = Color::srgb(1.0, 0.85, 0.3);

/// 選章畫面：列出每章的數字鍵、章名與角色，玩完的章節標「已完成」。
fn spawn_story_select(mut commands: Commands, font: Res<UiFont>, progress: Res<ProgressRes>) {
    commands
        .spawn((DespawnOnExit(AppState::StorySelect), overlay(0.7)))
        .with_children(|p| {
            p.spawn(line(&font, text::STORY_SELECT_TITLE, 44.0, Color::WHITE));
            for (i, c) in story().chapters.iter().enumerate() {
                let mut row = text::fill(
                    text::STORY_ROW,
                    &[&(i + 1).to_string(), &c.title, c.role.name()],
                );
                let done = progress.0.story_done.contains(&c.id);
                if done {
                    row = format!("{row}　{}", text::STORY_DONE);
                }
                let color = if done { DIM } else { Color::WHITE };
                p.spawn(line(&font, row, 28.0, color));
            }
            p.spawn(line(&font, text::STORY_SELECT_KEYS, 20.0, KEYS_COLOR));
        });
}

/// 一章的開場：章名、角色、開場文字與第 1 段的串場文字。
fn spawn_story_intro(mut commands: Commands, font: Res<UiFont>, mode: Res<GameMode>) {
    let GameMode::Story { chapter: c, .. } = *mode else {
        return;
    };
    let c = chapter(c);
    commands
        .spawn((DespawnOnExit(AppState::StoryIntro), overlay(0.8)))
        .with_children(|p| {
            p.spawn(line(&font, c.title.clone(), 48.0, Color::WHITE));
            p.spawn(line(&font, c.role.name(), 22.0, DIM));
            p.spawn(line(&font, c.intro.clone(), 28.0, Color::WHITE));
            p.spawn(line(&font, c.legs[0].before.clone(), 24.0, DIM));
            p.spawn(line(&font, text::STORY_NEXT_KEYS, 22.0, KEYS_COLOR));
        });
}

/// 章末：反思一句、真實數據與來源，Enter 回選章。
fn spawn_story_ending(commands: &mut Commands, font: &UiFont, book: &FactBook, c: &Chapter) {
    let (mut node, bg) = overlay(0.85);
    node.row_gap = px(10);
    commands
        .spawn((DespawnOnExit(AppState::Cleared), node, bg))
        .with_children(|p| {
            p.spawn(line(font, c.title.clone(), 40.0, Color::WHITE));
            p.spawn(line(
                font,
                c.ending.clone(),
                30.0,
                Color::srgb(0.5, 1.0, 0.5),
            ));
            p.spawn(line(font, text::FACTS_HEADING, 24.0, Color::WHITE));
            for f in c.fact_ids.iter().filter_map(|id| book.fact(id)) {
                p.spawn(line(font, f.text.clone(), 22.0, Color::WHITE));
                p.spawn(line(
                    font,
                    text::fill(text::SOURCE, &[&f.source_name, &f.period, &f.verified_on]),
                    16.0,
                    DIM,
                ));
                // 網址不折行：在斜線處斷開會看不出是同一個網址。
                p.spawn(line_with(
                    font,
                    f.display_url(),
                    14.0,
                    DIM,
                    LineBreak::NoWrap,
                ));
            }
            p.spawn(line(font, text::STORY_END_KEYS, 22.0, KEYS_COLOR));
        });
}

fn spawn_paused(mut commands: Commands, font: Res<UiFont>) {
    commands
        .spawn((DespawnOnExit(AppState::Paused), overlay(0.6)))
        .with_children(|p| {
            p.spawn(line(&font, text::PAUSED, 56.0, Color::WHITE));
            p.spawn(line(&font, text::RESUME, 26.0, DIM));
            p.spawn(line(&font, text::SETTINGS_HINT, 22.0, DIM));
        });
}

fn start_death(mut commands: Commands, mut timer: ResMut<DeathTimer>) {
    timer.0 = 0.0;
    // 死亡畫面內容最多，行距與上下留白比其他畫面緊。
    let (mut node, bg) = overlay(0.0);
    node.row_gap = px(10);
    node.padding = UiRect::axes(px(32), px(12));
    commands.spawn((
        DespawnOnExit(AppState::Dead),
        DeathFade { shown: false },
        node,
        bg,
    ));
}

/// 倒下並淡出 FALL_SECS 秒後，顯示駕駛罵聲、新聞標題、真實數據與安全提示。不畫血。
/// 無盡生存多兩行：活了幾天與最佳紀錄，按鍵換成從第 1 天重來。
#[allow(clippy::too_many_arguments)]
fn death_sequence(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut timer: ResMut<DeathTimer>,
    font: Res<UiFont>,
    world: Res<SimWorld>,
    facts: Res<Facts>,
    mode: Res<GameMode>,
    progress: Res<ProgressRes>,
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
                        44.0,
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
                    // 網址不折行：在斜線處斷開會看不出是同一個網址。
                    p.spawn(line_with(
                        &font,
                        f.display_url(),
                        14.0,
                        DIM,
                        LineBreak::NoWrap,
                    ));
                }
                p.spawn(line(
                    &font,
                    text::fill(text::TIP, &[&copy.tip]),
                    24.0,
                    Color::srgb(0.6, 1.0, 0.6),
                ));
            }
            let keys = match *mode {
                GameMode::Levels => text::DEAD_KEYS,
                GameMode::Story { .. } => text::STORY_DEAD_KEYS,
                GameMode::Endless(run) => {
                    p.spawn(line(
                        &font,
                        text::fill(text::ENDLESS_SURVIVED, &[&run.days_survived().to_string()]),
                        32.0,
                        Color::WHITE,
                    ));
                    p.spawn(line(
                        &font,
                        text::fill(text::ENDLESS_BEST, &[&progress.0.best_days.to_string()]),
                        22.0,
                        DIM,
                    ));
                    text::ENDLESS_DEAD_KEYS
                }
            };
            p.spawn(line(&font, keys, 22.0, Color::srgb(1.0, 0.85, 0.3)));
        });
    }
}

fn spawn_cleared(
    mut commands: Commands,
    font: Res<UiFont>,
    world: Res<SimWorld>,
    current: Res<CurrentLevel>,
    mode: Res<GameMode>,
    facts: Res<Facts>,
    progress: Res<ProgressRes>,
) {
    // 劇情模式：最後一段過完是章末；其他段顯示下一段的串場文字，Enter 繼續。
    if let GameMode::Story { chapter: c, leg } = *mode
        && finished(c, leg)
    {
        spawn_story_ending(&mut commands, &font, &facts.0, chapter(c));
        return;
    }
    // 無盡生存：到便利商店或平安到家，Enter 走下一段。
    // 關卡模式：還有下一關時 Enter 進下一關；最後一關 Enter 重玩，並換成全破的文案。
    let (sub, keys) = match *mode {
        GameMode::Endless(run) => (cleared_line(&run), text::ENDLESS_NEXT_KEYS),
        GameMode::Story { chapter: c, leg } => {
            (chapter(c).legs[leg].before.clone(), text::STORY_NEXT_KEYS)
        }
        GameMode::Levels if has_next_level(current.0) => {
            (text::CLEARED_SUB.to_string(), text::CLEARED_KEYS_NEXT)
        }
        GameMode::Levels => (text::ALL_CLEARED.to_string(), text::CLEARED_KEYS),
    };
    // 模擬時間從關卡暖機秒數起算；過關時間只算玩家實際玩的部分。
    let time = match world.0.outcome {
        Outcome::Cleared { time } => time,
        _ => world.0.time,
    } - world.0.level().warm_up;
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
            // 關卡模式：這次的安全評分與各項，以及這一關的最佳評分（已經記進存檔）。
            if *mode == GameMode::Levels {
                let score = world.0.score();
                p.spawn(line(
                    &font,
                    text::fill(
                        text::SCORE,
                        &[&score.points().to_string(), &Score::MAX_POINTS.to_string()],
                    ),
                    30.0,
                    SCORE_COLOR,
                ));
                for (ok, row) in score_rows(&score) {
                    p.spawn(line(&font, row, 22.0, if ok { Color::WHITE } else { DIM }));
                }
                if let Some(best) = progress.0.best_scores.get(&world.0.level().id) {
                    p.spawn(line(&font, best_line(best), 20.0, DIM));
                }
            }
            p.spawn(line(&font, sub, 24.0, DIM));
            p.spawn(line(&font, keys, 22.0, Color::srgb(1.0, 0.85, 0.3)));
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_scales_down_only_for_short_windows() {
        assert_eq!(ui_scale_for(720.0), 1.0);
        assert_eq!(ui_scale_for(1080.0), 1.0);
        assert!((ui_scale_for(640.0) - 640.0 / 720.0).abs() < 1e-6);
        assert!((ui_scale_for(360.0) - 0.5).abs() < 1e-6);
    }
}

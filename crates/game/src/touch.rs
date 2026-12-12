//! 觸控操作（網頁版的手機與平板）：螢幕上的按鈕送出和鍵盤一樣的按鍵；遊玩中左半邊是虛擬搖桿（移動），
//! 右半邊拖曳轉頭（靈敏度沿用滑鼠設定）。
//!
//! 各畫面的邏輯只讀 `ButtonInput<KeyCode>`：觸控按鈕在手指放開時按下對應的鍵、下一幀放開，
//! 和鍵盤點一下一樣，所以「鍵不漏到下一個畫面」的既有規則（just_released、同幀順序）照舊成立。
//! 沒有觸控過就不顯示按鈕、不改任何輸入：只用鍵盤滑鼠時行為不變。
//! 網頁版在主要指標是觸控（`pointer: coarse`，手機與平板）時一開始就顯示按鈕。

use crate::UiFont;
use crate::endless::GameMode;
use crate::levels::{CurrentLevel, has_next_level};
use crate::save::ProgressRes;
use crate::sim_plugin::SimWorld;
use crate::state::AppState;
use crate::story::{finished, story};
use crate::text;
use bevy::input::InputSystems;
use bevy::input::mouse::{MouseButtonInput, MouseMotion};
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use stay_alive_core::level::{level_count, level_number_at};

/// 沒有視窗時（無頭測試）換算觸控位置用的視窗大小（邏輯像素）。
pub const TOUCH_FALLBACK_VIEWPORT: Vec2 = Vec2::new(1280.0, 720.0);

/// 最後一次觸控後這麼久之內收到的滑鼠事件，當成瀏覽器跟著觸控送的相容事件，不算真的滑鼠。
const TOUCH_MOUSE_GRACE_SECS: f32 = 0.5;

/// 虛擬搖桿推到底的距離（邏輯像素）。
const STICK_RADIUS: f32 = 70.0;

/// 數字按鈕：第 n 個是數字鍵 n，第 10 個是數字鍵 0（第 10 關，同鍵盤）。
const DIGIT_KEYS: [KeyCode; 10] = [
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
];
const DIGIT_LABELS: [&str; 10] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"];

/// 一顆觸控按鈕：點了等於按一下 key。rect 是在視窗裡的範圍，左上 (0, 0)、右下 (1, 1)。
#[derive(Clone, Debug, PartialEq)]
pub struct TouchButton {
    pub label: &'static str,
    pub key: KeyCode,
    pub rect: Rect,
}

/// 目前畫面的觸控按鈕；每幀依狀態重算，變了才改。
#[derive(Resource, Default, Debug, PartialEq)]
pub struct TouchButtons(pub Vec<TouchButton>);

/// 觸控按鈕的畫面實體。
#[derive(Component)]
pub struct TouchButtonUi;

/// 一根手指在做什麼：按著按鈕、推搖桿、拖曳轉頭，或沒作用。
#[derive(Clone, Copy, Debug)]
enum Finger {
    /// 按下時在哪個畫面、哪顆按鈕上；放開時還在同一個畫面、同一顆按鈕上才算點。
    Button {
        key: KeyCode,
        rect: Rect,
        state: AppState,
    },
    Stick {
        origin: Vec2,
        pos: Vec2,
    },
    Look {
        last: Vec2,
    },
    Ignored,
}

/// 觸控狀態：觸控是否啟用（顯示按鈕、遊玩時不鎖游標）、每根手指在做什麼、下一幀要放開的鍵。
/// 摸螢幕就啟用；之後改用真的滑鼠（沒有手指按著、離上次觸控夠久）就關掉。
/// 網頁版主要指標是觸控時（手機、平板），滑鼠事件（觸控筆或外接滑鼠）不會關掉觸控，遊玩也不鎖游標。
#[derive(Resource, Default)]
pub struct TouchState {
    pub active: bool,
    /// 網頁版主要指標是觸控（手機、平板）：這時滑鼠事件（觸控筆或外接滑鼠）都不會把觸控關掉。
    pub coarse_pointer: bool,
    fingers: HashMap<u64, Finger>,
    release: Vec<KeyCode>,
    /// 最後一次收到觸控事件的真實時間（開機後經過的秒數）。
    last_touch: Option<f32>,
    /// 這一幀是否有手指按著或剛觸控過：網頁版 winit 會把觸控也送成滑鼠移動，這時不採用滑鼠移動量。
    recent: bool,
}

impl TouchState {
    /// 現在的滑鼠移動是不是觸控跟著送的：有手指按著，或剛觸控過。
    pub(crate) fn mouse_is_touch(&self) -> bool {
        self.recent || !self.fingers.is_empty()
    }
}

/// 虛擬搖桿這一幀的移動量（-1 到 1）；stick 是搖桿的起點與手指位置（邏輯像素），畫面用。
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub(crate) struct TouchMove {
    pub forward: f32,
    pub strafe: f32,
    pub stick: Option<(Vec2, Vec2)>,
}

/// 還沒用掉的拖曳轉頭量（邏輯像素）；遊玩中的輸入系統每幀用掉。
#[derive(Resource, Default)]
pub(crate) struct TouchLook(pub Vec2);

/// 觸控邏輯：讀觸控、算按鈕。由 SimPlugin 掛上，無頭測試也會跑。
pub(crate) fn plugin(app: &mut App) {
    app.add_message::<TouchInput>()
        .add_message::<MouseMotion>()
        .add_message::<MouseButtonInput>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<TouchState>()
        .init_resource::<TouchButtons>()
        .init_resource::<TouchMove>()
        .init_resource::<TouchLook>()
        // 排在 Bevy 的輸入系統之後：鍵盤狀態先清掉這一幀的 just_pressed，觸控按下的鍵才留得到 Update。
        .add_systems(PreUpdate, read_touches.after(InputSystems))
        .add_systems(Update, update_buttons)
        .add_systems(OnExit(AppState::Playing), forget_look);
    #[cfg(target_arch = "wasm32")]
    app.add_systems(Startup, detect_coarse_pointer);
}

/// 畫面層：觸控按鈕與虛擬搖桿的圖示。
pub fn ui_plugin(app: &mut App) {
    app.add_systems(Update, (draw_buttons.after(update_buttons), draw_stick));
}

/// 網頁版：主要指標是觸控（手機、平板）就一開始顯示按鈕；有觸控螢幕的筆電主要指標是滑鼠，不算。
#[cfg(target_arch = "wasm32")]
fn detect_coarse_pointer(mut touch: ResMut<TouchState>) {
    let coarse = web_sys::window()
        .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
        .is_some_and(|m| m.matches());
    if coarse {
        touch.active = true;
        touch.coarse_pointer = true;
    }
}

/// 觸控沒啟用；啟用時遊玩不鎖游標（觸控裝置沒有 pointer lock）。
pub(crate) fn touch_inactive(touch: Res<TouchState>) -> bool {
    !touch.active
}

/// 視窗大小（邏輯像素）；沒有視窗時用預設值。
fn viewport(windows: &Query<&Window, With<PrimaryWindow>>) -> Vec2 {
    windows
        .single()
        .ok()
        .map(Window::size)
        .filter(|s| s.x > 0.0 && s.y > 0.0)
        .unwrap_or(TOUCH_FALLBACK_VIEWPORT)
}

/// 搖桿從 origin 推到 pos：x 往右、y 往下，長度不超過 1。
pub(crate) fn stick_vector(origin: Vec2, pos: Vec2, radius: f32) -> Vec2 {
    ((pos - origin) / radius).clamp_length_max(1.0)
}

/// 在 n（視窗比例座標）上的按鈕。
fn hit(buttons: &[TouchButton], n: Vec2) -> Option<&TouchButton> {
    buttons.iter().find(|b| b.rect.contains(n))
}

#[allow(clippy::too_many_arguments)]
fn read_touches(
    mut messages: MessageReader<TouchInput>,
    windows: Query<&Window, With<PrimaryWindow>>,
    state: Res<State<AppState>>,
    buttons: Res<TouchButtons>,
    mut touch: ResMut<TouchState>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut movement: ResMut<TouchMove>,
    mut look: ResMut<TouchLook>,
    time: Res<Time<Real>>,
    mut mouse_motion: MessageReader<MouseMotion>,
    mut mouse_buttons: MessageReader<MouseButtonInput>,
) {
    let touch = touch.bypass_change_detection();
    let mouse_used = mouse_motion.read().count() + mouse_buttons.read().count() > 0;
    // 上一幀點下的鍵這一幀放開：和鍵盤點一下一樣，下一個畫面只看到 just_released。
    for k in touch.release.drain(..) {
        keys.release(k);
    }
    let size = viewport(&windows);
    let now = *state.get();
    let playing = now == AppState::Playing;
    let mut touched = false;
    // 還沒啟用時按鈕看不見：這一幀開始時沒啟用，這一幀摸下去的手指（同幀幾根都算）只把觸控啟用，
    // 不按到看不見的按鈕、不推搖桿。
    let was_active = touch.active;
    for m in messages.read() {
        touched = true;
        let n = m.position / size;
        match m.phase {
            TouchPhase::Started => {
                touch.active = true;
                let has_stick = touch
                    .fingers
                    .values()
                    .any(|f| matches!(f, Finger::Stick { .. }));
                let finger = if !was_active {
                    Finger::Ignored
                } else if let Some(b) = hit(&buttons.0, n) {
                    Finger::Button {
                        key: b.key,
                        rect: b.rect,
                        state: now,
                    }
                } else if !playing {
                    Finger::Ignored
                } else if n.x < 0.5 {
                    if has_stick {
                        Finger::Ignored
                    } else {
                        Finger::Stick {
                            origin: m.position,
                            pos: m.position,
                        }
                    }
                } else {
                    Finger::Look { last: m.position }
                };
                touch.fingers.insert(m.id, finger);
            }
            TouchPhase::Moved => match touch.fingers.get_mut(&m.id) {
                Some(Finger::Stick { pos, .. }) => *pos = m.position,
                Some(Finger::Look { last }) => {
                    if playing {
                        look.0 += m.position - *last;
                    }
                    *last = m.position;
                }
                _ => {}
            },
            TouchPhase::Ended => {
                if let Some(Finger::Button { key, rect, state }) = touch.fingers.remove(&m.id)
                    && state == now
                    && rect.contains(n)
                {
                    keys.press(key);
                    touch.release.push(key);
                }
            }
            TouchPhase::Canceled => {
                touch.fingers.remove(&m.id);
            }
        }
    }
    let now_secs = time.elapsed_secs();
    if touched {
        touch.last_touch = Some(now_secs);
    }
    touch.recent = touch
        .last_touch
        .is_some_and(|t| now_secs - t < TOUCH_MOUSE_GRACE_SECS);
    // 混用裝置：觸控之後改用真的滑鼠，就收起按鈕，下次進遊玩時照常鎖游標。
    // 主要指標是觸控的裝置（手機、平板）上的滑鼠事件多半是觸控筆，不算改用滑鼠。
    if mouse_used && !touch.mouse_is_touch() && !touch.coarse_pointer {
        touch.active = false;
    }
    let stick = touch
        .fingers
        .values()
        .find_map(|f| match *f {
            Finger::Stick { origin, pos } => Some((origin, pos)),
            _ => None,
        })
        .filter(|_| playing);
    let v = stick.map_or(Vec2::ZERO, |(o, p)| stick_vector(o, p, STICK_RADIUS));
    movement.set_if_neq(TouchMove {
        forward: -v.y,
        strafe: v.x,
        stick,
    });
}

/// 離開遊玩時丟掉還沒用掉的轉頭量，回來時不會突然轉一下。
fn forget_look(mut look: ResMut<TouchLook>) {
    look.0 = Vec2::ZERO;
}

/// 算按鈕要知道的事。
pub(crate) struct ButtonCtx {
    pub state: AppState,
    pub mode: GameMode,
    pub current_level: usize,
    pub endless_unlocked: bool,
    pub phone_up: bool,
}

fn update_buttons(
    state: Res<State<AppState>>,
    mode: Res<GameMode>,
    current: Res<CurrentLevel>,
    progress: Res<ProgressRes>,
    world: Res<SimWorld>,
    mut buttons: ResMut<TouchButtons>,
) {
    let ctx = ButtonCtx {
        state: *state.get(),
        mode: *mode,
        current_level: current.0,
        endless_unlocked: progress.0.endless_unlocked(),
        phone_up: world.0.phone_up(),
    };
    buttons.set_if_neq(TouchButtons(buttons_for(&ctx)));
}

/// 選單按鈕直排的左緣（畫面寬的比例）；選關畫面依這個讓出右側（screens::select_layout::TOUCH_RESERVED）。
pub(crate) const COLUMN_LEFT: f32 = 0.85;

/// 選單按鈕排成右側一直排，避開置中的選單內容。
fn column(entries: &[(&'static str, KeyCode)]) -> Vec<TouchButton> {
    const LEFT: f32 = COLUMN_LEFT;
    const RIGHT: f32 = 0.98;
    const TOP: f32 = 0.05;
    const SPAN: f32 = 0.9;
    const GAP: f32 = 0.02;
    const MAX_HEIGHT: f32 = 0.12;
    let n = entries.len() as f32;
    let h = ((SPAN - GAP * (n - 1.0)) / n).min(MAX_HEIGHT);
    entries
        .iter()
        .enumerate()
        .map(|(i, &(label, key))| {
            let y = TOP + i as f32 * (h + GAP);
            TouchButton {
                label,
                key,
                rect: Rect::new(LEFT, y, RIGHT, y + h),
            }
        })
        .collect()
}

/// 數字按鈕：編號 1–10 各一顆（10 對應數字鍵 0），其他的略過。
fn digit(n: usize) -> Option<(&'static str, KeyCode)> {
    let i = n.checked_sub(1)?;
    Some((*DIGIT_LABELS.get(i)?, *DIGIT_KEYS.get(i)?))
}

/// 各畫面的觸控按鈕，每顆對應那個畫面已有的一個按鍵。
pub(crate) fn buttons_for(c: &ButtonCtx) -> Vec<TouchButton> {
    use KeyCode::*;
    let back = (text::TOUCH_BACK, Escape);
    let title = (text::TOUCH_TITLE, Escape);
    match c.state {
        AppState::Title => {
            let mut v = vec![(text::TOUCH_START, Enter), (text::TOUCH_STORY, KeyT)];
            if c.endless_unlocked {
                v.push((text::TOUCH_ENDLESS, KeyE));
            }
            v.extend([(text::TOUCH_ABOUT, KeyI), (text::TOUCH_SETTINGS, KeyO)]);
            column(&v)
        }
        AppState::LevelSelect => {
            // 每關一顆：數字是關卡編號，和數字鍵一樣直接開始那一關。
            let mut v: Vec<_> = (0..level_count())
                .filter_map(|i| digit(level_number_at(i)? as usize))
                .collect();
            v.push(back);
            column(&v)
        }
        AppState::StorySelect => {
            let mut v: Vec<_> = (1..=story().chapters.len()).filter_map(digit).collect();
            v.push(back);
            column(&v)
        }
        AppState::StoryIntro => column(&[(text::TOUCH_START, Enter), title]),
        AppState::About => column(&[
            (text::TOUCH_PREV_PAGE, ArrowLeft),
            (text::TOUCH_NEXT_PAGE, ArrowRight),
            back,
        ]),
        AppState::Settings => column(&[
            (text::TOUCH_UP, ArrowUp),
            (text::TOUCH_DOWN, ArrowDown),
            (text::TOUCH_LEFT, ArrowLeft),
            (text::TOUCH_RIGHT, ArrowRight),
            back,
        ]),
        AppState::Playing => {
            // 暫停鈕在上方中間，避開左上的號誌與右上的關卡名；收起手機在手機畫面右邊。
            let mut v = vec![TouchButton {
                label: text::TOUCH_PAUSE,
                key: Escape,
                rect: Rect::new(0.44, 0.02, 0.56, 0.11),
            }];
            if c.phone_up {
                v.push(TouchButton {
                    label: text::TOUCH_PHONE,
                    key: KeyF,
                    rect: Rect::new(0.86, 0.45, 0.98, 0.57),
                });
            }
            v
        }
        AppState::Paused => column(&[(text::TOUCH_RESUME, Enter), (text::TOUCH_SETTINGS, KeyO)]),
        AppState::Dead => {
            let retry = match c.mode {
                GameMode::Endless(_) => text::TOUCH_RESTART,
                _ => text::TOUCH_RETRY,
            };
            column(&[(retry, Enter), title])
        }
        AppState::Cleared => match c.mode {
            GameMode::Levels if has_next_level(c.current_level) => column(&[
                (text::TOUCH_NEXT_LEVEL, Enter),
                (text::TOUCH_REPLAY, KeyR),
                title,
            ]),
            GameMode::Levels => column(&[(text::TOUCH_REPLAY, Enter), title]),
            GameMode::Story { chapter, leg } if finished(chapter, leg) => {
                column(&[(text::TOUCH_STORY_MENU, Enter), title])
            }
            _ => column(&[(text::TOUCH_CONTINUE, Enter), title]),
        },
    }
}

/// 按鈕或觸控狀態變了就重畫：沒用過觸控時不畫。
fn draw_buttons(
    mut commands: Commands,
    font: Res<UiFont>,
    touch: Res<TouchState>,
    buttons: Res<TouchButtons>,
    old: Query<Entity, With<TouchButtonUi>>,
    mut shown: Local<Option<bool>>,
) {
    if !buttons.is_changed() && *shown == Some(touch.active) {
        return;
    }
    *shown = Some(touch.active);
    for e in &old {
        commands.entity(e).despawn();
    }
    if !touch.active {
        return;
    }
    for b in &buttons.0 {
        commands
            .spawn((
                TouchButtonUi,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(b.rect.min.x * 100.0),
                    top: Val::Percent(b.rect.min.y * 100.0),
                    width: Val::Percent(b.rect.width() * 100.0),
                    height: Val::Percent(b.rect.height() * 100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
                GlobalZIndex(20),
            ))
            .with_child((
                Text::new(b.label),
                font.at(24.0),
                TextColor(Color::WHITE),
                TextLayout::new(Justify::Center, LineBreak::default()),
            ));
    }
}

/// 虛擬搖桿的底座與握把；knob 是握把。
#[derive(Component)]
struct StickPart {
    knob: bool,
}

/// 推搖桿時在手指按下的地方畫底座，握把跟著手指（不超出底座）。
fn draw_stick(
    mut commands: Commands,
    movement: Res<TouchMove>,
    windows: Query<&Window, With<PrimaryWindow>>,
    scale: Option<Res<UiScale>>,
    mut parts: Query<(&StickPart, &mut Node, &mut Visibility)>,
) {
    if parts.is_empty() {
        for (knob, alpha) in [(false, 0.25), (true, 0.5)] {
            commands.spawn((
                StickPart { knob },
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                BackgroundColor(Color::srgba(1.0, 1.0, 1.0, alpha)),
                Visibility::Hidden,
                GlobalZIndex(19),
            ));
        }
        return;
    }
    let size = viewport(&windows);
    let s = scale.map_or(1.0, |s| s.0).max(0.01);
    for (part, mut node, mut vis) in &mut parts {
        let Some((origin, pos)) = movement.stick else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (center, r) = if part.knob {
            (
                origin + (pos - origin).clamp_length_max(STICK_RADIUS),
                STICK_RADIUS * 0.45,
            )
        } else {
            (origin, STICK_RADIUS)
        };
        node.left = Val::Percent((center.x - r) / size.x * 100.0);
        node.top = Val::Percent((center.y - r) / size.y * 100.0);
        node.width = Val::Px(2.0 * r / s);
        node.height = Val::Px(2.0 * r / s);
        node.border_radius = BorderRadius::all(Val::Percent(50.0));
        vis.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(state: AppState) -> ButtonCtx {
        ButtonCtx {
            state,
            mode: GameMode::Levels,
            current_level: 0,
            endless_unlocked: false,
            phone_up: false,
        }
    }

    const ALL: [AppState; 10] = [
        AppState::Title,
        AppState::LevelSelect,
        AppState::StorySelect,
        AppState::StoryIntro,
        AppState::About,
        AppState::Settings,
        AppState::Playing,
        AppState::Paused,
        AppState::Dead,
        AppState::Cleared,
    ];

    /// 每顆按鈕的文字都是介面文字表裡的一整條（字型覆蓋測試逐字檢查那張表）；數字鈕（含「10」）的每個字都在 DIGITS 裡。
    #[test]
    fn button_labels_are_ui_strings() {
        let strings = crate::ui_strings();
        let mut c = ctx(AppState::Title);
        c.endless_unlocked = true;
        c.phone_up = true;
        for state in ALL {
            c.state = state;
            for b in buttons_for(&c) {
                let ok = strings.contains(&b.label)
                    || (!b.label.is_empty() && b.label.chars().all(|ch| text::DIGITS.contains(ch)));
                assert!(ok, "{state:?} 的按鈕文字 {:?} 不在 ui_strings", b.label);
            }
        }
    }

    #[test]
    fn stick_is_clamped_to_unit_length() {
        let v = stick_vector(Vec2::ZERO, Vec2::new(0.0, -35.0), 70.0);
        assert!((v - Vec2::new(0.0, -0.5)).length() < 1e-6);
        let v = stick_vector(Vec2::ZERO, Vec2::new(300.0, 400.0), 70.0);
        assert!((v.length() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn buttons_stay_on_screen_and_do_not_overlap() {
        for state in ALL {
            let b = buttons_for(&ctx(state));
            assert!(!b.is_empty(), "{state:?}");
            for (i, x) in b.iter().enumerate() {
                assert!(x.rect.min.cmpge(Vec2::ZERO).all() && x.rect.max.cmple(Vec2::ONE).all());
                for y in &b[i + 1..] {
                    assert!(
                        x.rect.intersect(y.rect).is_empty(),
                        "{state:?}：{x:?} 與 {y:?}"
                    );
                }
            }
        }
    }

    /// 遊玩中只有暫停鈕，而且不在搖桿與轉頭的主要範圍中間。
    #[test]
    fn playing_has_pause_and_phone_when_up() {
        let b = buttons_for(&ctx(AppState::Playing));
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].key, KeyCode::Escape);
        let mut c = ctx(AppState::Playing);
        c.phone_up = true;
        let up = buttons_for(&c);
        assert!(up.iter().any(|b| b.key == KeyCode::KeyF));
        // 每個按鈕都整個落在畫面四邊 15% 的帶狀範圍內，不蓋住中間的搖桿與轉頭區。
        const EDGE: f32 = 0.15;
        for x in &up {
            let r = x.rect;
            assert!(
                r.max.y <= EDGE
                    || r.min.y >= 1.0 - EDGE
                    || r.max.x <= EDGE
                    || r.min.x >= 1.0 - EDGE,
                "{x:?} 不在畫面邊緣"
            );
        }
    }

    #[test]
    fn level_select_has_a_button_per_level() {
        let b = buttons_for(&ctx(AppState::LevelSelect));
        assert_eq!(b.len(), level_count() + 1);
        assert_eq!(b.last().unwrap().key, KeyCode::Escape);
    }

    #[test]
    fn hit_finds_button_under_finger() {
        let b = buttons_for(&ctx(AppState::Title));
        assert_eq!(
            hit(&b, b[0].rect.center()).map(|b| b.key),
            Some(KeyCode::Enter)
        );
        assert!(hit(&b, Vec2::new(0.5, 0.5)).is_none());
    }

    #[test]
    fn cleared_buttons_follow_mode() {
        let mut c = ctx(AppState::Cleared);
        assert!(buttons_for(&c).iter().any(|b| b.key == KeyCode::KeyR));
        c.current_level = level_count() - 1;
        assert!(!buttons_for(&c).iter().any(|b| b.key == KeyCode::KeyR));
        c.mode = GameMode::Story {
            chapter: 0,
            leg: 99,
        };
        assert_eq!(buttons_for(&c)[0].label, text::TOUCH_STORY_MENU);
    }
}

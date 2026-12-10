//! HUD：左上行人號誌與倒數、右上關卡標題、中央準心；不禮讓的車擦身而過時浮出駕駛的罵聲。

use crate::UiFont;
use crate::audio::DriverShout;
use crate::camera::{PlayerCamera, ground_to_world};
use crate::endless::{GameMode, hud_title};
use crate::levels::{LevelScoped, LoadedLevel};
use crate::sim_plugin::{Facts, Round, SimStep, SimWorld};
use crate::state::AppState;
use crate::text;
use bevy::platform::collections::HashSet;
use bevy::prelude::*;
use stay_alive_core::geom::circle_hits_obb;
use stay_alive_core::rng::Rng;
use stay_alive_core::signal::PedLight;
use stay_alive_core::sim::World;

/// 不禮讓的車離行人多近算擦身而過（公尺，行人中心到車身）。
const NEAR_MISS: f32 = 2.5;
/// 離開時車速超過多少才算擦身而過（公尺/秒）；行人走離停著的車不算。
const NEAR_MISS_SPEED: f32 = 1.0;
/// 罵聲對話框顯示幾秒。
const BUBBLE_SECS: f32 = 2.0;

#[derive(Component)]
struct HudRoot;

/// HUD 右上的關卡標題，跟 HudRoot 一起顯示或隱藏。
#[derive(Component)]
struct LevelTitle;

/// HUD 右上關卡標題的文字。
#[derive(Component)]
struct LevelTitleText;

/// 學生章節拿起手機時蓋住畫面下方的手機畫面。
#[derive(Component)]
struct PhoneScreen;

/// 手機畫面上的訊息文字。
#[derive(Component)]
struct PhoneMessage;

/// HUD 顯示或隱藏時一起切換的實體。
type HudParts = Or<(With<HudRoot>, With<LevelTitle>)>;

#[derive(Component)]
struct SignalIcon;

#[derive(Component)]
struct SignalLabel;

#[derive(Component)]
struct SignalSeconds;

/// 駕駛罵聲對話框：哪台車、還剩幾秒。
#[derive(Component)]
struct SwearBubble {
    vehicle: u64,
    left: f32,
}

/// 擦身而過的判定狀態：現在在行人身邊的車、這一局已經罵過的車（每台只罵一次）。
#[derive(Resource, Default)]
struct NearMiss {
    close: HashSet<u64>,
    sworn: HashSet<u64>,
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<NearMiss>()
        .add_message::<DriverShout>()
        .add_systems(Startup, (spawn_hud, spawn_phone))
        .add_systems(
            Update,
            (
                reset_sworn.run_if(resource_changed::<Round>),
                show_hud,
                update_signal,
                near_miss_swearing
                    .after(SimStep)
                    .run_if(in_state(AppState::Playing)),
                move_bubbles.run_if(in_state(AppState::Playing)),
                update_phone.after(SimStep),
            )
                .chain(),
        );
}

/// HUD 的關卡相關部分：開始時與換關時依目前關卡產生，排在顯示 HUD 之前。
pub(crate) fn level_plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            spawn_level_title.run_if(resource_changed::<LoadedLevel>),
            // 關卡沒換也要更新：無盡生存的天數與去回程每一段都變，換模式時同一關的標題也不同。
            refresh_level_title.run_if(resource_changed::<Round>),
        )
            .chain()
            .before(show_hud),
    );
}

/// 開新一局時把關卡標題換成目前模式與關卡的文字。
fn refresh_level_title(
    world: Res<SimWorld>,
    mode: Res<GameMode>,
    mut titles: Query<&mut Text, With<LevelTitleText>>,
) {
    let s = hud_title(&mode, &world.0);
    for mut t in &mut titles {
        if t.0 != s {
            t.0.clone_from(&s);
        }
    }
}

/// 右上的關卡標題：依目前關卡產生，換關時重建。
fn spawn_level_title(
    mut commands: Commands,
    font: Res<UiFont>,
    world: Res<SimWorld>,
    mode: Res<GameMode>,
) {
    commands
        .spawn((
            LevelScoped,
            LevelTitle,
            Node {
                position_type: PositionType::Absolute,
                right: px(16),
                top: px(16),
                padding: UiRect::all(px(8)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            Visibility::Hidden,
        ))
        .with_child((
            LevelTitleText,
            Text::new(hud_title(&mode, &world.0)),
            font.at(22.0),
            TextColor(Color::WHITE),
        ));
}

fn spawn_hud(mut commands: Commands, font: Res<UiFont>) {
    let white = TextColor(Color::WHITE);
    let shadow = BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45));
    commands
        .spawn((
            HudRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            Visibility::Hidden,
        ))
        .with_children(|root| {
            // 左上：行人號誌圖示與倒數。
            root.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    left: px(16),
                    top: px(16),
                    padding: UiRect::all(px(8)),
                    column_gap: px(10),
                    align_items: AlignItems::Center,
                    ..default()
                },
                shadow,
            ))
            .with_children(|p| {
                p.spawn((
                    SignalIcon,
                    Node {
                        width: px(28),
                        height: px(28),
                        ..default()
                    },
                    BackgroundColor(Color::BLACK),
                ));
                p.spawn((SignalLabel, Text::new(""), font.at(22.0), white));
                p.spawn((SignalSeconds, Text::new(""), font.at(22.0), white));
            });
            // 中央準心。
            for (w, h) in [(18, 2), (2, 18)] {
                root.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Percent(50.0),
                        top: Val::Percent(50.0),
                        width: px(w),
                        height: px(h),
                        margin: UiRect {
                            left: px(-w / 2),
                            top: px(-h / 2),
                            ..default()
                        },
                        ..default()
                    },
                    BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.8)),
                ));
            }
        });
}

/// 手機畫面：畫面下方約 60% 的深色圓角框，中間是訊息，底部提示 F 收起。平常隱藏。
fn spawn_phone(mut commands: Commands, font: Res<UiFont>) {
    commands
        .spawn((
            PhoneScreen,
            Node {
                position_type: PositionType::Absolute,
                left: percent(15),
                width: percent(70),
                bottom: px(0),
                height: percent(60),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::all(px(28)),
                border_radius: BorderRadius::top(px(28)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.06, 0.07, 0.1, 0.96)),
            Visibility::Hidden,
        ))
        .with_children(|p| {
            p.spawn((
                Node {
                    padding: UiRect::axes(px(22), px(14)),
                    margin: UiRect::top(px(40)),
                    border_radius: BorderRadius::all(px(16)),
                    max_width: percent(90),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.2, 0.45, 0.85)),
            ))
            .with_child((
                PhoneMessage,
                Text::new(""),
                font.at(32.0),
                TextColor(Color::WHITE),
            ));
            p.spawn((
                Text::new(text::PHONE_HINT),
                font.at(24.0),
                TextColor(Color::srgb(1.0, 0.85, 0.3)),
            ));
        });
}

/// 拿起手機時（只有劇情模式的學生章節會有）在遊玩與暫停中顯示手機畫面與這一則訊息。
fn update_phone(
    state: Res<State<AppState>>,
    world: Res<SimWorld>,
    mut screen: Query<&mut Visibility, With<PhoneScreen>>,
    mut message: Query<&mut Text, With<PhoneMessage>>,
) {
    let playing = matches!(state.get(), AppState::Playing | AppState::Paused);
    let msg = world.0.phone_message().filter(|_| playing).and_then(|i| {
        let all = &crate::story::story().phone_messages;
        all.get(i % all.len().max(1))
    });
    for mut v in &mut screen {
        v.set_if_neq(if msg.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if let Some(m) = msg {
        for mut t in &mut message {
            if t.0 != *m {
                t.0.clone_from(m);
            }
        }
    }
}

fn reset_sworn(mut near: ResMut<NearMiss>) {
    near.close.clear();
    near.sworn.clear();
}

/// HUD 只在遊玩與暫停時顯示。
fn show_hud(state: Res<State<AppState>>, mut hud: Query<&mut Visibility, HudParts>) {
    let shown = matches!(state.get(), AppState::Playing | AppState::Paused);
    for mut v in &mut hud {
        v.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

fn update_signal(
    world: Res<SimWorld>,
    mut icon: Query<&mut BackgroundColor, With<SignalIcon>>,
    mut label: Query<&mut Text, (With<SignalLabel>, Without<SignalSeconds>)>,
    mut secs: Query<&mut Text, (With<SignalSeconds>, Without<SignalLabel>)>,
) {
    let w = &world.0;
    let light = w.ped_light();
    let blink_on = (w.time * 2.0).fract() < 0.5;
    let (color, name) = match light {
        PedLight::Green => (Color::srgb(0.1, 0.85, 0.3), text::PED_GREEN),
        PedLight::Flashing if blink_on => (Color::srgb(0.1, 0.85, 0.3), text::PED_FLASHING),
        PedLight::Flashing => (Color::srgb(0.05, 0.2, 0.08), text::PED_FLASHING),
        PedLight::Red => (Color::srgb(0.9, 0.1, 0.08), text::PED_RED),
        PedLight::Off => (Color::srgb(0.4, 0.4, 0.4), text::PED_NONE),
    };
    for mut c in &mut icon {
        c.set_if_neq(BackgroundColor(color));
    }
    for mut t in &mut label {
        if t.0 != name {
            t.0 = name.to_string();
        }
    }
    let remaining = w
        .ped_remaining()
        .map(|r| text::fill(text::SECONDS, &[&format!("{}", r.ceil() as u32)]))
        .unwrap_or_default();
    for mut t in &mut secs {
        if t.0 != remaining {
            t.0.clone_from(&remaining);
        }
    }
}

/// 不禮讓的車開進行人身邊 NEAR_MISS 公尺內、又沒撞上就離開時，駕駛罵一句。每台車只罵一次。
fn near_miss_swearing(
    mut commands: Commands,
    world: Res<SimWorld>,
    facts: Res<Facts>,
    font: Res<UiFont>,
    time: Res<Time<Real>>,
    mut near: ResMut<NearMiss>,
    mut shouts: MessageWriter<DriverShout>,
) {
    let w = &world.0;
    if w.outcome != stay_alive_core::sim::Outcome::Running {
        return;
    }
    let close_now: HashSet<u64> = w
        .vehicles
        .iter()
        .filter(|v| !v.yields && circle_hits_obb(w.ped.pos, NEAR_MISS, &v.obb()))
        .map(|v| v.id)
        .collect();
    // 上一幀還在身邊、這一幀開走了的車，就是擦身而過；行人自己走開、車停著的不算。
    let passed: Vec<u64> = near.close.difference(&close_now).copied().collect();
    near.close = close_now;
    if !swear_allowed(w) {
        return;
    }
    for id in passed {
        let Some(v) = w.vehicles.iter().find(|v| v.id == id) else {
            continue;
        };
        if v.speed < NEAR_MISS_SPEED || !near.sworn.insert(id) {
            continue;
        }
        let Some(copy) = facts.0.death(v.death) else {
            continue;
        };
        let seed = time.elapsed().as_nanos() as u64 ^ v.id.wrapping_mul(0x9E37_79B9);
        let Some(line) = pick(&copy.driver_lines, seed) else {
            continue;
        };
        // 罵人的同時按喇叭（音效外掛聽這個訊息）。
        shouts.write(DriverShout { vehicle: v.id });
        commands.spawn(bubble(v.id)).with_child((
            Text::new(line.to_string()),
            font.at(26.0),
            TextColor(Color::srgb(0.75, 0.05, 0.05)),
        ));
    }
}

/// 罵聲對話框本體（不含文字）。離開遊玩（暫停、死亡、過關）就移除，不會帶到下一局。
fn bubble(vehicle: u64) -> impl Bundle {
    (
        DespawnOnExit(AppState::Playing),
        SwearBubble {
            vehicle,
            left: BUBBLE_SECS,
        },
        Node {
            position_type: PositionType::Absolute,
            left: percent(40),
            top: percent(30),
            max_width: px(420),
            padding: UiRect::axes(px(14), px(10)),
            border_radius: BorderRadius::all(px(12)),
            ..default()
        },
        BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.92)),
    )
}

/// 行人在不在會被罵的地方：只罵站在斑馬線或車道上的人，人行道上的不罵。
fn swear_allowed(w: &World) -> bool {
    !w.level().sidewalks.iter().any(|r| r.contains(w.ped.pos))
}

/// 隨機挑一句。
pub(crate) fn pick(items: &[String], seed: u64) -> Option<&str> {
    if items.is_empty() {
        return None;
    }
    let i = (Rng::new(seed).next_u64() % items.len() as u64) as usize;
    Some(&items[i])
}

/// 車頂在視窗中的位置（邏輯像素）換成對話框的 left、top。
/// UI 的 px 會再乘上 UiScale（矮視窗縮小時小於 1）：先把車頂換成 UI 座標，再減 UI 單位的偏移，
/// 對話框與偏移才會一起縮放，不會往左上偏。
fn bubble_position(p: Vec2, ui_scale: f32) -> (f32, f32) {
    let s = if ui_scale > 0.0 { ui_scale } else { 1.0 };
    (p.x / s - 120.0, (p.y / s - 70.0).max(8.0))
}

/// 對話框跟著那台車（車頂上方），時間到就移除。倒數用虛擬時間，只在遊玩中進行。
fn move_bubbles(
    mut commands: Commands,
    time: Res<Time>,
    world: Res<SimWorld>,
    camera: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    ui_scale: Res<UiScale>,
    mut bubbles: Query<(Entity, &mut SwearBubble, &mut Node)>,
) {
    let cam = camera.single().ok();
    for (e, mut b, mut node) in &mut bubbles {
        b.left -= time.delta_secs();
        if b.left <= 0.0 {
            commands.entity(e).despawn();
            continue;
        }
        let Some(v) = world.0.vehicles.iter().find(|v| v.id == b.vehicle) else {
            continue;
        };
        let Some((camera, gt)) = cam else {
            continue;
        };
        let (center, _) = v.pose();
        if let Ok(p) = camera.world_to_viewport(gt, ground_to_world(center, 2.6)) {
            let (x, y) = bubble_position(p, ui_scale.0);
            node.left = px(x);
            node.top = px(y);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::state::app::StatesPlugin;
    use stay_alive_core::geom::V2;
    use stay_alive_core::level::{LEVEL1_RON, load_level};
    use stay_alive_core::pedestrian::Profile;

    fn level1() -> World {
        World::new(load_level(LEVEL1_RON).unwrap(), Profile::ADULT)
    }

    #[test]
    fn no_swearing_at_pedestrian_on_sidewalk() {
        let mut w = level1();
        // 起點在西側人行道上。
        assert!(!swear_allowed(&w), "人行道上 {:?} 不該被罵", w.ped.pos);
        // 斑馬線上、右轉車道上。
        w.ped.pos = V2::new(16.5, 18.0);
        assert!(swear_allowed(&w));
        w.ped.pos = V2::new(16.5, 26.0);
        assert!(swear_allowed(&w));
    }

    #[test]
    fn bubble_position_undoes_ui_scale() {
        // 矮視窗 UiScale = 0.5：對話框跟偏移一起縮小，畫面上的位置 = 車頂 - (120, 70) * 0.5。
        let (x, y) = bubble_position(Vec2::new(620.0, 270.0), 0.5);
        assert_eq!((x * 0.5, y * 0.5), (560.0, 235.0));
        assert_eq!(
            bubble_position(Vec2::new(620.0, 270.0), 1.0),
            (500.0, 200.0)
        );
        // 貼著上緣時留 8 px。
        assert_eq!(bubble_position(Vec2::new(300.0, 10.0), 1.0).1, 8.0);
    }

    #[test]
    fn bubble_is_removed_when_leaving_playing() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Playing);
        app.update();
        app.world_mut().spawn(bubble(7));
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Dead);
        app.update();
        let left = app
            .world_mut()
            .query::<&SwearBubble>()
            .iter(app.world())
            .count();
        assert_eq!(left, 0, "離開遊玩後罵聲對話框應該消失");
    }
}

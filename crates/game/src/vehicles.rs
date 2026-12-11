//! 車輛：每台 core Vehicle 對應一個實體，每幀依 obb() 的中心與角度更新位置；駕駛看見你時擋風玻璃上方浮出眼睛。
//! 汽車用 Kenney 模型；機車（含騎士）與公車是 props 的自製模型。倒車中的車亮倒車燈（HUD 不另提示）。

use crate::camera::{ground_to_world, yaw_to_rotation};
use crate::props::{self, PropAssets, vehicle_parts};
use crate::sim_plugin::{Round, SimStep, SimWorld};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use stay_alive_core::level::VehicleKind;

/// 車輛實體對應的 core 車輛編號。
#[derive(Component)]
pub struct VehicleTag(u64);

impl VehicleTag {
    /// 對應的 `Vehicle::id`。
    pub fn id(&self) -> u64 {
        self.0
    }
}

/// 眼神接觸圖示（兩顆白色小球）。
#[derive(Component)]
struct EyeIcon;

/// 倒車燈（車尾兩塊白色發光方塊）：倒車中才顯示。
#[derive(Component)]
pub struct ReverseLight;

/// 夜間照亮路面的車燈（SpotLight，不投影）。每台車都有一個，同時亮著的只有離玩家最近的 MAX_HEADLIGHTS 個。
#[derive(Component)]
pub struct Headlight;

/// 夜間同時亮著的車燈聚光燈上限：網頁版 WebGL2 的燈數預算（見 docs/superpowers/specs/2026-12-11-night-level-design.md）。
pub const MAX_HEADLIGHTS: usize = 4;
/// 車燈聚光燈的亮度（lumen）、照射距離（公尺）與張角（弧度）。
const HEADLIGHT_LUMENS: f32 = 4_000_000.0;
const HEADLIGHT_RANGE: f32 = 35.0;
const HEADLIGHT_OUTER: f32 = 0.5;
const HEADLIGHT_INNER: f32 = 0.3;

/// Kenney Car Kit 的車款：檔名、模型的寬（x）與長（z）。模型車頭朝 +Z。
const CAR_MODELS: [(&str, f32, f32); 2] = [("sedan", 1.5, 2.55), ("taxi", 1.5, 2.75)];

/// 汽車的 Kenney 模型與眼神接觸圖示；機車與公車是 props 的自製模型（共用網格與材質）。
#[derive(Resource)]
struct VehicleAssets {
    cars: Vec<Handle<WorldAsset>>,
    eye: Handle<Mesh>,
    eye_mat: Handle<StandardMaterial>,
    /// 倒車燈的網格（單位方塊），材質和眼睛一樣是不受光照的白色。夜間的頭燈也用它。
    light: Handle<Mesh>,
    /// 夜間尾燈：不受光照的紅色。
    tail_mat: Handle<StandardMaterial>,
}

pub fn plugin(app: &mut App) {
    props::init(app);
    app.add_systems(Startup, load_assets).add_systems(
        Update,
        (
            despawn_all.run_if(resource_changed::<Round>),
            sync_vehicles.after(SimStep),
        )
            .chain(),
    );
}

fn load_assets(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let cars = CAR_MODELS
        .iter()
        .map(|(name, _, _)| {
            assets.load(
                GltfAssetLabel::Scene(0).from_asset(format!("models/kenney/car-kit/{name}.glb")),
            )
        })
        .collect();
    commands.insert_resource(VehicleAssets {
        cars,
        eye: meshes.add(Sphere::new(0.12)),
        light: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
        eye_mat: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        }),
        tail_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.9, 0.05, 0.05),
            unlit: true,
            ..default()
        }),
    });
}

/// 新的一局：車輛編號從頭算，舊實體全部移除。
fn despawn_all(mut commands: Commands, vehicles: Query<Entity, With<VehicleTag>>) {
    for e in &vehicles {
        commands.entity(e).despawn();
    }
}

/// 夜間車燈的設定：要不要畫車燈、聚光燈一開始亮不亮。
#[derive(Clone, Copy)]
struct Lamps {
    night: bool,
    lit: bool,
}

/// 子物件的區域座標：-Z 是車頭，X 是右側。
fn spawn_vehicle(
    commands: &mut Commands,
    a: &VehicleAssets,
    shared: &PropAssets,
    id: u64,
    kind: VehicleKind,
    t: Transform,
    lamps: Lamps,
) {
    let half = kind.half_extents();
    let (len, width) = (2.0 * half.x, 2.0 * half.y);
    let mut root = commands.spawn((VehicleTag(id), t, Visibility::default()));
    // 眼睛的高度與前後位置（區域座標）。
    let eye_at = match kind {
        VehicleKind::Car => {
            let (_, mw, ml) = CAR_MODELS[(id % CAR_MODELS.len() as u64) as usize];
            let s = width / mw;
            root.with_child((
                WorldAssetRoot(a.cars[(id % a.cars.len() as u64) as usize].clone()),
                Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::PI))
                    .with_scale(Vec3::new(s, s, len / ml)),
            ));
            Vec3::new(0.0, 1.95, -0.35 * half.x)
        }
        VehicleKind::Scooter | VehicleKind::Bus => {
            root.with_children(|p| {
                for part in vehicle_parts(kind, id) {
                    p.spawn(shared.bundle(&part));
                }
            });
            if kind == VehicleKind::Bus {
                Vec3::new(0.0, 3.6, -0.8 * half.x)
            } else {
                Vec3::new(0.0, 2.0, 0.0)
            }
        }
    };
    // 倒車燈：車尾（+Z）兩側、離地 0.8 公尺。和眼睛一樣掛在一個沒有網格的父實體下，整組一起顯示或隱藏。
    root.with_children(|p| {
        p.spawn((
            ReverseLight,
            Transform::from_xyz(0.0, 0.8, half.x + 0.03),
            Visibility::Hidden,
        ))
        .with_children(|l| {
            for x in [-(half.y - 0.3), half.y - 0.3] {
                l.spawn((
                    Mesh3d(a.light.clone()),
                    MeshMaterial3d(a.eye_mat.clone()),
                    Transform::from_xyz(x, 0.0, 0.0).with_scale(Vec3::new(0.25, 0.12, 0.05)),
                ));
            }
        });
    });
    if lamps.night {
        spawn_lamps(&mut root, a, kind, lamps.lit);
    }
    root.with_children(|p| {
        p.spawn((
            EyeIcon,
            Transform::from_translation(eye_at),
            Visibility::Hidden,
        ))
        .with_children(|e| {
            for x in [-0.17, 0.17] {
                e.spawn((
                    Mesh3d(a.eye.clone()),
                    MeshMaterial3d(a.eye_mat.clone()),
                    Transform::from_xyz(x, 0.0, 0.0),
                ));
            }
        });
    });
}

/// 夜間車燈：車頭兩顆白色頭燈、車尾兩顆紅色尾燈（機車各一顆），都是不受光照的小方塊；
/// 另有一個照亮前方路面的聚光燈（Headlight），lit 為 false 時先隱藏。
fn spawn_lamps(root: &mut EntityCommands, a: &VehicleAssets, kind: VehicleKind, lit: bool) {
    let half = kind.half_extents();
    let (xs, y): (&[f32], f32) = match kind {
        VehicleKind::Scooter => (&[0.0], 0.9),
        _ => (&[-(half.y - 0.3), half.y - 0.3], 0.7),
    };
    root.with_children(|p| {
        for &x in xs {
            p.spawn((
                Mesh3d(a.light.clone()),
                MeshMaterial3d(a.eye_mat.clone()),
                Transform::from_xyz(x, y, -(half.x + 0.02)).with_scale(Vec3::new(0.25, 0.12, 0.04)),
            ));
            p.spawn((
                Mesh3d(a.light.clone()),
                MeshMaterial3d(a.tail_mat.clone()),
                Transform::from_xyz(x, y + 0.1, half.x + 0.02)
                    .with_scale(Vec3::new(0.2, 0.1, 0.04)),
            ));
        }
        p.spawn((
            Headlight,
            SpotLight {
                color: Color::srgb(1.0, 0.97, 0.9),
                intensity: HEADLIGHT_LUMENS,
                range: HEADLIGHT_RANGE,
                outer_angle: HEADLIGHT_OUTER,
                inner_angle: HEADLIGHT_INNER,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(0.0, y, -(half.x + 0.1))
                .looking_to(Vec3::new(0.0, -0.12, -1.0), Vec3::Y),
            if lit {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        ));
    });
}

/// 夜間離行人最近的 MAX_HEADLIGHTS 台車的編號：只有它們的車燈聚光燈亮著。白天回空的。
fn lit_headlights(w: &stay_alive_core::sim::World) -> Vec<u64> {
    if w.level().night.is_none() {
        return Vec::new();
    }
    let mut by_dist: Vec<(f32, u64)> = w
        .vehicles
        .iter()
        .map(|v| ((v.obb().center - w.ped.pos).len(), v.id))
        .collect();
    by_dist.sort_by(|a, b| a.0.total_cmp(&b.0));
    by_dist
        .into_iter()
        .take(MAX_HEADLIGHTS)
        .map(|(_, id)| id)
        .collect()
}

/// 車輛底下依狀態顯示或隱藏的子實體：眼睛、倒車燈、夜間車燈聚光燈（三者擇一）。
type Toggles<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Visibility,
        AnyOf<(&'static EyeIcon, &'static ReverseLight, &'static Headlight)>,
    ),
>;

fn sync_vehicles(
    mut commands: Commands,
    world: Res<SimWorld>,
    assets: Option<Res<VehicleAssets>>,
    shared: Option<Res<PropAssets>>,
    mut vehicles: Query<(Entity, &VehicleTag, &mut Transform, &Children)>,
    mut toggles: Toggles,
) {
    let (Some(assets), Some(shared)) = (assets, shared) else {
        return;
    };
    let w = &world.0;
    let index: HashMap<u64, usize> = w
        .vehicles
        .iter()
        .enumerate()
        .map(|(i, v)| (v.id, i))
        .collect();
    let pose = |i: usize| {
        // 車身位置與角度一律取 obb()：大客車轉彎時後軸內切，車身要跟著內輪差掃過去。
        let body = w.vehicles[i].obb();
        Transform::from_translation(ground_to_world(body.center, 0.0))
            .with_rotation(yaw_to_rotation(body.angle))
    };
    let night = w.level().night.is_some();
    let lit = lit_headlights(w);
    let mut seen = Vec::with_capacity(w.vehicles.len());
    for (e, tag, mut t, children) in &mut vehicles {
        let Some(&i) = index.get(&tag.id()) else {
            commands.entity(e).despawn();
            continue;
        };
        seen.push(tag.id());
        *t = pose(i);
        // 只有行人看得到這台車、而且駕駛在煞車或停下時才顯示眼睛。
        let contact = w.eye_contact(i);
        let reversing = w.vehicles[i].reversing();
        let shown = |on: bool| {
            if on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            }
        };
        for c in children {
            if let Ok((mut vis, (eye, reverse, _))) = toggles.get_mut(*c) {
                let on = if eye.is_some() {
                    contact
                } else if reverse.is_some() {
                    reversing
                } else {
                    lit.contains(&tag.id())
                };
                vis.set_if_neq(shown(on));
            }
        }
    }
    for (i, v) in w.vehicles.iter().enumerate() {
        if !seen.contains(&v.id) {
            let lamps = Lamps {
                night,
                lit: lit.contains(&v.id),
            };
            spawn_vehicle(
                &mut commands,
                &assets,
                &shared,
                v.id,
                v.kind,
                pose(i),
                lamps,
            );
        }
    }
}

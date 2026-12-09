//! 車輛：每台 core Vehicle 對應一個實體，每幀依 obb() 的中心與角度更新位置；駕駛看見你時擋風玻璃上方浮出眼睛。

use crate::camera::{ground_to_world, yaw_to_rotation};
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

/// Kenney Car Kit 的車款：檔名、模型的寬（x）與長（z）。模型車頭朝 +Z。
const CAR_MODELS: [(&str, f32, f32); 2] = [("sedan", 1.5, 2.55), ("taxi", 1.5, 2.75)];

#[derive(Resource)]
struct VehicleAssets {
    cars: Vec<Handle<WorldAsset>>,
    eye: Handle<Mesh>,
    eye_mat: Handle<StandardMaterial>,
    scooter_body: Handle<Mesh>,
    scooter_wheel: Handle<Mesh>,
    rider: Handle<Mesh>,
    helmet: Handle<Mesh>,
    bus: Handle<Mesh>,
    paint: [Handle<StandardMaterial>; 3],
    dark: Handle<StandardMaterial>,
}

pub fn plugin(app: &mut App) {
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
        eye_mat: materials.add(StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            ..default()
        }),
        scooter_body: meshes.add(Cuboid::new(0.45, 0.45, 1.5)),
        scooter_wheel: meshes.add(Cylinder::new(0.25, 0.12)),
        rider: meshes.add(Cuboid::new(0.42, 0.6, 0.3)),
        helmet: meshes.add(Sphere::new(0.15)),
        bus: meshes.add(Cuboid::new(2.5, 3.0, 12.0)),
        paint: [
            materials.add(Color::srgb(0.85, 0.85, 0.82)),
            materials.add(Color::srgb(0.7, 0.12, 0.1)),
            materials.add(Color::srgb(0.15, 0.3, 0.6)),
        ],
        dark: materials.add(Color::srgb(0.1, 0.1, 0.1)),
    });
}

/// 新的一局：車輛編號從頭算，舊實體全部移除。
fn despawn_all(mut commands: Commands, vehicles: Query<Entity, With<VehicleTag>>) {
    for e in &vehicles {
        commands.entity(e).despawn();
    }
}

/// 子物件的區域座標：-Z 是車頭，X 是右側。
fn spawn_vehicle(
    commands: &mut Commands,
    a: &VehicleAssets,
    id: u64,
    kind: VehicleKind,
    t: Transform,
) {
    let half = kind.half_extents();
    let (len, width) = (2.0 * half.x, 2.0 * half.y);
    let mut root = commands.spawn((VehicleTag(id), t, Visibility::default()));
    let paint = a.paint[(id % 3) as usize].clone();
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
        VehicleKind::Scooter => {
            root.with_children(|p| {
                p.spawn((
                    Mesh3d(a.scooter_body.clone()),
                    MeshMaterial3d(paint.clone()),
                    Transform::from_xyz(0.0, 0.5, 0.0),
                ));
                for z in [-0.65, 0.65] {
                    p.spawn((
                        Mesh3d(a.scooter_wheel.clone()),
                        MeshMaterial3d(a.dark.clone()),
                        Transform::from_xyz(0.0, 0.25, z)
                            .with_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
                    ));
                }
                p.spawn((
                    Mesh3d(a.rider.clone()),
                    MeshMaterial3d(a.dark.clone()),
                    Transform::from_xyz(0.0, 1.05, 0.2),
                ));
                p.spawn((
                    Mesh3d(a.helmet.clone()),
                    MeshMaterial3d(paint.clone()),
                    Transform::from_xyz(0.0, 1.5, 0.15),
                ));
            });
            Vec3::new(0.0, 1.9, 0.0)
        }
        VehicleKind::Bus => {
            root.with_child((
                Mesh3d(a.bus.clone()),
                MeshMaterial3d(paint.clone()),
                Transform::from_xyz(0.0, 1.6, 0.0).with_scale(Vec3::new(
                    width / 2.5,
                    1.0,
                    len / 12.0,
                )),
            ));
            Vec3::new(0.0, 3.4, -0.8 * half.x)
        }
    };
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

fn sync_vehicles(
    mut commands: Commands,
    world: Res<SimWorld>,
    assets: Option<Res<VehicleAssets>>,
    mut vehicles: Query<(Entity, &VehicleTag, &mut Transform, &Children)>,
    mut eyes: Query<&mut Visibility, With<EyeIcon>>,
) {
    let Some(assets) = assets else {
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
        for c in children {
            if let Ok(mut vis) = eyes.get_mut(*c) {
                vis.set_if_neq(if contact {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
        }
    }
    for (i, v) in w.vehicles.iter().enumerate() {
        if !seen.contains(&v.id) {
            spawn_vehicle(&mut commands, &assets, v.id, v.kind, pose(i));
        }
    }
}

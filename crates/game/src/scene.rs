//! 3D 路口：道路、人行道、斑馬線、建築、騎樓、道具、街景裝飾、行人號誌桿與光線。都依 LevelDef 產生。

use crate::camera::{ground_to_world, yaw_to_rotation};
use crate::levels::{LevelScoped, LoadedLevel};
use crate::props::{self, Decor, PropAssets, decor, prop_parts};
use crate::sim_plugin::SimWorld;
use crate::textures::{self, SceneMaterials, Tex, world_uvs};
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use stay_alive_core::geom::{Rect, V2};
use stay_alive_core::level::{LevelDef, PILLAR, SCENE_EXTEND, SIGNAL_POLE, extend_to_outside};
use stay_alive_core::signal::PedLight;

/// 地圖邊緣的建築與人行道往外延伸多遠（公尺），讓路看起來繼續延伸。延伸的部分只是畫面；
/// 騎樓柱子的排法跟著它，所以值放在 core。
const EXTEND: f32 = SCENE_EXTEND;
/// 人行道高度（公尺）。
const CURB: f32 = 0.15;
/// 斑馬線白條紋寬與間距（公尺）。
const STRIPE: f32 = 0.5;
/// 建築模型的格子大小（公尺）。
const BUILDING_CELL: f32 = 7.0;
/// 騎樓天花板高度（公尺）。柱子的位置與大小在 core（LevelDef::arcades、PILLAR），和擋路判定共用。
const ARCADE_HEIGHT: f32 = 3.4;

/// Kenney City Kit (Commercial) 的建築與模型的底面大小（x, z，模型單位）。
/// 第四欄是模型高度（模型單位，取自 .glb 的頂點範圍），頂樓加蓋放在它上面。
const BUILDINGS: [(&str, f32, f32, f32); 6] = [
    ("building-a", 0.884, 0.94, 1.293),
    ("building-b", 0.97, 0.94, 1.293),
    ("building-d", 0.84, 0.9, 1.293),
    ("building-f", 0.84, 1.03, 1.693),
    ("building-g", 0.97, 0.922, 1.693),
    ("building-h", 0.884, 1.008, 1.293),
];

/// 一格建築模型：哪個模型、地面中心、格子大小、縮放與屋頂高度（公尺）。
struct BuildingCell {
    name: &'static str,
    center: V2,
    size: V2,
    scale: Vec3,
    roof: f32,
}

/// blocked（往地圖外延伸後）切成約 BUILDING_CELL 見方的格子，每格放一棟模型。
fn building_cells(lv: &LevelDef) -> Vec<BuildingCell> {
    let mut out = Vec::new();
    let mut k = 0;
    for b in lv.blocked.iter().map(|b| extend_to_outside(b, lv.size)) {
        let d = b.max - b.min;
        let (nx, ny) = (
            (d.x / BUILDING_CELL).ceil().max(1.0),
            (d.y / BUILDING_CELL).ceil().max(1.0),
        );
        let (cw, ch) = (d.x / nx, d.y / ny);
        for i in 0..nx as usize {
            for j in 0..ny as usize {
                let (name, mx, mz, my) = BUILDINGS[(k * 7 + j * 3) % BUILDINGS.len()];
                k += 1;
                let center = V2::new(
                    b.min.x + cw * (i as f32 + 0.5),
                    b.min.y + ch * (j as f32 + 0.5),
                );
                let (sx, sz) = (cw / mx, ch / mz);
                let sy = (sx + sz) / 2.0 * 1.2;
                out.push(BuildingCell {
                    name,
                    center,
                    size: V2::new(cw, ch),
                    scale: Vec3::new(sx, sy, sz),
                    roof: my * sy,
                });
            }
        }
    }
    out
}

/// 每格建築的（地面中心、格子大小、屋頂高度），給頂樓加蓋用。
pub(crate) fn building_roofs(lv: &LevelDef) -> Vec<(V2, V2, f32)> {
    building_cells(lv)
        .into_iter()
        .map(|c| (c.center, c.size, c.roof))
        .collect()
}

/// 白天的天空與環境光。
const DAY_SKY: Color = Color::srgb(0.55, 0.75, 0.95);
const DAY_AMBIENT: f32 = 600.0;
/// 夜間（第 10 關）的天空、環境光與月光（方向光，lux，不投影）。
const NIGHT_SKY: Color = Color::srgb(0.03, 0.04, 0.09);
const NIGHT_AMBIENT: f32 = 15.0;
const MOONLIGHT: f32 = 30.0;
/// 路燈燈桿高度（公尺）與光源亮度（lumen）。光源不投影：網頁版 WebGL2 的燈數預算見夜間關卡設計文件。
const LAMP_HEIGHT: f32 = 6.0;
const LAMP_LUMENS: f32 = 1_500_000.0;
/// 光源離地高度（公尺）：燈頭下方一點。
const LAMP_LIGHT_Y: f32 = LAMP_HEIGHT - 0.3;

/// 路燈光源的照射距離：剛好照到地面上 core 的照亮半徑 radius，畫面亮處和駕駛看得到人的地方一致。
fn lamp_range(radius: f32) -> f32 {
    radius.hypot(LAMP_LIGHT_Y)
}

/// 夜間關卡的一支路燈（燈桿與燈頭）；壞掉的也有，只是燈頭暗、沒有光源。燈桿只是畫面，不擋路。
#[derive(Component)]
pub struct StreetLamp;

/// 路燈的光源（PointLight）：只有沒壞的路燈才有。
#[derive(Component)]
pub struct StreetLampLight;

pub(crate) fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(DAY_SKY))
        .insert_resource(GlobalAmbientLight {
            brightness: DAY_AMBIENT,
            ..default()
        })
        .add_systems(Update, show_ped_signal);
}

/// 雙黃線：線寬與兩線中心距（公尺）。
const MEDIAN_LINE: f32 = 0.15;
const MEDIAN_GAP: f32 = 0.4;

/// 安全島 island 沿長邊兩端之外、到地圖外 EXTEND 的雙黃線（每端兩條）。
fn median_lines(island: &Rect, size: V2) -> Vec<Rect> {
    let d = island.max - island.min;
    let c = island.center();
    let mut out = Vec::new();
    for k in [-0.5, 0.5] {
        let off = k * MEDIAN_GAP;
        let h = MEDIAN_LINE / 2.0;
        if d.y >= d.x {
            let (x0, x1) = (c.x + off - h, c.x + off + h);
            out.push(Rect {
                min: V2::new(x0, -EXTEND),
                max: V2::new(x1, island.min.y),
            });
            out.push(Rect {
                min: V2::new(x0, island.max.y),
                max: V2::new(x1, size.y + EXTEND),
            });
        } else {
            let (y0, y1) = (c.y + off - h, c.y + off + h);
            out.push(Rect {
                min: V2::new(-EXTEND, y0),
                max: V2::new(island.min.x, y1),
            });
            out.push(Rect {
                min: V2::new(island.max.x, y0),
                max: V2::new(size.x + EXTEND, y1),
            });
        }
    }
    out.retain(|r| r.min.x < r.max.x && r.min.y < r.max.y);
    out
}

/// 關卡場景：開始時與換關時（LoadedLevel 改變）依目前關卡產生。舊的實體由開新一局時移除。
pub(crate) fn level_plugin(app: &mut App) {
    props::init(app);
    textures::plugin(app);
    app.add_systems(
        Update,
        (spawn_world, spawn_signals).run_if(resource_changed::<LoadedLevel>),
    );
}

fn srgb_hex(hex: u32) -> Color {
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// 地面矩形 r、高度 y0..y1 的方塊。
fn rect_box(r: &Rect, y0: f32, y1: f32) -> (Cuboid, Transform) {
    let size = r.max - r.min;
    (
        Cuboid::new(size.x, y1 - y0, size.y),
        Transform::from_translation(ground_to_world(r.center(), (y0 + y1) / 2.0)),
    )
}

fn spawn_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    shared: Res<PropAssets>,
    scene_mats: Res<SceneMaterials>,
    world: Res<SimWorld>,
) {
    let lv: &LevelDef = world.0.level();
    let night = lv.night.as_ref();
    // 天空與環境光依關卡設定；換關時兩組都重設，不會從夜間帶回白天。
    commands.insert_resource(ClearColor(if night.is_some() {
        NIGHT_SKY
    } else {
        DAY_SKY
    }));
    commands.insert_resource(GlobalAmbientLight {
        brightness: if night.is_some() {
            NIGHT_AMBIENT
        } else {
            DAY_AMBIENT
        },
        ..default()
    });
    // 亮著的路燈燈頭：自己發光的暖白色。
    let lamp_on = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.9, 0.7),
        emissive: LinearRgba::rgb(12.0, 9.0, 5.0),
        ..default()
    });
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.9,
            ..default()
        })
    };
    // 路面、人行道、牆面與騎樓柱用共用材質：讀到 AI 生成的貼圖後換成貼圖，讀不到時維持純色。
    let road = scene_mats.material(Tex::Asphalt);
    let sidewalk = scene_mats.material(Tex::ArcadeTile);
    let wall = scene_mats.material(Tex::WallTile);
    let pillar = wall.clone();
    let stripe = mat(Color::srgb(0.93, 0.93, 0.93));
    let ceiling = mat(srgb_hex(0xd8d2c4));
    let island = mat(srgb_hex(0x8f8f8f));

    if let Some(night) = night {
        // 夜間：微弱的月光（不投影）加路燈。
        commands.spawn((
            LevelScoped,
            DirectionalLight {
                illuminance: MOONLIGHT,
                color: Color::srgb(0.7, 0.8, 1.0),
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(10.0, 30.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
        ));
        let pole = meshes.add(Cuboid::new(0.15, LAMP_HEIGHT, 0.15));
        let head = meshes.add(Cuboid::new(0.7, 0.15, 0.35));
        let pole_mat = mat(srgb_hex(0x4a4a4a));
        let lamp_off = mat(srgb_hex(0x2a2a2a));
        for l in &night.lights {
            commands
                .spawn((
                    LevelScoped,
                    StreetLamp,
                    Transform::from_translation(ground_to_world(l.pos, 0.0)),
                    Visibility::default(),
                ))
                .with_children(|p| {
                    p.spawn((
                        Mesh3d(pole.clone()),
                        MeshMaterial3d(pole_mat.clone()),
                        Transform::from_xyz(0.0, LAMP_HEIGHT / 2.0, 0.0),
                    ));
                    let head_mat = if l.broken {
                        lamp_off.clone()
                    } else {
                        lamp_on.clone()
                    };
                    p.spawn((
                        Mesh3d(head.clone()),
                        MeshMaterial3d(head_mat),
                        Transform::from_xyz(0.0, LAMP_HEIGHT, 0.0),
                    ));
                    if !l.broken {
                        p.spawn((
                            StreetLampLight,
                            PointLight {
                                color: Color::srgb(1.0, 0.85, 0.65),
                                intensity: LAMP_LUMENS,
                                range: lamp_range(l.radius),
                                shadow_maps_enabled: false,
                                ..default()
                            },
                            Transform::from_xyz(0.0, LAMP_LIGHT_Y, 0.0),
                        ));
                    }
                });
        }
    } else {
        // 晴天：一盞方向光（太陽）加環境光。
        commands.spawn((
            LevelScoped,
            DirectionalLight {
                illuminance: lux::AMBIENT_DAYLIGHT,
                shadow_maps_enabled: true,
                ..default()
            },
            Transform::from_xyz(10.0, 30.0, 10.0).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }

    // 道路：整片柏油，人行道與建築蓋在上面。
    let ground = Rect {
        min: V2::new(-EXTEND, -EXTEND),
        max: lv.size + V2::new(EXTEND, EXTEND),
    };
    let size = ground.max - ground.min;
    let at = ground_to_world(ground.center(), 0.0);
    commands.spawn((
        LevelScoped,
        Mesh3d(meshes.add(world_uvs(
            Plane3d::default().mesh().size(size.x, size.y).into(),
            at,
            Tex::Asphalt.tile(),
        ))),
        MeshMaterial3d(road),
        Transform::from_translation(at),
    ));

    let sidewalks: Vec<Rect> = lv
        .sidewalks
        .iter()
        .map(|s| extend_to_outside(s, lv.size))
        .collect();
    // 中央安全島和人行道一樣高（CURB），畫成灰色平台。
    for (orig, s) in lv.sidewalks.iter().zip(&sidewalks) {
        let (shape, t) = rect_box(s, 0.0, CURB);
        let m = if lv.is_island(orig) {
            island.clone()
        } else {
            sidewalk.clone()
        };
        let mesh = world_uvs(shape.into(), t.translation, Tex::ArcadeTile.tile());
        commands.spawn((LevelScoped, Mesh3d(meshes.add(mesh)), MeshMaterial3d(m), t));
    }

    // 路緣石（高低差）：比人行道高出一點的灰色石條，看得出哪裡沒有斜坡；沒畫到的路緣是斜坡。
    let curb_stone = mat(srgb_hex(0x7d7d78));
    for c in &lv.curbs {
        let (shape, t) = rect_box(c, 0.0, CURB + 0.03);
        commands.spawn((
            LevelScoped,
            CurbStone,
            Mesh3d(meshes.add(shape)),
            MeshMaterial3d(curb_stone.clone()),
            t,
        ));
    }

    // 斜坡：在路緣畫黃色警示帶，標出高低差變化、輪椅上下得去的地方。
    let ramp_band = mat(srgb_hex(0xe8c020));
    for r in &lv.ramps {
        let (shape, t) = rect_box(r, 0.0, CURB + 0.01);
        commands.spawn((
            LevelScoped,
            RampBand,
            Mesh3d(meshes.add(shape)),
            MeshMaterial3d(ramp_band.clone()),
            t,
        ));
    }

    // 安全島外的中央分隔：沿安全島長邊、從島的兩端畫雙黃線到地圖外（延伸 EXTEND），只是畫面。
    let yellow = mat(srgb_hex(0xe8b830));
    for s in lv.sidewalks.iter().filter(|s| lv.is_island(s)) {
        for r in median_lines(s, lv.size) {
            let (shape, t) = rect_box(&r, 0.0, 0.02);
            commands.spawn((
                LevelScoped,
                Mesh3d(meshes.add(shape)),
                MeshMaterial3d(yellow.clone()),
                t,
            ));
        }
    }

    // 斑馬線：沿行人行走方向（長邊）每 1 公尺一條 0.5 公尺寬的白條紋。
    for cw in &lv.crosswalks {
        let d = cw.max - cw.min;
        let along_x = d.x >= d.y;
        let len = if along_x { d.x } else { d.y };
        let mut a = STRIPE / 2.0;
        while a + STRIPE / 2.0 <= len {
            let r = if along_x {
                Rect {
                    min: V2::new(cw.min.x + a - STRIPE / 2.0, cw.min.y),
                    max: V2::new(cw.min.x + a + STRIPE / 2.0, cw.max.y),
                }
            } else {
                Rect {
                    min: V2::new(cw.min.x, cw.min.y + a - STRIPE / 2.0),
                    max: V2::new(cw.max.x, cw.min.y + a + STRIPE / 2.0),
                }
            };
            let (shape, t) = rect_box(&r, 0.0, 0.02);
            commands.spawn((
                LevelScoped,
                Mesh3d(meshes.add(shape)),
                MeshMaterial3d(stripe.clone()),
                t,
            ));
            a += 2.0 * STRIPE;
        }
    }

    // 建築：blocked 範圍先放一個實心方塊（模型之間的縫不會透出後面的車），再鋪 Kenney 模型。
    for b in lv.blocked.iter().map(|b| extend_to_outside(b, lv.size)) {
        let (shape, t) = rect_box(&b.expand(-0.3), 0.0, 9.0);
        commands.spawn((
            LevelScoped,
            Mesh3d(meshes.add(world_uvs(shape.into(), t.translation, Tex::WallTile.tile()))),
            MeshMaterial3d(wall.clone()),
            t,
        ));
    }
    for cell in building_cells(lv) {
        commands.spawn((
            LevelScoped,
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(format!(
                "models/kenney/city-kit-commercial/{}.glb",
                cell.name
            )))),
            Transform::from_translation(ground_to_world(cell.center, 0.0)).with_scale(cell.scale),
        ));
    }

    // 道具（違停機車、攤販、紙箱堆）與台灣街景裝飾：共用網格與材質的自製模型，只是畫面。
    for (k, prop) in lv.props.iter().enumerate() {
        for part in prop_parts(prop, k as u32) {
            commands.spawn((LevelScoped, Decor, shared.bundle(&part)));
        }
    }
    for part in decor(lv, &building_roofs(lv)) {
        commands.spawn((LevelScoped, Decor, shared.bundle(&part)));
    }

    // 騎樓：建築臨人行道的一側，柱子在路緣那一側，斑馬線前後不放柱子。
    let column = meshes.add(world_uvs(
        Cuboid::new(PILLAR, ARCADE_HEIGHT, PILLAR).into(),
        Vec3::ZERO,
        Tex::WallTile.tile(),
    ));
    for (strip, pillars) in lv.arcades() {
        let (shape, t) = rect_box(&strip, ARCADE_HEIGHT, ARCADE_HEIGHT + 0.3);
        commands.spawn((
            LevelScoped,
            Mesh3d(meshes.add(shape)),
            MeshMaterial3d(ceiling.clone()),
            t,
        ));
        for p in pillars {
            commands.spawn((
                LevelScoped,
                Mesh3d(column.clone()),
                MeshMaterial3d(pillar.clone()),
                Transform::from_translation(ground_to_world(p, ARCADE_HEIGHT / 2.0)),
            ));
        }
    }
}

/// 行人號誌桿的根實體；沒有行人號誌的關卡不會有。
#[derive(Component)]
pub struct PedSignalPost;

/// 一段路緣石：關卡的高低差（curbs），輪椅上下不了；沒有路緣石的路緣是斜坡。
#[derive(Component)]
pub struct CurbStone;

/// 一個斜坡的黃色警示帶（關卡的 ramps），只是畫面。
#[derive(Component)]
pub struct RampBand;

/// 行人號誌的紅燈或綠燈燈箱。
#[derive(Component)]
struct Lamp {
    green: bool,
}

/// 倒數秒數的七段顯示器：第幾位數（0 十位、1 個位）、哪一段（0..7 = a..g）。
#[derive(Component)]
struct Segment {
    digit: u8,
    seg: u8,
}

#[derive(Resource)]
struct LampMaterials {
    red_on: Handle<StandardMaterial>,
    green_on: Handle<StandardMaterial>,
    off: Handle<StandardMaterial>,
}

/// 每個數字亮哪幾段，位元 0..7 對應 a..g。
const DIGIT_SEGMENTS: [u8; 10] = [
    0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
    0b1111111, 0b1101111,
];

fn glow(materials: &mut Assets<StandardMaterial>, c: LinearRgba) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::from(c),
        // 太亮會被色調映射壓成白色，看不出紅綠。
        emissive: c * 2.0,
        ..default()
    })
}

/// 依 signal_posts 放行人號誌桿。
fn spawn_signals(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    world: Res<SimWorld>,
) {
    let mats = LampMaterials {
        red_on: glow(&mut materials, LinearRgba::rgb(1.0, 0.08, 0.05)),
        green_on: glow(&mut materials, LinearRgba::rgb(0.1, 1.0, 0.3)),
        off: materials.add(Color::srgb(0.08, 0.08, 0.08)),
    };
    let digit_on = glow(&mut materials, LinearRgba::rgb(1.0, 0.55, 0.05));
    let metal = materials.add(Color::srgb(0.25, 0.27, 0.28));
    let pole = meshes.add(Cylinder::new(SIGNAL_POLE / 2.0, 3.2));
    let housing = meshes.add(Cuboid::new(0.45, 1.0, 0.3));
    let counter = meshes.add(Cuboid::new(0.5, 0.4, 0.25));
    let lamp = meshes.add(Cuboid::new(0.32, 0.32, 0.02));
    let seg_h = meshes.add(Cuboid::new(0.11, 0.03, 0.01));
    let seg_v = meshes.add(Cuboid::new(0.03, 0.11, 0.01));

    for (pos, facing) in world.0.level().signal_posts() {
        // 子物件的區域座標：-Z 是燈面朝向，面對燈面的人看到的右手邊是 -X。
        commands
            .spawn((
                LevelScoped,
                PedSignalPost,
                Transform::from_translation(ground_to_world(pos, CURB))
                    .with_rotation(yaw_to_rotation(facing)),
                Visibility::default(),
            ))
            .with_children(|p| {
                p.spawn((
                    Mesh3d(pole.clone()),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(0.0, 1.6, 0.0),
                ));
                p.spawn((
                    Mesh3d(housing.clone()),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(0.0, 2.75, 0.0),
                ));
                p.spawn((
                    Lamp { green: false },
                    Mesh3d(lamp.clone()),
                    MeshMaterial3d(mats.off.clone()),
                    Transform::from_xyz(0.0, 3.0, -0.16),
                ));
                p.spawn((
                    Lamp { green: true },
                    Mesh3d(lamp.clone()),
                    MeshMaterial3d(mats.off.clone()),
                    Transform::from_xyz(0.0, 2.52, -0.16),
                ));
                p.spawn((
                    Mesh3d(counter.clone()),
                    MeshMaterial3d(metal.clone()),
                    Transform::from_xyz(0.0, 2.0, 0.0),
                ));
                // 七段顯示器，座標以看的人為準（右為正），x 要取負。
                let segs: [(f32, f32, bool); 7] = [
                    (0.0, 0.13, true),
                    (0.065, 0.065, false),
                    (0.065, -0.065, false),
                    (0.0, -0.13, true),
                    (-0.065, -0.065, false),
                    (-0.065, 0.065, false),
                    (0.0, 0.0, true),
                ];
                for digit in 0..2u8 {
                    let cx = if digit == 0 { -0.1 } else { 0.1 };
                    for (seg, &(x, y, horizontal)) in segs.iter().enumerate() {
                        p.spawn((
                            Segment {
                                digit,
                                seg: seg as u8,
                            },
                            Mesh3d(if horizontal {
                                seg_h.clone()
                            } else {
                                seg_v.clone()
                            }),
                            MeshMaterial3d(digit_on.clone()),
                            Transform::from_xyz(-(cx + x), 2.0 + y, -0.13),
                            Visibility::Hidden,
                        ));
                    }
                }
            });
    }
    commands.insert_resource(mats);
}

/// 依模擬時間點亮紅燈或綠燈（閃綠每秒閃兩次），倒數顯示綠燈剩幾秒。
fn show_ped_signal(
    world: Res<SimWorld>,
    mats: Option<Res<LampMaterials>>,
    mut lamps: Query<(&Lamp, &mut MeshMaterial3d<StandardMaterial>)>,
    mut segments: Query<(&Segment, &mut Visibility)>,
) {
    let Some(mats) = mats else {
        return;
    };
    let w = &world.0;
    let light = w.ped_light();
    let blink_on = (w.time * 2.0).fract() < 0.5;
    for (lamp, mut m) in &mut lamps {
        let on = match light {
            PedLight::Green => lamp.green,
            PedLight::Flashing => lamp.green && blink_on,
            PedLight::Red => !lamp.green,
            PedLight::Off => false,
        };
        let want = match (on, lamp.green) {
            (false, _) => &mats.off,
            (true, true) => &mats.green_on,
            (true, false) => &mats.red_on,
        };
        if m.0 != *want {
            m.0 = want.clone();
        }
    }
    let shown = w.ped_remaining().map(|r| (r.ceil() as u32).min(99));
    for (s, mut vis) in &mut segments {
        let lit = shown.is_some_and(|n| {
            let (tens, ones) = (n / 10, n % 10);
            let value = if s.digit == 0 { tens } else { ones };
            let blank = s.digit == 0 && tens == 0;
            !blank && DIGIT_SEGMENTS[value as usize] & (1 << s.seg) != 0
        });
        vis.set_if_neq(if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stay_alive_core::level::{
        LEVEL1_RON, LEVEL4_RON, LEVEL5_RON, level_count, load_level, load_level_at,
    };
    use std::f32::consts::PI;

    /// 柱子中心 p 的地面範圍（邊長 PILLAR 的正方形，和畫面上的柱子一樣大）。
    fn pillar_rect(p: V2) -> Rect {
        let h = V2::new(PILLAR / 2.0, PILLAR / 2.0);
        Rect {
            min: p - h,
            max: p + h,
        }
    }

    #[test]
    fn props_do_not_overlap_arcade_pillars() {
        for i in 0..level_count() {
            let lv = load_level_at(i).unwrap();
            let pillars: Vec<Rect> = lv
                .arcades()
                .into_iter()
                .flat_map(|(_, ps)| ps)
                .map(pillar_rect)
                .collect();
            for p in &lv.props {
                let r = &p.rect;
                for q in &pillars {
                    let overlap = r.min.x < q.max.x
                        && q.min.x < r.max.x
                        && r.min.y < q.max.y
                        && q.min.y < r.max.y;
                    assert!(
                        !overlap,
                        "{}：道具 {:?} {:?} 和騎樓柱 {:?} 重疊",
                        lv.id, p.kind, r, q
                    );
                }
            }
        }
    }

    #[test]
    fn default_posts_at_both_ends_of_each_crosswalk() {
        let lv = load_level(LEVEL1_RON).unwrap();
        let posts = lv.signal_posts();
        assert_eq!(posts.len(), 2 * lv.crosswalks.len());
        assert_eq!(posts[0].1, 0.0, "西端的燈面朝東");
        assert_eq!(posts[1].1, PI, "東端的燈面朝西");
        assert!(load_level(LEVEL5_RON).unwrap().signal_posts().is_empty());
    }

    #[test]
    fn level4_median_lines_outside_island() {
        let lv = load_level(LEVEL4_RON).unwrap();
        let isl = *lv.sidewalks.iter().find(|s| lv.is_island(s)).unwrap();
        let lines = median_lines(&isl, lv.size);
        assert_eq!(lines.len(), 4, "島的南北兩端各兩條");
        for r in &lines {
            assert!(
                r.max.y <= isl.min.y || r.min.y >= isl.max.y,
                "{r:?} 畫到島上"
            );
            assert!(
                r.min.x > isl.min.x && r.max.x < isl.max.x,
                "{r:?} 不在島的寬度內"
            );
        }
    }

    #[test]
    fn level4_posts_face_across_nearest_crosswalk() {
        let lv = load_level(LEVEL4_RON).unwrap();
        let posts = lv.signal_posts();
        let facings: Vec<f32> = posts.iter().map(|p| p.1).collect();
        assert_eq!(posts.len(), lv.ped_signal_posts.len());
        // 西側人行道朝東；安全島西端朝西、東端朝東；東側人行道朝西。
        assert_eq!(facings, vec![0.0, PI, 0.0, PI]);
    }
}

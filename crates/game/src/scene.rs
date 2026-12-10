//! 3D 路口：道路、人行道、斑馬線、建築、騎樓、行人號誌桿與光線。都依 LevelDef 產生。

use crate::camera::{ground_to_world, yaw_to_rotation};
use crate::levels::{LevelScoped, LoadedLevel};
use crate::sim_plugin::SimWorld;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use stay_alive_core::geom::{Rect, V2};
use stay_alive_core::level::{LevelDef, PropKind};
use stay_alive_core::signal::PedLight;

/// 地圖邊緣的建築與人行道往外延伸多遠（公尺），讓路看起來繼續延伸。只是畫面，不進模擬。
const EXTEND: f32 = 30.0;
/// 人行道高度（公尺）。
const CURB: f32 = 0.15;
/// 斑馬線白條紋寬與間距（公尺）。
const STRIPE: f32 = 0.5;
/// 建築模型的格子大小（公尺）。
const BUILDING_CELL: f32 = 7.0;
/// 騎樓：天花板高度、最深幾公尺、柱距、柱子邊長（公尺）。
const ARCADE_HEIGHT: f32 = 3.4;
const ARCADE_DEPTH: f32 = 3.0;
const PILLAR_SPACING: f32 = 4.0;
const PILLAR: f32 = 0.4;

/// Kenney City Kit (Commercial) 的建築與模型的底面大小（x, z，模型單位）。
const BUILDINGS: [(&str, f32, f32); 6] = [
    ("building-a", 0.884, 0.94),
    ("building-b", 0.97, 0.94),
    ("building-d", 0.84, 0.9),
    ("building-f", 0.84, 1.03),
    ("building-g", 0.97, 0.922),
    ("building-h", 0.884, 1.008),
];

pub(crate) fn plugin(app: &mut App) {
    app.insert_resource(ClearColor(Color::srgb(0.55, 0.75, 0.95)))
        .insert_resource(GlobalAmbientLight {
            brightness: 600.0,
            ..default()
        })
        .add_systems(Update, show_ped_signal);
}

/// 關卡場景：開始時與換關時（LoadedLevel 改變）依目前關卡產生。舊的實體由開新一局時移除。
pub(crate) fn level_plugin(app: &mut App) {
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

/// 碰到地圖邊緣的矩形往外延伸 EXTEND。
fn extend_to_outside(r: &Rect, size: V2) -> Rect {
    let mut e = *r;
    if r.min.x <= 0.0 {
        e.min.x -= EXTEND;
    }
    if r.min.y <= 0.0 {
        e.min.y -= EXTEND;
    }
    if r.max.x >= size.x {
        e.max.x += EXTEND;
    }
    if r.max.y >= size.y {
        e.max.y += EXTEND;
    }
    e
}

/// 建築 b 緊鄰人行道 s 的那一段騎樓：(騎樓範圍, 柱子那一側往騎樓外的方向)。
fn arcade_strip(b: &Rect, s: &Rect) -> Option<(Rect, V2)> {
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a0.max(b0), a1.min(b1));
    let (x0, x1) = overlap(b.min.x, b.max.x, s.min.x, s.max.x);
    let (y0, y1) = overlap(b.min.y, b.max.y, s.min.y, s.max.y);
    let depth = |w: f32| w.min(ARCADE_DEPTH);
    let r = |min: V2, max: V2| Rect { min, max };
    if s.min.x == b.max.x && y1 > y0 {
        let d = depth(s.max.x - s.min.x);
        Some((
            r(V2::new(b.max.x, y0), V2::new(b.max.x + d, y1)),
            V2::new(1.0, 0.0),
        ))
    } else if s.max.x == b.min.x && y1 > y0 {
        let d = depth(s.max.x - s.min.x);
        Some((
            r(V2::new(b.min.x - d, y0), V2::new(b.min.x, y1)),
            V2::new(-1.0, 0.0),
        ))
    } else if s.min.y == b.max.y && x1 > x0 {
        let d = depth(s.max.y - s.min.y);
        Some((
            r(V2::new(x0, b.max.y), V2::new(x1, b.max.y + d)),
            V2::new(0.0, 1.0),
        ))
    } else if s.max.y == b.min.y && x1 > x0 {
        let d = depth(s.max.y - s.min.y);
        Some((
            r(V2::new(x0, b.min.y - d), V2::new(x1, b.min.y)),
            V2::new(0.0, -1.0),
        ))
    } else {
        None
    }
}

fn spawn_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    assets: Res<AssetServer>,
    world: Res<SimWorld>,
) {
    let lv: &LevelDef = world.0.level();
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.9,
            ..default()
        })
    };
    let road = mat(srgb_hex(0x3a3a3a));
    let sidewalk = mat(srgb_hex(0xb8a68a));
    let stripe = mat(Color::srgb(0.93, 0.93, 0.93));
    let wall = mat(srgb_hex(0x8c8478));
    let ceiling = mat(srgb_hex(0xd8d2c4));
    let pillar = mat(srgb_hex(0xa89c8a));
    let island = mat(srgb_hex(0x8f8f8f));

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

    // 道路：整片柏油，人行道與建築蓋在上面。
    let ground = Rect {
        min: V2::new(-EXTEND, -EXTEND),
        max: lv.size + V2::new(EXTEND, EXTEND),
    };
    let size = ground.max - ground.min;
    commands.spawn((
        LevelScoped,
        Mesh3d(meshes.add(Plane3d::default().mesh().size(size.x, size.y))),
        MeshMaterial3d(road),
        Transform::from_translation(ground_to_world(ground.center(), 0.0)),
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
        commands.spawn((LevelScoped, Mesh3d(meshes.add(shape)), MeshMaterial3d(m), t));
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
    let blocked: Vec<Rect> = lv
        .blocked
        .iter()
        .map(|b| extend_to_outside(b, lv.size))
        .collect();
    let mut k = 0;
    for b in &blocked {
        let (shape, t) = rect_box(&b.expand(-0.3), 0.0, 9.0);
        commands.spawn((
            LevelScoped,
            Mesh3d(meshes.add(shape)),
            MeshMaterial3d(wall.clone()),
            t,
        ));
        let d = b.max - b.min;
        let (nx, ny) = (
            (d.x / BUILDING_CELL).ceil().max(1.0),
            (d.y / BUILDING_CELL).ceil().max(1.0),
        );
        let (cw, ch) = (d.x / nx, d.y / ny);
        for i in 0..nx as usize {
            for j in 0..ny as usize {
                let (name, mx, mz) = BUILDINGS[(k * 7 + j * 3) % BUILDINGS.len()];
                k += 1;
                let center = V2::new(
                    b.min.x + cw * (i as f32 + 0.5),
                    b.min.y + ch * (j as f32 + 0.5),
                );
                let (sx, sz) = (cw / mx, ch / mz);
                let sy = (sx + sz) / 2.0 * 1.2;
                commands.spawn((
                    LevelScoped,
                    WorldAssetRoot(
                        assets.load(
                            GltfAssetLabel::Scene(0).from_asset(format!(
                                "models/kenney/city-kit-commercial/{name}.glb"
                            )),
                        ),
                    ),
                    Transform::from_translation(ground_to_world(center, 0.0))
                        .with_scale(Vec3::new(sx, sy, sz)),
                ));
            }
        }
    }

    // 道具：程式產生的方塊，不新增模型檔。
    let mut prop_box = |commands: &mut Commands, r: &Rect, y0: f32, y1: f32, color: u32| {
        let (shape, t) = rect_box(r, y0, y1);
        commands.spawn((
            LevelScoped,
            Mesh3d(meshes.add(shape)),
            MeshMaterial3d(mat(srgb_hex(color))),
            t,
        ));
    };
    for p in &lv.props {
        let r = &p.rect;
        match p.kind {
            PropKind::ParkedScooter => {
                prop_box(&mut commands, r, 0.0, 1.1, 0x3c3f44);
                // 座墊：車身上面偏中間的一塊色塊。
                let c = r.center();
                let half = (r.max - r.min) * 0.3;
                let seat = Rect {
                    min: c - half,
                    max: c + half,
                };
                prop_box(&mut commands, &seat, 1.1, 1.25, 0x7a2e2e);
            }
            PropKind::Stall => {
                // 0–2.2 m 整個範圍都實心，和判定的擋視線一致：
                // 桌面（0–0.9 m）、堆滿貨品的貨架（0.9–2.0 m）、彩色棚子（2.0–2.2 m）。
                prop_box(&mut commands, r, 0.0, 0.9, 0x8a6a3a);
                prop_box(&mut commands, r, 0.9, 2.0, 0xc9a24a);
                prop_box(&mut commands, r, 2.0, 2.2, 0xd8433a);
            }
            PropKind::Clutter => prop_box(&mut commands, r, 0.0, 0.6, 0xb08a54),
        }
    }

    // 騎樓：建築臨人行道的一側，柱子在路緣那一側，斑馬線前後不放柱子。
    let column = meshes.add(Cuboid::new(PILLAR, ARCADE_HEIGHT, PILLAR));
    for (strip, pillars) in arcades(lv) {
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

/// 關卡的每一段騎樓：(騎樓範圍, 柱子中心)。建築與人行道和畫面一樣先往地圖外延伸 EXTEND，
/// 柱子排在騎樓外緣，沿騎樓長邊從延伸後的起點算起每 PILLAR_SPACING 一根，斑馬線前後不放。
fn arcades(lv: &LevelDef) -> Vec<(Rect, Vec<V2>)> {
    let blocked: Vec<Rect> = lv
        .blocked
        .iter()
        .map(|b| extend_to_outside(b, lv.size))
        .collect();
    let sidewalks: Vec<Rect> = lv
        .sidewalks
        .iter()
        .map(|s| extend_to_outside(s, lv.size))
        .collect();
    let mut out = Vec::new();
    for b in &blocked {
        for s in &sidewalks {
            let Some((strip, dir)) = arcade_strip(b, s) else {
                continue;
            };
            let along_x = dir.y != 0.0;
            let (lo, hi) = if along_x {
                (strip.min.x, strip.max.x)
            } else {
                (strip.min.y, strip.max.y)
            };
            let edge = if dir.x > 0.0 {
                strip.max.x - PILLAR
            } else if dir.x < 0.0 {
                strip.min.x + PILLAR
            } else if dir.y > 0.0 {
                strip.max.y - PILLAR
            } else {
                strip.min.y + PILLAR
            };
            let mut pillars = Vec::new();
            let mut a = lo + PILLAR_SPACING / 2.0;
            while a < hi {
                let p = if along_x {
                    V2::new(a, edge)
                } else {
                    V2::new(edge, a)
                };
                if !lv.crosswalks.iter().any(|cw| cw.expand(1.0).contains(p)) {
                    pillars.push(p);
                }
                a += PILLAR_SPACING;
            }
            out.push((strip, pillars));
        }
    }
    out
}

/// 行人號誌桿的根實體；沒有行人號誌的關卡不會有。
#[derive(Component)]
pub struct PedSignalPost;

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

/// 斑馬線 cw 上從 pos 那一端望向另一端的朝向（弧度）。
fn facing_across(cw: &Rect, pos: V2) -> f32 {
    let d = cw.max - cw.min;
    let c = cw.center();
    if d.x >= d.y {
        if pos.x < c.x {
            0.0
        } else {
            std::f32::consts::PI
        }
    } else if pos.y < c.y {
        std::f32::consts::FRAC_PI_2
    } else {
        -std::f32::consts::FRAC_PI_2
    }
}

/// 點 p 到矩形 r 的距離（在裡面為 0）。
fn dist_to_rect(p: V2, r: &Rect) -> f32 {
    let nearest = V2::new(p.x.clamp(r.min.x, r.max.x), p.y.clamp(r.min.y, r.max.y));
    (p - nearest).len()
}

/// 行人號誌桿的 (位置, 燈面朝向)：燈面朝向斑馬線另一端，給對面的行人看。
/// 關卡有給 ped_signal_posts 就照它放，朝向最近那條斑馬線的另一端；
/// 沒給就在每條斑馬線兩端的人行道上各放一支。沒有行人號誌的路口不放。
fn signal_posts(lv: &LevelDef) -> Vec<(V2, f32)> {
    if !lv.signal.ped_signal {
        return Vec::new();
    }
    if !lv.ped_signal_posts.is_empty() {
        return lv
            .ped_signal_posts
            .iter()
            .filter_map(|&p| {
                let cw = lv
                    .crosswalks
                    .iter()
                    .min_by(|a, b| dist_to_rect(p, a).total_cmp(&dist_to_rect(p, b)))?;
                Some((p, facing_across(cw, p)))
            })
            .collect();
    }
    lv.crosswalks
        .iter()
        .flat_map(|cw| {
            let d = cw.max - cw.min;
            let ends = if d.x >= d.y {
                [
                    V2::new(cw.min.x - 0.6, cw.min.y - 0.4),
                    V2::new(cw.max.x + 0.6, cw.max.y + 0.4),
                ]
            } else {
                [
                    V2::new(cw.max.x + 0.4, cw.min.y - 0.6),
                    V2::new(cw.min.x - 0.4, cw.max.y + 0.6),
                ]
            };
            ends.map(|p| (p, facing_across(cw, p)))
        })
        .collect()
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
    let pole = meshes.add(Cylinder::new(0.06, 3.2));
    let housing = meshes.add(Cuboid::new(0.45, 1.0, 0.3));
    let counter = meshes.add(Cuboid::new(0.5, 0.4, 0.25));
    let lamp = meshes.add(Cuboid::new(0.32, 0.32, 0.02));
    let seg_h = meshes.add(Cuboid::new(0.11, 0.03, 0.01));
    let seg_v = meshes.add(Cuboid::new(0.03, 0.11, 0.01));

    for (pos, facing) in signal_posts(world.0.level()) {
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
            let pillars: Vec<Rect> = arcades(&lv)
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
        let posts = signal_posts(&lv);
        assert_eq!(posts.len(), 2 * lv.crosswalks.len());
        assert_eq!(posts[0].1, 0.0, "西端的燈面朝東");
        assert_eq!(posts[1].1, PI, "東端的燈面朝西");
        assert!(signal_posts(&load_level(LEVEL5_RON).unwrap()).is_empty());
    }

    #[test]
    fn level4_posts_face_across_nearest_crosswalk() {
        let lv = load_level(LEVEL4_RON).unwrap();
        let posts = signal_posts(&lv);
        let facings: Vec<f32> = posts.iter().map(|p| p.1).collect();
        assert_eq!(posts.len(), lv.ped_signal_posts.len());
        // 西側人行道朝東；安全島西端朝西、東端朝東；東側人行道朝西。
        assert_eq!(facings, vec![0.0, PI, 0.0, PI]);
    }
}

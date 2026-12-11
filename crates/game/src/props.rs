//! 自製模型：機車、公車、攤販、紙箱堆與台灣街景裝飾，全部由 Bevy 基本形狀組成（不加外部模型）。
//!
//! 網頁版效能：每個零件都是四個共用單位網格（方塊、圓柱、球、鐵窗）之一，大小靠 Transform 縮放；
//! 材質也只有 [Mat] 列出的那一組，每種一個 handle。模型與裝飾先算成純資料（[Part] 清單），
//! 測試直接檢查外框，畫面再依清單產生實體。
//!
//! 裝飾（[decor]）只是畫面：不進 core 的 walk_blocked／sight_blocked，也不擋車。地圖內齊腰到頭頂
//! 高度的裝飾只能放在本來就走不過去的地方；斑馬線與終點上只有頭頂以上的東西（電線，以及二樓以上的窗、鐵窗、冷氣、招牌）。

use crate::camera::{ground_to_world, yaw_to_rotation};
use bevy::prelude::*;
use stay_alive_core::geom::{Rect, V2};
use stay_alive_core::level::{LevelDef, Prop, PropKind, VehicleKind, extend_to_outside};
use std::f32::consts::{FRAC_PI_2, PI};

/// 街景裝飾與道具模型的零件實體（每關一次產生，數量有上限測試）。
#[derive(Component)]
pub struct Decor;

/// 共用的單位網格。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prim {
    /// 邊長 1 的方塊。
    Cube,
    /// 直徑 1、高 1 的圓柱（軸沿 Y）。
    Cylinder,
    /// 直徑 1 的球。
    Ball,
    /// 1×1 的鐵窗（外框加直條，厚 1，沿 Z）。
    Grille,
}

impl Prim {
    /// 單位網格的種類數。
    pub const COUNT: usize = 4;
    const ALL: [Prim; 4] = [Prim::Cube, Prim::Cylinder, Prim::Ball, Prim::Grille];
}

/// 共用材質。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mat {
    Paint0,
    Paint1,
    Paint2,
    Paint3,
    Paint4,
    Tire,
    Seat,
    Metal,
    DarkMetal,
    Glass,
    Headlight,
    Taillight,
    Shirt0,
    Shirt1,
    Shirt2,
    Pants,
    Visor,
    RouteSign,
    RouteDigit,
    BusStripe,
    Wood,
    Goods,
    AwningRed,
    AwningWhite,
    Cardboard,
    CardboardDark,
    Grille,
    AcUnit,
    AcFan,
    Tin,
    TinRoof,
    WaterTank,
    Sign0,
    Sign1,
    Sign2,
    Sign3,
    SignPanel,
    RedLine,
    YellowLine,
    WhiteLine,
    Pole,
    Wire,
    Transformer,
}

impl Mat {
    pub const ALL: [Mat; 43] = [
        Mat::Paint0,
        Mat::Paint1,
        Mat::Paint2,
        Mat::Paint3,
        Mat::Paint4,
        Mat::Tire,
        Mat::Seat,
        Mat::Metal,
        Mat::DarkMetal,
        Mat::Glass,
        Mat::Headlight,
        Mat::Taillight,
        Mat::Shirt0,
        Mat::Shirt1,
        Mat::Shirt2,
        Mat::Pants,
        Mat::Visor,
        Mat::RouteSign,
        Mat::RouteDigit,
        Mat::BusStripe,
        Mat::Wood,
        Mat::Goods,
        Mat::AwningRed,
        Mat::AwningWhite,
        Mat::Cardboard,
        Mat::CardboardDark,
        Mat::Grille,
        Mat::AcUnit,
        Mat::AcFan,
        Mat::Tin,
        Mat::TinRoof,
        Mat::WaterTank,
        Mat::Sign0,
        Mat::Sign1,
        Mat::Sign2,
        Mat::Sign3,
        Mat::SignPanel,
        Mat::RedLine,
        Mat::YellowLine,
        Mat::WhiteLine,
        Mat::Pole,
        Mat::Wire,
        Mat::Transformer,
    ];

    /// 第 i 種車漆（循環）。
    pub fn paint(i: u64) -> Mat {
        [
            Mat::Paint0,
            Mat::Paint1,
            Mat::Paint2,
            Mat::Paint3,
            Mat::Paint4,
        ][(i % 5) as usize]
    }
}

/// 一個零件：用哪個單位網格、哪個材質，Transform 的縮放就是零件大小。
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub prim: Prim,
    pub mat: Mat,
    pub t: Transform,
}

impl Part {
    /// 中心 c、大小 size 的方塊。
    pub fn cube(mat: Mat, c: Vec3, size: Vec3) -> Part {
        Part {
            prim: Prim::Cube,
            mat,
            t: Transform::from_translation(c).with_scale(size),
        }
    }

    /// 外框（Transform 所在座標系），保守地把每個單位網格當成邊長 1 的方塊。
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { -0.5 } else { 0.5 },
                if i & 2 == 0 { -0.5 } else { 0.5 },
                if i & 4 == 0 { -0.5 } else { 0.5 },
            );
            let p = self.t.transform_point(corner);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        (lo, hi)
    }
}

/// 整組零件的外框。
pub fn bounds(parts: &[Part]) -> (Vec3, Vec3) {
    parts.iter().map(Part::bounds).fold(
        (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
        |(lo, hi), (a, b)| (lo.min(a), hi.max(b)),
    )
}

/// 共用的網格與材質 handle：整個遊戲只建一次。
#[derive(Resource)]
pub struct PropAssets {
    meshes: Vec<Handle<Mesh>>,
    mats: Vec<Handle<StandardMaterial>>,
}

impl FromWorld for PropAssets {
    fn from_world(world: &mut World) -> Self {
        let meshes = {
            let mut assets = world.resource_mut::<Assets<Mesh>>();
            Prim::ALL
                .iter()
                .map(|p| {
                    assets.add(match p {
                        Prim::Cube => Mesh::from(Cuboid::new(1.0, 1.0, 1.0)),
                        Prim::Cylinder => Mesh::from(Cylinder::new(0.5, 1.0)),
                        Prim::Ball => Mesh::from(Sphere::new(0.5)),
                        Prim::Grille => grille_mesh(),
                    })
                })
                .collect()
        };
        let mut assets = world.resource_mut::<Assets<StandardMaterial>>();
        let mats = Mat::ALL.iter().map(|m| assets.add(m.material())).collect();
        PropAssets { meshes, mats }
    }
}

/// 鐵窗：1×1 外框加五根直條與一根橫條，合成一個網格（一扇鐵窗一個實體）。
fn grille_mesh() -> Mesh {
    let bar = |c: Vec3, s: Vec3| {
        Mesh::from(Cuboid::new(s.x, s.y, s.z)).transformed_by(Transform::from_translation(c))
    };
    let mut m = bar(Vec3::new(0.0, 0.47, 0.0), Vec3::new(1.0, 0.06, 1.0));
    let mut add = |c: Vec3, s: Vec3| {
        m.merge(&bar(c, s)).expect("方塊網格的屬性相同，一定能合併");
    };
    add(Vec3::new(0.0, -0.47, 0.0), Vec3::new(1.0, 0.06, 1.0));
    add(Vec3::new(-0.47, 0.0, 0.0), Vec3::new(0.06, 1.0, 1.0));
    add(Vec3::new(0.47, 0.0, 0.0), Vec3::new(0.06, 1.0, 1.0));
    for i in 1..6 {
        let x = -0.5 + i as f32 / 6.0;
        add(Vec3::new(x, 0.0, 0.3), Vec3::new(0.025, 1.0, 0.1));
    }
    add(Vec3::new(0.0, 0.0, 0.3), Vec3::new(1.0, 0.025, 0.1));
    m
}

impl Mat {
    fn material(self) -> StandardMaterial {
        let (hex, glow) = match self {
            Mat::Paint0 => (0xd9d9d1, false),
            Mat::Paint1 => (0xb31f1a, false),
            Mat::Paint2 => (0x264d99, false),
            Mat::Paint3 => (0x2f7d4a, false),
            Mat::Paint4 => (0xe0b020, false),
            Mat::Tire => (0x1a1a1a, false),
            Mat::Seat => (0x2a211c, false),
            Mat::Metal => (0x8a8f94, false),
            Mat::DarkMetal => (0x3a3d40, false),
            Mat::Glass => (0x22303f, false),
            Mat::Headlight => (0xfff2c0, true),
            Mat::Taillight => (0xc01818, true),
            Mat::Shirt0 => (0x4a6fa5, false),
            Mat::Shirt1 => (0x6b6b6b, false),
            Mat::Shirt2 => (0x9b3b3b, false),
            Mat::Pants => (0x2b2f3a, false),
            Mat::Visor => (0x101418, false),
            Mat::RouteSign => (0xffa020, true),
            Mat::RouteDigit => (0x201000, false),
            Mat::BusStripe => (0xf0f0f0, false),
            Mat::Wood => (0x8a6a3a, false),
            Mat::Goods => (0xc9a24a, false),
            Mat::AwningRed => (0xd8433a, false),
            Mat::AwningWhite => (0xf2efe6, false),
            Mat::Cardboard => (0xb08a54, false),
            Mat::CardboardDark => (0x94703f, false),
            Mat::Grille => (0x2e3133, false),
            Mat::AcUnit => (0xe6e3da, false),
            Mat::AcFan => (0x55585a, false),
            Mat::Tin => (0x5a7d9a, false),
            Mat::TinRoof => (0x8a9aa6, false),
            Mat::WaterTank => (0xb5b9bd, false),
            Mat::Sign0 => (0xc8302a, false),
            Mat::Sign1 => (0xe8c020, false),
            Mat::Sign2 => (0x2a62b8, false),
            Mat::Sign3 => (0x2f9a58, false),
            Mat::SignPanel => (0xf4f1e8, false),
            Mat::RedLine => (0xc0281f, false),
            Mat::YellowLine => (0xe8b830, false),
            Mat::WhiteLine => (0xededed, false),
            Mat::Pole => (0x9c9a94, false),
            Mat::Wire => (0x111111, false),
            Mat::Transformer => (0x6e7378, false),
        };
        let c = Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
        StandardMaterial {
            base_color: c,
            // 車燈與路線牌自己發光；太亮會被色調映射壓成白色。
            emissive: if glow {
                LinearRgba::from(c) * 2.0
            } else {
                LinearRgba::BLACK
            },
            perceptual_roughness: 0.85,
            ..default()
        }
    }
}

impl PropAssets {
    pub fn mesh(&self, p: Prim) -> Handle<Mesh> {
        self.meshes[Prim::ALL.iter().position(|q| *q == p).unwrap_or(0)].clone()
    }

    pub fn mat(&self, m: Mat) -> Handle<StandardMaterial> {
        self.mats[Mat::ALL.iter().position(|q| *q == m).unwrap_or(0)].clone()
    }

    /// 零件的網格、材質與位置。
    pub fn bundle(&self, p: &Part) -> (Mesh3d, MeshMaterial3d<StandardMaterial>, Transform) {
        (
            Mesh3d(self.mesh(p.prim)),
            MeshMaterial3d(self.mat(p.mat)),
            p.t,
        )
    }
}

/// 加入共用素材（需要 Mesh 與 StandardMaterial 的素材容器）。
pub(crate) fn init(app: &mut App) {
    app.init_resource::<PropAssets>();
}

/// 輪子：直徑 d、寬 w，軸沿 X。
fn wheel(c: Vec3, d: f32, w: f32) -> Part {
    Part {
        prim: Prim::Cylinder,
        mat: Mat::Tire,
        t: Transform::from_translation(c)
            .with_rotation(Quat::from_rotation_z(FRAC_PI_2))
            .with_scale(Vec3::new(d, w, d)),
    }
}

/// 機車（區域座標：-Z 車頭、+X 右、原點在地面車身中心）。rider 是（上衣、安全帽）的材質。
/// 車長約 1.7 公尺、寬 0.62 公尺（core 車身 1.9 × 0.7）。
pub fn scooter(paint: Mat, rider: Option<(Mat, Mat)>) -> Vec<Part> {
    let v = Vec3::new;
    let mut out = vec![
        wheel(v(0.0, 0.22, -0.62), 0.44, 0.12),
        wheel(v(0.0, 0.22, 0.6), 0.44, 0.12),
        // 踏板、後車身（座墊下的置物箱）、座墊、尾燈。
        Part::cube(Mat::DarkMetal, v(0.0, 0.32, -0.05), v(0.36, 0.1, 0.6)),
        Part::cube(paint, v(0.0, 0.55, 0.38), v(0.42, 0.42, 0.78)),
        Part::cube(Mat::Seat, v(0.0, 0.81, 0.3), v(0.34, 0.1, 0.66)),
        Part::cube(Mat::Taillight, v(0.0, 0.62, 0.78), v(0.2, 0.08, 0.04)),
        // 前擋板、前土除、龍頭、把手、大燈、後照鏡。
        Part::cube(paint, v(0.0, 0.62, -0.42), v(0.44, 0.66, 0.12)),
        Part::cube(paint, v(0.0, 0.5, -0.62), v(0.16, 0.1, 0.42)),
        Part::cube(paint, v(0.0, 0.98, -0.5), v(0.1, 0.36, 0.1)),
        Part::cube(paint, v(0.0, 1.1, -0.52), v(0.34, 0.16, 0.18)),
        Part::cube(Mat::DarkMetal, v(0.0, 1.13, -0.46), v(0.62, 0.04, 0.04)),
        Part::cube(Mat::Headlight, v(0.0, 1.1, -0.62), v(0.16, 0.1, 0.03)),
    ];
    for x in [-0.25, 0.25] {
        out.push(Part::cube(
            Mat::DarkMetal,
            v(x, 1.23, -0.47),
            v(0.02, 0.18, 0.02),
        ));
        out.push(Part::cube(
            Mat::DarkMetal,
            v(x * 1.1, 1.33, -0.47),
            v(0.1, 0.06, 0.02),
        ));
    }
    if let Some((shirt, helmet)) = rider {
        out.extend([
            // 大腿、小腿（腳踩踏板）、上身、手臂伸向把手、安全帽與面罩。
            Part::cube(Mat::Pants, v(0.0, 0.93, 0.02), v(0.36, 0.16, 0.48)),
            Part::cube(Mat::Pants, v(-0.11, 0.6, -0.24), v(0.12, 0.44, 0.12)),
            Part::cube(Mat::Pants, v(0.11, 0.6, -0.24), v(0.12, 0.44, 0.12)),
            Part::cube(shirt, v(0.0, 1.24, 0.24), v(0.4, 0.56, 0.24)),
            Part::cube(shirt, v(-0.22, 1.24, -0.12), v(0.1, 0.1, 0.56)),
            Part::cube(shirt, v(0.22, 1.24, -0.12), v(0.1, 0.1, 0.56)),
            Part {
                prim: Prim::Ball,
                mat: helmet,
                t: Transform::from_xyz(0.0, 1.68, 0.22).with_scale(Vec3::splat(0.32)),
            },
            Part::cube(Mat::Visor, v(0.0, 1.66, 0.06), v(0.22, 0.1, 0.04)),
        ]);
    }
    out
}

/// 公車（區域座標同機車），len、width 是車身長寬。路線牌只是號碼樣式的色塊，不寫真實路線或客運名稱。
pub fn bus(paint: Mat, len: f32, width: f32) -> Vec<Part> {
    let v = Vec3::new;
    let (hl, hw) = (len / 2.0, width / 2.0);
    let mut out = vec![
        // 車身、腰線、側面車窗帶。
        Part::cube(paint, v(0.0, 1.75, 0.0), v(width, 2.7, len)),
        Part::cube(
            Mat::BusStripe,
            v(0.0, 1.05, 0.0),
            v(width + 0.02, 0.18, len + 0.02),
        ),
        Part::cube(
            Mat::Glass,
            v(0.0, 2.3, 0.3),
            v(width + 0.02, 0.95, len - 1.6),
        ),
        // 擋風玻璃、後窗。
        Part::cube(
            Mat::Glass,
            v(0.0, 2.05, -hl - 0.01),
            v(width - 0.2, 1.5, 0.04),
        ),
        Part::cube(
            Mat::Glass,
            v(0.0, 2.3, hl + 0.01),
            v(width - 0.4, 0.8, 0.04),
        ),
        // 前方路線牌：發光的色塊加三個號碼樣式的深色方塊。
        Part::cube(Mat::RouteSign, v(0.0, 2.95, -hl - 0.02), v(1.3, 0.28, 0.04)),
        // 車頂冷氣。
        Part::cube(Mat::Metal, v(0.0, 3.22, -0.5), v(1.6, 0.24, 2.6)),
    ];
    for x in [-0.3, 0.0, 0.3] {
        out.push(Part::cube(
            Mat::RouteDigit,
            v(x, 2.95, -hl - 0.045),
            v(0.16, 0.2, 0.02),
        ));
    }
    for x in [-hw + 0.3, hw - 0.3] {
        out.push(Part::cube(
            Mat::Headlight,
            v(x, 0.85, -hl - 0.01),
            v(0.3, 0.15, 0.04),
        ));
        out.push(Part::cube(
            Mat::Taillight,
            v(x, 0.85, hl + 0.01),
            v(0.25, 0.25, 0.04),
        ));
    }
    // 車門在右側（+X）：前門與中門。
    for z in [-hl + 1.2, 0.8] {
        out.push(Part::cube(
            Mat::Glass,
            v(hw + 0.01, 1.55, z),
            v(0.04, 2.2, 1.1),
        ));
    }
    // 前軸在車頭後 2.5 公尺（core 的前懸＝半長 6 − 軸距 7 / 2），後軸再往後 7 公尺（core 的軸距）。
    for z in [-hl + 2.5, -hl + 9.5] {
        for x in [-hw + 0.13, hw - 0.13] {
            out.push(wheel(v(x, 0.5, z), 1.0, 0.32));
        }
    }
    out
}

/// 攤販（區域座標：X 東、-Z 北，原點在範圍中心的地面），size 是地面範圍的長寬。
/// 0–2.2 m 整個範圍都實心，和判定的擋視線一致：桌面、堆滿貨品的貨架、棚子；上面再加紅白條紋遮陽棚。
pub fn stall(size: V2) -> Vec<Part> {
    let v = Vec3::new;
    let mut out = vec![
        Part::cube(Mat::Wood, v(0.0, 0.45, 0.0), v(size.x, 0.9, size.y)),
        Part::cube(Mat::Goods, v(0.0, 1.45, 0.0), v(size.x, 1.1, size.y)),
        Part::cube(Mat::AwningRed, v(0.0, 2.1, 0.0), v(size.x, 0.2, size.y)),
    ];
    let along_x = size.x >= size.y;
    let long = size.x.max(size.y);
    let n = (long / 0.5).round().max(2.0) as usize;
    let w = long / n as f32;
    for i in 0..n {
        let a = -long / 2.0 + w * (i as f32 + 0.5);
        let mat = if i % 2 == 0 {
            Mat::AwningRed
        } else {
            Mat::AwningWhite
        };
        let (c, s) = if along_x {
            (v(a, 2.26, 0.0), v(w, 0.12, size.y))
        } else {
            (v(0.0, 2.26, a), v(size.x, 0.12, w))
        };
        out.push(Part::cube(mat, c, s));
    }
    out
}

/// 簡單的整數雜湊：同一個種子每次都長一樣。
fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// 0..1 的雜湊值。
fn unit(x: u32) -> f32 {
    (hash(x) % 1000) as f32 / 1000.0
}

/// 紙箱堆（區域座標同攤販）：約 0.55 公尺一格，每格一個紙箱，有些上面再疊一個；最高 1 公尺。
pub fn boxes(size: V2, seed: u32) -> Vec<Part> {
    let (nx, ny) = (
        (size.x / 0.55).floor().max(1.0) as u32,
        (size.y / 0.55).floor().max(1.0) as u32,
    );
    let (cx, cy) = (size.x / nx as f32, size.y / ny as f32);
    let mut out = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            let k = seed.wrapping_mul(97).wrapping_add(i * 31 + j);
            let s = 0.82 + 0.15 * unit(k);
            let (bx, by) = (cx * s, cy * s);
            let h = 0.35 + 0.2 * unit(k + 7);
            let c = Vec3::new(
                -size.x / 2.0 + cx * (i as f32 + 0.5),
                h / 2.0,
                -(-size.y / 2.0 + cy * (j as f32 + 0.5)),
            );
            let mat = if hash(k).is_multiple_of(2) {
                Mat::Cardboard
            } else {
                Mat::CardboardDark
            };
            out.push(Part::cube(mat, c, Vec3::new(bx, h, by)));
            if hash(k + 3).is_multiple_of(3) {
                let h2 = 0.3 + 0.15 * unit(k + 11);
                out.push(Part::cube(
                    Mat::Cardboard,
                    Vec3::new(c.x, h + h2 / 2.0, c.z),
                    Vec3::new(bx * 0.8, h2, by * 0.8),
                ));
            }
        }
    }
    out
}

/// 地面矩形 r、高度 y0..y1 的方塊（世界座標）。
fn ground_box(mat: Mat, r: &Rect, y0: f32, y1: f32) -> Part {
    let d = r.max - r.min;
    Part::cube(
        mat,
        ground_to_world(r.center(), (y0 + y1) / 2.0),
        Vec3::new(d.x, y1 - y0, d.y),
    )
}

/// 區域零件放到世界座標：root 是模型根的 Transform。
fn place(parts: Vec<Part>, root: Transform) -> Vec<Part> {
    parts
        .into_iter()
        .map(|p| Part {
            t: root.mul_transform(p.t),
            ..p
        })
        .collect()
}

/// 關卡道具的模型（世界座標），seed 讓同類道具長得不完全一樣。
pub fn prop_parts(prop: &Prop, seed: u32) -> Vec<Part> {
    let r = &prop.rect;
    let size = r.max - r.min;
    let at = Transform::from_translation(ground_to_world(r.center(), 0.0));
    match prop.kind {
        PropKind::ParkedScooter => {
            // 車身沿範圍的長邊，車頭朝哪邊看種子；縮放到放得進範圍。
            let along_x = size.x >= size.y;
            let (long, short) = (size.x.max(size.y), size.x.min(size.y));
            let s = (long / 1.9).min(short / 0.7);
            let flip = if hash(seed).is_multiple_of(2) {
                0.0
            } else {
                PI
            };
            let yaw = if along_x { 0.0 } else { FRAC_PI_2 } + flip;
            let root = at
                .with_rotation(yaw_to_rotation(yaw))
                .with_scale(Vec3::splat(s));
            place(scooter(Mat::paint(u64::from(hash(seed))), None), root)
        }
        PropKind::Stall => place(stall(size), at),
        PropKind::Clutter => place(boxes(size, seed), at),
        PropKind::ParkedVan => {
            // 車身沿範圍的長邊，車頭朝哪邊看種子；車身就是整個範圍。
            let along_x = size.x >= size.y;
            let (long, short) = (size.x.max(size.y), size.x.min(size.y));
            let flip = if hash(seed).is_multiple_of(2) {
                0.0
            } else {
                PI
            };
            let yaw = if along_x { 0.0 } else { FRAC_PI_2 } + flip;
            place(
                van(Mat::paint(u64::from(hash(seed))), long, short),
                at.with_rotation(yaw_to_rotation(yaw)),
            )
        }
    }
}

/// 違停的廂型車（區域座標：-Z 車頭、X 右側，原點在車身中心的地面），長 len、寬 width。
/// 車身 0.35–2.25 公尺整個實心，比眼睛（1.6 公尺）高，擋視線和判定一致。
pub fn van(paint: Mat, len: f32, width: f32) -> Vec<Part> {
    let v = Vec3::new;
    let (hl, hw) = (len / 2.0, width / 2.0);
    // 車身比範圍內縮一點，車窗與燈貼在車身外，整台不超出範圍。
    let mut out = vec![
        Part::cube(paint, v(0.0, 1.3, 0.0), v(width - 0.04, 1.9, len - 0.08)),
        // 側窗帶與擋風玻璃。
        Part::cube(Mat::Glass, v(0.0, 1.75, -0.4), v(width, 0.6, len - 1.6)),
        Part::cube(
            Mat::Glass,
            v(0.0, 1.7, -hl + 0.02),
            v(width - 0.2, 0.7, 0.04),
        ),
    ];
    for x in [-hw + 0.25, hw - 0.25] {
        out.push(Part::cube(
            Mat::Headlight,
            v(x, 0.75, -hl + 0.02),
            v(0.3, 0.15, 0.04),
        ));
        out.push(Part::cube(
            Mat::Taillight,
            v(x, 0.75, hl - 0.02),
            v(0.2, 0.3, 0.04),
        ));
    }
    for z in [-hl + 1.0, hl - 1.0] {
        for x in [-hw + 0.15, hw - 0.15] {
            out.push(wheel(v(x, 0.35, z), 0.7, 0.25));
        }
    }
    out
}

/// 車種對應的模型（機車含騎士、公車；汽車用 Kenney 模型，不在這裡）。
pub fn vehicle_parts(kind: VehicleKind, id: u64) -> Vec<Part> {
    let half = kind.half_extents();
    match kind {
        VehicleKind::Scooter => {
            let shirt = [Mat::Shirt0, Mat::Shirt1, Mat::Shirt2][(id % 3) as usize];
            scooter(Mat::paint(id), Some((shirt, Mat::paint(id + 2))))
        }
        VehicleKind::Bus => bus(Mat::paint(id % 3), 2.0 * half.x, 2.0 * half.y),
        VehicleKind::Car => Vec::new(),
    }
}

/// 建築臨街的一面：沿 X 或 Y 走的直線，法線指向街道。
struct Facade {
    along_x: bool,
    /// 牆面所在的座標（along_x 時是 y，否則是 x）。
    line: f32,
    /// 法線方向（+1 或 -1）。
    normal: f32,
    lo: f32,
    hi: f32,
}

impl Facade {
    /// 沿牆 a0..a1、離牆 o0..o1 的地面矩形。
    fn rect(&self, a0: f32, a1: f32, o0: f32, o1: f32) -> Rect {
        let (p0, p1) = (self.line + self.normal * o0, self.line + self.normal * o1);
        let (n0, n1) = (p0.min(p1), p0.max(p1));
        if self.along_x {
            Rect {
                min: V2::new(a0, n0),
                max: V2::new(a1, n1),
            }
        } else {
            Rect {
                min: V2::new(n0, a0),
                max: V2::new(n1, a1),
            }
        }
    }
}

/// 矩形 r（往外延伸後）臨街的每一面：牆外 1 公尺在地圖內、而且不在其他 solid 裡。
fn street_sides(r: &Rect, solid: &[Rect], size: V2) -> Vec<Facade> {
    let map = Rect {
        min: V2::default(),
        max: size,
    };
    let sides = [
        (true, r.min.y, -1.0, r.min.x, r.max.x),
        (true, r.max.y, 1.0, r.min.x, r.max.x),
        (false, r.min.x, -1.0, r.min.y, r.max.y),
        (false, r.max.x, 1.0, r.min.y, r.max.y),
    ];
    let mut out = Vec::new();
    for (along_x, line, normal, lo, hi) in sides {
        let (mlo, mhi) = if along_x {
            (lo.max(0.0), hi.min(size.x))
        } else {
            (lo.max(0.0), hi.min(size.y))
        };
        if mlo >= mhi {
            continue;
        }
        let f = Facade {
            along_x,
            line,
            normal,
            lo,
            hi,
        };
        let probe = f.rect((mlo + mhi) / 2.0, (mlo + mhi) / 2.0, 1.0, 1.0).min;
        if map.contains(probe) && !solid.iter().any(|s| s.contains(probe)) {
            out.push(f);
        }
    }
    out
}

/// 繞 Y 軸轉，讓區域 X（寬）沿著牆面、區域 Z（厚）沿著法線。
fn facing(f: &Facade) -> Quat {
    if f.along_x {
        Quat::IDENTITY
    } else {
        Quat::from_rotation_y(FRAC_PI_2)
    }
}

/// 建築立面：二、三樓的窗與鐵窗、冷氣室外機、直立招牌（純色板，不寫字）。都在 3.8 公尺以上。
fn facade_decor(f: &Facade, k0: u32, out: &mut Vec<Part>) -> u32 {
    let mut k = k0;
    let step = 4.0;
    let mut a = f.lo + step / 2.0;
    while a + step / 2.0 <= f.hi {
        let window = |out: &mut Vec<Part>, y: f32, grille: bool| {
            let pane = f.rect(a - 0.75, a + 0.75, 0.0, 0.04);
            out.push(ground_box(Mat::Glass, &pane, y - 0.6, y + 0.6));
            if grille {
                let g = f.rect(a - 0.8, a + 0.8, 0.0, 0.24);
                out.push(Part {
                    prim: Prim::Grille,
                    mat: Mat::Grille,
                    t: Transform::from_translation(ground_to_world(g.center(), y))
                        .with_rotation(facing(f))
                        .with_scale(Vec3::new(1.6, 1.3, 0.24)),
                });
            }
        };
        window(out, 4.95, true);
        if hash(k).is_multiple_of(2) {
            window(out, 7.4, true);
        }
        if hash(k + 1).is_multiple_of(3) {
            // 冷氣室外機掛在窗邊，前面一個風扇圓盤。
            let ac = f.rect(a + 0.8, a + 1.55, 0.0, 0.4);
            out.push(ground_box(Mat::AcUnit, &ac, 3.95, 4.5));
            let fan = f.rect(a + 1.175, a + 1.175, 0.42, 0.42).min;
            let axis = if f.along_x {
                Quat::from_rotation_x(FRAC_PI_2)
            } else {
                Quat::from_rotation_z(FRAC_PI_2)
            };
            out.push(Part {
                prim: Prim::Cylinder,
                mat: Mat::AcFan,
                t: Transform::from_translation(ground_to_world(fan, 4.22))
                    .with_rotation(axis)
                    .with_scale(Vec3::new(0.36, 0.04, 0.36)),
            });
        }
        if hash(k + 2).is_multiple_of(4) && a + step <= f.hi {
            // 直立招牌：從牆面伸出的彩色框，中間白色面板，不寫字。
            let edge = a + step / 2.0;
            let frame = f.rect(edge - 0.11, edge + 0.11, 0.15, 1.25);
            let color =
                [Mat::Sign0, Mat::Sign1, Mat::Sign2, Mat::Sign3][(hash(k + 3) % 4) as usize];
            out.push(ground_box(color, &frame, 4.0, 7.0));
            let panel = f.rect(edge - 0.13, edge + 0.13, 0.25, 1.15);
            out.push(ground_box(Mat::SignPanel, &panel, 4.15, 6.85));
        }
        k += 1;
        a += step;
    }
    k
}

/// 路線 route 是否有任何一點落在 r（往外擴 margin）裡。
fn route_near(route: &[V2], r: &Rect, margin: f32) -> bool {
    let r = r.expand(margin);
    route.windows(2).any(|w| {
        let d = w[1] - w[0];
        let n = (d.len() / 0.5).ceil().max(1.0) as usize;
        (0..=n).any(|i| r.contains(w[0] + d * (i as f32 / n as f32)))
    })
}

/// 區間 lo..hi 扣掉 cuts 之後剩下的段落。
fn subtract(lo: f32, hi: f32, cuts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = vec![(lo, hi)];
    for &(c0, c1) in cuts {
        out = out
            .into_iter()
            .flat_map(|(a, b)| {
                let mut v = Vec::new();
                if c0 > a {
                    v.push((a, b.min(c0)));
                }
                if c1 < b {
                    v.push((a.max(c1), b));
                }
                v
            })
            .filter(|(a, b)| b - a > 0.3)
            .collect();
    }
    out
}

/// 路緣：紅線（禁止臨停）或黃線（禁止停車），每隔一段畫一排機車停車格（白線）；
/// 停車格只畫在離車流路線夠遠的地方，斑馬線與終點前後不畫；spaces 為 false（違停車靠著的路緣）整段不畫。
fn curb_decor(lv: &LevelDef, f: &Facade, line_mat: Mat, spaces: bool, out: &mut Vec<Part>) {
    let cuts: Vec<(f32, f32)> = lv
        .crosswalks
        .iter()
        .chain([&lv.goal])
        .map(|c| c.expand(0.3))
        .filter(|c| {
            let strip = f.rect(f.lo, f.hi, 0.0, 2.0);
            c.min.x < strip.max.x
                && strip.min.x < c.max.x
                && c.min.y < strip.max.y
                && strip.min.y < c.max.y
        })
        .map(|c| {
            if f.along_x {
                (c.min.x, c.max.x)
            } else {
                (c.min.y, c.max.y)
            }
        })
        .collect();
    let clear = |r: &Rect| {
        !lv.spawners
            .iter()
            .any(|s| route_near(&s.route, r, s.kind.half_extents().y + 0.4))
    };
    for (s0, s1) in subtract(f.lo, f.hi, &cuts) {
        // 每 6 公尺一段；第 2、5、8… 段離車流夠遠就畫停車格，其餘畫線（相鄰的線段合併）。
        let n = ((s1 - s0) / 6.0).floor().max(1.0) as usize;
        let w = (s1 - s0) / n as f32;
        let mut run: Option<f32> = None;
        for i in 0..n {
            let (c0, c1) = (s0 + w * i as f32, s0 + w * (i + 1) as f32);
            let area = f.rect(c0, c1, 0.0, 1.8);
            if spaces && i % 3 == 1 && w >= 3.0 && clear(&area) {
                if let Some(r0) = run.take() {
                    out.push(ground_box(line_mat, &f.rect(r0, c0, 0.0, 0.15), 0.0, 0.025));
                }
                out.push(ground_box(
                    Mat::WhiteLine,
                    &f.rect(c0, c1, 1.7, 1.8),
                    0.0,
                    0.025,
                ));
                let boxes = (w / 1.0).floor() as usize;
                for j in 0..=boxes {
                    let a = c0 + (c1 - c0) * j as f32 / boxes as f32;
                    let a = a.clamp(c0 + 0.05, c1 - 0.05);
                    out.push(ground_box(
                        Mat::WhiteLine,
                        &f.rect(a - 0.05, a + 0.05, 0.0, 1.7),
                        0.0,
                        0.025,
                    ));
                }
            } else if run.is_none() {
                run = Some(c0);
            }
        }
        if let Some(r0) = run {
            out.push(ground_box(line_mat, &f.rect(r0, s1, 0.0, 0.15), 0.0, 0.025));
        }
    }
}

/// 一根電線桿：所在的路緣（沿 X 或 Y、路緣座標、法線）、沿路緣的位置與地面座標。
struct PoleAt {
    along_x: bool,
    line: f32,
    normal: f32,
    a: f32,
    p: V2,
}

/// 電線桿：立在路緣 f 內側 0.45 公尺的人行道上，只立在地圖外（離地圖 1.5 公尺以上，走不到），
/// 不立在騎樓頂下。每 15 公尺一根；人行道往地圖外延伸的盡頭外再各立一根，騎樓整條都有頂的
/// 人行道（第 3–5 關）也就有桿子。
fn pole_sites(lv: &LevelDef, f: &Facade, arcades: &[Rect]) -> Vec<PoleAt> {
    let map = Rect {
        min: V2::default(),
        max: lv.size,
    }
    .expand(1.5);
    let mut along = Vec::new();
    let mut a = f.lo + 6.0;
    while a <= f.hi - 6.0 {
        along.push(a);
        a += 15.0;
    }
    along.extend([f.lo - 0.3, f.hi + 0.3]);
    along
        .into_iter()
        .filter_map(|a| {
            let p = f.rect(a, a, -0.45, -0.45).min;
            let r = Rect {
                min: p - V2::new(0.2, 0.2),
                max: p + V2::new(0.2, 0.2),
            };
            let under_roof = arcades.iter().any(|s| {
                r.min.x < s.max.x && s.min.x < r.max.x && r.min.y < s.max.y && s.min.y < r.max.y
            });
            (!map.contains(p) && !under_roof).then_some(PoleAt {
                along_x: f.along_x,
                line: f.line,
                normal: f.normal,
                a,
                p,
            })
        })
        .collect()
}

/// 電線桿（桿身、橫擔、每隔一根一個變壓器）與電線：同一條路緣線上相鄰的桿子之間拉兩條電線，
/// 高 7.9 公尺，跨過地圖上空（只是畫面，不進擋路與擋視線判定）。
fn pole_decor(mut poles: Vec<PoleAt>, out: &mut Vec<Part>) {
    poles.sort_by(|x, y| {
        (x.along_x, x.normal > 0.0)
            .cmp(&(y.along_x, y.normal > 0.0))
            .then(x.line.total_cmp(&y.line))
            .then(x.a.total_cmp(&y.a))
    });
    poles.dedup_by(|x, y| {
        x.along_x == y.along_x
            && x.normal == y.normal
            && (x.line - y.line).abs() < 0.01
            && (x.a - y.a).abs() < 1.0
    });
    for (i, pole) in poles.iter().enumerate() {
        let p = pole.p;
        out.push(Part {
            prim: Prim::Cylinder,
            mat: Mat::Pole,
            t: Transform::from_translation(ground_to_world(p, 4.25))
                .with_scale(Vec3::new(0.3, 8.5, 0.3)),
        });
        // 橫擔垂直於路緣，從人行道內 1.15 公尺伸到路緣外 0.25 公尺。
        let f = Facade {
            along_x: pole.along_x,
            line: pole.line,
            normal: pole.normal,
            lo: pole.a,
            hi: pole.a,
        };
        out.push(ground_box(
            Mat::Pole,
            &f.rect(pole.a - 0.05, pole.a + 0.05, -1.15, 0.25),
            7.95,
            8.05,
        ));
        if i.is_multiple_of(2) {
            out.push(Part {
                prim: Prim::Cylinder,
                mat: Mat::Transformer,
                t: Transform::from_translation(ground_to_world(p, 6.4))
                    .with_scale(Vec3::new(0.5, 0.9, 0.5)),
            });
        }
    }
    for w in poles.windows(2) {
        let (x, y) = (&w[0], &w[1]);
        let same_line =
            x.along_x == y.along_x && x.normal == y.normal && (x.line - y.line).abs() < 0.01;
        if !same_line {
            continue;
        }
        let f = Facade {
            along_x: x.along_x,
            line: x.line,
            normal: x.normal,
            lo: x.a,
            hi: y.a,
        };
        for off in [-0.95, 0.05] {
            out.push(ground_box(
                Mat::Wire,
                &f.rect(x.a, y.a, off - 0.015, off + 0.015),
                7.88,
                7.91,
            ));
        }
    }
}

/// 頂樓加蓋：地圖附近（15 公尺內）的建築多數頂上一間鐵皮屋，其餘放一個水塔；更遠的看不清楚，不放。
fn roof_decor(roofs: &[(V2, V2, f32)], size: V2, out: &mut Vec<Part>) {
    let near = Rect {
        min: V2::default(),
        max: size,
    }
    .expand(15.0);
    for (i, &(c, size, roof)) in roofs.iter().enumerate() {
        if !near.contains(c) {
            continue;
        }
        let k = hash(1000 + i as u32);
        if k.is_multiple_of(3) {
            out.push(Part {
                prim: Prim::Cylinder,
                mat: Mat::WaterTank,
                t: Transform::from_translation(ground_to_world(c, roof + 0.6))
                    .with_scale(Vec3::new(1.4, 1.6, 1.4)),
            });
            continue;
        }
        let half = size * 0.28;
        let shack = Rect {
            min: c - half,
            max: c + half,
        };
        out.push(ground_box(Mat::Tin, &shack, roof - 0.8, roof + 2.2));
        out.push(ground_box(
            Mat::TinRoof,
            &shack.expand(0.25),
            roof + 2.2,
            roof + 2.32,
        ));
    }
}

/// 關卡的街景裝飾（世界座標）。building_roofs 是每格建築的（地面中心、格子大小、屋頂高度）。
pub fn decor(lv: &LevelDef, building_roofs: &[(V2, V2, f32)]) -> Vec<Part> {
    let mut out = Vec::new();
    let blocked: Vec<Rect> = lv
        .blocked
        .iter()
        .map(|b| extend_to_outside(b, lv.size))
        .collect();
    let sidewalks: Vec<Rect> = lv
        .sidewalks
        .iter()
        .filter(|s| !lv.is_island(s))
        .map(|s| extend_to_outside(s, lv.size))
        .collect();
    let mut k = 0;
    for b in &blocked {
        for f in street_sides(b, &blocked, lv.size) {
            k = facade_decor(&f, k, &mut out);
        }
    }
    let solid: Vec<Rect> = blocked.iter().chain(&sidewalks).copied().collect();
    let arcades: Vec<Rect> = lv.arcades().into_iter().map(|(r, _)| r).collect();
    let mut poles = Vec::new();
    for (i, s) in sidewalks.iter().enumerate() {
        for (j, f) in street_sides(s, &solid, lv.size).iter().enumerate() {
            // 有違停廂型車靠著的路緣整段畫紅線（禁止臨時停車），不畫停車格：車是停在紅線上違停。
            let strip = f.rect(f.lo, f.hi, 0.0, 2.0);
            let no_stopping = lv.props.iter().any(|p| {
                p.kind == PropKind::ParkedVan
                    && p.rect.min.x < strip.max.x
                    && strip.min.x < p.rect.max.x
                    && p.rect.min.y < strip.max.y
                    && strip.min.y < p.rect.max.y
            });
            let line = if no_stopping || (i + j) % 2 == 0 {
                Mat::RedLine
            } else {
                Mat::YellowLine
            };
            curb_decor(lv, f, line, !no_stopping, &mut out);
            poles.extend(pole_sites(lv, f, &arcades));
        }
    }
    pole_decor(poles, &mut out);
    roof_decor(building_roofs, lv.size, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::building_roofs;
    use stay_alive_core::level::{level_count, load_level_at};

    /// 世界座標外框投影到地面的矩形。
    fn ground(lo: Vec3, hi: Vec3) -> Rect {
        Rect {
            min: V2::new(lo.x, -hi.z),
            max: V2::new(hi.x, -lo.z),
        }
    }

    fn overlaps(a: &Rect, b: &Rect) -> bool {
        a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
    }

    fn inside(a: &Rect, b: &Rect, tol: f32) -> bool {
        a.min.x >= b.min.x - tol
            && a.max.x <= b.max.x + tol
            && a.min.y >= b.min.y - tol
            && a.max.y <= b.max.y + tol
    }

    fn count(parts: &[Part], prim: Prim, mat: Mat) -> usize {
        parts
            .iter()
            .filter(|p| p.prim == prim && p.mat == mat)
            .count()
    }

    /// 模型外框不超出 core 車身（半長 half_len、半寬 half_wid）±10 公分，也不縮成一團。
    fn fits(parts: &[Part], half_len: f32, half_wid: f32, what: &str) {
        assert!(!parts.is_empty(), "{what}：模型沒有零件");
        let (lo, hi) = bounds(parts);
        let tol = 0.1;
        assert!(
            lo.x >= -half_wid - tol && hi.x <= half_wid + tol,
            "{what}：寬 {}..{} 超出車身 ±{half_wid}",
            lo.x,
            hi.x
        );
        assert!(
            lo.z >= -half_len - tol && hi.z <= half_len + tol,
            "{what}：長 {}..{} 超出車身 ±{half_len}",
            lo.z,
            hi.z
        );
        assert!(lo.y >= -0.01, "{what}：沉到地面下 {}", lo.y);
        assert!(
            hi.z - lo.z >= 1.6 * half_len && hi.x - lo.x >= 1.6 * half_wid,
            "{what}：模型 {lo:?}..{hi:?} 比車身小太多"
        );
    }

    /// 違停廂型車旁的路緣畫紅線（禁止臨時停車），車底下不畫停車格。
    #[test]
    fn parked_van_curb_is_red() {
        for id in 0..level_count() {
            let lv = load_level_at(id).unwrap();
            let parts = decor(&lv, &building_roofs(&lv));
            for van in lv.props.iter().filter(|p| p.kind == PropKind::ParkedVan) {
                let beside = van.rect.expand(0.5);
                let on = |m: Mat| {
                    parts.iter().any(|p| {
                        let (lo, hi) = p.bounds();
                        p.mat == m && hi.y < 0.1 && overlaps(&ground(lo, hi), &beside)
                    })
                };
                assert!(on(Mat::RedLine), "{}：廂型車旁沒有紅線", lv.id);
                assert!(!on(Mat::YellowLine), "{}：廂型車旁畫了黃線", lv.id);
                assert!(!on(Mat::WhiteLine), "{}：廂型車停在停車格", lv.id);
            }
        }
    }

    #[test]
    fn scooter_model_fits_hitbox() {
        let h = VehicleKind::Scooter.half_extents();
        for id in 0..10 {
            let parts = vehicle_parts(VehicleKind::Scooter, id);
            fits(&parts, h.x, h.y, "機車");
            assert_eq!(count(&parts, Prim::Cylinder, Mat::Tire), 2, "前後兩輪");
            assert!(parts.iter().any(|p| p.prim == Prim::Ball), "騎士要戴安全帽");
            let (_, hi) = bounds(&parts);
            assert!((1.6..2.0).contains(&hi.y), "騎士頭頂 {}", hi.y);
        }
        let parked = scooter(Mat::Paint0, None);
        fits(&parked, h.x, h.y, "違停機車");
        assert!(
            !parked.iter().any(|p| p.prim == Prim::Ball),
            "違停機車沒有騎士"
        );
    }

    #[test]
    fn bus_model_fits_hitbox() {
        let h = VehicleKind::Bus.half_extents();
        for id in 0..5 {
            let parts = vehicle_parts(VehicleKind::Bus, id);
            fits(&parts, h.x, h.y, "公車");
            assert_eq!(count(&parts, Prim::Cylinder, Mat::Tire), 4, "四個輪子");
            // 輪軸和 core 一致：前懸 = 半長 - 軸距 / 2（core 的 front_overhang），後軸再往後一個軸距。
            let wb = VehicleKind::Bus.wheelbase().unwrap();
            let front = -h.x + (h.x - wb / 2.0);
            let mut axles: Vec<f32> = parts
                .iter()
                .filter(|p| p.mat == Mat::Tire)
                .map(|p| p.t.translation.z)
                .collect();
            axles.sort_by(f32::total_cmp);
            axles.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
            assert_eq!(axles.len(), 2, "兩根輪軸 {axles:?}");
            assert!(
                (axles[0] - front).abs() < 1e-4,
                "前軸 {} 應在 {front}",
                axles[0]
            );
            assert!((axles[1] - (front + wb)).abs() < 1e-4, "後軸 {}", axles[1]);
            let sign: Vec<&Part> = parts.iter().filter(|p| p.mat == Mat::RouteSign).collect();
            assert_eq!(sign.len(), 1, "一塊路線牌");
            assert!(sign[0].bounds().0.z < -h.x + 0.2, "路線牌在車頭");
            assert!(parts.iter().any(|p| p.mat == Mat::Glass), "要有車窗");
        }
    }

    /// 道具模型不超出關卡檔的範圍（擋路範圍和畫面一致）；攤販 0–2.2 m 實心（擋視線），
    /// 紙箱堆與違停機車矮於眼睛。
    #[test]
    fn prop_models_fit_their_rects() {
        for i in 0..level_count() {
            let lv = load_level_at(i).unwrap();
            for (k, prop) in lv.props.iter().enumerate() {
                let parts = prop_parts(prop, k as u32);
                assert!(!parts.is_empty(), "{}：{:?} 沒有模型", lv.id, prop.kind);
                let (lo, hi) = bounds(&parts);
                let g = ground(lo, hi);
                assert!(
                    inside(&g, &prop.rect, 0.01),
                    "{}：{:?} 模型 {g:?} 超出 {:?}",
                    lv.id,
                    prop.kind,
                    prop.rect
                );
                match prop.kind {
                    PropKind::Stall => {
                        let solid = parts.iter().any(|p| {
                            let (a, b) = p.bounds();
                            a.y <= 0.01 && b.y >= 0.89 && inside(&prop.rect, &ground(a, b), 0.01)
                        });
                        assert!(solid && hi.y >= 2.2, "{}：攤販要整個實心到 2.2 m", lv.id);
                    }
                    PropKind::ParkedVan => {
                        let solid = parts.iter().any(|p| {
                            let (a, b) = p.bounds();
                            a.y <= 0.4 && b.y >= 2.2 && inside(&prop.rect, &ground(a, b), 0.05)
                        });
                        assert!(solid, "{}：廂型車要整個實心到 2.2 m", lv.id);
                    }
                    PropKind::Clutter | PropKind::ParkedScooter => {
                        assert!(
                            hi.y <= 1.45,
                            "{}：{:?} 高 {}，會擋到眼睛高度（1.6 m）的視線",
                            lv.id,
                            prop.kind,
                            hi.y
                        );
                    }
                }
            }
        }
    }

    /// 地圖內齊腰到頭頂高度（0.05–2.6 m）的裝飾，只能放在本來就走不過去的地方（walk_blocked）；
    /// 其他裝飾（路面標線、二樓以上的鐵窗冷氣招牌、頂樓、地圖外的電線桿）不影響走路與視線。
    #[test]
    fn decor_does_not_block() {
        for i in 0..level_count() {
            let lv = load_level_at(i).unwrap();
            let map = Rect {
                min: V2::default(),
                max: lv.size,
            };
            let walk = lv.walk_blocked();
            let parts = decor(&lv, &building_roofs(&lv));
            assert!(!parts.is_empty(), "{}：沒有裝飾", lv.id);
            for part in &parts {
                let (lo, hi) = part.bounds();
                if hi.y <= 0.05 || lo.y >= 2.6 {
                    continue;
                }
                let g = ground(lo, hi);
                if !overlaps(&g, &map) {
                    continue;
                }
                assert!(
                    walk.iter().any(|w| inside(&g, w, 0.01)),
                    "{}：裝飾 {:?} {g:?} 站在走得到的地方",
                    lv.id,
                    part.mat
                );
            }
        }
    }

    /// 斑馬線與終點上不畫標線、不放東西；只有 3 公尺以上的東西（電線，以及二樓以上的窗、鐵窗、冷氣、招牌）可以經過上空。
    #[test]
    fn decor_avoids_crosswalks_and_goal() {
        for i in 0..level_count() {
            let lv = load_level_at(i).unwrap();
            for part in decor(&lv, &building_roofs(&lv)) {
                let (lo, hi) = part.bounds();
                if lo.y >= 3.0 {
                    continue;
                }
                let g = ground(lo, hi);
                for r in lv.crosswalks.iter().chain([&lv.goal]) {
                    assert!(
                        !overlaps(&g, r),
                        "{}：裝飾 {:?} {g:?} 壓到 {r:?}",
                        lv.id,
                        part.mat
                    );
                }
            }
        }
    }

    /// 全部關卡合起來要看得到設計決定 8 的每一種台灣街景元素；電線桿與電線每關都要有：
    /// 至少一根桿子（不在騎樓頂下），至少一段電線在 6 公尺以上跨過地圖上空。
    #[test]
    fn decor_has_taiwan_elements() {
        let mut all = Vec::new();
        for i in 0..level_count() {
            let lv = load_level_at(i).unwrap();
            let parts = decor(&lv, &building_roofs(&lv));
            let map = Rect {
                min: V2::default(),
                max: lv.size,
            };
            let arcades: Vec<Rect> = lv.arcades().into_iter().map(|(r, _)| r).collect();
            let poles: Vec<&Part> = parts
                .iter()
                .filter(|p| p.mat == Mat::Pole && p.prim == Prim::Cylinder)
                .collect();
            assert!(!poles.is_empty(), "{}：沒有電線桿", lv.id);
            for p in &poles {
                let (lo, hi) = p.bounds();
                let g = ground(lo, hi);
                assert!(
                    !arcades.iter().any(|a| overlaps(&g, a)),
                    "{}：電線桿 {g:?} 立在騎樓頂下",
                    lv.id
                );
            }
            assert!(
                parts.iter().any(|p| {
                    let (lo, hi) = p.bounds();
                    p.mat == Mat::Wire && lo.y >= 6.0 && overlaps(&ground(lo, hi), &map)
                }),
                "{}：沒有跨過地圖上空的電線",
                lv.id
            );
            all.extend(parts);
        }
        assert!(all.iter().any(|p| p.prim == Prim::Grille), "鐵窗");
        for m in [
            Mat::AcUnit,
            Mat::Tin,
            Mat::WaterTank,
            Mat::SignPanel,
            Mat::RedLine,
            Mat::YellowLine,
            Mat::WhiteLine,
            Mat::Transformer,
        ] {
            assert!(all.iter().any(|p| p.mat == m), "缺 {m:?}");
        }
    }
}

//! AI 生成的街景貼圖（`assets/textures/`，來源與檢查紀錄見 ASSETS.md）：柏油路面、騎樓地磚、
//! 建築外牆二丁掛。
//!
//! 貼圖和 Kenney 模型一樣在執行時由 AssetServer 讀，不編進執行檔，wasm 大小不變。取樣設成重複，
//! 網格的 UV 依世界座標（公尺）除以 [Tex::tile] 換算，相鄰的方塊接得起來。PNG 本身沒有 mipmap，
//! 讀到後在 CPU 補上（遠處的路面才不會閃爍）。
//!
//! 讀到之前、讀不到（檔案不見、格式錯）或沒有 Image 素材容器（無頭測試）時，材質維持原本的純色，
//! 不會 panic，也不會因為貼圖沒好而整面不畫。

use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

/// 場景用到的貼圖。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tex {
    /// 柏油路面。
    Asphalt,
    /// 騎樓與人行道的地磚。
    ArcadeTile,
    /// 建築外牆與騎樓柱子的二丁掛磁磚。
    WallTile,
}

impl Tex {
    pub const ALL: [Tex; 3] = [Tex::Asphalt, Tex::ArcadeTile, Tex::WallTile];

    /// 相對 assets/ 的路徑。
    pub fn path(self) -> &'static str {
        match self {
            Tex::Asphalt => "textures/asphalt.png",
            Tex::ArcadeTile => "textures/arcade-tile.png",
            Tex::WallTile => "textures/wall-tile.png",
        }
    }

    /// 一張貼圖在場景裡對應的邊長（公尺）。地磚圖是 4×4 塊約 30 公分的磚；二丁掛一列 4 塊約 23 公分。
    pub fn tile(self) -> f32 {
        match self {
            Tex::Asphalt => 6.0,
            Tex::ArcadeTile => 1.2,
            Tex::WallTile => 1.0,
        }
    }

    /// 讀不到貼圖時的純色（也就是加貼圖前的顏色）。
    pub fn fallback(self) -> Color {
        let hex: u32 = match self {
            Tex::Asphalt => 0x3a3a3a,
            Tex::ArcadeTile => 0xb8a68a,
            Tex::WallTile => 0x8c8478,
        };
        Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    fn index(self) -> usize {
        Tex::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// 路面、人行道與牆面共用的材質，以及它們的貼圖。
#[derive(Resource)]
pub struct SceneMaterials {
    mats: Vec<Handle<StandardMaterial>>,
    /// 每種貼圖一個 handle；沒有 Image 素材容器時是空的。
    images: Vec<Handle<Image>>,
    /// 哪些貼圖已經套上材質。
    applied: Vec<bool>,
}

impl SceneMaterials {
    /// 這種表面的材質。
    pub fn material(&self, t: Tex) -> Handle<StandardMaterial> {
        self.mats[t.index()].clone()
    }

    /// 這種表面的貼圖；沒有讀（無頭測試）時是 None。
    pub fn image(&self, t: Tex) -> Option<&Handle<Image>> {
        self.images.get(t.index())
    }
}

impl FromWorld for SceneMaterials {
    fn from_world(world: &mut World) -> Self {
        let images = match world.get_resource::<AssetServer>() {
            Some(server) if world.contains_resource::<Assets<Image>>() => Tex::ALL
                .iter()
                .map(|t| {
                    server
                        .load_builder()
                        .with_settings(|s: &mut ImageLoaderSettings| {
                            s.sampler = repeat_sampler();
                        })
                        .load(t.path())
                })
                .collect(),
            _ => Vec::new(),
        };
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        let mats = Tex::ALL
            .iter()
            .map(|t| {
                materials.add(StandardMaterial {
                    base_color: t.fallback(),
                    perceptual_roughness: 0.9,
                    ..default()
                })
            })
            .collect();
        SceneMaterials {
            mats,
            images,
            applied: vec![false; Tex::ALL.len()],
        }
    }
}

/// 重複拼接、三線性過濾的取樣設定（各向異性在 WebGL2 不支援時由 wgpu 忽略）。
fn repeat_sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    })
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<SceneMaterials>()
        .add_systems(Update, apply_textures.run_if(textures_pending));
}

fn textures_pending(sm: Res<SceneMaterials>) -> bool {
    !sm.images.is_empty() && sm.applied.iter().any(|a| !a)
}

/// 貼圖讀到後補 mipmap、套上材質（底色改白，顏色全由貼圖決定）。讀不到的就一直維持純色。
fn apply_textures(
    mut sm: ResMut<SceneMaterials>,
    images: Option<ResMut<Assets<Image>>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(mut images) = images else {
        return;
    };
    for t in Tex::ALL {
        let i = t.index();
        if sm.applied[i] {
            continue;
        }
        let handle = sm.images[i].clone();
        let Some(mut image) = images.get_mut(&handle) else {
            continue;
        };
        add_mipmaps(&mut image);
        if let Some(mut m) = materials.get_mut(&sm.mats[i]) {
            m.base_color = Color::WHITE;
            m.base_color_texture = Some(handle);
        }
        sm.applied[i] = true;
    }
}

/// 替 8 位元 RGBA 的 2D 貼圖補上完整的 mipmap（2×2 平均縮小到 1×1）。已經有 mipmap、壓縮格式或
/// 其他格式就不動，回傳 false。
pub fn add_mipmaps(image: &mut Image) -> bool {
    let desc = &image.texture_descriptor;
    let ok_format = matches!(
        desc.format,
        TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
    );
    if !ok_format || desc.mip_level_count != 1 || desc.size.depth_or_array_layers != 1 {
        return false;
    }
    let (mut w, mut h) = (desc.size.width as usize, desc.size.height as usize);
    let Some(data) = image.data.as_mut() else {
        return false;
    };
    if data.len() != w * h * 4 || w == 0 || h == 0 {
        return false;
    }
    let mut levels = 1;
    let mut start = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = Vec::with_capacity(nw * nh * 4);
        for y in 0..nh {
            for x in 0..nw {
                let (x0, y0) = ((2 * x).min(w - 1), (2 * y).min(h - 1));
                let (x1, y1) = ((2 * x + 1).min(w - 1), (2 * y + 1).min(h - 1));
                for c in 0..4 {
                    let px = |xx: usize, yy: usize| u32::from(data[start + (yy * w + xx) * 4 + c]);
                    let sum = px(x0, y0) + px(x1, y0) + px(x0, y1) + px(x1, y1);
                    next.push(((sum + 2) / 4) as u8);
                }
            }
        }
        start = data.len();
        data.extend_from_slice(&next);
        (w, h) = (nw, nh);
        levels += 1;
    }
    image.texture_descriptor.mip_level_count = levels;
    true
}

/// 依世界座標重算網格的 UV：mesh 的頂點加上 origin 是世界座標（Bevy 3D，公尺），每 tile 公尺重複一次。
/// 朝上下的面用 (x, z)，朝東西的面用 (z, -y)，朝南北的面用 (x, -y)（貼圖上方朝上）。
pub fn world_uvs(mut mesh: Mesh, origin: Vec3, tile: f32) -> Mesh {
    let (Some(VertexAttributeValues::Float32x3(pos)), Some(VertexAttributeValues::Float32x3(nor))) = (
        mesh.attribute(Mesh::ATTRIBUTE_POSITION),
        mesh.attribute(Mesh::ATTRIBUTE_NORMAL),
    ) else {
        return mesh;
    };
    let uvs: Vec<[f32; 2]> = pos
        .iter()
        .zip(nor)
        .map(|(p, n)| {
            let p = Vec3::from_array(*p) + origin;
            let n = Vec3::from_array(*n).abs();
            let uv = if n.y >= n.x && n.y >= n.z {
                Vec2::new(p.x, p.z)
            } else if n.x >= n.z {
                Vec2::new(p.z, -p.y)
            } else {
                Vec2::new(p.x, -p.y)
            };
            (uv / tile).to_array()
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension};

    #[test]
    fn every_texture_file_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for t in Tex::ALL {
            assert!(root.join(t.path()).is_file(), "{t:?}：找不到 {}", t.path());
        }
    }

    #[test]
    fn cuboid_top_uvs_follow_world_meters() {
        let mesh = world_uvs(
            Cuboid::new(4.0, 1.0, 2.0).into(),
            Vec3::new(10.0, 0.0, 0.0),
            2.0,
        );
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("沒有 UV");
        };
        let Some(VertexAttributeValues::Float32x3(nor)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("沒有法向量");
        };
        let top: Vec<[f32; 2]> = uv
            .iter()
            .zip(nor)
            .filter(|(_, n)| n[1] > 0.5)
            .map(|(u, _)| *u)
            .collect();
        let us: Vec<f32> = top.iter().map(|u| u[0]).collect();
        let vs: Vec<f32> = top.iter().map(|u| u[1]).collect();
        let span = |v: &[f32]| {
            v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
        };
        // 寬 4 公尺、深 2 公尺，每 2 公尺一張：橫向兩張、縱向一張；x 從 8 到 12 公尺。
        assert!((span(&us) - 2.0).abs() < 1e-5, "{us:?}");
        assert!((span(&vs) - 1.0).abs() < 1e-5, "{vs:?}");
        assert!(
            us.iter().all(|u| (4.0 - 1e-5..=6.0 + 1e-5).contains(u)),
            "{us:?}"
        );
    }

    #[test]
    fn side_faces_keep_texture_upright() {
        let mesh = world_uvs(Cuboid::new(1.0, 2.0, 1.0).into(), Vec3::ZERO, 1.0);
        let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("沒有頂點");
        };
        let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("沒有 UV");
        };
        let Some(VertexAttributeValues::Float32x3(nor)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("沒有法向量");
        };
        // 側面：越高的頂點 v 越小（貼圖上緣在上）。
        for ((p, u), n) in pos.iter().zip(uv).zip(nor) {
            if n[1].abs() < 0.5 {
                assert!((u[1] + p[1]).abs() < 1e-5, "{p:?} {u:?}");
            }
        }
    }

    fn rgba(w: u32, h: u32, px: [u8; 4]) -> Image {
        Image::new_fill(
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &px,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }

    #[test]
    fn mipmaps_cover_every_level() {
        let mut img = rgba(8, 4, [200, 100, 50, 255]);
        assert!(add_mipmaps(&mut img));
        // 8×4、4×2、2×1、1×1。
        assert_eq!(img.texture_descriptor.mip_level_count, 4);
        let len = img.data.as_ref().unwrap().len();
        assert_eq!(len, (32 + 8 + 2 + 1) * 4);
        assert_eq!(&img.data.as_ref().unwrap()[len - 4..], &[200, 100, 50, 255]);
        assert!(!add_mipmaps(&mut img), "已經有 mipmap 就不再加");
    }

    #[test]
    fn mipmaps_average_two_by_two() {
        let mut img = rgba(2, 2, [0, 0, 0, 255]);
        img.data.as_mut().unwrap()[0] = 200;
        img.data.as_mut().unwrap()[4] = 100;
        assert!(add_mipmaps(&mut img));
        assert_eq!(&img.data.as_ref().unwrap()[16..], &[75, 0, 0, 255]);
    }
}

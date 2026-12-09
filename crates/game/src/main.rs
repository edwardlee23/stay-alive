//! Stay Alive：台灣過馬路。3D 第一人稱遊戲層，負責輸入、畫面與狀態切換。

use bevy::prelude::*;
use bevy::window::WindowResolution;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Stay Alive 台灣過馬路".into(),
                resolution: WindowResolution::new(1280, 720),
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup)
        .run();
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fonts: ResMut<Assets<Font>>,
) {
    // 灰色地面，暫代路口。
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(40.0, 40.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.45, 0.45, 0.47))),
    ));
    commands.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(4.0, 10.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // 行人眼睛高度 1.6 公尺。
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 1.6, 8.0).looking_at(Vec3::new(0.0, 0.0, -4.0), Vec3::Y),
    ));

    // 字型編進執行檔：原生與 wasm 走同一條路，不依賴執行時的 assets 目錄位置。
    let font = fonts.add(Font::from_bytes(
        include_bytes!("../../../assets/fonts/Cubic_11.ttf").to_vec(),
    ));
    commands
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_child((
            Text::new("Stay Alive：台灣過馬路"),
            TextFont {
                font: font.into(),
                font_size: FontSize::Px(48.),
                ..default()
            },
        ));
}

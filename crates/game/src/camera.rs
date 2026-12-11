//! 第一人稱鏡頭與座標換算；標題畫面時鏡頭在路口上空繞圈。

use crate::save::SettingsRes;
use crate::screens::{DeathTimer, FALL_SECS};
use crate::settings_menu::SettingsFrom;
use crate::sim_plugin::{PARKED, PedInputRes, Round, SimStep, SimWorld, is_title_background};
use crate::state::AppState;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use stay_alive_core::geom::V2;
use stay_alive_core::vision::FOV;
use std::f32::consts::TAU;

/// 站著的眼睛高度（公尺），開機時鏡頭的高度；遊玩時改用角色的 `Profile::eye_height`。
pub const EYE_HEIGHT: f32 = 1.6;
/// 倒地後的眼睛高度（公尺）。
const FALLEN_HEIGHT: f32 = 0.25;
/// 倒地時鏡頭往側邊滾的角度（弧度）。
const FALL_ROLL: f32 = 1.4;
/// 標題畫面鏡頭的高度（公尺）。
const ORBIT_HEIGHT: f32 = 6.0;
/// 標題畫面鏡頭離路口中心的水平距離（公尺）；離四角建築都還有 2 公尺以上。
const ORBIT_RADIUS: f32 = 10.0;
/// 標題畫面鏡頭繞的中心：第 1 關主幹道與支道交會的路口中央（標題背景一定是第 1 關）。
pub const TITLE_ORBIT_CENTER: V2 = V2::new(20.0, 26.0);
/// 標題畫面鏡頭繞一圈的秒數。
const ORBIT_SECS: f32 = 60.0;
/// 走路晃動的上下振幅（公尺）。
const BOB_AMPLITUDE: f32 = 0.03;
/// 走路晃動每秒幾次（步頻）。
const BOB_HZ: f32 = 1.8;

/// 鏡頭仰角（弧度），只來自滑鼠，不進模擬。
#[derive(Resource, Default)]
pub(crate) struct CameraPitch(pub f32);

/// 玩家的第一人稱鏡頭。
#[derive(Component)]
pub(crate) struct PlayerCamera;

/// 輪椅的手：鏡頭的子實體，畫面下半部左右各一隻手，握著一小段手輪圈（自製模型）。
/// 只有要斜坡的角色（輪椅使用者）在遊玩中看得到。
#[derive(Component)]
pub struct WheelchairHands;

/// 右手的中心（鏡頭座標，-Z 朝前）；左手左右對稱。視野角最窄 70°、視窗最寬 21:9 時，手仍整個在畫面內
/// （見 wheelchair_hands_on_screen），離鏡頭的地面距離也在輪椅的身體半徑內（見 wheelchair_hands_inside_body）。
const HAND: Vec3 = Vec3::new(0.15, -0.04, -0.3);
/// 握在手輪圈上的手（半徑，公尺）。
const HAND_RADIUS: f32 = 0.035;
/// 手輪圈的半徑與管徑（公尺）。
const RIM_RADIUS: f32 = 0.2;
const RIM_TUBE: f32 = 0.012;
/// 畫出來的那段手輪圈：以手握的輪圈頂點為中心、前後各 30°，兩端都比手低（見 wheelchair_rim_stays_below_hands）。
const RIM_ARC: f32 = std::f32::consts::FRAC_PI_6;
/// 那段手輪圈分成幾節膠囊。
const RIM_SEGMENTS: usize = 6;

/// 左右兩隻手的中心（鏡頭座標）。
pub(crate) fn hand_centers() -> [Vec3; 2] {
    [-1.0, 1.0].map(|side| HAND * Vec3::new(side, 1.0, 1.0))
}

/// 一隻手握著的那段手輪圈上，從後端到前端的 n + 1 個點（鏡頭座標）：輪圈頂點就是手的位置，
/// 圓心在手正下方 RIM_RADIUS，沿視線方向（YZ 平面）展開 ±RIM_ARC。
fn rim_arc(hand: Vec3, n: usize) -> Vec<Vec3> {
    let center = hand - Vec3::Y * RIM_RADIUS;
    (0..=n)
        .map(|i| {
            let a = -RIM_ARC + 2.0 * RIM_ARC * i as f32 / n as f32;
            center + RIM_RADIUS * Vec3::new(0.0, a.cos(), -a.sin())
        })
        .collect()
}

/// 兩段手輪圈上的取樣點（鏡頭座標）；測試用來檢查輪圈的位置。
#[cfg(test)]
fn rim_points() -> Vec<Vec3> {
    hand_centers()
        .into_iter()
        .flat_map(|h| rim_arc(h, 60))
        .collect()
}

/// 鏡頭外掛；死亡計時自己初始化，無頭測試不加畫面外掛也能用。
pub fn plugin(app: &mut App) {
    app.init_resource::<CameraPitch>()
        .init_resource::<DeathTimer>()
        .add_systems(Startup, spawn_camera)
        .add_systems(
            Update,
            (
                reset_pitch.run_if(resource_changed::<Round>),
                follow_ped.after(SimStep),
                show_hands,
                fit_fov,
            )
                .chain(),
        )
        .add_systems(Update, build_hands);
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        PlayerCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: vertical_fov(FOV, 16.0 / 9.0),
            near: 0.05,
            ..default()
        }),
        Transform::from_xyz(0.0, EYE_HEIGHT, 0.0),
        children![(WheelchairHands, Transform::default(), Visibility::Hidden)],
    ));
}

/// 有網格與材質容器時（畫面層，或帶素材的無頭測試）替輪椅的手加上零件：左右各一個手輪圈與一隻手。
fn build_hands(
    mut commands: Commands,
    hands: Query<Entity, (With<WheelchairHands>, Without<Children>)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    for e in &hands {
        let hand = meshes.add(Sphere::new(HAND_RADIUS));
        let metal = materials.add(StandardMaterial {
            base_color: Color::srgb(0.6, 0.6, 0.62),
            metallic: 0.8,
            perceptual_roughness: 0.4,
            ..default()
        });
        let skin = materials.add(StandardMaterial {
            base_color: Color::srgb(0.85, 0.65, 0.49),
            perceptual_roughness: 0.8,
            ..default()
        });
        // 每段手輪圈分成 RIM_SEGMENTS 節膠囊，每節從一點連到下一點（膠囊預設沿 Y 軸）。
        let pts = rim_arc(HAND, RIM_SEGMENTS);
        let piece = meshes.add(Capsule3d::new(RIM_TUBE, (pts[1] - pts[0]).length()));
        commands.entity(e).with_children(|p| {
            for h in hand_centers() {
                let pts = rim_arc(h, RIM_SEGMENTS);
                for w in pts.windows(2) {
                    let dir = (w[1] - w[0]).normalize();
                    p.spawn((
                        Mesh3d(piece.clone()),
                        MeshMaterial3d(metal.clone()),
                        Transform::from_translation((w[0] + w[1]) / 2.0)
                            .with_rotation(Quat::from_rotation_arc(Vec3::Y, dir)),
                    ));
                }
            }
            for h in hand_centers() {
                p.spawn((
                    Mesh3d(hand.clone()),
                    MeshMaterial3d(skin.clone()),
                    Transform::from_translation(h),
                ));
            }
        });
    }
}

/// 遊玩（含暫停、過關畫面）時，輪椅使用者看得到自己的手；死亡畫面與其他角色看不到。
/// 標題、選關、選章、開場與關於畫面時行人放在地圖外（PARKED），也看不到；
/// 回標題時世界換回第 1 關的成年人，所以不必另看標題背景。
fn show_hands(
    world: Res<SimWorld>,
    state: Res<State<AppState>>,
    mut hands: Query<&mut Visibility, With<WheelchairHands>>,
) {
    let seated = world.0.ped.profile.needs_ramp
        && world.0.ped.pos != PARKED
        && *state.get() != AppState::Dead;
    let want = if seated {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut v in &mut hands {
        v.set_if_neq(want);
    }
}

fn reset_pitch(mut pitch: ResMut<CameraPitch>) {
    pitch.0 = 0.0;
}

/// 走路晃動：只有開啟而且在移動時才晃，停下來就回到眼睛高度、下次從頭晃起。只動鏡頭，不動模擬。
#[derive(Default)]
pub(crate) struct HeadBob {
    t: f32,
}

impl HeadBob {
    /// 這一幀鏡頭的上下位移（公尺）。
    pub(crate) fn offset(&mut self, enabled: bool, moving: bool, dt: f32) -> f32 {
        if !(enabled && moving) {
            self.t = 0.0;
            return 0.0;
        }
        self.t += dt;
        BOB_AMPLITUDE * (TAU * BOB_HZ * self.t).sin()
    }
}

/// 標題畫面的鏡頭：在 center 上空 ORBIT_HEIGHT 公尺、半徑 ORBIT_RADIUS 公尺繞圈，看著路口中心；
/// t 是經過的秒數，ORBIT_SECS 秒一圈。
pub(crate) fn orbit_transform(center: V2, t: f32) -> Transform {
    let angle = TAU * t / ORBIT_SECS;
    let eye = center + V2::from_angle(angle) * ORBIT_RADIUS;
    Transform::from_translation(ground_to_world(eye, ORBIT_HEIGHT))
        .looking_at(ground_to_world(center, 0.0), Vec3::Y)
}

/// 鏡頭跟著行人，高度是角色的眼睛高度（坐輪椅較低）；死亡時在 FALL_SECS 內往側邊倒下；開啟走路晃動時有移動輸入就上下晃
/// （看輸入不看位置：更新率比模擬快時，有些幀模擬沒走，晃動也不能歸零）。
/// 標題畫面（含從標題進的設定畫面），以及行人還放在地圖外的選關、選章、開場、關於畫面，改成在路口上空繞圈。
#[allow(clippy::too_many_arguments)]
fn follow_ped(
    world: Res<SimWorld>,
    pitch: Res<CameraPitch>,
    state: Res<State<AppState>>,
    from: Res<SettingsFrom>,
    death: Res<DeathTimer>,
    settings: Res<SettingsRes>,
    time: Res<Time>,
    input: Res<PedInputRes>,
    mut bob: Local<HeadBob>,
    mut cams: Query<&mut Transform, With<PlayerCamera>>,
) {
    if is_title_background(state.get(), &from) || world.0.ped.pos == PARKED {
        let t = orbit_transform(TITLE_ORBIT_CENTER, time.elapsed_secs());
        for mut c in &mut cams {
            *c = t;
        }
        return;
    }
    let ped = &world.0.ped;
    let playing = *state.get() == AppState::Playing;
    let moving = playing && (input.0.forward != 0.0 || input.0.strafe != 0.0);
    let bob = bob.offset(settings.0.head_bob, moving, time.delta_secs());
    let eye = ped.profile.eye_height;
    let (height, roll) = if *state.get() == AppState::Dead {
        let k = (death.0 / FALL_SECS).min(1.0);
        let k = k * k;
        (eye + (FALLEN_HEIGHT - eye) * k, FALL_ROLL * k)
    } else {
        (eye + bob, 0.0)
    };
    for mut t in &mut cams {
        t.translation = ground_to_world(ped.pos, height);
        t.rotation =
            yaw_to_rotation(ped.yaw) * Quat::from_rotation_x(pitch.0) * Quat::from_rotation_z(roll);
    }
}

/// 視窗比例或設定的視野角改變時，依水平 FOV 重算垂直 FOV。
fn fit_fov(
    windows: Query<&Window, With<PrimaryWindow>>,
    settings: Res<SettingsRes>,
    mut projections: Query<&mut Projection, With<PlayerCamera>>,
) {
    let Ok(win) = windows.single() else {
        return;
    };
    let aspect = win.width() / win.height();
    if !(aspect.is_finite() && aspect > 0.0) {
        return;
    }
    let fov = vertical_fov(settings.0.fov_rad(), aspect);
    for mut p in &mut projections {
        let stale =
            matches!(p.as_ref(), Projection::Perspective(pp) if (pp.fov - fov).abs() > 1e-4);
        if stale && let Projection::Perspective(pp) = p.as_mut() {
            pp.fov = fov;
        }
    }
}

/// core 地面座標 (x, y) 加上高度，換成 Bevy 3D 座標 (x, 高度, -y)。
pub fn ground_to_world(p: V2, height: f32) -> Vec3 {
    Vec3::new(p.x, height, -p.y)
}

/// core 的朝向（0 朝東、逆時針為正）換成 Bevy 旋轉：旋轉後的前方（-Z）指向該方向。
pub fn yaw_to_rotation(yaw: f32) -> Quat {
    // 繞 Y 軸轉 θ 時，-Z 轉到 (-sin θ, 0, -cos θ)；要等於 (cos yaw, 0, -sin yaw)，θ = yaw - π/2。
    Quat::from_rotation_y(yaw - std::f32::consts::FRAC_PI_2)
}

/// 由水平視角與畫面寬高比換算垂直視角（弧度）。
pub fn vertical_fov(horizontal: f32, aspect: f32) -> f32 {
    2.0 * ((horizontal / 2.0).tan() / aspect).atan()
}

#[cfg(test)]
mod tests {
    use super::*;
    use stay_alive_core::settings::Settings;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn coordinate_mapping() {
        assert_eq!(
            ground_to_world(V2::new(3.0, 4.0), 1.6),
            Vec3::new(3.0, 1.6, -4.0)
        );
        let east = yaw_to_rotation(0.0) * Vec3::NEG_Z;
        assert!(east.abs_diff_eq(Vec3::X, 1e-5), "yaw 0 的前方：{east}");
        let north = yaw_to_rotation(FRAC_PI_2) * Vec3::NEG_Z;
        assert!(
            north.abs_diff_eq(Vec3::NEG_Z, 1e-5),
            "yaw π/2 的前方：{north}"
        );
    }

    /// 設定的視野角套到鏡頭：依視窗比例換算成垂直視角，改設定後跟著變。
    #[test]
    fn fov_setting_changes_projection() {
        let mut app = App::new();
        app.insert_resource(SettingsRes(Settings::default()))
            .add_systems(Update, fit_fov);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut().spawn((
            PlayerCamera,
            Projection::Perspective(PerspectiveProjection::default()),
        ));
        let fov = |app: &mut App| {
            let w = app.world_mut();
            match w.query::<&Projection>().single(w).unwrap() {
                Projection::Perspective(p) => p.fov,
                _ => panic!("應該是透視投影"),
            }
        };
        app.update();
        let expected = vertical_fov(85f32.to_radians(), 1280.0 / 720.0);
        assert!((fov(&mut app) - expected).abs() < 1e-4);
        app.world_mut().resource_mut::<SettingsRes>().0.fov_deg = 100;
        app.update();
        let expected = vertical_fov(100f32.to_radians(), 1280.0 / 720.0);
        assert!((fov(&mut app) - expected).abs() < 1e-4, "{}", fov(&mut app));
    }

    /// 繞圈的鏡頭不會鑽進第 1 關的建築：每個位置離建築都至少 2 公尺。
    #[test]
    fn title_orbit_stays_clear_of_buildings() {
        let level = stay_alive_core::level::load_level_at(0).unwrap();
        for i in 0..360 {
            let t = ORBIT_SECS * i as f32 / 360.0;
            let p = orbit_transform(TITLE_ORBIT_CENTER, t).translation;
            let g = V2::new(p.x, -p.z);
            for b in &level.blocked {
                let nearest = V2::new(g.x.clamp(b.min.x, b.max.x), g.y.clamp(b.min.y, b.max.y));
                assert!((g - nearest).len() >= 2.0, "{g:?} 太靠近建築 {b:?}");
            }
        }
    }

    #[test]
    fn head_bob_off_by_default() {
        let mut bob = HeadBob::default();
        let enabled = Settings::default().head_bob;
        for _ in 0..120 {
            assert_eq!(bob.offset(enabled, true, 1.0 / 60.0), 0.0);
        }
    }

    /// 開啟時只有在移動才晃：上下振幅 3 公分、每秒 1.8 次；停下來就回到眼睛高度。
    #[test]
    fn head_bob_only_when_moving() {
        let mut bob = HeadBob::default();
        for _ in 0..60 {
            assert_eq!(bob.offset(true, false, 1.0 / 60.0), 0.0);
        }
        let mut peak: f32 = 0.0;
        let mut ups = 0;
        let mut prev = 0.0;
        for _ in 0..600 {
            let y = bob.offset(true, true, 1.0 / 60.0);
            peak = peak.max(y.abs());
            if prev <= 0.0 && y > 0.0 {
                ups += 1;
            }
            prev = y;
        }
        assert!((peak - 0.03).abs() < 1e-3, "振幅 {peak}");
        // 10 秒、每秒 1.8 次：約 18 次由下往上。
        assert!((17..=19).contains(&ups), "{ups} 次");
        assert_eq!(bob.offset(true, false, 1.0 / 60.0), 0.0);
    }

    /// 輪椅的手整個落在畫面內：設定的視野角最窄 70° 到最寬 100°，16:9 與 21:9 的視窗都看得到，手的中心在畫面下半部。
    #[test]
    fn wheelchair_hands_on_screen() {
        for h_deg in [70.0f32, 85.0, 100.0] {
            for aspect in [16.0 / 9.0, 21.0 / 9.0] {
                let h = h_deg.to_radians();
                let tan_x = (h / 2.0).tan();
                let tan_y = (vertical_fov(h, aspect) / 2.0).tan();
                for c in hand_centers() {
                    let d = -c.z;
                    assert!(d > 0.0, "手要在鏡頭前方：{c}");
                    let x = (c.x.abs() + HAND_RADIUS) / d;
                    let y_bottom = (c.y - HAND_RADIUS) / d;
                    assert!(x < tan_x, "{h_deg}°、比例 {aspect}：手 {c} 超出左右邊");
                    assert!(
                        y_bottom > -tan_y,
                        "{h_deg}°、比例 {aspect}：手 {c} 超出下緣"
                    );
                    assert!(c.y < 0.0, "手應在畫面下半部：{c}");
                }
            }
        }
    }

    /// 手與手輪圈都收在輪椅的身體半徑內：每一點離鏡頭的地面距離 √(x²+z²) 加上粗細都小於 0.45 公尺，
    /// 頂到機車或牆時不會穿進去。
    #[test]
    fn wheelchair_hands_inside_body() {
        let reach = stay_alive_core::pedestrian::Profile::WHEELCHAIR.radius;
        let ground = |p: Vec3| Vec2::new(p.x, p.z).length();
        for p in rim_points() {
            let d = ground(p) + RIM_TUBE;
            assert!(d < reach, "手輪圈 {p} 離鏡頭 {d} 公尺");
        }
        for c in hand_centers() {
            let d = ground(c) + HAND_RADIUS;
            assert!(d < reach, "手 {c} 離鏡頭 {d} 公尺");
        }
    }

    /// 手輪圈只是手握著的一小段，不高過手；整段在鏡頭前方、投影在畫面中線以下（不會浮在視線高度）。
    #[test]
    fn wheelchair_rim_stays_below_hands() {
        let hand_y = hand_centers()[0].y;
        for p in rim_points() {
            assert!(p.z < 0.0, "手輪圈 {p} 要在鏡頭前方");
            assert!(p.y + RIM_TUBE < 0.0, "手輪圈 {p} 投影越過畫面中線");
            assert!(p.y <= hand_y + 1e-5, "手輪圈 {p} 高過手（{hand_y}）");
        }
    }

    #[test]
    fn vertical_fov_conversion() {
        let h = 85f32.to_radians();
        assert!((vertical_fov(h, 1.0) - h).abs() < 1e-5);
        let v = vertical_fov(h, 16.0 / 9.0).to_degrees();
        // 2·atan(tan(42.5°) / (16/9)) = 54.53°。
        assert!((v - 54.53).abs() < 0.2, "16:9 的垂直視角：{v}°");
    }
}

//! 第一人稱鏡頭與座標換算。

use crate::screens::{DeathTimer, FALL_SECS};
use crate::sim_plugin::{Round, SimStep, SimWorld};
use crate::state::AppState;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use stay_alive_core::geom::V2;
use stay_alive_core::vision::FOV;

/// 眼睛高度（公尺）。
pub const EYE_HEIGHT: f32 = 1.6;
/// 倒地後的眼睛高度（公尺）。
const FALLEN_HEIGHT: f32 = 0.25;
/// 倒地時鏡頭往側邊滾的角度（弧度）。
const FALL_ROLL: f32 = 1.4;

/// 鏡頭仰角（弧度），只來自滑鼠，不進模擬。
#[derive(Resource, Default)]
pub(crate) struct CameraPitch(pub f32);

/// 玩家的第一人稱鏡頭。
#[derive(Component)]
pub(crate) struct PlayerCamera;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<CameraPitch>()
        .add_systems(Startup, spawn_camera)
        .add_systems(
            Update,
            (
                reset_pitch.run_if(resource_changed::<Round>),
                follow_ped.after(SimStep),
                fit_fov,
            )
                .chain(),
        );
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
    ));
}

fn reset_pitch(mut pitch: ResMut<CameraPitch>) {
    pitch.0 = 0.0;
}

/// 鏡頭跟著行人；死亡時在 FALL_SECS 內往側邊倒下。
fn follow_ped(
    world: Res<SimWorld>,
    pitch: Res<CameraPitch>,
    state: Res<State<AppState>>,
    death: Res<DeathTimer>,
    mut cams: Query<&mut Transform, With<PlayerCamera>>,
) {
    let ped = &world.0.ped;
    let (height, roll) = if *state.get() == AppState::Dead {
        let k = (death.0 / FALL_SECS).min(1.0);
        let k = k * k;
        (EYE_HEIGHT + (FALLEN_HEIGHT - EYE_HEIGHT) * k, FALL_ROLL * k)
    } else {
        (EYE_HEIGHT, 0.0)
    };
    for mut t in &mut cams {
        t.translation = ground_to_world(ped.pos, height);
        t.rotation =
            yaw_to_rotation(ped.yaw) * Quat::from_rotation_x(pitch.0) * Quat::from_rotation_z(roll);
    }
}

/// 視窗比例改變時，依水平 FOV 重算垂直 FOV。
fn fit_fov(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut projections: Query<&mut Projection, With<PlayerCamera>>,
) {
    let Ok(win) = windows.single() else {
        return;
    };
    let aspect = win.width() / win.height();
    if !(aspect.is_finite() && aspect > 0.0) {
        return;
    }
    let fov = vertical_fov(FOV, aspect);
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

    #[test]
    fn vertical_fov_conversion() {
        let h = 85f32.to_radians();
        assert!((vertical_fov(h, 1.0) - h).abs() < 1e-5);
        let v = vertical_fov(h, 16.0 / 9.0).to_degrees();
        // 2·atan(tan(42.5°) / (16/9)) = 54.53°。
        assert!((v - 54.53).abs() < 0.2, "16:9 的垂直視角：{v}°");
    }
}

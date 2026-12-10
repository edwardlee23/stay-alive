//! 視野：水平視角錐、距離與遮蔽判定。

use crate::geom::{Obb, Rect, V2, angle_diff, segment_hits_rect};

/// 預設的水平視角（弧度）：85 度。關卡與機器人測試都用它；玩家在設定裡改視野角時，World 改用設定的值。
pub const FOV: f32 = 85.0 * std::f32::consts::PI / 180.0;
/// 可見距離（公尺）。
pub const RANGE: f32 = 40.0;

/// 目標中心或四角任一點：在 RANGE 內、位於水平視角 fov（弧度）的視角錐內、且與眼睛的連線不被任何遮蔽物擋住，就算看得到。
pub fn can_see(eye: V2, look: f32, fov: f32, target: &Obb, occluders: &[Rect]) -> bool {
    let corners = target.corners();
    let points = [
        target.center,
        corners[0],
        corners[1],
        corners[2],
        corners[3],
    ];
    points.iter().any(|&p| {
        let d = p - eye;
        d.len() <= RANGE
            && angle_diff(d.angle(), look).abs() <= fov / 2.0
            && !occluders.iter().any(|r| segment_hits_rect(eye, p, r))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: V2 = V2::new(0.0, 0.0);

    fn car_at(x: f32, y: f32) -> Obb {
        Obb {
            center: V2::new(x, y),
            half: V2::new(2.2, 0.9),
            angle: 0.0,
        }
    }

    fn wall(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: V2::new(x0, y0),
            max: V2::new(x1, y1),
        }
    }

    #[test]
    fn 正前方看得到() {
        assert!(can_see(EYE, 0.0, FOV, &car_at(10.0, 0.0), &[]));
    }

    #[test]
    fn 正後方看不到() {
        assert!(!can_see(EYE, 0.0, FOV, &car_at(-10.0, 0.0), &[]));
    }

    #[test]
    fn 超出距離看不到() {
        assert!(!can_see(EYE, 0.0, FOV, &car_at(50.0, 0.0), &[]));
    }

    #[test]
    fn 大牆完全擋住看不到() {
        let w = wall(5.0, -10.0, 6.0, 10.0);
        assert!(!can_see(EYE, 0.0, FOV, &car_at(10.0, 0.0), &[w]));
    }

    #[test]
    fn 只擋住中心但一角露出看得到() {
        let w = wall(5.0, -0.3, 6.0, 0.3);
        assert!(can_see(EYE, 0.0, FOV, &car_at(10.0, 0.0), &[w]));
    }

    /// 車在 40 度方向：85 度視野看得到，70 度視野（半角 35 度）看不到。
    #[test]
    fn narrow_fov_hides_side_target() {
        let a = 40.0_f32.to_radians();
        let p = V2::from_angle(a) * 30.0;
        let car = car_at(p.x, p.y);
        assert!(can_see(EYE, 0.0, 85f32.to_radians(), &car, &[]));
        assert!(!can_see(EYE, 0.0, 70f32.to_radians(), &car, &[]));
    }

    #[test]
    fn 五十度側邊四角都在視角外看不到() {
        let a = 50.0_f32.to_radians();
        let p = V2::from_angle(a) * 30.0;
        assert!(!can_see(EYE, 0.0, FOV, &car_at(p.x, p.y), &[]));
    }
}

//! 視野：水平視角錐、距離與遮蔽判定；夜間關卡另有路燈與車燈的照明判定（見 docs/superpowers/specs/2026-12-11-night-level-design.md）。

use crate::geom::{Obb, Rect, V2, angle_diff, segment_hits_rect};
use serde::Deserialize;

/// 預設的水平視角（弧度）：85 度。關卡與機器人測試都用它；玩家在設定裡改視野角時，World 改用設定的值。
pub const FOV: f32 = 85.0 * std::f32::consts::PI / 180.0;
/// 可見距離（公尺）。
pub const RANGE: f32 = 40.0;
/// 夜間行人看車的距離（公尺）：車開著頭燈與尾燈，比白天的 RANGE 看得遠。遊戲參數，不出現在畫面上。
pub const NIGHT_CAR_RANGE: f32 = 80.0;
/// 車燈照得到、駕駛認得出深色衣服行人的距離（公尺，從前保險桿算起）。
/// 遊戲參數：扣掉禮讓時停在斑馬線前的 1.5 公尺（vehicle 的 YIELD_MARGIN），只剩 13.5 公尺可煞，
/// 比 13 m/s（約時速 47 公里）以 MAX_DECEL 煞車要的約 14.1 公尺短，第 10 關的車都停不住。畫面與數據頁都不寫這個數字。
pub const HEADLIGHT_REACH: f32 = 15.0;
/// 車燈往兩側張開的半角（弧度）：20 度。
pub const HEADLIGHT_HALF_ANGLE: f32 = 20.0 * std::f32::consts::PI / 180.0;

/// 一盞路燈：照亮地面上 pos 為圓心、radius 公尺內的圓。壞掉的（broken）只畫燈桿，不照亮。
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct StreetLight {
    pub pos: V2,
    pub radius: f32,
    #[serde(default)]
    pub broken: bool,
}

/// 地面上的點 p 在任一盞沒壞的路燈照亮範圍內。
pub fn under_street_light(p: V2, lights: &[StreetLight]) -> bool {
    lights
        .iter()
        .any(|l| !l.broken && (p - l.pos).len() <= l.radius)
}

/// 地面上的點 p 在車 car 的車燈範圍內：前保險桿往前 HEADLIGHT_REACH 公尺內，
/// 橫向從車寬開始、往前每公尺兩側各張開 tan(HEADLIGHT_HALF_ANGLE)。車燈跟著車頭方向。
pub fn in_headlights(car: &Obb, p: V2) -> bool {
    let fwd = V2::from_angle(car.angle);
    let left = V2::from_angle(car.angle + std::f32::consts::FRAC_PI_2);
    let d = p - car.center;
    let along = d.dot(fwd) - car.half.x;
    let lateral = d.dot(left).abs();
    along > 0.0
        && along <= HEADLIGHT_REACH
        && lateral <= car.half.y + along * HEADLIGHT_HALF_ANGLE.tan()
}

/// 夜間駕駛看得到地面上的點 p（行人）需要它被照亮：站在亮著的路燈下，或在這台車自己的車燈範圍內。
/// 別台車的車燈不算。死角與遮擋另外判斷（見 Vehicle::driver_sees）。
pub fn lit_for_driver(car: &Obb, p: V2, lights: &[StreetLight]) -> bool {
    under_street_light(p, lights) || in_headlights(car, p)
}

/// 目標中心或四角任一點：在 RANGE 內、位於水平視角 fov（弧度）的視角錐內、且與眼睛的連線不被任何遮蔽物擋住，就算看得到。
pub fn can_see(eye: V2, look: f32, fov: f32, target: &Obb, occluders: &[Rect]) -> bool {
    can_see_within(eye, look, fov, target, occluders, RANGE)
}

/// 同 can_see，可見距離改成 range 公尺（夜間看車燈用 NIGHT_CAR_RANGE）。
pub fn can_see_within(
    eye: V2,
    look: f32,
    fov: f32,
    target: &Obb,
    occluders: &[Rect],
    range: f32,
) -> bool {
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
        d.len() <= range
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

    fn lamp(x: f32, y: f32, broken: bool) -> StreetLight {
        StreetLight {
            pos: V2::new(x, y),
            radius: 6.0,
            broken,
        }
    }

    /// 車在原點朝東，前保險桿在 x = 2.2。同一個方向（正前方）上，車燈照不到的暗處看不到，
    /// 站到亮著的路燈下就看得到；路燈壞了照樣看不到。
    #[test]
    fn 暗處看不到_路燈下看得到() {
        let car = car_at(0.0, 0.0);
        let far = V2::new(25.0, 0.0);
        assert!(!lit_for_driver(&car, far, &[]), "車燈照不到 22.8 公尺外");
        assert!(lit_for_driver(&car, far, &[lamp(25.0, 2.0, false)]));
        assert!(
            !lit_for_driver(&car, far, &[lamp(25.0, 2.0, true)]),
            "壞掉的路燈不照亮"
        );
    }

    /// 同一個方向，近到車燈照得到就看得到。
    #[test]
    fn 車燈照到看得到() {
        let car = car_at(0.0, 0.0);
        assert!(lit_for_driver(&car, V2::new(12.0, 0.0), &[]));
        assert!(in_headlights(
            &car,
            V2::new(2.2 + HEADLIGHT_REACH - 0.1, 0.0)
        ));
        assert!(!in_headlights(
            &car,
            V2::new(2.2 + HEADLIGHT_REACH + 0.1, 0.0)
        ));
    }

    /// 車燈只照前方的梯形：太偏旁邊或在車後面都照不到。
    #[test]
    fn 車燈照不到旁邊與車後() {
        let car = car_at(0.0, 0.0);
        assert!(!in_headlights(&car, V2::new(10.0, 8.0)));
        assert!(!in_headlights(&car, V2::new(-5.0, 0.0)));
        // 車身旁邊、還沒到前保險桿的位置也是暗的。
        assert!(!in_headlights(&car, V2::new(1.0, 1.5)));
        // 車燈跟著車頭轉：朝北的車照北邊。
        let north = Obb {
            center: V2::new(0.0, 0.0),
            half: V2::new(2.2, 0.9),
            angle: std::f32::consts::FRAC_PI_2,
        };
        assert!(in_headlights(&north, V2::new(0.0, 10.0)));
        assert!(!in_headlights(&north, V2::new(10.0, 0.0)));
    }

    /// 夜間行人看車靠車燈：60 公尺外白天的距離看不到，夜間的距離看得到。
    #[test]
    fn 夜間看車燈看得比較遠() {
        let car = car_at(60.0, 0.0);
        assert!(!can_see(EYE, 0.0, FOV, &car, &[]));
        assert!(can_see_within(EYE, 0.0, FOV, &car, &[], NIGHT_CAR_RANGE));
        assert!(!can_see_within(
            EYE,
            0.0,
            FOV,
            &car_at(90.0, 0.0),
            &[],
            NIGHT_CAR_RANGE
        ));
    }

    #[test]
    fn 五十度側邊四角都在視角外看不到() {
        let a = 50.0_f32.to_radians();
        let p = V2::from_angle(a) * 30.0;
        assert!(!can_see(EYE, 0.0, FOV, &car_at(p.x, p.y), &[]));
    }
}

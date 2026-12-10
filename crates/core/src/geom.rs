//! 地面平面幾何。座標 (x, y)，y 朝北，單位公尺。

use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};

/// 地面平面上的二維向量（公尺）。
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

impl V2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// 長度。
    pub fn len(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// 單位向量；零向量回傳零向量。
    pub fn norm(self) -> Self {
        let l = self.len();
        if l == 0.0 {
            Self::default()
        } else {
            Self::new(self.x / l, self.y / l)
        }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// 與 +x 軸的夾角（弧度，atan2）。
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }

    /// 角度 a（弧度）方向的單位向量。
    pub fn from_angle(a: f32) -> Self {
        Self::new(a.cos(), a.sin())
    }
}

impl Add for V2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for V2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f32> for V2 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k)
    }
}

/// 軸對齊矩形（公尺）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub min: V2,
    pub max: V2,
}

impl Rect {
    /// 點在矩形內（含邊界）。
    pub fn contains(&self, p: V2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    /// 四邊各向外擴 m 公尺（m 為負則內縮）。
    pub fn expand(&self, m: f32) -> Rect {
        Rect {
            min: V2::new(self.min.x - m, self.min.y - m),
            max: V2::new(self.max.x + m, self.max.y + m),
        }
    }

    pub fn center(&self) -> V2 {
        (self.min + self.max) * 0.5
    }

    /// 四個角，依 (min.x, min.y)、(max.x, min.y)、(max.x, max.y)、(min.x, max.y) 順序。
    pub fn corners(&self) -> [V2; 4] {
        [
            self.min,
            V2::new(self.max.x, self.min.y),
            self.max,
            V2::new(self.min.x, self.max.y),
        ]
    }
}

/// 有方向的矩形：中心、半長寬（沿自身 x、y 軸）、旋轉角（弧度）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obb {
    pub center: V2,
    pub half: V2,
    pub angle: f32,
}

impl Obb {
    /// 四個角（世界座標），依 (-,-)、(+,-)、(+,+)、(-,+) 順序。
    pub fn corners(&self) -> [V2; 4] {
        let ax = V2::from_angle(self.angle) * self.half.x;
        let ay = V2::from_angle(self.angle + std::f32::consts::FRAC_PI_2) * self.half.y;
        [
            self.center - ax - ay,
            self.center + ax - ay,
            self.center + ax + ay,
            self.center - ax + ay,
        ]
    }
}

/// 圓（圓心 c、半徑 r）是否與 OBB 相交（相切算相交）。
pub fn circle_hits_obb(c: V2, r: f32, o: &Obb) -> bool {
    let d = c - o.center;
    let (s, k) = (-o.angle).sin_cos();
    // 轉到 OBB 的區域座標。
    let local = V2::new(d.x * k - d.y * s, d.x * s + d.y * k);
    let nearest = V2::new(
        local.x.clamp(-o.half.x, o.half.x),
        local.y.clamp(-o.half.y, o.half.y),
    );
    let diff = local - nearest;
    diff.dot(diff) <= r * r
}

/// OBB 是否與軸對齊矩形相交（分離軸法；相切算相交）。
pub fn obb_hits_rect(o: &Obb, r: &Rect) -> bool {
    let rc = r.corners();
    let oc = o.corners();
    let axes = [
        V2::new(1.0, 0.0),
        V2::new(0.0, 1.0),
        V2::from_angle(o.angle),
        V2::from_angle(o.angle + std::f32::consts::FRAC_PI_2),
    ];
    axes.iter().all(|&axis| {
        let span = |pts: &[V2; 4]| {
            pts.iter()
                .map(|p| p.dot(axis))
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| {
                    (lo.min(d), hi.max(d))
                })
        };
        let ((a0, a1), (b0, b1)) = (span(&oc), span(&rc));
        a0 <= b1 && b0 <= a1
    })
}

/// 兩個 OBB 是否相交（分離軸法；相切算相交）。
pub fn obb_hits_obb(a: &Obb, b: &Obb) -> bool {
    let (ac, bc) = (a.corners(), b.corners());
    let axes = [
        V2::from_angle(a.angle),
        V2::from_angle(a.angle + std::f32::consts::FRAC_PI_2),
        V2::from_angle(b.angle),
        V2::from_angle(b.angle + std::f32::consts::FRAC_PI_2),
    ];
    axes.iter().all(|&axis| {
        let span = |pts: &[V2; 4]| {
            pts.iter()
                .map(|p| p.dot(axis))
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), d| {
                    (lo.min(d), hi.max(d))
                })
        };
        let ((a0, a1), (b0, b1)) = (span(&ac), span(&bc));
        a0 <= b1 && b0 <= a1
    })
}

/// 線段 a→b 是否與矩形相交（slab 法；端點在內也算）。
pub fn segment_hits_rect(a: V2, b: V2, r: &Rect) -> bool {
    let d = b - a;
    let (mut t0, mut t1) = (0.0_f32, 1.0_f32);
    for (p, dp, lo, hi) in [(a.x, d.x, r.min.x, r.max.x), (a.y, d.y, r.min.y, r.max.y)] {
        if dp == 0.0 {
            if p < lo || p > hi {
                return false;
            }
        } else {
            let (ta, tb) = ((lo - p) / dp, (hi - p) / dp);
            t0 = t0.max(ta.min(tb));
            t1 = t1.min(ta.max(tb));
            if t0 > t1 {
                return false;
            }
        }
    }
    true
}

/// a - b 換算到 (-π, π]（弧度）。
pub fn angle_diff(a: f32, b: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let d = (a - b).rem_euclid(TAU);
    if d > PI { d - TAU } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_basics() {
        let a = V2::new(3.0, 4.0);
        assert_eq!(a.len(), 5.0);
        assert_eq!(a.norm(), V2::new(0.6, 0.8));
        assert_eq!(V2::default().norm(), V2::default());
        assert!((V2::from_angle(std::f32::consts::FRAC_PI_2) - V2::new(0.0, 1.0)).len() < 1e-6);
        assert_eq!((a + V2::new(1.0, 1.0)) * 2.0, V2::new(8.0, 10.0));
    }

    #[test]
    fn obb_obb() {
        let a = Obb {
            center: V2::new(0.0, 0.0),
            half: V2::new(2.0, 1.0),
            angle: 0.0,
        };
        let at = |x: f32, y: f32, angle: f32| Obb {
            center: V2::new(x, y),
            half: V2::new(2.0, 1.0),
            angle,
        };
        assert!(obb_hits_obb(&a, &at(3.9, 0.0, 0.0)));
        assert!(!obb_hits_obb(&a, &at(4.1, 0.0, 0.0)));
        // 轉 45° 的車角伸進來。
        assert!(obb_hits_obb(&a, &at(4.0, 0.0, std::f32::consts::FRAC_PI_4)));
        // 只看 a 的軸會誤判相交：斜放、角對角但沒碰到。
        assert!(!obb_hits_obb(
            &a,
            &at(3.5, 2.6, std::f32::consts::FRAC_PI_4)
        ));
        assert!(obb_hits_obb(&a, &at(0.0, 2.0, std::f32::consts::FRAC_PI_2)));
    }

    #[test]
    fn circle_obb() {
        let o = Obb {
            center: V2::new(0.0, 0.0),
            half: V2::new(2.0, 1.0),
            angle: 0.0,
        };
        assert!(circle_hits_obb(V2::new(2.2, 0.0), 0.3, &o));
        assert!(!circle_hits_obb(V2::new(2.4, 0.0), 0.3, &o));
        let r = Obb {
            angle: std::f32::consts::FRAC_PI_2,
            ..o
        };
        assert!(circle_hits_obb(V2::new(0.0, 2.2), 0.3, &r));
        assert!(!circle_hits_obb(V2::new(2.2, 0.0), 0.3, &r));
    }

    #[test]
    fn segment_rect() {
        let r = Rect {
            min: V2::new(-1.0, -1.0),
            max: V2::new(1.0, 1.0),
        };
        assert!(segment_hits_rect(V2::new(-5.0, 0.0), V2::new(5.0, 0.0), &r));
        assert!(!segment_hits_rect(
            V2::new(-5.0, 2.0),
            V2::new(5.0, 2.0),
            &r
        ));
        assert!(segment_hits_rect(V2::new(0.0, 0.0), V2::new(0.5, 0.5), &r));
        assert!(!segment_hits_rect(
            V2::new(-5.0, 0.0),
            V2::new(-2.0, 0.0),
            &r
        ));
    }

    #[test]
    fn angle_wraps() {
        use std::f32::consts::PI;
        assert!((angle_diff(0.1, 2.0 * PI - 0.1) - 0.2).abs() < 1e-5);
        assert!((angle_diff(-3.0, 3.0) - (2.0 * PI - 6.0)).abs() < 1e-5);
    }

    #[test]
    fn obb_rect() {
        let r = Rect {
            min: V2::new(0.0, 0.0),
            max: V2::new(4.0, 2.0),
        };
        let at = |x: f32, y: f32, angle: f32| Obb {
            center: V2::new(x, y),
            half: V2::new(2.0, 0.5),
            angle,
        };
        // 重疊、完全在外、相切。
        assert!(obb_hits_rect(&at(2.0, 1.0, 0.0), &r));
        assert!(!obb_hits_rect(&at(7.0, 1.0, 0.0), &r));
        assert!(obb_hits_rect(&at(6.0, 1.0, 0.0), &r));
        // 轉 45 度後外接矩形與 r 重疊，但沿 OBB 自身的軸分離。
        let tilted = at(5.2, 3.2, -std::f32::consts::FRAC_PI_4);
        assert!(!obb_hits_rect(&tilted, &r));
        // 直立的 OBB 從上方插進矩形。
        assert!(obb_hits_rect(
            &at(1.0, 3.5, std::f32::consts::FRAC_PI_2),
            &r
        ));
        // 矩形整個在 OBB 裡面。
        let big = Obb {
            center: V2::new(2.0, 1.0),
            half: V2::new(10.0, 10.0),
            angle: 0.3,
        };
        assert!(obb_hits_rect(&big, &r));
    }

    #[test]
    fn rect_basics() {
        let r = Rect {
            min: V2::new(0.0, 0.0),
            max: V2::new(4.0, 2.0),
        };
        assert!(r.contains(V2::new(1.0, 1.0)));
        assert!(!r.contains(V2::new(5.0, 1.0)));
        assert_eq!(r.center(), V2::new(2.0, 1.0));
        assert_eq!(r.expand(1.0).min, V2::new(-1.0, -1.0));
        assert_eq!(r.expand(1.0).max, V2::new(5.0, 3.0));
    }
}

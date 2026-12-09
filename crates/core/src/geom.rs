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
}

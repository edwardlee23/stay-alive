//! 可重現的亂數（xorshift64*），同一個 seed 永遠產生同一個序列。

/// xorshift64* 亂數產生器。
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// seed 為 0 時換成固定的非零常數（xorshift 的狀態不能為 0）。
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// [0, 1) 的 f32（取高 24 位元，剛好是 f32 的尾數精度）。
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// [a, b] 的 f32：next_f32 是 [0, 1)，但乘上 (b - a) 再加 a 的浮點捨入可能剛好得到 b
    /// （例如 6 + 6·(1 - 2^-24) 算出 12）。
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_reproducible() {
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        for _ in 0..100 {
            let x = a.next_f32();
            assert_eq!(x, b.next_f32());
            assert!((0.0..1.0).contains(&x));
        }
        let mut z = Rng::new(0);
        assert_ne!(z.next_u64(), 0);
    }

    #[test]
    fn rng_range() {
        let mut r = Rng::new(3);
        for _ in 0..100 {
            // 閉區間：浮點捨入可能剛好得到 b（見 Rng::range 的註解）。
            assert!((2.0..=5.0).contains(&r.range(2.0, 5.0)));
        }
    }
}

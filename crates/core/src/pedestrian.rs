//! 行人（玩家）的移動與轉頭：轉頭有速率上限，移動時以圓與障礙、地圖邊界碰撞。

use crate::geom::{Rect, V2};

/// 行人的身體與行動能力。
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    /// 步行速度（公尺／秒）。
    pub walk_speed: f32,
    /// 轉頭速度上限（弧度／秒），限制滑鼠轉頭的速度。
    pub turn_speed: f32,
    /// 身體半徑（公尺）。
    pub radius: f32,
    /// 眼睛高度（公尺）：站著 1.6，坐輪椅較低。只影響畫面的鏡頭高度。
    pub eye_height: f32,
    /// 上下不了沒有斜坡的高低差（關卡的 curbs 當牆）：輪椅。其他人跨得過路緣。
    pub needs_ramp: bool,
}

impl Profile {
    /// 一般成年人。
    pub const ADULT: Profile = Profile {
        walk_speed: 1.4,
        turn_speed: 6.0,
        radius: 0.3,
        eye_height: 1.6,
        needs_ramp: false,
    };

    /// 長輩（劇情第一章）：閃爍秒數依法以每秒 1 公尺算，長輩走不到；高雄對長者路口改用 0.8。
    pub const ELDER: Profile = Profile {
        walk_speed: 0.8,
        turn_speed: 1.5,
        radius: 0.3,
        eye_height: 1.6,
        needs_ramp: false,
    };

    /// 推嬰兒車的家長（劇情第二章）：連嬰兒車算進身體（寬 0.8 公尺），騎樓裡 0.7 公尺的縫擠不過去。
    pub const PARENT: Profile = Profile {
        walk_speed: 1.1,
        turn_speed: 4.0,
        radius: 0.4,
        eye_height: 1.6,
        needs_ramp: false,
    };

    /// 學生（劇情第三章）：身體和成年人一樣，另有手機分心（見 `World::with_phone`，只影響畫面與眼神接觸）。
    pub const STUDENT: Profile = Profile::ADULT;

    /// 輪椅使用者（劇情第四章）：連輪椅算進身體寬 0.9 公尺（市區道路無障礙坡道的最小淨寬），比嬰兒車寬；
    /// 自己推輪椅，速度取每秒 1 公尺；轉向要轉整台輪椅，比走路慢；坐著，眼睛高度約 1.2 公尺。
    /// 上下不了沒有斜坡的路緣與騎樓高低差，只能從斜坡進出。
    pub const WHEELCHAIR: Profile = Profile {
        walk_speed: 1.0,
        turn_speed: 2.0,
        radius: 0.45,
        eye_height: 1.2,
        needs_ramp: true,
    };
}

/// 一步的操作輸入。
#[derive(Clone, Copy, Debug, Default)]
pub struct PedInput {
    /// 前進（+1）或後退（-1），範圍 [-1, 1]。
    pub forward: f32,
    /// 往右（+1）或往左（-1）平移，範圍 [-1, 1]。
    pub strafe: f32,
    /// 這一步想轉的角度（弧度），正值往左（逆時針）；來自滑鼠或 Q/E。
    pub turn: f32,
    /// 收起手機（F）；手機沒拿起來時沒有作用。
    pub put_phone_away: bool,
}

/// 行人。
#[derive(Clone, Debug)]
pub struct Pedestrian {
    pub pos: V2,
    /// 朝向（弧度），0 = 朝東。
    pub yaw: f32,
    pub profile: Profile,
}

/// 圓心 c、半徑 r 的圓是否碰到 blocked 或超出 size 大小的地圖。
fn collides(c: V2, r: f32, size: V2, blocked: &[Rect]) -> bool {
    if c.x < r || c.x > size.x - r || c.y < r || c.y > size.y - r {
        return true;
    }
    blocked.iter().any(|b| {
        let nearest = V2::new(c.x.clamp(b.min.x, b.max.x), c.y.clamp(b.min.y, b.max.y));
        (c - nearest).len() < r
    })
}

impl Pedestrian {
    pub fn new(pos: V2, yaw: f32, profile: Profile) -> Self {
        Self { pos, yaw, profile }
    }

    /// 前進一步：先轉向，再依輸入移動（x、y 軸分開試，被擋的軸取消）。
    pub fn step(&mut self, dt: f32, input: &PedInput, size: V2, blocked: &[Rect]) {
        self.step_scaled(dt, input, size, blocked, 1.0);
    }

    /// 同 `step`，但步速乘上 speed_scale（目前手機不減速，PHONE_SLOWDOWN = 1.0，保留供調整）；轉頭速度不變。
    pub fn step_scaled(
        &mut self,
        dt: f32,
        input: &PedInput,
        size: V2,
        blocked: &[Rect],
        speed_scale: f32,
    ) {
        let max_turn = self.profile.turn_speed * dt;
        self.yaw += input.turn.clamp(-max_turn, max_turn);

        let dir = V2::from_angle(self.yaw) * input.forward
            + V2::from_angle(self.yaw - std::f32::consts::FRAC_PI_2) * input.strafe;
        let dir = if dir.len() > 1.0 { dir.norm() } else { dir };
        let delta = dir * (self.profile.walk_speed * speed_scale * dt);

        let r = self.profile.radius;
        let tx = V2::new(self.pos.x + delta.x, self.pos.y);
        if !collides(tx, r, size, blocked) {
            self.pos = tx;
        }
        let ty = V2::new(self.pos.x, self.pos.y + delta.y);
        if !collides(ty, r, size, blocked) {
            self.pos = ty;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::Rng;

    const DT: f32 = 1.0 / 60.0;

    fn ped_at(x: f32, y: f32) -> Pedestrian {
        Pedestrian::new(V2::new(x, y), 0.0, Profile::ADULT)
    }

    #[test]
    fn walks_at_profile_speed() {
        let size = V2::new(40.0, 40.0);
        let mut p = ped_at(5.0, 20.0);
        let fwd = PedInput {
            forward: 1.0,
            ..Default::default()
        };
        for _ in 0..60 {
            p.step(DT, &fwd, size, &[]);
        }
        assert!((p.pos.x - 5.0 - 1.4).abs() < 0.01, "x = {}", p.pos.x);

        let mut q = ped_at(5.0, 20.0);
        let diag = PedInput {
            forward: 1.0,
            strafe: 1.0,
            ..Default::default()
        };
        for _ in 0..60 {
            q.step(DT, &diag, size, &[]);
        }
        let moved = (q.pos - V2::new(5.0, 20.0)).len();
        assert!((moved - 1.4).abs() < 0.01, "moved = {moved}");
    }

    #[test]
    fn turn_is_rate_limited() {
        let size = V2::new(40.0, 40.0);
        let mut p = ped_at(20.0, 20.0);
        let turn = PedInput {
            turn: 1.0,
            ..Default::default()
        };
        p.step(DT, &turn, size, &[]);
        assert!((p.yaw - 6.0 * DT).abs() < 1e-6, "yaw = {}", p.yaw);

        let mut q = ped_at(20.0, 20.0);
        let right = PedInput {
            strafe: 1.0,
            ..Default::default()
        };
        q.step(DT, &right, size, &[]);
        assert!(q.pos.y < 20.0 && (q.pos.x - 20.0).abs() < 1e-5);
    }

    #[test]
    fn pedestrian_never_enters_blocked_or_leaves_map() {
        let size = V2::new(40.0, 40.0);
        let blocked = [Rect {
            min: V2::new(15.0, 15.0),
            max: V2::new(25.0, 25.0),
        }];
        let mut rng = Rng::new(3);
        // 從障礙旁出發，轉頭偏向障礙中心，隨機走動才會一直撞上障礙的邊與角。
        let mut p = ped_at(14.0, 20.0);
        let r = p.profile.radius;
        let center = V2::new(20.0, 20.0);
        let mut input = PedInput::default();
        // 因碰到障礙而被取消移動的步數：同一步不帶障礙會走到別處，就是被障礙擋下。
        let mut blocked_steps = 0;
        for i in 0..10_000 {
            if i % 30 == 0 {
                input = PedInput {
                    forward: rng.range(-0.2, 1.0),
                    strafe: rng.range(-1.0, 1.0),
                    ..Default::default()
                };
            }
            input.turn =
                crate::geom::angle_diff((center - p.pos).angle(), p.yaw) + rng.range(-0.5, 0.5);
            let mut free = p.clone();
            free.step(DT, &input, size, &[]);
            p.step(DT, &input, size, &blocked);
            if free.pos != p.pos {
                blocked_steps += 1;
            }
            for b in &blocked {
                let n = V2::new(
                    p.pos.x.clamp(b.min.x, b.max.x),
                    p.pos.y.clamp(b.min.y, b.max.y),
                );
                assert!(
                    (p.pos - n).len() >= r - 1e-4,
                    "step {i}: 進入障礙 {:?}",
                    p.pos
                );
            }
            assert!(
                p.pos.x >= r && p.pos.x <= 40.0 - r,
                "step {i}: x 出界 {}",
                p.pos.x
            );
            assert!(
                p.pos.y >= r && p.pos.y <= 40.0 - r,
                "step {i}: y 出界 {}",
                p.pos.y
            );
        }
        assert!(blocked_steps > 0, "隨機走動從未碰到障礙，測試等於空轉");
    }

    #[test]
    fn diagonal_into_wall_slides_along_it() {
        let size = V2::new(40.0, 40.0);
        let blocked = [Rect {
            min: V2::new(15.0, 15.0),
            max: V2::new(25.0, 25.0),
        }];
        // 身體右緣離牆 0.01 公尺，朝東北斜走：x 軸被牆擋住，y 軸照常滑動。
        let start = V2::new(15.0 - 0.3 - 0.01, 20.0);
        let diag = PedInput {
            forward: 1.0,
            ..Default::default()
        };
        let mut p = Pedestrian::new(start, std::f32::consts::FRAC_PI_4, Profile::ADULT);
        let mut free = p.clone();
        for _ in 0..60 {
            p.step(DT, &diag, size, &blocked);
            free.step(DT, &diag, size, &[]);
        }
        let slide = 1.4 * std::f32::consts::FRAC_1_SQRT_2;
        assert!(
            free.pos.x - start.x > 0.9,
            "對照組應該往東走：{:?}",
            free.pos
        );
        assert!(p.pos.x <= 15.0 - 0.3 + 1e-4, "x 應被牆擋住：{:?}", p.pos);
        assert!(
            (p.pos.y - start.y - slide).abs() < 0.01,
            "y 應照常滑動：{:?}",
            p.pos
        );
    }
}

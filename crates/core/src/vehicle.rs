//! 車輛：沿路線行駛，依號誌、行人與前車停等。

use crate::death::DeathKind;
use crate::geom::{Obb, Rect, V2};
use crate::level::{Spawner, VehicleKind};
use crate::signal::CarLight;

const ACCEL: f32 = 3.0;
/// 最大減速度（公尺/秒²）。
pub const MAX_DECEL: f32 = 6.0;
/// 號誌：離停止線多近才開始考慮停（公尺）。
const SIGNAL_LOOKAHEAD: f32 = 20.0;
/// 黃燈：已經在煞車的車，判斷「停不住」時多給的容差（公尺），避免先煞再加速。
const YELLOW_HYSTERESIS: f32 = 0.5;
/// 禮讓：往前看多遠有沒有進入斑馬線（公尺）。
const YIELD_LOOKAHEAD: f32 = 12.0;
/// 禮讓：停在斑馬線前多遠（公尺）。
const YIELD_MARGIN: f32 = 1.5;
/// 禮讓：行人在斑馬線外多少公尺內仍算要過馬路。
const PED_NEAR: f32 = 1.0;
/// 跟車：停在前車車尾後多遠（公尺）。
pub const FOLLOW_GAP: f32 = 2.0;

/// 路線總長。
pub fn route_len(route: &[V2]) -> f32 {
    route.windows(2).map(|w| (w[1] - w[0]).len()).sum()
}

/// 路線上距起點 s 處的位置與行進方向（弧度）。
/// s 超出兩端時沿首尾路段延伸；長度為 0 的路段略過。
pub fn point_at(route: &[V2], s: f32) -> (V2, f32) {
    let mut segs = route
        .windows(2)
        .filter(|w| (w[1] - w[0]).len() > 0.0)
        .peekable();
    let Some(first) = segs.peek().copied() else {
        return (route.first().copied().unwrap_or_default(), 0.0);
    };
    // 找 s 所在路段；超出終點時用最後一段，起點之前用第一段。
    let mut start = 0.0;
    let mut seg = first;
    while let Some(w) = segs.next() {
        seg = w;
        let len = (w[1] - w[0]).len();
        if s <= start + len || segs.peek().is_none() {
            break;
        }
        start += len;
    }
    let dir = (seg[1] - seg[0]).norm();
    (seg[0] + dir * (s - start), dir.angle())
}

/// 每步由外部提供的環境資訊。
pub struct VehicleCtx<'a> {
    pub light: CarLight,
    pub ped_pos: V2,
    /// 行人有沒有路權（行人燈不是紅燈）。行人紅燈時，沒有車會為他停。
    pub ped_has_right_of_way: bool,
    pub crosswalks: &'a [Rect],
    /// 前車車尾沿同一路線的距離。
    pub leader_back: Option<f32>,
}

/// 一台行駛中的車。
#[derive(Clone, Debug)]
pub struct Vehicle {
    /// 同一局內每台車唯一的編號，依出現順序遞增，不重複使用。
    pub id: u64,
    pub kind: VehicleKind,
    pub route: Vec<V2>,
    /// 前保險桿沿路線的距離。
    pub s: f32,
    pub speed: f32,
    pub cruise: f32,
    pub yields: bool,
    pub signal_group: usize,
    pub stop_line: f32,
    pub death: DeathKind,
    pub braking: bool,
}

impl Vehicle {
    pub fn from_spawner(sp: &Spawner, yields: bool) -> Vehicle {
        Vehicle {
            id: 0,
            kind: sp.kind,
            route: sp.route.clone(),
            s: 0.0,
            speed: sp.speed,
            cruise: sp.speed,
            yields,
            signal_group: sp.signal_group,
            stop_line: sp.stop_line,
            death: sp.death,
            braking: false,
        }
    }

    /// 車身中心與車頭方向。
    pub fn pose(&self) -> (V2, f32) {
        point_at(&self.route, self.s - self.kind.half_extents().x)
    }

    pub fn obb(&self) -> Obb {
        let (center, angle) = self.pose();
        Obb {
            center,
            half: self.kind.half_extents(),
            angle,
        }
    }

    /// 車尾沿路線的距離。
    pub fn back_s(&self) -> f32 {
        self.s - 2.0 * self.kind.half_extents().x
    }

    /// 車尾已過路線終點。
    pub fn finished(&self) -> bool {
        self.back_s() > route_len(&self.route)
    }

    fn signal_stop(&self, light: CarLight) -> Option<f32> {
        // gap = 0 表示已停在線上，仍要等。
        let gap = self.stop_line - self.s;
        if light == CarLight::Green || !(0.0..SIGNAL_LOOKAHEAD).contains(&gap) {
            return None;
        }
        if light == CarLight::Yellow {
            // 以最大減速度也停不住就通過；已在煞車的車放寬一點，才不會先煞再加速。
            let slack = if self.braking { YELLOW_HYSTERESIS } else { 0.0 };
            if self.speed * self.speed / (2.0 * MAX_DECEL) > gap + slack {
                return None;
            }
        }
        Some(self.stop_line)
    }

    fn yield_stop(&self, ctx: &VehicleCtx) -> Option<f32> {
        // 行人紅燈時沒有路權，會禮讓的駕駛也不會為闖紅燈的人停。
        if !self.yields || !ctx.ped_has_right_of_way {
            return None;
        }
        let mut best: Option<f32> = None;
        for cw in ctx.crosswalks {
            if !cw.expand(PED_NEAR).contains(ctx.ped_pos) {
                continue;
            }
            // 已經壓進斑馬線就不停。
            if cw.contains(point_at(&self.route, self.s).0) {
                continue;
            }
            let inside = |d: f32| cw.contains(point_at(&self.route, self.s + d).0);
            let mut d = 0.5;
            while d <= YIELD_LOOKAHEAD {
                if inside(d) {
                    // 在 (d - 0.5, d] 內二分找出實際進入點。
                    let (mut lo, mut hi) = (d - 0.5, d);
                    for _ in 0..12 {
                        let mid = (lo + hi) * 0.5;
                        if inside(mid) {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    let stop = self.s + hi - YIELD_MARGIN;
                    best = Some(best.map_or(stop, |b| b.min(stop)));
                    break;
                }
                d += 0.5;
            }
        }
        best
    }

    pub fn step(&mut self, dt: f32, ctx: &VehicleCtx) {
        let stop = [
            self.signal_stop(ctx.light),
            self.yield_stop(ctx),
            ctx.leader_back.map(|b| b - FOLLOW_GAP),
        ]
        .into_iter()
        .flatten()
        .reduce(f32::min);

        let desired = match stop {
            Some(p) => self
                .cruise
                // 扣掉一步的行駛量，補償離散步長造成的滯後，才不會衝過停車點。
                .min((2.0 * MAX_DECEL * (p - self.s - self.speed * dt).max(0.0)).sqrt()),
            None => self.cruise,
        };
        if desired < self.speed {
            self.speed = (self.speed - MAX_DECEL * dt).max(desired);
            self.braking = true;
        } else {
            self.speed = (self.speed + ACCEL * dt).min(desired);
            self.braking = false;
        }
        let next = self.s + self.speed * dt;
        match stop {
            // 離散步長的微小衝過去：車本來就停得住時，停在目標點上。
            // 停不住（速度遠高於停車剖面）就照常衝過去，不可瞬間停住。
            Some(p)
                if self.s <= p
                    && next > p
                    && self.speed <= (2.0 * MAX_DECEL * (p - self.s)).sqrt() + MAX_DECEL * dt =>
            {
                self.s = p;
                self.speed = 0.0;
            }
            _ => self.s = next,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn route() -> Vec<V2> {
        vec![V2::new(0.0, 0.0), V2::new(60.0, 0.0)]
    }

    fn crosswalk() -> Rect {
        Rect {
            min: V2::new(30.0, -5.0),
            max: V2::new(34.0, 5.0),
        }
    }

    fn car(yields: bool, stop_line: f32) -> Vehicle {
        let sp = Spawner {
            kind: VehicleKind::Car,
            route: route(),
            speed: 9.0,
            interval: (4.0, 9.0),
            yield_chance: 0.5,
            signal_group: 0,
            stop_line,
            death: DeathKind::RightTurnNoYield,
        };
        Vehicle::from_spawner(&sp, yields)
    }

    fn run(v: &mut Vehicle, secs: f32, ctx: &VehicleCtx, mut each: impl FnMut(&Vehicle)) {
        for _ in 0..(secs / DT).round() as usize {
            v.step(DT, ctx);
            each(v);
        }
    }

    #[test]
    fn yielding_car_stops_before_crosswalk() {
        let cws = [crosswalk()];
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(32.0, 0.0),
            ped_has_right_of_way: true,
            crosswalks: &cws,
            leader_back: None,
        };
        let mut v = car(true, 100.0);
        let r = v.route.clone();
        run(&mut v, 10.0, &ctx, |v| {
            assert!(point_at(&r, v.s).0.x <= 30.0, "s = {}", v.s);
        });
        assert!(v.speed < 0.05, "speed = {}", v.speed);
    }

    #[test]
    fn yielding_car_ignores_jaywalker_on_red() {
        let cws = [crosswalk()];
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(32.0, 0.0),
            ped_has_right_of_way: false,
            crosswalks: &cws,
            leader_back: None,
        };
        let mut v = car(true, 100.0);
        let cruise = v.cruise;
        run(&mut v, 10.0, &ctx, |v| {
            assert!(v.speed >= cruise - 0.01, "行人紅燈時不該為他減速");
        });
        assert!(v.s > 60.0, "s = {}", v.s);
    }

    #[test]
    fn non_yielding_car_drives_through() {
        let cws = [crosswalk()];
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(32.0, 0.0),
            ped_has_right_of_way: true,
            crosswalks: &cws,
            leader_back: None,
        };
        let mut v = car(false, 100.0);
        let cruise = v.cruise;
        run(&mut v, 10.0, &ctx, |v| {
            assert!(v.speed >= cruise - 0.01);
        });
        assert!(v.s > 60.0, "s = {}", v.s);
    }

    #[test]
    fn red_light_stops_at_stop_line() {
        let ctx = VehicleCtx {
            light: CarLight::Red,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: None,
        };
        let mut v = car(true, 25.0);
        run(&mut v, 10.0, &ctx, |_| {});
        assert!((24.8..=25.1).contains(&v.s), "s = {}", v.s);
    }

    #[test]
    fn follower_keeps_gap() {
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: Some(20.0),
        };
        let mut v = car(true, 100.0);
        run(&mut v, 10.0, &ctx, |_| {});
        assert!(v.s <= 18.05, "s = {}", v.s);
    }

    #[test]
    fn finishes_route() {
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: None,
        };
        let mut v = car(true, 100.0);
        run(&mut v, 20.0, &ctx, |_| {});
        assert!(v.finished());
    }

    #[test]
    fn unstoppable_car_runs_red_without_instant_stop() {
        let ctx = VehicleCtx {
            light: CarLight::Red,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: None,
        };
        let mut v = car(true, 26.0);
        v.s = 25.0;
        let mut prev = v.speed;
        run(&mut v, 3.0, &ctx, |v| {
            assert!(prev - v.speed <= 6.0 * DT + 1e-3, "drop {}", prev - v.speed);
            prev = v.speed;
        });
        assert!(v.s > 26.0, "s = {}", v.s);
    }

    #[test]
    fn yielding_car_too_close_enters_crosswalk() {
        let cws = [crosswalk()];
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(32.0, 0.0),
            ped_has_right_of_way: true,
            crosswalks: &cws,
            leader_back: None,
        };
        let mut v = car(true, 100.0);
        v.s = 28.0;
        let mut prev = v.speed;
        run(&mut v, 3.0, &ctx, |v| {
            assert!(prev - v.speed <= 6.0 * DT + 1e-3, "drop {}", prev - v.speed);
            prev = v.speed;
        });
        assert!(v.s > 30.0, "s = {}", v.s);
    }

    #[test]
    fn yellow_far_car_stops_near_car_goes() {
        let ctx = VehicleCtx {
            light: CarLight::Yellow,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: None,
        };
        let mut far = car(true, 25.0);
        far.s = 10.0;
        let mut prev = far.speed;
        run(&mut far, 10.0, &ctx, |v| {
            assert!(v.speed <= prev + 1e-4, "先煞再加速");
            prev = v.speed;
        });
        assert!((24.8..=25.0).contains(&far.s), "s = {}", far.s);

        let mut near = car(true, 25.0);
        near.s = 22.0;
        run(&mut near, 3.0, &ctx, |v| {
            assert!(!v.braking, "不該煞車");
            assert!(v.speed >= 9.0 - 1e-4);
        });
        assert!(near.s > 25.0);
    }

    #[test]
    fn point_at_extends_beyond_ends() {
        let r = route();
        assert_eq!(route_len(&r), 60.0);
        let (p, a) = point_at(&r, -5.0);
        assert_eq!((p, a), (V2::new(-5.0, 0.0), 0.0));
        assert_eq!(point_at(&r, 65.0).0, V2::new(65.0, 0.0));
    }
}

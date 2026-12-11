//! 車輛：沿路線行駛，依號誌、行人與前車停等。

use crate::death::DeathKind;
use crate::geom::{Obb, Rect, V2, circle_hits_obb};
use crate::level::{Spawner, VehicleKind};
use crate::signal::CarLight;

const ACCEL: f32 = 3.0;
/// 最大減速度（公尺/秒²）。
pub const MAX_DECEL: f32 = 6.0;
/// 號誌：離停止線多近才開始考慮停（公尺）；車速快到煞車距離更長時，改看煞車距離加 SIGNAL_MARGIN。
const SIGNAL_LOOKAHEAD: f32 = 20.0;
/// 號誌：快車的考慮距離比煞車距離多留多少（公尺）。15 m/s 以下的車仍是 SIGNAL_LOOKAHEAD。
const SIGNAL_MARGIN: f32 = 1.0;
/// 黃燈：已經在煞車的車，判斷「停不住」時多給的容差（公尺），避免先煞再加速。
const YELLOW_HYSTERESIS: f32 = 0.5;
/// 禮讓：往前看多遠有沒有進入斑馬線（公尺）。車速快到煞車距離更長時，判斷距離改成
/// 煞車距離 + YIELD_MARGIN + YIELD_BRAKE_MARGIN，才停得在斑馬線前；約 10.7 m/s 以下的車仍是 YIELD_LOOKAHEAD。
const YIELD_LOOKAHEAD: f32 = 12.0;
/// 禮讓：快車的判斷距離在煞車距離與 YIELD_MARGIN 之外再多留多少（公尺），補償離散步長。
const YIELD_BRAKE_MARGIN: f32 = 1.0;
/// 禮讓：停在斑馬線前多遠（公尺）。
const YIELD_MARGIN: f32 = 1.5;
/// 禮讓：行人在斑馬線外多少公尺內仍算要過馬路。
const PED_NEAR: f32 = 1.0;
/// 大客車右側死角：從車身往外多寬（公尺）。
const RIGHT_BLIND: f32 = 2.5;
/// 大客車車頭死角：從前保險桿往前多遠（公尺）。
const FRONT_BLIND: f32 = 2.0;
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
    /// 後軸點（地面座標）。只有有軸距的車（Some）會維護：每步朝前軸點拉近、保持軸距（追跡曲線），
    /// 轉彎時因此切到彎道內側。沒有軸距的車是 None。用 `rear()` 讀、`set_s()` 改位置。
    rear: Option<V2>,
}

impl Vehicle {
    pub fn from_spawner(sp: &Spawner, yields: bool) -> Vehicle {
        let mut v = Vehicle {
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
            rear: None,
        };
        v.reset_rear();
        v
    }

    /// 後軸點（地面座標）；沒有軸距的車回 None。
    pub fn rear(&self) -> Option<V2> {
        self.rear
    }

    /// 直接指定前保險桿沿路線的距離，並把後軸放回前軸沿路線往後一個軸距處（車身拉直）。
    /// 一般行駛由 `step` 推進；要跳到某個位置（生車、測試）用這個，才不會讓後軸過時。
    pub fn set_s(&mut self, s: f32) {
        self.s = s;
        self.reset_rear();
    }

    /// 後軸放在前軸沿路線往後一個軸距處。
    fn reset_rear(&mut self) {
        self.rear = self
            .kind
            .wheelbase()
            .map(|wb| point_at(&self.route, self.s - self.front_overhang(wb) - wb).0);
    }

    /// 前懸：前保險桿到前軸的距離。
    fn front_overhang(&self, wheelbase: f32) -> f32 {
        self.kind.half_extents().x - wheelbase / 2.0
    }

    /// 前軸點（地面座標），沿路線走；沒有軸距的車回 None。
    pub fn front_axle(&self) -> Option<V2> {
        let wb = self.kind.wheelbase()?;
        Some(point_at(&self.route, self.s - self.front_overhang(wb)).0)
    }

    /// 車身中心與車頭方向。
    /// 有軸距的車：方向是後軸指向前軸，中心由兩軸位置與前後懸推得；
    /// 其他車：中心沿路線、方向取路線切線。
    pub fn pose(&self) -> (V2, f32) {
        let half = self.kind.half_extents();
        let (Some(wb), Some(front), Some(rear)) =
            (self.kind.wheelbase(), self.front_axle(), self.rear)
        else {
            return point_at(&self.route, self.s - half.x);
        };
        let dir = (front - rear).norm();
        let front_oh = self.front_overhang(wb);
        let rear_oh = 2.0 * half.x - wb - front_oh;
        let center = (front + rear) * 0.5 + dir * ((front_oh - rear_oh) / 2.0);
        (center, dir.angle())
    }

    pub fn obb(&self) -> Obb {
        let (center, angle) = self.pose();
        Obb {
            center,
            half: self.kind.half_extents(),
            angle,
        }
    }

    /// 駕駛死角（地面座標的 OBB，跟著車身轉）。大客車有兩塊：右側整個車身長、往外 2.5 m，
    /// 與車頭前方 0–2.0 m、車寬；其他車沒有死角，回 None。
    pub fn blind_spots(&self) -> Option<[Obb; 2]> {
        if self.kind != VehicleKind::Bus {
            return None;
        }
        let body = self.obb();
        let fwd = V2::from_angle(body.angle);
        // 車身座標的 y 軸朝左，右側是 -y。
        let left = V2::from_angle(body.angle + std::f32::consts::FRAC_PI_2);
        let half = body.half;
        let at = |local: V2, half: V2| Obb {
            center: body.center + fwd * local.x + left * local.y,
            half,
            angle: body.angle,
        };
        Some([
            at(
                V2::new(0.0, -(half.y + RIGHT_BLIND / 2.0)),
                V2::new(half.x, RIGHT_BLIND / 2.0),
            ),
            at(
                V2::new(half.x + FRONT_BLIND / 2.0, 0.0),
                V2::new(FRONT_BLIND / 2.0, half.y),
            ),
        ])
    }

    /// 駕駛看不看得到地面上的點 p：不在任何死角內就看得到。
    pub fn driver_sees(&self, p: V2) -> bool {
        !self
            .blind_spots()
            .is_some_and(|spots| spots.iter().any(|o| circle_hits_obb(p, 0.0, o)))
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
        let stopping = self.speed * self.speed / (2.0 * MAX_DECEL);
        let lookahead = SIGNAL_LOOKAHEAD.max(stopping + SIGNAL_MARGIN);
        if light == CarLight::Green || !(0.0..lookahead).contains(&gap) {
            return None;
        }
        if light == CarLight::Yellow {
            // 以最大減速度也停不住就通過；已在煞車的車放寬一點，才不會先煞再加速。
            let slack = if self.braking { YELLOW_HYSTERESIS } else { 0.0 };
            if stopping > gap + slack {
                return None;
            }
        }
        Some(self.stop_line)
    }

    fn yield_stop(&self, ctx: &VehicleCtx) -> Option<f32> {
        // 行人紅燈時沒有路權，會禮讓的駕駛也不會為闖紅燈的人停；
        // 行人站在死角裡，駕駛看不到，也不會停。
        if !self.yields || !ctx.ped_has_right_of_way || !self.driver_sees(ctx.ped_pos) {
            return None;
        }
        let stopping = self.speed * self.speed / (2.0 * MAX_DECEL);
        let lookahead = YIELD_LOOKAHEAD.max(stopping + YIELD_MARGIN + YIELD_BRAKE_MARGIN);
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
            while d <= lookahead {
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
        // 後軸朝新的前軸點拉近，保持軸距。
        if let (Some(wb), Some(front), Some(rear)) =
            (self.kind.wheelbase(), self.front_axle(), self.rear)
        {
            let d = front - rear;
            if d.len() > 0.0 {
                self.rear = Some(front - d.norm() * wb);
            }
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

    /// 快車的煞車距離超過 YIELD_LOOKAHEAD（15 m/s 要約 19 公尺）時，決定禮讓的車也要提早煞、
    /// 停在斑馬線前，不能減速了卻停不及撞上行人（#38）。×1.15 是無盡生存封頂時的車速倍率。
    #[test]
    fn fast_yielding_car_stops_before_crosswalk() {
        let cws = [crosswalk()];
        let ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(32.0, 0.0),
            ped_has_right_of_way: true,
            crosswalks: &cws,
            leader_back: None,
        };
        for speed in [15.0, 15.0 * 1.15] {
            let mut v = car(true, 100.0);
            v.cruise = speed;
            v.speed = speed;
            let r = v.route.clone();
            run(&mut v, 10.0, &ctx, |v| {
                assert!(
                    point_at(&r, v.s).0.x <= 30.0,
                    "車速 {speed}：衝進斑馬線，s = {}",
                    v.s
                );
            });
            assert!(v.speed < 0.05, "車速 {speed}：沒停住，speed = {}", v.speed);
        }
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

    /// 車速快到煞車距離超過 SIGNAL_LOOKAHEAD（18 m/s 要 27 公尺）時，紅燈也要提早煞、停在停止線上，
    /// 不能衝過停止線再加速闖紅燈（無盡生存加快車速後的回歸）。
    #[test]
    fn fast_car_stops_at_red() {
        let ctx = VehicleCtx {
            light: CarLight::Red,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: None,
        };
        let mut v = car(true, 50.0);
        v.cruise = 18.0;
        v.speed = 18.0;
        run(&mut v, 10.0, &ctx, |v| {
            assert!(v.s <= 50.1, "衝過停止線：s = {}", v.s);
        });
        assert!((49.8..=50.1).contains(&v.s), "s = {}", v.s);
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

    /// 由西往東開來、半徑 10 m 的 90° 右轉，轉完往南；回傳路線與轉彎圓心。
    fn right_turn_route() -> (Vec<V2>, V2) {
        let center = V2::new(0.0, -10.0);
        let mut r = vec![V2::new(-40.0, 0.0)];
        for i in 0..=90 {
            let t = (i as f32).to_radians();
            r.push(center + V2::new(t.sin(), t.cos()) * 10.0);
        }
        r.push(V2::new(10.0, -50.0));
        (r, center)
    }

    fn vehicle_on(kind: VehicleKind, route: Vec<V2>) -> Vehicle {
        let sp = Spawner {
            kind,
            route,
            speed: 5.0,
            interval: (4.0, 9.0),
            yield_chance: 0.0,
            signal_group: 0,
            stop_line: 1000.0,
            death: DeathKind::RightTurnNoYield,
        };
        Vehicle::from_spawner(&sp, false)
    }

    fn green_ctx() -> VehicleCtx<'static> {
        VehicleCtx {
            light: CarLight::Green,
            ped_pos: V2::new(500.0, 500.0),
            ped_has_right_of_way: true,
            crosswalks: &[],
            leader_back: None,
        }
    }

    #[test]
    fn bus_rear_cuts_inside_on_right_turn() {
        let (r, center) = right_turn_route();
        let mut v = vehicle_on(VehicleKind::Bus, r);
        let ctx = green_ctx();
        let (mut front_min, mut rear_min) = (f32::MAX, f32::MAX);
        let mut steps = 0;
        while !v.finished() {
            v.step(DT, &ctx);
            let front = v.front_axle().expect("Bus 有軸距");
            front_min = front_min.min((front - center).len());
            let rear = v.rear().expect("Bus 有後軸");
            rear_min = rear_min.min((rear - center).len());
            // 兩軸距離維持軸距。
            assert!(((front - rear).len() - 7.0).abs() < 1e-3);
            steps += 1;
            assert!(steps < 100_000, "沒開完路線");
        }
        eprintln!("front_min = {front_min}, rear_min = {rear_min}");
        // 內輪差要貼近幾何值：前軸走半徑 R 的圓弧，後軸（軸距 L）走半徑 sqrt(R² - L²) 的圓，
        // 差 R - sqrt(R² - L²)。R = 10、L = 7 時約 2.86 公尺。
        // 後軸是追著前軸走的曳線，90 度彎還沒走到穩態，實測約 2.2，所以容差放 0.8 公尺。
        let (radius, wheelbase) = (10.0_f32, 7.0_f32);
        let expected = radius - (radius * radius - wheelbase * wheelbase).sqrt();
        let offtrack = front_min - rear_min;
        assert!(
            (offtrack - expected).abs() < 0.8,
            "內輪差 {offtrack}，幾何值 {expected}（front_min = {front_min}, rear_min = {rear_min}）"
        );
    }

    #[test]
    fn bus_straight_has_no_offtracking() {
        let mut v = vehicle_on(VehicleKind::Bus, route());
        let ctx = green_ctx();
        while !v.finished() {
            v.step(DT, &ctx);
            let front = v.front_axle().expect("Bus 有軸距");
            let rear = v.rear().expect("Bus 有後軸");
            assert!((rear.y - front.y).abs() < 0.01, "rear = {rear:?}");
            let obb = v.obb();
            assert!(obb.angle.abs() < 1e-3, "angle = {}", obb.angle);
        }
    }

    #[test]
    fn car_pose_unchanged() {
        let (r, _) = right_turn_route();
        let mut v = vehicle_on(VehicleKind::Car, r.clone());
        assert_eq!(VehicleKind::Car.wheelbase(), None);
        assert!(v.front_axle().is_none());
        let ctx = green_ctx();
        while !v.finished() {
            v.step(DT, &ctx);
            let half = v.kind.half_extents();
            let (center, angle) = point_at(&r, v.s - half.x);
            assert_eq!(
                v.obb(),
                Obb {
                    center,
                    half,
                    angle
                }
            );
        }
    }

    fn bus_at(s: f32) -> Vehicle {
        let mut v = vehicle_on(VehicleKind::Bus, route());
        v.speed = 0.0;
        v.set_s(s);
        v
    }

    #[test]
    fn set_s_moves_rear_axle_along_route() {
        let mut v = bus_at(20.0);
        let front = v.front_axle().expect("Bus 有軸距");
        let rear = v.rear().expect("Bus 有後軸");
        assert!((front - rear).len() - 7.0 < 1e-3);
        assert!(((front - rear).len() - 7.0).abs() < 1e-3);
        assert!(rear.y.abs() < 1e-3);
        // 往前跳 10 m，後軸跟著走 10 m。
        v.set_s(30.0);
        let rear2 = v.rear().expect("Bus 有後軸");
        assert!(
            (rear2.x - rear.x - 10.0).abs() < 1e-3,
            "{rear:?} -> {rear2:?}"
        );
        // 沒有軸距的車沒有後軸。
        assert!(car(true, 100.0).rear().is_none());
    }

    #[test]
    fn bus_cannot_see_right_side() {
        // 往東開、車頭在 x = 20：車身 x 8–20，右側是南方。
        let v = bus_at(20.0);
        assert_eq!(v.blind_spots().map(|s| s.len()), Some(2));
        // 右側緊貼車身、車身中段與車尾旁。
        for p in [V2::new(14.0, -2.0), V2::new(9.0, -3.5), V2::new(19.5, -1.5)] {
            assert!(!v.driver_sees(p), "右側 {p:?} 應在死角內");
        }
        // 車頭正前方 0–2 m。
        for p in [V2::new(20.5, 0.0), V2::new(21.8, 1.0)] {
            assert!(!v.driver_sees(p), "車頭前 {p:?} 應在死角內");
        }
        // 死角外：右側 2.5 m 以外、車頭 2 m 以外。
        assert!(v.driver_sees(V2::new(14.0, -4.0)));
        assert!(v.driver_sees(V2::new(23.0, 0.0)));
    }

    #[test]
    fn bus_sees_left_side() {
        let v = bus_at(20.0);
        for p in [V2::new(14.0, 2.0), V2::new(9.0, 3.5), V2::new(19.5, 1.5)] {
            assert!(v.driver_sees(p), "左側 {p:?} 應看得到");
        }
    }

    #[test]
    fn car_has_no_blind_spot() {
        let mut v = car(true, 100.0);
        v.s = 20.0;
        assert!(v.blind_spots().is_none());
        for p in [V2::new(17.0, -1.5), V2::new(20.5, 0.0), V2::new(17.0, 1.5)] {
            assert!(v.driver_sees(p), "{p:?}");
        }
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

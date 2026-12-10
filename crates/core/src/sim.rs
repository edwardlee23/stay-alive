//! 模擬世界：以固定步長推進行人、號誌與車輛，判定死亡或過關。

use crate::death::DeathKind;
use crate::geom::{Obb, Rect, V2, angle_diff, circle_hits_obb, obb_hits_obb};
use crate::level::LevelDef;
use crate::pedestrian::{PedInput, Pedestrian, Profile};
use crate::rng::Rng;
use crate::signal::PedLight;
use crate::vehicle::{FOLLOW_GAP, MAX_DECEL, Vehicle, VehicleCtx, point_at};
use crate::vision::can_see;

/// 固定模擬步長（秒）。
pub const DT: f32 = 1.0 / 60.0;
/// advance 一次最多跑幾個步長；落後更多的時間直接丟掉。
pub const MAX_SUBSTEPS: u32 = 10;

/// 同一路線上的車，車尾至少要離開路線起點多遠才放下一台（公尺）。
/// 新車以巡航速度出現，所以實際還要加上它的煞停距離，才停得住在前車後方。
const SPAWN_CLEARANCE: f32 = 2.0;
/// 速度低於此值（公尺/秒）視為停下，可以和駕駛對上眼。
const STOPPED_SPEED: f32 = 0.5;

/// 看別條路線的車：煞停距離加跟車距離之外，再往前多看幾公尺。
const PROBE_MARGIN: f32 = 4.0;
/// 別條路線的車要預先看它幾秒後的位置。
const PROBE_AHEAD_SECS: f32 = 1.0;
/// 預測車身位置的取樣間隔（公尺）。
const PROBE_STEP: f32 = 0.5;
/// 預測車身比實際每側再寬多少（公尺），留一點空隙。
const PROBE_BODY_MARGIN: f32 = 0.1;

/// 車 v 沿自己路線、從前保險桿往前 look 公尺的通道會不會碰到 other；碰到時回傳 other
/// 在通道裡最靠近的位置離前保險桿多遠（公尺，不小於 0）。通道每側比車寬多半個車長：
/// 彎道上的車身是沿切線擺的長方形，會凸出路線兩側。只是粗篩，細判交給 probe_hit。
fn corridor_hit(v: &Vehicle, look: f32, other: &Obb) -> Option<f32> {
    let half = v.kind.half_extents();
    let front = point_at(&v.route, v.s).0;
    if (other.center - front).len() > look + 2.0 * half.x + other.half.len() {
        return None;
    }
    let half_w = half.y + half.x / 2.0;
    let (lo, hi) = (v.s, v.s + look);
    let mut start = 0.0;
    for w in v.route.windows(2) {
        let len = (w[1] - w[0]).len();
        let end = start + len;
        let (a, b) = (start.max(lo), end.min(hi));
        start = end;
        if len <= 0.0 || b <= a {
            continue;
        }
        let dir = (w[1] - w[0]).norm();
        let pa = w[0] + dir * (a - (end - len));
        let lane = Obb {
            center: pa + dir * ((b - a) / 2.0),
            half: V2::new((b - a) / 2.0, half_w),
            angle: dir.angle(),
        };
        if obb_hits_obb(&lane, other) {
            let near = other
                .corners()
                .iter()
                .map(|c| (*c - pa).dot(dir))
                .fold(f32::INFINITY, f32::min)
                .clamp(0.0, b - a);
            return Some(a - lo + near);
        }
    }
    None
}

/// 車 v 再往前開 d 公尺時的車身（每側加寬 PROBE_BODY_MARGIN）。沒有軸距的車和 pose 一樣沿切線擺；
/// 有軸距的車（大客車）擺在前後保險桿的路線點連成的弦上：沿切線擺的長車身在彎道上兩端
/// 會往外凸好幾公尺，弦比較接近車尾往內切的實際位置。
fn future_body(v: &Vehicle, d: f32) -> Obb {
    let half = v.kind.half_extents();
    let half = V2::new(half.x, half.y + PROBE_BODY_MARGIN);
    if v.kind.wheelbase().is_none() {
        let (center, angle) = point_at(&v.route, v.s + d - half.x);
        return Obb {
            center,
            half,
            angle,
        };
    }
    let front = point_at(&v.route, v.s + d).0;
    let rear = point_at(&v.route, v.s + d - 2.0 * half.x).0;
    Obb {
        center: (front + rear) * 0.5,
        half,
        angle: (front - rear).angle(),
    }
}

/// 車 v 再往前開 d 公尺（0 ≤ d ≤ look）時車身會不會碰到 other：回傳最小的 d（以 PROBE_STEP 取樣）。
fn probe_hit(v: &Vehicle, look: f32, other: &Obb) -> Option<f32> {
    let coarse = corridor_hit(v, look, other)?;
    let half = v.kind.half_extents();
    let mut d = (coarse - 2.0 * half.x).max(0.0);
    while d <= look {
        let body = future_body(v, d);
        if obb_hits_obb(&body, other) {
            return Some(d);
        }
        d += PROBE_STEP;
    }
    None
}

/// 一局的結果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Running,
    Cleared { time: f32 },
    Dead { kind: DeathKind, time: f32 },
}

/// 一局進行中的完整狀態。
#[derive(Clone, Debug)]
pub struct World {
    /// 關卡定義。唯讀：行人與視線的阻擋範圍在開局快取，開局後改關卡會與快取不符。
    level: LevelDef,
    /// 模擬時間（秒），也是號誌的循環時間；開局時等於 level.warm_up。
    pub time: f32,
    pub ped: Pedestrian,
    pub vehicles: Vec<Vehicle>,
    pub outcome: Outcome,
    /// 行人走不過去的範圍（blocked 加道具），開局算一次。
    walk_blocked: Vec<Rect>,
    /// 擋視線的範圍（occluders 加攤販），開局算一次。
    sight_blocked: Vec<Rect>,
    rng: Rng,
    /// 每個產生器下一次放車的時間。
    next_spawn: Vec<f32>,
    /// vehicles\[i\] 來自哪個產生器。
    vehicle_spawner: Vec<usize>,
    /// 每個產生器的路線編號：路線點列相同的產生器共用同一個編號，車輛只跟同路線的前車。
    route_id: Vec<usize>,
    /// 下一台車的編號。
    next_vehicle_id: u64,
    /// advance 尚未消化的時間。
    acc: f32,
    /// 這次穿越是不是在行人綠燈（含閃爍）時踏上斑馬線：None 表示還沒踏上；
    /// 踏上任一斑馬線時記下，回到人行道（含安全島）時清掉。
    crossing_on_green: Option<bool>,
}

impl World {
    pub fn level(&self) -> &LevelDef {
        &self.level
    }

    pub fn new(level: LevelDef, profile: Profile) -> World {
        let mut rng = Rng::new(level.seed);
        let next_spawn = level
            .spawners
            .iter()
            .map(|sp| rng.range(sp.interval.0, sp.interval.1))
            .collect();
        let route_id = level
            .spawners
            .iter()
            .map(|sp| {
                level
                    .spawners
                    .iter()
                    .position(|o| o.route == sp.route)
                    .unwrap_or_default()
            })
            .collect();
        let ped = Pedestrian::new(level.start, level.start_yaw, profile);
        let walk_blocked = level.walk_blocked();
        let sight_blocked = level.sight_blocked();
        let mut world = World {
            level,
            time: 0.0,
            ped,
            vehicles: Vec::new(),
            outcome: Outcome::Running,
            walk_blocked,
            sight_blocked,
            rng,
            next_spawn,
            vehicle_spawner: Vec::new(),
            route_id,
            next_vehicle_id: 0,
            acc: 0.0,
            crossing_on_green: None,
        };
        world.warm_up();
        world
    }

    /// 開局前空跑 level.warm_up 秒：號誌、生車與車輛行駛照常推進，行人不移動、不碰撞、
    /// 不判定結果。行人此時不在場，所以暖機中車輛不為行人禮讓，車流只受號誌與前車影響。
    /// 結束時 time 剛好等於 warm_up。
    fn warm_up(&mut self) {
        let n = (self.level.warm_up / DT).round() as usize;
        for i in 0..n {
            self.time = i as f32 * DT;
            self.spawn();
            self.drive(false);
        }
        self.time = self.level.warm_up;
    }

    /// 前進一個 DT；已分出結果就什麼都不做。
    pub fn step(&mut self, input: &PedInput) -> &Outcome {
        if self.outcome != Outcome::Running {
            return &self.outcome;
        }
        let lv = &self.level;
        self.ped.step(DT, input, lv.size, &self.walk_blocked);
        self.track_crossing();
        self.spawn();
        self.drive(true);

        let lv = &self.level;
        let r = self.ped.profile.radius;
        if let Some(v) = self
            .vehicles
            .iter()
            .find(|v| circle_hits_obb(self.ped.pos, r, &v.obb()))
        {
            // 綠燈時踏上斑馬線、紅燈時還在路上被撞：是綠燈秒數不夠，不是闖紅燈。
            // 紅燈時踏上斑馬線、被撞時仍是紅燈：是闖紅燈，不論哪台車、哪種車型撞到。
            // 有行人號誌才適用（沒有號誌的斑馬線 ped_light 是 Off）。
            let red_now = self.ped_light() == PedLight::Red;
            let short_green = self.crossing_on_green == Some(true) && red_now;
            let jaywalk = self.crossing_on_green == Some(false) && red_now;
            self.outcome = Outcome::Dead {
                kind: if short_green {
                    DeathKind::ShortGreen
                } else if jaywalk {
                    DeathKind::Jaywalk
                } else {
                    v.death
                },
                time: self.time,
            };
        } else if lv.goal.contains(self.ped.pos) {
            self.outcome = Outcome::Cleared { time: self.time };
        }
        self.time += DT;
        &self.outcome
    }

    /// 記錄這次穿越從什麼燈號開始：踏上斑馬線那一步的行人燈是綠或閃爍就算綠燈開始；
    /// 不在斑馬線上（人行道或一般車道）就重置：在斑馬線外被撞不算綠燈出發，
    /// 之後再踏上斑馬線時依當時的燈號重新記錄。
    fn track_crossing(&mut self) {
        let pos = self.ped.pos;
        if self.level.crosswalks.iter().any(|c| c.contains(pos)) {
            if self.crossing_on_green.is_none() {
                let light = self.ped_light();
                self.crossing_on_green =
                    Some(matches!(light, PedLight::Green | PedLight::Flashing));
            }
        } else {
            self.crossing_on_green = None;
        }
    }

    /// 累積實際經過的時間，以 DT 為單位推進，最多 MAX_SUBSTEPS 步；多的時間丟掉。
    /// input.turn 是這次呼叫要轉的總量：各子步只套用還沒轉完的部分（仍受每步上限限制），
    /// 一步轉不完的留給下一個子步；子步跑完仍沒轉完的部分丟掉。
    pub fn advance(&mut self, elapsed: f32, input: &PedInput) -> &Outcome {
        self.acc += elapsed.max(0.0);
        let mut sub = *input;
        let mut n = 0;
        while self.acc >= DT && n < MAX_SUBSTEPS {
            let yaw = self.ped.yaw;
            self.step(&sub);
            sub.turn -= angle_diff(self.ped.yaw, yaw);
            self.acc -= DT;
            n += 1;
        }
        if self.acc >= DT {
            self.acc = 0.0;
        }
        &self.outcome
    }

    pub fn ped_light(&self) -> PedLight {
        self.level.signal.ped(self.time)
    }

    pub fn ped_remaining(&self) -> Option<f32> {
        self.level.signal.ped_remaining(self.time)
    }

    /// 行人現在看不看得到第 i 台車。
    pub fn vehicle_visible(&self, i: usize) -> bool {
        can_see(
            self.ped.pos,
            self.ped.yaw,
            &self.vehicles[i].obb(),
            &self.sight_blocked,
        )
    }

    /// 看得到第 i 台車、它正在煞車或已停下，且你不在駕駛死角裡：駕駛看見你了。
    pub fn eye_contact(&self, i: usize) -> bool {
        let v = &self.vehicles[i];
        self.vehicle_visible(i)
            && (v.braking || v.speed < STOPPED_SPEED)
            && v.driver_sees(self.ped.pos)
    }

    /// 到時間的產生器放車；同路線上有車離起點太近（新車停不住）就延到下一步。
    fn spawn(&mut self) {
        for (i, sp) in self.level.spawners.iter().enumerate() {
            if self.time < self.next_spawn[i] {
                continue;
            }
            let route = self.route_id[i];
            let clearance = SPAWN_CLEARANCE
                .max(FOLLOW_GAP + sp.speed * sp.speed / (2.0 * MAX_DECEL) + sp.speed * DT);
            let blocked = self
                .vehicles
                .iter()
                .zip(&self.vehicle_spawner)
                .any(|(v, &k)| self.route_id[k] == route && v.back_s() < clearance);
            if blocked {
                continue;
            }
            let yields = self.rng.next_f32() < sp.yield_chance;
            let mut v = Vehicle::from_spawner(sp, yields);
            v.id = self.next_vehicle_id;
            self.next_vehicle_id += 1;
            self.vehicles.push(v);
            self.vehicle_spawner.push(i);
            self.next_spawn[i] = self.time + self.rng.range(sp.interval.0, sp.interval.1);
        }
    }

    /// 別條路線的車（或同路線的前車）擋在第 i 台車前方時，回傳第 i 台車該停在哪裡之前
    /// （沿路線的距離，和同路線前車的車尾一樣用法）。兩台車互相擋到對方（匯入、交叉）時，
    /// 對方車身離自己比較近的那台讓；一樣近就讓先出現的車（編號小）先走。
    fn probe_obstacles(&self) -> Vec<Option<f32>> {
        let n = self.vehicles.len();
        let obbs: Vec<Obb> = self.vehicles.iter().map(|v| v.obb()).collect();
        // 別條路線的車也看它 PROBE_AHEAD_SECS 秒後會在哪裡：兩台車同時開進匯流處時，
        // 只看對方現在的車身，發現時已經停不住。
        let ahead: Vec<Obb> = self
            .vehicles
            .iter()
            .map(|v| future_body(v, v.speed * PROBE_AHEAD_SECS))
            .collect();
        let route: Vec<usize> = self
            .vehicle_spawner
            .iter()
            .map(|&k| self.route_id[k])
            .collect();
        let look: Vec<f32> = self
            .vehicles
            .iter()
            .map(|v| v.speed * v.speed / (2.0 * MAX_DECEL) + FOLLOW_GAP + PROBE_MARGIN)
            .collect();
        let (vs, s) = (&self.vehicles, |i: usize| self.vehicles[i].s);
        // 同路線只看前面的車：前車有內輪差時，車尾不在路線上，只看沿路線的車尾位置會撞上去。
        let hit = |i: usize, j: usize| {
            if i == j || (route[i] == route[j] && s(j) <= s(i)) {
                return None;
            }
            let now = probe_hit(&vs[i], look[i], &obbs[j]);
            if route[i] == route[j] {
                return now;
            }
            [now, probe_hit(&vs[i], look[i], &ahead[j])]
                .into_iter()
                .flatten()
                .reduce(f32::min)
        };
        (0..n)
            .map(|i| {
                (0..n)
                    .filter_map(|j| {
                        let d = hit(i, j)?;
                        let gives_way = route[i] == route[j]
                            || match hit(j, i) {
                                None => true,
                                Some(back) => {
                                    d < back
                                        || (d == back && self.vehicles[i].id > self.vehicles[j].id)
                                }
                            };
                        gives_way.then_some(self.vehicles[i].s + d)
                    })
                    .reduce(f32::min)
            })
            .collect()
    }

    /// 每台車依自己的號誌群組、同路線上最近的前車與擋在前方的別條路線車輛推進，
    /// 再移除開完路線的車。ped_present 為 false（暖機）時，車輛不為行人禮讓。
    fn drive(&mut self, ped_present: bool) {
        let cross = self.probe_obstacles();
        let lv = &self.level;
        let ped_light = self.ped_light();
        // 先記下這一步開始時每台車的路線與位置，前車一律用步進前的狀態。
        let snapshot: Vec<(usize, f32, f32)> = self
            .vehicles
            .iter()
            .zip(&self.vehicle_spawner)
            .map(|(v, &k)| (self.route_id[k], v.s, v.back_s()))
            .collect();
        for (i, v) in self.vehicles.iter_mut().enumerate() {
            let (route, s, _) = snapshot[i];
            let leader_back = snapshot
                .iter()
                .enumerate()
                .filter(|&(j, &(r, sj, _))| j != i && r == route && sj > s)
                .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
                .map(|(_, &(_, _, back))| back)
                .into_iter()
                .chain(cross[i])
                .reduce(f32::min);
            let ctx = VehicleCtx {
                light: lv.signal.car(v.signal_group, self.time),
                ped_pos: self.ped.pos,
                ped_has_right_of_way: ped_present && ped_light != PedLight::Red,
                crosswalks: &lv.crosswalks,
                leader_back,
            };
            v.step(DT, &ctx);
        }
        let mut keep = self.vehicles.iter().map(|v| !v.finished());
        self.vehicle_spawner.retain(|_| keep.next().unwrap_or(true));
        self.vehicles.retain(|v| !v.finished());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::death::DeathKind;
    use crate::geom::{Rect, V2};
    use crate::level::{LevelDef, Prop, PropKind, Spawner, VehicleKind};
    use crate::pedestrian::{PedInput, Profile};
    use crate::signal::{CarPhase, SignalPlan};

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: V2::new(x0, y0),
            max: V2::new(x1, y1),
        }
    }

    /// 一條南北向車道 x = 17，起點 (10, 10) 面向東，車流號誌永遠綠燈。
    fn lane(yield_chance: f32) -> Spawner {
        Spawner {
            kind: VehicleKind::Car,
            route: vec![V2::new(17.0, -10.0), V2::new(17.0, 50.0)],
            speed: 9.0,
            interval: (1.0, 2.0),
            yield_chance,
            signal_group: 0,
            stop_line: 0.0,
            death: DeathKind::RightTurnNoYield,
        }
    }

    fn level(spawners: Vec<Spawner>, goal: Rect) -> LevelDef {
        LevelDef {
            id: "t".into(),
            title: "測試".into(),
            intro: "測試關".into(),
            size: V2::new(40.0, 40.0),
            start: V2::new(10.0, 10.0),
            goal,
            blocked: vec![],
            sidewalks: vec![],
            crosswalks: vec![rect(15.0, 8.0, 19.0, 12.0)],
            occluders: vec![],
            props: vec![],
            signal: SignalPlan {
                cycle: 60.0,
                ped_green: (0.0, 60.0),
                ped_flash_last: 8.0,
                ped_signal: true,
                car_groups: vec![CarPhase {
                    green: (0.0, 60.0),
                    yellow: 0.0,
                }],
            },
            spawners,
            seed: 42,
            warm_up: 0.0,
            start_yaw: 0.0,
            ped_signal_posts: vec![],
        }
    }

    fn far_goal() -> Rect {
        rect(34.0, 34.0, 38.0, 38.0)
    }

    const FWD: PedInput = PedInput {
        forward: 1.0,
        strafe: 0.0,
        turn: 0.0,
    };

    fn secs(s: f32) -> usize {
        (s / DT).round() as usize
    }

    /// 走到車道中央 x = 17 後站著不動。
    fn walk_into_lane(w: &mut World) {
        for _ in 0..secs(60.0) {
            let input = if w.ped.pos.x < 17.0 {
                FWD
            } else {
                PedInput::default()
            };
            if *w.step(&input) != Outcome::Running {
                break;
            }
        }
    }

    /// 行人從 (14.5, 10) 出發，沿 plan 走：每段 (目標 x, 何時可以出發)，到了就停；
    /// 車道 x = 17 上的車不禮讓，行人最後站在車道中央直到被撞。
    fn walk_plan(ped_green: (f32, f32), sidewalks: Vec<Rect>, plan: &[(f32, f32)]) -> Outcome {
        let mut lv = level(vec![lane(0.0)], far_goal());
        lv.signal.ped_green = ped_green;
        lv.sidewalks = sidewalks;
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        let mut leg = 0;
        for _ in 0..secs(30.0) {
            let Some(&(x, after)) = plan.get(leg) else {
                break;
            };
            let dx = x - w.ped.pos.x;
            let input = if w.time < after {
                PedInput::default()
            } else if dx.abs() <= 1.4 * DT {
                leg += 1;
                PedInput::default()
            } else {
                PedInput {
                    forward: dx.signum(),
                    ..PedInput::default()
                }
            };
            if *w.step(&input) != Outcome::Running {
                break;
            }
        }
        while w.outcome == Outcome::Running && w.time < 60.0 {
            w.step(&PedInput::default());
        }
        w.outcome
    }

    #[test]
    fn entered_on_green_hit_on_red_is_short_green() {
        // 綠燈 0–2 秒：行人 0.4 秒時踏上斑馬線（x 15），站到車道中央；第一台車最快 3 秒後才到。
        let outcome = walk_plan((0.0, 2.0), vec![], &[(17.0, 0.0)]);
        assert!(
            matches!(
                outcome,
                Outcome::Dead {
                    kind: DeathKind::ShortGreen,
                    ..
                }
            ),
            "outcome = {outcome:?}"
        );
    }

    #[test]
    fn entered_on_red_hit_on_red_is_jaywalk_whatever_the_car() {
        // 紅燈踏上斑馬線、紅燈被撞：就算撞人的是右轉車（death = RightTurnNoYield）也判闖紅燈。
        let outcome = walk_plan((59.0, 59.5), vec![], &[(17.0, 0.0)]);
        assert!(
            matches!(
                outcome,
                Outcome::Dead {
                    kind: DeathKind::Jaywalk,
                    ..
                }
            ),
            "outcome = {outcome:?}"
        );
    }

    #[test]
    fn entered_on_green_hit_on_green_keeps_spawner_death() {
        // 整局綠燈：被右轉車撞是車的錯，維持產生器的死因。
        let outcome = walk_plan((0.0, 60.0), vec![], &[(17.0, 0.0)]);
        assert!(
            matches!(
                outcome,
                Outcome::Dead {
                    kind: DeathKind::RightTurnNoYield,
                    ..
                }
            ),
            "outcome = {outcome:?}"
        );
    }

    #[test]
    fn entered_on_red_hit_on_green_keeps_spawner_death() {
        // 紅燈踏上斑馬線，但被撞時已經轉綠：不算闖紅燈撞死。
        let outcome = walk_plan((2.0, 60.0), vec![], &[(17.0, 0.0)]);
        assert!(
            matches!(
                outcome,
                Outcome::Dead {
                    kind: DeathKind::RightTurnNoYield,
                    ..
                }
            ),
            "outcome = {outcome:?}"
        );
    }

    #[test]
    fn returning_to_sidewalk_resets_crossing() {
        // 綠燈時踏上斑馬線（x 15.5），退回人行道（x 14），紅燈後才再走進車道：算紅燈才踏上，判闖紅燈（而非綠燈秒數過短）。
        let sidewalk = rect(5.0, 8.0, 15.0, 12.0);
        let outcome = walk_plan(
            (0.0, 2.0),
            vec![sidewalk],
            &[(15.5, 0.0), (14.0, 0.0), (17.0, 5.0)],
        );
        assert!(
            matches!(
                outcome,
                Outcome::Dead {
                    kind: DeathKind::Jaywalk,
                    ..
                }
            ),
            "outcome = {outcome:?}"
        );
    }

    #[test]
    fn walking_off_crosswalk_into_road_resets_crossing() {
        // 綠燈 0–2 秒時踏上斑馬線（x 15.5），往北走出斑馬線到 y 14（車道外緣，不在人行道上），
        // 紅燈後才往東走進車道 x 17：已經離開斑馬線，不算綠燈出發。
        let mut lv = level(vec![lane(0.0)], far_goal());
        lv.signal.ped_green = (0.0, 2.0);
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        let step = 1.4 * DT;
        for _ in 0..secs(60.0) {
            let p = w.ped.pos;
            let input = if p.x < 15.5 - step && p.y < 10.5 {
                FWD
            } else if p.y < 14.0 - step {
                // 朝東時往左平移就是往北。
                PedInput {
                    strafe: -1.0,
                    ..PedInput::default()
                }
            } else if w.time >= 5.0 && p.x < 17.0 {
                FWD
            } else {
                PedInput::default()
            };
            if *w.step(&input) != Outcome::Running {
                break;
            }
        }
        assert!(
            matches!(
                w.outcome,
                Outcome::Dead {
                    kind: DeathKind::RightTurnNoYield,
                    ..
                }
            ),
            "outcome = {:?}",
            w.outcome
        );
    }

    #[test]
    fn world_uses_start_yaw() {
        let mut lv = level(vec![], far_goal());
        lv.start_yaw = std::f32::consts::FRAC_PI_2;
        let w = World::new(lv, Profile::ADULT);
        assert_eq!(w.ped.yaw, std::f32::consts::FRAC_PI_2);
    }

    #[test]
    fn walking_into_non_yielding_car_dies() {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        walk_into_lane(&mut w);
        assert!(
            matches!(
                w.outcome,
                Outcome::Dead {
                    kind: DeathKind::RightTurnNoYield,
                    ..
                }
            ),
            "outcome = {:?}",
            w.outcome
        );
    }

    /// 行人一開局就站在車道中央的斑馬線上，站 30 秒；車流全是會禮讓的車。
    fn stand_in_lane(ped_green: (f32, f32)) -> Outcome {
        let mut lv = level(vec![lane(1.0)], far_goal());
        lv.signal.ped_green = ped_green;
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(17.0, 10.0);
        for _ in 0..secs(30.0) {
            if *w.step(&PedInput::default()) != Outcome::Running {
                break;
            }
        }
        w.outcome
    }

    #[test]
    fn yielding_cars_do_not_stop_for_jaywalker() {
        // 行人燈在測試的 30 秒內都是紅燈：行人沒有路權，會禮讓的車也不停。
        let outcome = stand_in_lane((59.0, 59.5));
        assert!(
            matches!(outcome, Outcome::Dead { .. }),
            "outcome = {outcome:?}"
        );
    }

    #[test]
    fn yielding_car_stops_when_no_ped_signal() {
        // 沒有行人號誌：行人視為有路權，會禮讓的車要停。
        let mut lv = level(vec![lane(1.0)], far_goal());
        lv.signal.ped_signal = false;
        lv.signal.ped_green = (59.0, 59.5);
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(17.0, 10.0);
        for _ in 0..secs(30.0) {
            if *w.step(&PedInput::default()) != Outcome::Running {
                break;
            }
        }
        assert_eq!(w.outcome, Outcome::Running);
    }

    #[test]
    fn yielding_cars_stop_for_pedestrian_on_green() {
        assert_eq!(stand_in_lane((0.0, 60.0)), Outcome::Running);
    }

    /// 一台會禮讓的大客車，沿 x = 17 往北；只放一台（開局立刻出車，下一台 100 秒後）。
    fn one_bus_world(lv_route: Vec<V2>, stop_line: f32, car_green: (f32, f32)) -> World {
        let bus = Spawner {
            kind: VehicleKind::Bus,
            route: lv_route,
            interval: (100.0, 100.0),
            yield_chance: 1.0,
            stop_line,
            ..lane(1.0)
        };
        let mut lv = level(vec![bus], far_goal());
        lv.signal.car_groups[0].green = car_green;
        let mut w = World::new(lv, Profile::ADULT);
        w.next_spawn[0] = 0.0;
        w
    }

    #[test]
    fn bus_does_not_yield_to_ped_in_blind_spot() {
        // 大客車車頭在 y = 7.9，斑馬線 y 8–12 就在前面；行人站在車頭右前 (19.5, 7.5)，
        // 在斑馬線旁 1 m 內、行人綠燈，但在右側死角裡：駕駛看不到，不減速。
        // 車身長 12 m，行人在車頭後 0.4 m：車頭前進 11 m 內（車尾還沒過行人）都在死角裡。
        let mut w = one_bus_world(
            vec![V2::new(17.0, 7.9), V2::new(17.0, 50.0)],
            0.0,
            (0.0, 60.0),
        );
        w.ped.pos = V2::new(19.5, 7.5);
        let mut max_s: f32 = 0.0;
        for _ in 0..secs(10.0) {
            assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
            let v = &w.vehicles[0];
            if v.s >= 11.0 {
                break;
            }
            max_s = max_s.max(v.s);
            assert!(!v.driver_sees(w.ped.pos), "s = {}：行人應在死角內", v.s);
            assert!(!v.braking, "s = {}：駕駛看不到行人，不該煞車", v.s);
            assert!(v.speed >= v.cruise - 0.01, "speed = {}", v.speed);
        }
        assert!(max_s > 10.0, "只檢查到車頭前進 {max_s} m");
    }

    #[test]
    fn no_eye_contact_from_blind_spot() {
        // 大客車紅燈停在停止線（車頭 y = 0，車身 y -12–0）。
        let run = |pos: V2, yaw: f32| {
            let mut w = one_bus_world(
                vec![V2::new(17.0, -20.0), V2::new(17.0, 50.0)],
                20.0,
                (30.0, 60.0),
            );
            w.ped.pos = pos;
            w.ped.yaw = yaw;
            for _ in 0..secs(8.0) {
                assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
            }
            assert!(w.vehicles[0].speed < STOPPED_SPEED, "大客車應已停下");
            assert!(w.vehicle_visible(0), "行人應看得到車");
            w.eye_contact(0)
        };
        // 左側（西）面向東：對上眼。
        assert!(run(V2::new(14.5, -3.0), 0.0));
        // 右側死角（東）面向西：看得到車，駕駛看不到你。
        assert!(!run(V2::new(19.5, -3.0), std::f32::consts::PI));
    }

    #[test]
    fn pedestrian_cannot_walk_through_prop() {
        let mut lv = level(vec![], far_goal());
        lv.props = vec![Prop {
            kind: PropKind::ParkedScooter,
            rect: rect(14.0, 9.0, 15.0, 11.0),
        }];
        let mut w = World::new(lv, Profile::ADULT);
        for _ in 0..secs(5.0) {
            w.step(&FWD);
        }
        assert!(
            (w.ped.pos.x - 14.0).abs() <= w.ped.profile.radius + w.ped.profile.walk_speed * DT,
            "x = {}，應停在道具邊緣",
            w.ped.pos.x
        );
        assert!(w.ped.pos.x < 14.0, "不能進到道具裡");
    }

    /// 行人站 (10, 10) 面向東，車道在 x = 17；回傳車第一次開到行人正前方（y 差 1 公尺內）時看不看得到。
    fn sees_car_ahead(kind: PropKind) -> bool {
        let mut lv = level(vec![lane(0.0)], far_goal());
        lv.props = vec![Prop {
            kind,
            rect: rect(12.0, 5.0, 13.0, 15.0),
        }];
        let mut w = World::new(lv, Profile::ADULT);
        for _ in 0..secs(30.0) {
            w.step(&PedInput::default());
            if let Some(i) = w
                .vehicles
                .iter()
                .position(|v| (v.obb().center.y - 10.0).abs() < 1.0)
            {
                return w.vehicle_visible(i);
            }
        }
        panic!("30 秒內沒有車開到行人前方");
    }

    #[test]
    fn stall_blocks_sight_scooter_does_not() {
        assert!(!sees_car_ahead(PropKind::Stall));
        assert!(sees_car_ahead(PropKind::ParkedScooter));
        assert!(sees_car_ahead(PropKind::Clutter));
    }

    #[test]
    fn standing_on_sidewalk_survives() {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        for _ in 0..secs(60.0) {
            w.step(&PedInput::default());
        }
        assert_eq!(w.outcome, Outcome::Running);
        assert!(!w.vehicles.is_empty(), "應該有車經過");
    }

    #[test]
    fn reaching_goal_clears() {
        let mut w = World::new(level(vec![], rect(14.0, 9.0, 16.0, 11.0)), Profile::ADULT);
        for _ in 0..secs(10.0) {
            if *w.step(&FWD) != Outcome::Running {
                break;
            }
        }
        assert!(
            matches!(w.outcome, Outcome::Cleared { .. }),
            "outcome = {:?}",
            w.outcome
        );
    }

    #[test]
    fn terminal_outcome_is_sticky() {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        walk_into_lane(&mut w);
        let (outcome, time) = (w.outcome, w.time);
        assert!(matches!(outcome, Outcome::Dead { .. }));
        for _ in 0..100 {
            w.step(&FWD);
        }
        assert_eq!(w.outcome, outcome);
        assert_eq!(w.time, time);
    }

    #[test]
    fn same_seed_same_world() {
        let lv = level(vec![lane(0.5)], far_goal());
        let mut a = World::new(lv.clone(), Profile::ADULT);
        let mut b = World::new(lv, Profile::ADULT);
        for _ in 0..secs(30.0) {
            a.step(&PedInput::default());
            b.step(&PedInput::default());
        }
        assert!(!a.vehicles.is_empty());
        assert_eq!(a.vehicles.len(), b.vehicles.len());
        for (va, vb) in a.vehicles.iter().zip(&b.vehicles) {
            assert_eq!(va.s, vb.s);
        }
    }

    #[test]
    fn different_spawners_on_same_route_queue_without_overlap() {
        // 汽車紅燈停在停止線；同一路線的機車是另一個產生器、號誌永遠綠燈，
        // 只能因為前車而停。
        let route = vec![V2::new(-10.0, 20.0), V2::new(100.0, 20.0)];
        let car = Spawner {
            kind: VehicleKind::Car,
            route: route.clone(),
            speed: 9.0,
            interval: (1.0, 2.0),
            yield_chance: 0.0,
            signal_group: 0,
            stop_line: 40.0,
            death: DeathKind::RightTurnNoYield,
        };
        let scooter = Spawner {
            kind: VehicleKind::Scooter,
            speed: 11.0,
            signal_group: 1,
            ..car.clone()
        };
        let mut lv = level(vec![car, scooter], far_goal());
        lv.signal.car_groups = vec![
            // 汽車這組在測試的 30 秒內都是紅燈。
            CarPhase {
                green: (59.0, 59.5),
                yellow: 0.0,
            },
            CarPhase {
                green: (0.0, 60.0),
                yellow: 0.0,
            },
        ];
        let mut w = World::new(lv, Profile::ADULT);
        for _ in 0..secs(30.0) {
            w.step(&PedInput::default());
            let mut spans: Vec<(f32, f32)> = w.vehicles.iter().map(|v| (v.back_s(), v.s)).collect();
            spans.sort_by(|a, b| b.1.total_cmp(&a.1));
            for pair in spans.windows(2) {
                assert!(
                    pair[1].1 <= pair[0].0 + 1e-3,
                    "t = {}：車身重疊 {:?}",
                    w.time,
                    spans
                );
            }
        }
        let stopped_scooter = w
            .vehicles
            .iter()
            .any(|v| v.kind == VehicleKind::Scooter && v.speed < 0.05);
        assert!(stopped_scooter, "機車應該停在前車後方");
    }

    #[test]
    fn vehicle_ids_are_unique_and_increasing() {
        let mut w = World::new(level(vec![lane(0.5)], far_goal()), Profile::ADULT);
        let mut last_new = None;
        let mut distinct = 0;
        for _ in 0..secs(60.0) {
            w.step(&PedInput::default());
            for pair in w.vehicles.windows(2) {
                assert!(pair[0].id < pair[1].id, "t = {}：編號沒有遞增", w.time);
            }
            if let Some(v) = w.vehicles.last()
                && Some(v.id) != last_new
            {
                assert!(last_new.is_none_or(|l| v.id > l), "編號被重複使用");
                last_new = Some(v.id);
                distinct += 1;
            }
        }
        assert!(distinct > 5, "60 秒內應該出現多台車，只有 {distinct}");
    }

    #[test]
    fn warm_up_runs_traffic_without_pedestrian() {
        let mut lv = level(vec![lane(0.0)], far_goal());
        lv.warm_up = 10.0;
        // 行人起點直接放在車道中央：暖機時行人不參與碰撞，也不會被判死。
        lv.start = V2::new(17.0, 10.0);
        let w = World::new(lv, Profile::ADULT);
        assert_eq!(w.time, 10.0);
        assert_eq!(w.outcome, Outcome::Running);
        assert_eq!(w.ped.pos, V2::new(17.0, 10.0), "暖機時行人不該移動");
        assert!(!w.vehicles.is_empty(), "暖機後應該已經有車");
        assert!(
            w.vehicles.iter().any(|v| v.s > 20.0),
            "暖機時車輛應該在路線上行駛"
        );
    }

    #[test]
    fn warm_up_is_reproducible() {
        let mut lv = level(vec![lane(0.5)], far_goal());
        lv.warm_up = 7.5;
        let a = World::new(lv.clone(), Profile::ADULT);
        let b = World::new(lv, Profile::ADULT);
        assert_eq!(a.vehicles.len(), b.vehicles.len());
        for (va, vb) in a.vehicles.iter().zip(&b.vehicles) {
            assert_eq!(va.s, vb.s);
        }
    }

    #[test]
    fn advance_caps_substeps() {
        let mut w = World::new(level(vec![], far_goal()), Profile::ADULT);
        w.advance(5.0, &PedInput::default());
        assert!(w.time <= 10.0 * DT + 1e-6, "time = {}", w.time);
        assert!(w.time > 0.0);
        // 丟掉的時間不會留到下一次補跑。
        let t = w.time;
        w.advance(0.0, &PedInput::default());
        assert_eq!(w.time, t, "advance(0.0) 補跑了丟掉的時間");
    }

    #[test]
    fn advance_applies_turn_once_per_call() {
        let mut w = World::new(level(vec![], far_goal()), Profile::ADULT);
        let before = w.ped.yaw;
        let t0 = w.time;
        let input = PedInput {
            turn: 0.01,
            ..PedInput::default()
        };
        w.advance(3.5 * DT, &input);
        assert!(((w.time - t0) / DT - 3.0).abs() < 1e-3, "沒跑 3 步");
        let turned = crate::geom::angle_diff(w.ped.yaw, before);
        assert!((turned - 0.01).abs() < 1e-6, "轉了 {turned}，應只轉 0.01");
    }

    #[test]
    fn advance_spreads_large_turn_over_substeps() {
        let max_step = Profile::ADULT.turn_speed * DT;
        // 超過一步上限的量留給同一幀的下一個子步。
        let mut w = World::new(level(vec![], far_goal()), Profile::ADULT);
        let before = w.ped.yaw;
        let input = PedInput {
            turn: 1.5 * max_step,
            ..PedInput::default()
        };
        w.advance(3.5 * DT, &input);
        let turned = crate::geom::angle_diff(w.ped.yaw, before);
        assert!((turned - 1.5 * max_step).abs() < 1e-5, "轉了 {turned}");

        // Q/E 按住一幀 3 步：輸入量是 turn_speed * 幀長，每步都轉滿上限，不會變慢。
        let mut w = World::new(level(vec![], far_goal()), Profile::ADULT);
        let before = w.ped.yaw;
        let input = PedInput {
            turn: -Profile::ADULT.turn_speed * 3.5 * DT,
            ..PedInput::default()
        };
        w.advance(3.5 * DT, &input);
        let turned = crate::geom::angle_diff(w.ped.yaw, before);
        assert!((turned + 3.0 * max_step).abs() < 1e-5, "轉了 {turned}");
    }
}

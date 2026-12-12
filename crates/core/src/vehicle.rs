//! 車輛：沿路線行駛，依號誌、行人與前車停等。

use crate::death::DeathKind;
use crate::geom::{Obb, Rect, V2, circle_hits_obb, segment_hits_rect};
use crate::level::{Spawner, VehicleKind};
use crate::signal::CarLight;
use crate::vision::{StreetLight, lit_for_driver};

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
/// 倒車速度（公尺/秒），約時速 5 公里。
pub const REVERSE_SPEED: f32 = 1.5;
/// 倒車燈亮起後，停多久才開始往後倒（秒）。
pub const REVERSE_HOLD: f32 = 1.0;
/// 倒車時車尾正後方的死角：從後保險桿往後多遠（公尺），寬度同車寬。車身擋住，駕駛看不到。
pub const REAR_BLIND: f32 = 2.0;
/// 預測往前開的車身時，後軸每次追前軸最多走多遠（公尺），約和一步模擬的行駛量同級。
const PREDICT_STEP: f32 = 0.1;
/// 倒車：往後看多遠的路徑上有沒有行人（公尺）。
const REVERSE_LOOK: f32 = 4.0;
/// 倒車：行人離倒車路徑多近就算擋路（公尺，含行人半徑）。
const REVERSE_PED_NEAR: f32 = 0.8;
/// 倒車：倒出來時車身在接點前方（往路線前進方向）最多佔到多遠（公尺）。
/// 倒車路線的轉彎半徑加半個車寬要在這之內，判斷路線上有沒有車擋住倒車時用。
pub const REVERSE_AHEAD: f32 = 7.0;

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
    /// 擋住駕駛看行人的範圍（違停廂型車）：駕駛和行人之間被擋住，就看不到、不會禮讓。
    pub view_blocked: &'a [Rect],
    /// 停在格子裡的車可以開始倒車：路線上接點附近沒有車、也沒有車開過來。
    pub reverse_clear: bool,
    /// 夜間關卡的路燈；None 是白天。夜間駕駛只看得到被照亮的行人（見 `Vehicle::driver_sees_lit`）。
    pub night: Option<&'a [StreetLight]>,
}

/// 車輛目前的階段。一般的車一直是 Driving；倒車出停車格的車依序經過 Parked、Reversing、Driving。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// 沿路線往前開。
    Driving,
    /// 停在停車格裡，再過 wait 秒才要倒車。
    Parked { wait: f32 },
    /// 倒車燈亮著：先停 hold 秒，再沿倒車路線往後倒（s 遞減），倒到接點就轉成往前開。
    Reversing { hold: f32 },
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
    /// 目前的階段。
    pub phase: Phase,
    /// 倒車路線（依車頭方向排列，見 `level::Reverse`）；Parked 與 Reversing 時 s 是沿這條線的距離。
    reverse_path: Vec<V2>,
    /// 倒完後接上路線的位置（沿路線的距離）。
    join: f32,
    /// 倒完、接上路線往前開之後撞到人的死因（倒車時用 death）。
    drive_death: DeathKind,
    /// 後軸點（地面座標）。只有有軸距的車（Some）會維護：每步朝前軸點拉近、保持軸距（追跡曲線），
    /// 轉彎時因此切到彎道內側。沒有軸距的車是 None。用 `rear()` 讀、`set_s()` 改位置。
    rear: Option<V2>,
    /// 夜間：駕駛已經看過這個行人（被照亮時看到），行人還在斑馬線附近就一直記得，走出車燈也照樣讓。
    /// 行人離開斑馬線附近或沒有路權時忘記；白天不用。
    noticed: bool,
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
            phase: Phase::Driving,
            reverse_path: Vec::new(),
            join: 0.0,
            drive_death: sp.death,
            rear: None,
            noticed: false,
        };
        v.reset_rear();
        v
    }

    /// 倒車出停車格的車：停在格子裡（前保險桿在倒車路線終點），wait 秒後倒車。
    /// 產生器沒有倒車路線時，和 `from_spawner` 相同。
    pub fn parked(sp: &Spawner, yields: bool, wait: f32) -> Vehicle {
        let mut v = Vehicle::from_spawner(sp, yields);
        if let Some(rev) = &sp.reverse {
            v.reverse_path = rev.path.clone();
            v.join = rev.join;
            v.drive_death = rev.drive_death;
            v.s = route_len(&rev.path);
            v.speed = 0.0;
            v.phase = Phase::Parked { wait };
        }
        v
    }

    /// 照目前的行進方向再走 d 公尺後的車身：往前開沿路線往前（s + d），倒車沿倒車路線往回（s - d，
    /// 最多倒到接點）。停在格子裡、還沒開始倒的車不會動，回 None。d = 0 是現在的車身。
    /// 有軸距的車用和 `step` 同一套軸距模型（後軸追著前軸走），轉彎時車尾一樣切進彎道內側。
    pub fn predicted_obb(&self, d: f32) -> Option<Obb> {
        self.predicted_obbs(d, d.max(PREDICT_STEP))
            .and_then(|bodies| bodies.last().copied())
    }

    /// 照目前的行進方向往前預測的一串車身：走 0、step、2·step……公尺，最後一個是剛好 ahead 公尺
    /// （ahead ≤ 0 時只有現在的車身）。規則同 `predicted_obb`；一次算完一串，後軸只追一遍。
    pub fn predicted_obbs(&self, ahead: f32, step: f32) -> Option<Vec<Obb>> {
        if self.standing() {
            return None;
        }
        let ahead = ahead.max(0.0);
        let step = step.max(PREDICT_STEP);
        let half = self.kind.half_extents();
        let mut out = vec![self.obb()];
        let mut rear = self.rear;
        let mut done = 0.0;
        while done < ahead {
            let mark = (done + step).min(ahead);
            let (center, angle) = match (self.phase, self.kind.wheelbase()) {
                (Phase::Driving, Some(wb)) => {
                    // 和 step 一樣：前軸沿路線前進，後軸朝新的前軸點拉近、保持軸距；每次最多走 PREDICT_STEP。
                    let mut moved = done;
                    while moved < mark {
                        moved = (moved + PREDICT_STEP).min(mark);
                        if let (Some(front), Some(r)) = (self.front_axle_at(self.s + moved), rear) {
                            let d = front - r;
                            if d.len() > 0.0 {
                                rear = Some(front - d.norm() * wb);
                            }
                        }
                    }
                    self.pose_at(self.s + mark, rear)
                }
                (Phase::Driving, None) => point_at(&self.route, self.s + mark - half.x),
                _ => point_at(&self.reverse_path, (self.s - mark).max(0.0) - half.x),
            };
            out.push(Obb {
                center,
                half,
                angle,
            });
            done = mark;
        }
        Some(out)
    }

    /// 倒車燈亮著（正在倒車，或倒車前先停的那一下）。
    pub fn reversing(&self) -> bool {
        matches!(self.phase, Phase::Reversing { .. })
    }

    /// 停在格子裡、還沒開始動的車（停著，或倒車燈剛亮、還在停 hold 秒）。
    /// 這種車只是行人走不過去的障礙，碰到不算被撞；開始倒車才會撞人。
    pub fn standing(&self) -> bool {
        match self.phase {
            Phase::Parked { .. } => true,
            Phase::Reversing { hold } => hold > 0.0,
            Phase::Driving => false,
        }
    }

    /// 車身在地面上的外接矩形（軸對齊），給行人走路擋路用。
    pub fn bounds(&self) -> Rect {
        let c = self.obb().corners();
        let (mut min, mut max) = (c[0], c[0]);
        for p in &c[1..] {
            min = V2::new(min.x.min(p.x), min.y.min(p.y));
            max = V2::new(max.x.max(p.x), max.y.max(p.y));
        }
        Rect { min, max }
    }

    /// 這台車在路線上佔的範圍 (車頭, 車尾)，給同路線的車跟車、判斷能不能生車與倒車用：
    /// 往前開時是車身；倒車時是倒完會佔的那一段（後面的車先停下來等）；停在格子裡不佔路線。
    pub fn route_span(&self) -> Option<(f32, f32)> {
        match self.phase {
            Phase::Driving => Some((self.s, self.back_s())),
            Phase::Parked { .. } => None,
            Phase::Reversing { .. } => Some((self.join, self.join - self.length())),
        }
    }

    /// 倒車出停車格的車倒完會接上路線的位置；一般的車回 None。
    pub fn join(&self) -> Option<f32> {
        (!self.reverse_path.is_empty()).then_some(self.join)
    }

    /// 車身長度。
    fn length(&self) -> f32 {
        2.0 * self.kind.half_extents().x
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
        self.front_axle_at(self.s)
    }

    /// 前保險桿在路線 s 處時的前軸點；沒有軸距的車回 None。
    fn front_axle_at(&self, s: f32) -> Option<V2> {
        let wb = self.kind.wheelbase()?;
        Some(point_at(&self.route, s - self.front_overhang(wb)).0)
    }

    /// 車身中心與車頭方向。
    /// 有軸距的車：方向是後軸指向前軸，中心由兩軸位置與前後懸推得；
    /// 其他車：中心沿路線、方向取路線切線。
    pub fn pose(&self) -> (V2, f32) {
        let half = self.kind.half_extents();
        if self.phase != Phase::Driving {
            // 倒車的車沒有軸距（關卡驗證保證），車身沿倒車路線、車頭朝路線方向。
            return point_at(&self.reverse_path, self.s - half.x);
        }
        self.pose_at(self.s, self.rear)
    }

    /// 往前開的車在前保險桿位於路線 s、後軸在 rear 時的車身中心與車頭方向（`pose` 的規則）。
    fn pose_at(&self, s: f32, rear: Option<V2>) -> (V2, f32) {
        let half = self.kind.half_extents();
        let (Some(wb), Some(front), Some(rear)) =
            (self.kind.wheelbase(), self.front_axle_at(s), rear)
        else {
            return point_at(&self.route, s - half.x);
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
    /// 停在格子裡的車還沒在看路，一律看不到；倒車時看不到車尾正後方 REAR_BLIND 公尺內。
    pub fn driver_sees(&self, p: V2) -> bool {
        match self.phase {
            Phase::Parked { .. } => false,
            Phase::Reversing { .. } => !circle_hits_obb(p, 0.0, &self.rear_blind()),
            Phase::Driving => !self
                .blind_spots()
                .is_some_and(|spots| spots.iter().any(|o| circle_hits_obb(p, 0.0, o))),
        }
    }

    /// 駕駛看不看得到地面上的點 p，連光線一起算：白天（night 為 None）同 `driver_sees`；
    /// 夜間另外要 p 被照亮：在亮著的路燈下，或在這台車自己的車燈範圍內（`vision::lit_for_driver`）。
    pub fn driver_sees_lit(&self, p: V2, night: Option<&[StreetLight]>) -> bool {
        self.driver_sees(p) && night.is_none_or(|lights| lit_for_driver(&self.obb(), p, lights))
    }

    /// 駕駛現在知不知道行人在 p：夜間除了 `driver_sees_lit`，看過、還記得的行人（不在死角裡）也算。
    /// 白天同 `driver_sees`。禮讓與眼神接觸都用它；違停廂型車擋視線另由 `view_blocked_by` 判定。
    pub fn sees_ped(&self, p: V2, night: Option<&[StreetLight]>) -> bool {
        self.driver_sees_lit(p, night) || (night.is_some() && self.noticed && self.driver_sees(p))
    }

    /// 車尾正後方的死角（倒車時用）：後保險桿往後 REAR_BLIND 公尺、寬度同車寬。
    pub fn rear_blind(&self) -> Obb {
        let body = self.obb();
        let fwd = V2::from_angle(body.angle);
        Obb {
            center: body.center - fwd * (body.half.x + REAR_BLIND / 2.0),
            half: V2::new(REAR_BLIND / 2.0, body.half.y),
            angle: body.angle,
        }
    }

    /// 車尾沿路線的距離。
    pub fn back_s(&self) -> f32 {
        self.s - 2.0 * self.kind.half_extents().x
    }

    /// 車尾已過路線終點（倒車出來的車要先倒完）。
    pub fn finished(&self) -> bool {
        self.phase == Phase::Driving && self.back_s() > route_len(&self.route)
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
        // 行人站在死角裡、被違停車擋住，或夜間站在暗處，駕駛看不到，也不會停。
        if !self.yields
            || !ctx.ped_has_right_of_way
            || !self.sees_ped(ctx.ped_pos, ctx.night)
            || self.view_blocked(ctx)
        {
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

    /// 駕駛（車頭）和行人之間被違停車擋住。
    fn view_blocked(&self, ctx: &VehicleCtx) -> bool {
        self.view_blocked_by(ctx.ped_pos, ctx.view_blocked)
    }

    /// 駕駛（車頭）和地面上的點 p 之間被 blockers（違停廂型車）任一個擋住。
    /// 禮讓、夜間記住行人與眼神接觸都要檢查。
    pub fn view_blocked_by(&self, p: V2, blockers: &[Rect]) -> bool {
        let driver = point_at(&self.route, self.s).0;
        blockers.iter().any(|r| segment_hits_rect(driver, p, r))
    }

    /// 倒車時要不要為行人停：會禮讓、看得到行人，而且行人在往後 REVERSE_LOOK 公尺的倒車路徑上。
    fn reverse_yield(&self, ctx: &VehicleCtx) -> bool {
        if !self.yields
            || !ctx.ped_has_right_of_way
            || !self.driver_sees_lit(ctx.ped_pos, ctx.night)
        {
            return false;
        }
        let half = self.kind.half_extents();
        let mut d = 0.0;
        while d <= REVERSE_LOOK {
            let (center, angle) = point_at(&self.reverse_path, self.s - d - half.x);
            let body = Obb {
                center,
                half,
                angle,
            };
            if circle_hits_obb(ctx.ped_pos, REVERSE_PED_NEAR, &body) {
                return true;
            }
            d += 0.25;
        }
        false
    }

    /// 停在格子裡與倒車中的一步。
    fn step_reverse(&mut self, dt: f32, ctx: &VehicleCtx) {
        match self.phase {
            Phase::Parked { wait } => {
                let wait = wait - dt;
                self.phase = if wait <= 0.0 && ctx.reverse_clear {
                    Phase::Reversing { hold: REVERSE_HOLD }
                } else {
                    Phase::Parked { wait }
                };
            }
            Phase::Reversing { hold } if hold > 0.0 => {
                self.phase = Phase::Reversing { hold: hold - dt };
            }
            Phase::Reversing { .. } => {
                let stop = self.reverse_yield(ctx);
                if stop {
                    self.speed = (self.speed - MAX_DECEL * dt).max(0.0);
                    self.braking = true;
                } else {
                    self.speed = (self.speed + ACCEL * dt).min(REVERSE_SPEED);
                    self.braking = false;
                }
                self.s -= self.speed * dt;
                if self.s <= 0.0 {
                    // 倒完：接上路線，停著再往前開；之後撞到人不是倒車，死因換成 drive_death。
                    self.phase = Phase::Driving;
                    self.death = self.drive_death;
                    self.s = self.join;
                    self.speed = 0.0;
                    self.braking = false;
                    self.reset_rear();
                }
            }
            Phase::Driving => {}
        }
    }

    pub fn step(&mut self, dt: f32, ctx: &VehicleCtx) {
        if self.phase != Phase::Driving {
            self.step_reverse(dt, ctx);
            return;
        }
        if ctx.night.is_some() {
            let near = ctx
                .crosswalks
                .iter()
                .any(|cw| cw.expand(PED_NEAR).contains(ctx.ped_pos));
            self.noticed = near
                && ctx.ped_has_right_of_way
                && (self.noticed
                    || (self.driver_sees_lit(ctx.ped_pos, ctx.night) && !self.view_blocked(ctx)));
        }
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
    use crate::geom::angle_diff;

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
            reverse: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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
            reverse: None,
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
            view_blocked: &[],
            reverse_clear: true,
            night: None,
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

    /// 開到轉彎中段（前軸轉過約 45 度）的大客車，速度已到巡航。
    fn bus_mid_turn() -> Vehicle {
        let (r, center) = right_turn_route();
        let mut v = vehicle_on(VehicleKind::Bus, r);
        let ctx = green_ctx();
        loop {
            v.step(DT, &ctx);
            let f = v.front_axle().expect("Bus 有軸距") - center;
            if f.x > 0.0 && f.x >= f.y {
                break v;
            }
        }
    }

    #[test]
    fn bus_predicted_obb_starts_at_current_body() {
        // 轉彎中往前預測一點點，車身要和現在的車身（軸距模型）幾乎一樣，不能跳回路線中線。
        let v = bus_mid_turn();
        let now = v.obb();
        let next = v.predicted_obb(0.01).expect("行駛中");
        assert!(
            (next.center - now.center).len() < 0.05,
            "中心差 {}",
            (next.center - now.center).len()
        );
        assert!(angle_diff(next.angle, now.angle).abs() < 0.01);
    }

    #[test]
    fn bus_predicted_obb_matches_driving_ahead() {
        // 等速開 1 秒（5 公尺）後的車身要和預測的車身接近（後軸照同一套規則追前軸）。
        let mut v = bus_mid_turn();
        let d = v.speed * 1.0;
        let predicted = v.predicted_obb(d).expect("行駛中");
        let ctx = green_ctx();
        for _ in 0..60 {
            v.step(DT, &ctx);
        }
        let actual = v.obb();
        assert!(
            (predicted.center - actual.center).len() < 0.1,
            "中心差 {}",
            (predicted.center - actual.center).len()
        );
        assert!(angle_diff(predicted.angle, actual.angle).abs() < 0.02);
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

    // ---- 倒車出停車格 ----

    /// 停車格在往東開的車道（y = 0）北側：倒完時前保險桿在路線 s = 20 處（接點），
    /// 倒車路線從接點往東、左轉半徑 5 進格子，再往北 4.5 公尺，車頭朝北停著。
    fn reverse_spawner() -> Spawner {
        let join = 20.0;
        let c = V2::new(join, 5.0);
        let mut path = vec![V2::new(join, 0.0)];
        for i in 1..=18 {
            let t = (i as f32 * 5.0).to_radians();
            path.push(c + V2::new(t.sin(), -t.cos()) * 5.0);
        }
        path.push(V2::new(join + 5.0, 9.5));
        Spawner {
            kind: VehicleKind::Car,
            route: route(),
            speed: 9.0,
            interval: (1.0, 1.0),
            yield_chance: 0.0,
            signal_group: 0,
            stop_line: 1000.0,
            death: DeathKind::Reversing,
            reverse: Some(crate::level::Reverse {
                path,
                join,
                drive_death: DeathKind::NoSidewalk,
            }),
        }
    }

    fn far_ped_ctx(reverse_clear: bool) -> VehicleCtx<'static> {
        VehicleCtx {
            reverse_clear,
            night: None,
            ..green_ctx()
        }
    }

    #[test]
    fn parked_car_waits_reverses_then_drives() {
        let sp = reverse_spawner();
        let len = route_len(&sp.reverse.as_ref().unwrap().path);
        let mut v = Vehicle::parked(&sp, false, 2.0);
        assert_eq!(v.s, len);
        assert_eq!(v.phase, Phase::Parked { wait: 2.0 });
        assert_eq!(v.route_span(), None, "停在格子裡不佔路線");
        // 停在格子裡車頭朝北。
        assert!((v.obb().angle - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
        let ctx = far_ped_ctx(true);
        // 前 2 秒停著不動。
        for _ in 0..119 {
            v.step(DT, &ctx);
            assert_eq!(v.s, len);
            assert!(!v.reversing());
        }
        let mut prev = v.s;
        let mut saw_reversing = false;
        let mut steps = 0;
        while v.phase != Phase::Driving {
            v.step(DT, &ctx);
            if v.phase != Phase::Driving {
                assert!(v.s <= prev, "倒車時 s 要遞減：{prev} -> {}", v.s);
                assert!(v.speed <= REVERSE_SPEED + 1e-4);
                prev = v.s;
            }
            saw_reversing |= v.reversing();
            if v.reversing() {
                assert_eq!(v.route_span(), Some((20.0, 20.0 - 4.5)));
            }
            steps += 1;
            assert!(steps < 60 * 60, "倒不完");
        }
        assert!(saw_reversing);
        // 倒完：接上路線往東開，從停住開始。
        assert_eq!(v.s, 20.0);
        assert_eq!(v.speed, 0.0);
        assert!(v.obb().angle.abs() < 1e-3, "倒完車頭朝東");
        let s0 = v.s;
        run(&mut v, 2.0, &ctx, |_| {});
        assert!(v.s > s0 + 1.0, "倒完要往前開：s = {}", v.s);
        run(&mut v, 30.0, &ctx, |_| {});
        assert!(v.finished());
    }

    #[test]
    fn parked_car_waits_for_clear_route() {
        let sp = reverse_spawner();
        let mut v = Vehicle::parked(&sp, false, 0.5);
        run(&mut v, 5.0, &far_ped_ctx(false), |v| {
            assert!(matches!(v.phase, Phase::Parked { .. }), "路線上有車就不倒");
        });
        v.step(DT, &far_ped_ctx(true));
        assert!(v.reversing());
    }

    #[test]
    fn reversing_driver_cannot_see_right_behind() {
        let sp = reverse_spawner();
        let mut v = Vehicle::parked(&sp, true, 0.0);
        // 停在格子裡：車身 x 24.1–25.9、y 5–9.5，車尾朝南。
        assert!(!v.driver_sees(V2::new(25.0, 3.0)), "停著的車沒在看");
        v.step(DT, &far_ped_ctx(true));
        assert!(v.reversing());
        assert!(
            !v.driver_sees(V2::new(25.0, 4.0)),
            "車尾正後方 1 公尺看不到"
        );
        assert!(!v.driver_sees(V2::new(25.6, 3.2)));
        assert!(v.driver_sees(V2::new(25.0, 2.0)), "車尾後方 3 公尺看得到");
        assert!(v.driver_sees(V2::new(27.5, 4.0)), "斜後方看得到");
    }

    /// 會禮讓的駕駛看得到倒車路徑上的行人就停；行人在死角裡就照倒。
    #[test]
    fn reversing_yields_only_to_visible_pedestrian() {
        let sp = reverse_spawner();
        let ped = V2::new(25.0, 2.3);
        let ctx = VehicleCtx {
            ped_pos: ped,
            reverse_clear: true,
            night: None,
            ..green_ctx()
        };
        let r = 0.3;
        // 看得到（車尾後 2.7 公尺）：停下，車身沒碰到行人。
        let mut v = Vehicle::parked(&sp, true, 0.0);
        run(&mut v, 10.0, &ctx, |v| {
            assert!(
                !circle_hits_obb(ped, r, &v.obb()),
                "s = {}：撞到看得到的行人",
                v.s
            );
        });
        assert!(v.reversing() && v.speed < 0.05, "應該停著等");
        // 不禮讓的照倒，撞上去。
        let mut v = Vehicle::parked(&sp, false, 0.0);
        let mut hit = false;
        run(&mut v, 10.0, &ctx, |v| {
            hit |= circle_hits_obb(ped, r, &v.obb())
        });
        assert!(hit, "不禮讓的倒車車應該撞到行人");
        // 會禮讓、但行人在死角（車尾後 1 公尺）：看不到，照倒。
        let ped = V2::new(25.0, 4.0);
        let ctx = VehicleCtx {
            ped_pos: ped,
            reverse_clear: true,
            night: None,
            ..green_ctx()
        };
        let mut v = Vehicle::parked(&sp, true, 0.0);
        let mut hit = false;
        run(&mut v, 10.0, &ctx, |v| {
            hit |= circle_hits_obb(ped, r, &v.obb())
        });
        assert!(hit, "死角裡的行人駕駛看不到");
    }

    /// 違停廂型車擋在駕駛和行人之間：會禮讓的駕駛也看不到行人，不停。
    #[test]
    fn view_blocker_hides_pedestrian_from_driver() {
        let cws = [crosswalk()];
        let van = [Rect {
            min: V2::new(22.0, -5.0),
            max: V2::new(28.0, -2.0),
        }];
        // 行人站在斑馬線南端外（y -5.5），車從西邊開來，中間隔著廂型車。
        let ped = V2::new(31.0, -5.5);
        let mut ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: ped,
            ped_has_right_of_way: true,
            crosswalks: &cws,
            leader_back: None,
            view_blocked: &van,
            reverse_clear: true,
            night: None,
        };
        let mut v = car(true, 100.0);
        v.s = 14.0;
        let cruise = v.cruise;
        run(&mut v, 1.0, &ctx, |v| {
            assert!(v.speed >= cruise - 0.01, "看不到行人卻減速");
        });
        // 拿掉廂型車就看得到、會停。
        ctx.view_blocked = &[];
        let mut v = car(true, 100.0);
        v.s = 10.0;
        let r = v.route.clone();
        run(&mut v, 10.0, &ctx, |v| {
            assert!(point_at(&r, v.s).0.x <= 30.0, "s = {}", v.s);
        });
    }

    /// 夜間被廂型車擋住的行人，就算被照亮，駕駛也不會「記得」看過他（#67）。
    #[test]
    fn night_view_blocker_prevents_noticing() {
        let cws = [crosswalk()];
        let van = [Rect {
            min: V2::new(22.0, -5.0),
            max: V2::new(28.0, -2.0),
        }];
        let ped = V2::new(31.0, -5.5);
        let lights = [StreetLight {
            pos: ped,
            radius: 3.0,
            broken: false,
        }];
        let mut ctx = VehicleCtx {
            light: CarLight::Green,
            ped_pos: ped,
            ped_has_right_of_way: true,
            crosswalks: &cws,
            leader_back: None,
            view_blocked: &van,
            reverse_clear: true,
            night: Some(&lights),
        };
        let mut v = car(true, 100.0);
        v.s = 14.0;
        v.step(DT, &ctx);
        assert!(!v.noticed, "隔著廂型車不該注意到行人");
        // 拿掉廂型車就注意到了。
        ctx.view_blocked = &[];
        let mut v = car(true, 100.0);
        v.s = 14.0;
        v.step(DT, &ctx);
        assert!(v.noticed, "看得到、被照亮的行人應被注意到");
    }
}

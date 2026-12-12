//! 模擬世界：以固定步長推進行人、號誌與車輛，判定死亡或過關。

use crate::death::DeathKind;
use crate::geom::{Rect, angle_diff, circle_hits_obb};
use crate::level::LevelDef;
use crate::pedestrian::{PedInput, Pedestrian, Profile};
use crate::rng::Rng;
use crate::score::{CLOSE_CALL_SECS, ROAD_TOLERANCE, Score, in_road};
use crate::signal::PedLight;
use crate::vehicle::{FOLLOW_GAP, MAX_DECEL, Phase, REVERSE_AHEAD, Vehicle, VehicleCtx};
use crate::vision::{FOV, NIGHT_CAR_RANGE, RANGE, StreetLight, can_see_within};

/// 固定模擬步長（秒）。
pub const DT: f32 = 1.0 / 60.0;
/// advance 一次最多跑幾個步長；落後更多的時間直接丟掉。
pub const MAX_SUBSTEPS: u32 = 10;

/// 同一路線上的車，車尾至少要離開路線起點多遠才放下一台（公尺）。
/// 新車以巡航速度出現，所以實際還要加上它的煞停距離，才停得住在前車後方。
const SPAWN_CLEARANCE: f32 = 2.0;
/// 速度低於此值（公尺/秒）視為停下，可以和駕駛對上眼。
const STOPPED_SPEED: f32 = 0.5;
/// 判斷搶在車前時，沿車輛路線往前取樣的間隔（公尺）；比最小的車身（機車長 1.9 公尺）短很多。
const CLOSE_CALL_STEP: f32 = 0.5;

/// 手機兩次響之間隔幾秒（開啟或收起後重新計時，在這個範圍內依種子決定）。
pub const PHONE_INTERVAL: (f32, f32) = (6.0, 12.0);
/// 拿著手機時步速的倍率。1.0：手機的代價只在畫面（被訊息蓋住）與眼神接觸，不減速。
pub const PHONE_SLOWDOWN: f32 = 1.0;
/// 手機亂數種子的混合常數（不是密碼學用途），和車流用不同的亂數，開手機不改變車流。
const PHONE_MIX: u64 = 0x0050_484F_4E45;

/// 手機分心（劇情模式學生章節）：每隔一段時間響一次，響了就拿起來，按 F 才收起。
#[derive(Clone, Debug)]
struct Phone {
    rng: Rng,
    /// 下一次響的模擬時間。
    next_ring: f32,
    /// 現在拿著手機。
    up: bool,
    /// 響過幾次；拿著的是第 rings - 1 則訊息。
    rings: usize,
}

impl Phone {
    fn schedule(&mut self, now: f32) {
        self.next_ring = now + self.rng.range(PHONE_INTERVAL.0, PHONE_INTERVAL.1);
    }

    /// 這一步開始時：拿著就看要不要收起（收起後重新計時），沒拿著就看響了沒。
    fn update(&mut self, now: f32, put_away: bool) {
        if self.up {
            if put_away {
                self.up = false;
                self.schedule(now);
            }
        } else if now >= self.next_ring {
            self.up = true;
            self.rings += 1;
        }
    }
}

/// 車在路線上佔的範圍：(車頭, 車尾, 會往前佔到哪)，都是沿路線的距離。
type RouteSpan = (f32, f32, f32);

/// track_crossing 用的行人位置分類（見那裡的轉移表）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// 斑馬線上，或斑馬線旁的容許帶。
    Crossing,
    /// 安全島上，或島旁的容許帶。
    Island,
    /// 一般人行道。
    Sidewalk,
    /// 其他地方（車道）。
    Road,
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
    /// 每步由 `clock` 換算，不直接累加 f32（標題畫面掛幾天也不會越走越慢，#74）。
    pub time: f32,
    /// 以 f64 累加的模擬時間；`time` 被外部直接改過時，下一步從 `time` 重新接上。
    clock: f64,
    pub ped: Pedestrian,
    pub vehicles: Vec<Vehicle>,
    pub outcome: Outcome,
    /// 行人走不過去的範圍（blocked 加道具，輪椅再加高低差），開局算一次。
    walk_blocked: Vec<Rect>,
    /// 擋視線的範圍（occluders 加攤販與違停廂型車），開局算一次。
    sight_blocked: Vec<Rect>,
    /// 擋駕駛看行人的範圍（違停廂型車），開局算一次。
    driver_view_blocked: Vec<Rect>,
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
    /// 這次穿越是不是在行人恆亮綠燈（不含閃爍）時踏上斑馬線：None 表示還沒踏上；
    /// 踏上任一斑馬線時記下，回到一般人行道或離斑馬線超過 ROAD_TOLERANCE 時清掉
    /// （踩出斑馬線側邊 ROAD_TOLERANCE 內仍保留）。站上安全島時保留，
    /// 同一個綠燈週期內接著走下一段沿用；在島上遇到紅燈才清掉。
    crossing_on_green: Option<bool>,
    /// 最後站過的一般人行道（不是安全島）在 level.sidewalks 的索引：這次穿越的起點路緣。
    start_curb: Option<usize>,
    /// 穿越途中站上了安全島、還沒遇到紅燈（crossing_on_green 保留著），下一次踏上斑馬線時依燈號重新判斷。
    from_island: bool,
    /// 手機分心；None（預設）表示沒有手機。
    phone: Option<Phone>,
    /// 行人的水平視角（弧度）；預設 vision::FOV，玩家設定可改。
    fov: f32,
    /// 安全評分（各項違規次數）。
    score: Score,
    /// 上一步結束時各項違規是不是正在發生：(在車道上, 搶在車前)；
    /// 從「沒有」變成「有」才算一次。
    score_state: (bool, bool),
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
        let walk_blocked = level.walk_blocked_for(&profile);
        let sight_blocked = level.sight_blocked();
        let driver_view_blocked = level.driver_view_blocked();
        let mut world = World {
            level,
            time: 0.0,
            clock: 0.0,
            ped,
            vehicles: Vec::new(),
            outcome: Outcome::Running,
            walk_blocked,
            sight_blocked,
            driver_view_blocked,
            rng,
            next_spawn,
            vehicle_spawner: Vec::new(),
            route_id,
            next_vehicle_id: 0,
            acc: 0.0,
            crossing_on_green: None,
            from_island: false,
            start_curb: None,
            phone: None,
            fov: FOV,
            score: Score::default(),
            score_state: (false, false),
        };
        world.park();
        world.warm_up();
        world
    }

    /// 有倒車路線的產生器：開局（暖機前）就在格子裡放一台停著的車，停 interval 內的隨機秒數後倒車；之後不再放車。
    fn park(&mut self) {
        for (i, sp) in self.level.spawners.iter().enumerate() {
            if sp.reverse.is_none() {
                continue;
            }
            let yields = self.rng.next_f32() < sp.yield_chance;
            let wait = self.rng.range(sp.interval.0, sp.interval.1);
            let mut v = Vehicle::parked(sp, yields, wait);
            v.id = self.next_vehicle_id;
            self.next_vehicle_id += 1;
            self.vehicles.push(v);
            self.vehicle_spawner.push(i);
            self.next_spawn[i] = f32::INFINITY;
        }
    }

    /// 開啟手機分心（劇情模式學生章節）：從現在起 PHONE_INTERVAL 秒內響第一次。
    /// 手機用自己的亂數（由關卡種子混出），車流和不開手機時完全相同。
    pub fn with_phone(mut self) -> World {
        let mut phone = Phone {
            rng: Rng::new(self.level.seed ^ PHONE_MIX),
            next_ring: 0.0,
            up: false,
            rings: 0,
        };
        phone.schedule(self.time);
        self.phone = Some(phone);
        self
    }

    /// 現在是不是拿著手機。
    pub fn phone_up(&self) -> bool {
        self.phone.as_ref().is_some_and(|p| p.up)
    }

    /// 拿著手機時，正在看第幾則訊息（0 起算，每響一次加一；game 對訊息清單取餘數）。
    pub fn phone_message(&self) -> Option<usize> {
        self.phone.as_ref().filter(|p| p.up).map(|p| p.rings - 1)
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
        if let Some(phone) = &mut self.phone {
            phone.update(self.time, input.put_phone_away);
        }
        let scale = if self.phone_up() { PHONE_SLOWDOWN } else { 1.0 };
        let lv = &self.level;
        // 停在格子裡的車也走不過去（車身外接矩形）；開始倒車才拿掉，改由下面的碰撞判定。
        let standing: Vec<Rect> = self
            .vehicles
            .iter()
            .filter(|v| v.standing())
            .map(Vehicle::bounds)
            .collect();
        if standing.is_empty() {
            self.ped
                .step_scaled(DT, input, lv.size, &self.walk_blocked, scale);
        } else {
            let blocked = [self.walk_blocked.as_slice(), &standing].concat();
            self.ped.step_scaled(DT, input, lv.size, &blocked, scale);
        }
        self.track_crossing();
        self.spawn();
        self.drive(true);
        self.track_score();

        let lv = &self.level;
        let r = self.ped.profile.radius;
        if let Some(v) = self
            .vehicles
            .iter()
            .find(|v| !v.standing() && circle_hits_obb(self.ped.pos, r, &v.obb()))
        {
            // 恆亮綠燈時踏上斑馬線、紅燈時還在路上被撞：是綠燈秒數不夠，不是闖紅燈。
            // 紅燈或閃綠燈時踏上斑馬線、被撞時是紅燈：是闖紅燈，不論哪台車、哪種車型撞到。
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
        if self.clock as f32 != self.time {
            self.clock = f64::from(self.time);
        }
        self.clock += f64::from(DT);
        self.time = self.clock as f32;
        &self.outcome
    }

    /// 記錄這次穿越從什麼燈號開始（crossing_on_green），死因判定與安全評分的「等綠燈」共用。
    ///
    /// 每一步先依行人位置分成五類（依序判斷，先符合的算）：
    /// - 斑馬線：在任一斑馬線上。
    /// - 人行道：在一般人行道上（不是安全島）。
    /// - 安全島：在安全島上，或同時在安全島與斑馬線的 ROAD_TOLERANCE 內（島旁的容許帶）。
    /// - 容許帶：不在人行道上、在斑馬線的 ROAD_TOLERANCE 內（踩出斑馬線側邊、沿斑馬線外側走）。
    /// - 車道：其他地方。
    ///
    /// 再依位置與燈號（綠＝恆亮綠燈、閃＝綠燈閃爍、紅）轉移；「前」是這一步之前的記錄，「島」是 from_island：
    ///
    /// | 位置          | 前＝無          | 前＝有、島＝否 | 前＝有、島＝是（從島上出發）   |
    /// |---------------|-----------------|----------------|--------------------------------|
    /// | 斑馬線／容許帶 | 綠：是，閃紅：否 | 不變           | 綠：是，閃：不變，紅：否       |
    /// | 安全島         | 不變（無）      | 紅：清掉，其他不變 | 紅：清掉，其他不變         |
    /// | 人行道／車道   | 清掉            | 清掉           | 清掉                           |
    ///
    /// 之後的「島」：安全島是「轉移後有沒有記錄」，其他位置都是否。
    /// 例外（起點路緣，比上表優先）：在斑馬線／容許帶、燈號紅（或前＝無、燈號閃），而行人還在起點路緣
    /// （start_curb：最後站過的人行道或安全島）的 ROAD_TOLERANCE 內，記錄清掉、不扣分：只把腳尖踩上斑馬線
    /// 等著，還沒出發。紅燈或閃綠燈時離開這 1 公尺才依「前＝無」記成紅燈出發並扣分；等到下一輪恆亮綠燈
    /// 才走是綠燈出發；退回人行道則沒有穿越、不扣分。前＝有的閃綠燈（綠燈出發、從島上接著走）照上表。
    /// 過了起點路緣才轉紅的不受影響（仍是綠燈出發、走不完是綠燈秒數過短）。
    /// 離開斑馬線超過 ROAD_TOLERANCE（走到車道或人行道）記錄就清掉，回來時算另一次穿越。
    /// 閃綠燈時還沒進入斑馬線的人不該再進入，所以從無記錄踏上時，閃綠燈當成紅燈出發；
    /// 從島上接著走、同一個綠燈週期內（島上沒遇到紅燈）閃綠燈時沿用島前的記錄。
    /// 安全評分：有行人號誌時，記錄從不是「否」變成「否」就扣一次等綠燈的分。
    fn track_crossing(&mut self) {
        let pos = self.ped.pos;
        let lv = &self.level;
        let before = self.crossing_on_green;
        let near_crosswalk = lv
            .crosswalks
            .iter()
            .any(|c| c.expand(ROAD_TOLERANCE).contains(pos));
        let on_crosswalk = lv.crosswalks.iter().any(|c| c.contains(pos));
        let on_sidewalk = lv.sidewalks.iter().position(|s| s.contains(pos));
        let island_zone = |s: &Rect| lv.is_island(s) && s.expand(ROAD_TOLERANCE).contains(pos);
        let place = if on_crosswalk {
            Place::Crossing
        } else if let Some(i) = on_sidewalk {
            // 一般人行道與安全島都是起點路緣：下一段從這裡出發。
            self.start_curb = Some(i);
            if lv.is_island(&lv.sidewalks[i]) {
                Place::Island
            } else {
                Place::Sidewalk
            }
        } else if near_crosswalk && lv.sidewalks.iter().any(island_zone) {
            Place::Island
        } else if near_crosswalk {
            Place::Crossing
        } else {
            Place::Road
        };
        let light = self.ped_light();
        match place {
            Place::Crossing => {
                // 紅燈（或從無記錄、閃綠燈）時還在起點路緣 ROAD_TOLERANCE 內：只是腳尖踩上去等，還沒出發；
                // 清掉記錄、不扣分，離開這 1 公尺時再依當時燈號記錄（紅燈或閃綠燈就扣）。
                // 從島上同一個綠燈週期接著走（前＝有）的閃綠燈不在此列，照上表沿用。
                let at_start_curb = self
                    .start_curb
                    .and_then(|i| lv.sidewalks.get(i))
                    .is_some_and(|s| s.expand(ROAD_TOLERANCE).contains(pos));
                self.crossing_on_green = match (before, self.from_island) {
                    _ if at_start_curb
                        && (light == PedLight::Red
                            || (light == PedLight::Flashing && before.is_none())) =>
                    {
                        None
                    }
                    (None, _) => Some(light == PedLight::Green),
                    (Some(prev), true) => Some(match light {
                        PedLight::Green => true,
                        PedLight::Flashing => prev,
                        _ => false,
                    }),
                    (keep, false) => keep,
                };
                self.from_island = false;
            }
            Place::Island => {
                // 在島上遇到紅燈：這個綠燈週期結束了，下一段從島上重新出發，依當時燈號重新記錄。
                if light == PedLight::Red {
                    self.crossing_on_green = None;
                }
                self.from_island = self.crossing_on_green.is_some();
            }
            Place::Sidewalk | Place::Road => {
                self.crossing_on_green = None;
                self.from_island = false;
            }
        }
        if lv.signal.ped_signal && self.crossing_on_green == Some(false) && before != Some(false) {
            self.score.red_light += 1;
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

    /// 這一局到目前為止的安全評分。
    pub fn score(&self) -> Score {
        self.score
    }

    /// 更新安全評分的走進車道與搶在車前：各自從沒有變成有的那一步記一次。
    /// 「等綠燈」在 track_crossing 和死因用同一套判定記。
    fn track_score(&mut self) {
        let pos = self.ped.pos;
        let lv = &self.level;
        let road = in_road(pos, &lv.sidewalks, &lv.crosswalks, &lv.shoulders);
        let close = self.close_call();
        let (was_road, was_close) = self.score_state;
        if road && !was_road {
            self.score.road += 1;
        }
        if close && !was_close {
            self.score.close_calls += 1;
        }
        self.score_state = (road, close);
    }

    /// 有沒有行駛中（往前開或倒車）、沒在煞車的車，照現在的速度與行進方向 CLOSE_CALL_SECS 秒內會撞上行人。
    /// 停下或正在煞車的車表示駕駛看到你了，不算；停在格子裡還沒倒車的車也不算。
    fn close_call(&self) -> bool {
        let r = self.ped.profile.radius;
        let pos = self.ped.pos;
        self.vehicles
            .iter()
            .filter(|v| v.speed >= STOPPED_SPEED && !v.braking)
            .any(|v| {
                v.predicted_obbs(v.speed * CLOSE_CALL_SECS, CLOSE_CALL_STEP)
                    .is_some_and(|bodies| bodies.iter().any(|b| circle_hits_obb(pos, r, b)))
            })
    }

    /// 行人的水平視角（弧度）。
    pub fn fov(&self) -> f32 {
        self.fov
    }

    /// 改行人的水平視角（弧度）：玩家設定的視野角，看得到的範圍與畫面一致。
    pub fn set_fov(&mut self, rad: f32) {
        self.fov = rad;
    }

    /// 夜間關卡的路燈；白天回 None。
    pub fn night_lights(&self) -> Option<&[StreetLight]> {
        self.level.night.as_ref().map(|n| n.lights.as_slice())
    }

    /// 行人現在看不看得到第 i 台車。夜間車開著燈，看得到的距離是 NIGHT_CAR_RANGE。
    pub fn vehicle_visible(&self, i: usize) -> bool {
        let range = if self.level.night.is_some() {
            NIGHT_CAR_RANGE
        } else {
            RANGE
        };
        can_see_within(
            self.ped.pos,
            self.ped.yaw,
            self.fov,
            &self.vehicles[i].obb(),
            &self.sight_blocked,
            range,
        )
    }

    /// 看得到第 i 台車、它正在煞車或已停下，且你不在駕駛死角裡、中間沒有違停廂型車擋著
    /// （夜間還要被照亮）：駕駛看見你了。
    /// 低頭看手機時一律對不上眼。
    pub fn eye_contact(&self, i: usize) -> bool {
        let v = &self.vehicles[i];
        !self.phone_up()
            && self.vehicle_visible(i)
            && (v.braking || v.speed < STOPPED_SPEED)
            && v.sees_ped(self.ped.pos, self.night_lights())
            && !v.view_blocked_by(self.ped.pos, &self.driver_view_blocked)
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
                .any(|(v, &k)| {
                    self.route_id[k] == route
                        && v.route_span().is_some_and(|(_, back)| back < clearance)
                });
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

    /// 每台車依自己的號誌群組與同路線上最近的前車推進，再移除開完路線的車。
    /// ped_present 為 false（暖機）時，車輛不為行人禮讓。
    fn drive(&mut self, ped_present: bool) {
        let lv = &self.level;
        let ped_light = self.ped_light();
        // 先記下這一步開始時每台車的路線、在路線上佔的範圍 (車頭, 車尾) 與會往前佔到哪
        // （往前開的車：車頭加煞停距離；倒車的車：接點前 REVERSE_AHEAD），前車一律用步進前的狀態。
        // 停在格子裡的車不佔路線。
        let mut snapshot: Vec<(usize, Option<RouteSpan>)> = self
            .vehicles
            .iter()
            .zip(&self.vehicle_spawner)
            .map(|(v, &k)| {
                let reach = |s: f32| {
                    if v.reversing() {
                        s + REVERSE_AHEAD
                    } else {
                        s + v.speed * v.speed / (2.0 * MAX_DECEL) + 1.0
                    }
                };
                (
                    self.route_id[k],
                    v.route_span().map(|(s, back)| (s, back, reach(s))),
                )
            })
            .collect();
        for i in 0..self.vehicles.len() {
            let (route, span) = snapshot[i];
            let others = || {
                snapshot
                    .iter()
                    .enumerate()
                    .filter(move |&(j, &(r, _))| j != i && r == route)
                    .filter_map(|(_, &(_, sp))| sp)
            };
            let v = &mut self.vehicles[i];
            let leader_back = span.and_then(|(s, _, _)| {
                others()
                    .filter(|&(sj, _, _)| sj > s)
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, back, _)| back)
            });
            // 停在格子裡的車要倒出來：接點後方一個車身加跟車距離、到接點前 REVERSE_AHEAD 之間，
            // 沒有車佔著，也沒有車會在煞停前開進來。
            let reverse_clear = v.join().is_some_and(|join| {
                let lo = join - 2.0 * v.kind.half_extents().x - FOLLOW_GAP;
                let hi = join + REVERSE_AHEAD;
                !others().any(|(_, back, reach)| back < hi && reach > lo)
            });
            let ctx = VehicleCtx {
                light: lv.signal.car(v.signal_group, self.time),
                ped_pos: self.ped.pos,
                ped_has_right_of_way: ped_present && ped_light != PedLight::Red,
                crosswalks: &lv.crosswalks,
                leader_back,
                view_blocked: &self.driver_view_blocked,
                reverse_clear,
                night: lv.night.as_ref().map(|n| n.lights.as_slice()),
            };
            let was_parked = matches!(v.phase, Phase::Parked { .. });
            v.step(DT, &ctx);
            // 這一步開始倒車的車，後面的車馬上看得到：同一步不會有兩台相鄰的車一起倒出來。
            if was_parked && v.reversing() {
                snapshot[i].1 = v.route_span().map(|(s, back)| (s, back, s + REVERSE_AHEAD));
            }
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
    use crate::level::{LevelDef, Night, Prop, PropKind, Spawner, VehicleKind};
    use crate::pedestrian::{PedInput, Profile};
    use crate::score::Score;
    use crate::signal::{CarPhase, SignalPlan};
    use crate::vehicle::{REVERSE_SPEED, Vehicle};
    use crate::vision::StreetLight;
    use std::f32::consts::{FRAC_PI_2, PI};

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
            reverse: None,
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
            curbs: vec![],
            ramps: vec![],
            shoulders: vec![],
            night: None,
        }
    }

    fn far_goal() -> Rect {
        rect(34.0, 34.0, 38.0, 38.0)
    }

    const FWD: PedInput = PedInput {
        forward: 1.0,
        strafe: 0.0,
        turn: 0.0,
        put_phone_away: false,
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
    /// 行人號誌不閃爍（ped_flash_last = 0）：綠燈一直是恆亮綠燈。
    fn walk_plan(ped_green: (f32, f32), sidewalks: Vec<Rect>, plan: &[(f32, f32)]) -> Outcome {
        walk_plan_flash(ped_green, 0.0, sidewalks, plan)
    }

    /// 同 walk_plan，綠燈最後 flash_last 秒閃爍。
    fn walk_plan_flash(
        ped_green: (f32, f32),
        flash_last: f32,
        sidewalks: Vec<Rect>,
        plan: &[(f32, f32)],
    ) -> Outcome {
        let mut lv = level(vec![lane(0.0)], far_goal());
        lv.signal.ped_green = ped_green;
        lv.signal.ped_flash_last = flash_last;
        lv.sidewalks = sidewalks;
        run_plan(lv, plan)
    }

    /// 行人從 (14.5, 10) 出發，沿 plan 在 lv 裡走（同 walk_plan），回結果。
    fn run_plan(lv: LevelDef, plan: &[(f32, f32)]) -> Outcome {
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
    fn entered_on_flashing_hit_on_red_is_jaywalk() {
        // 綠燈 0–2 秒、最後 8 秒閃爍：踏上斑馬線時已經在閃，閃綠燈時不該再進入，被撞判闖紅燈而非綠燈秒數過短。
        let outcome = walk_plan_flash((0.0, 2.0), 8.0, vec![], &[(17.0, 0.0)]);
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

    /// 兩段斑馬線（x 15–19、21–25）中間是安全島（x 19–21），車道 x = 23 的車不禮讓，
    /// 第一台車 8–9 秒才出現。行人綠燈 0–6 秒，最後 3 秒閃爍。
    fn island_level() -> LevelDef {
        let mut car = lane(0.0);
        car.route = vec![V2::new(23.0, -10.0), V2::new(23.0, 50.0)];
        car.interval = (8.0, 9.0);
        let mut lv = level(vec![car], far_goal());
        lv.crosswalks = vec![rect(15.0, 8.0, 19.0, 12.0), rect(21.0, 8.0, 25.0, 12.0)];
        lv.sidewalks = vec![rect(5.0, 8.0, 15.0, 12.0), rect(19.0, 6.0, 21.0, 14.0)];
        lv.signal.ped_green = (0.0, 6.0);
        lv.signal.ped_flash_last = 3.0;
        assert!(lv.is_island(&lv.sidewalks[1]));
        lv
    }

    #[test]
    fn green_start_through_island_on_flashing_is_short_green() {
        // 恆亮綠燈踏上第一段，同一個綠燈週期內走過安全島，閃綠燈時接著走第二段：是同一次穿越，紅燈時被撞是綠燈秒數過短。
        let outcome = run_plan(island_level(), &[(23.0, 0.0)]);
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
    fn leaving_island_on_red_is_jaywalk() {
        // 走到安全島停下，紅燈（7 秒）才走第二段：從島上重新出發，算闖紅燈。
        let outcome = run_plan(island_level(), &[(20.0, 0.0), (23.0, 7.0)]);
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

    /// island_level 裡沿 plan 走（同 run_plan），走完最後一段就停，回世界。
    fn island_walk(plan: &[(f32, f32)]) -> World {
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        let mut leg = 0;
        while let Some(&(x, after)) = plan.get(leg) {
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
            let outcome = *w.step(&input);
            assert_eq!(outcome, Outcome::Running, "t = {}", w.time);
            assert!(w.time < 120.0, "走不完");
        }
        w
    }

    #[test]
    fn short_stop_on_island_then_flashing_keeps_green_start() {
        // 恆亮綠燈出發，在島上停到 4.5 秒（同一個綠燈週期、已在閃）才走第二段：沿用綠燈出發，不扣分。
        let w = island_walk(&[(20.0, 0.0), (21.5, 4.5)]);
        assert!(w.level().crosswalks[1].contains(w.ped.pos));
        assert_eq!(w.crossing_on_green, Some(true));
        assert_eq!(w.score().red_light, 0);
    }

    #[test]
    fn waiting_on_island_through_red_then_flashing_is_red_start() {
        // 在島上等過整個紅燈，到下一輪閃綠燈（63–66 秒）才走出島的 1 公尺（x 22.1）：
        // 不是同一個綠燈週期，算紅燈出發、扣分。
        let w = island_walk(&[(20.0, 0.0), (22.1, 64.0)]);
        assert!(w.level().crosswalks[1].contains(w.ped.pos));
        assert_eq!(w.crossing_on_green, Some(false));
        assert_eq!(w.score().red_light, 1);
    }

    #[test]
    fn green_start_through_island_on_flashing_keeps_score() {
        // 評分與死因用同一套判定：綠燈出發、同一個綠燈週期內走過安全島，不扣等綠燈的分。
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        hold(&mut w, &FWD, 6.0);
        assert!(w.ped.pos.x > 22.0, "x = {}", w.ped.pos.x);
        assert_eq!(w.score().red_light, 0);
    }

    #[test]
    fn stepping_just_off_crosswalk_keeps_green_start() {
        // 恆亮綠燈（0–1 秒）踏上斑馬線，閃綠燈時往北踩出斑馬線側邊 0.3 公尺再回來，走到車道中央站著：
        // 斑馬線外 1 公尺內還是同一次穿越，不扣等綠燈的分；紅燈時被撞是綠燈秒數過短。
        let mut car = lane(0.0);
        car.interval = (6.0, 7.0);
        let mut lv = level(vec![car], far_goal());
        lv.signal.ped_green = (0.0, 4.0);
        lv.signal.ped_flash_last = 3.0;
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        let mut leg = 0;
        let mut stepped_out_while_flashing = false;
        for _ in 0..secs(30.0) {
            let p = w.ped.pos;
            let (yaw, go) = match leg {
                0 if p.x < 15.5 => (0.0, true),
                0 => {
                    leg = 1;
                    (FRAC_PI_2, true)
                }
                1 if p.y < 12.3 => (FRAC_PI_2, true),
                1 => {
                    stepped_out_while_flashing = w.ped_light() == PedLight::Flashing;
                    leg = 2;
                    (-FRAC_PI_2, true)
                }
                2 if p.y > 10.0 => (-FRAC_PI_2, true),
                2 => {
                    leg = 3;
                    (0.0, true)
                }
                _ if p.x < 17.0 => (0.0, true),
                _ => (0.0, false),
            };
            w.ped.yaw = yaw;
            let input = if go { FWD } else { PedInput::default() };
            if *w.step(&input) != Outcome::Running {
                break;
            }
        }
        assert!(stepped_out_while_flashing, "應該在閃綠燈時踩出斑馬線");
        assert_eq!(w.score().red_light, 0);
        assert!(
            matches!(
                w.outcome,
                Outcome::Dead {
                    kind: DeathKind::ShortGreen,
                    ..
                }
            ),
            "outcome = {:?}",
            w.outcome
        );
    }

    /// 一段走法：(朝向, 走到哪裡算到, 最早出發時間)。
    type Leg<'a> = (f32, &'a dyn Fn(V2) -> bool, f32);

    /// 依序把行人轉向 legs\[i\].0（弧度），往前走到 legs\[i\].1 回 true 為止；
    /// legs\[i\].2 是這段最早什麼時候出發（之前站著不動）。走完最後一段就停。
    fn walk_legs(w: &mut World, legs: &[Leg]) {
        for &(yaw, done, after) in legs {
            while w.time < after {
                w.step(&PedInput::default());
            }
            w.ped.yaw = yaw;
            while !done(w.ped.pos) {
                assert_eq!(*w.step(&FWD), Outcome::Running);
                assert!(w.time < 120.0, "走不到");
            }
        }
    }

    /// track_crossing 的轉移表逐格檢查（island_level：綠 0–3 秒、閃 3–6 秒、紅 6–60 秒）。
    #[test]
    fn track_crossing_table() {
        let g = PedLight::Green;
        let f = PedLight::Flashing;
        let r = PedLight::Red;
        let time = |l: PedLight| match l {
            PedLight::Green => 1.0,
            PedLight::Flashing => 4.0,
            _ => 7.0,
        };
        // 各類位置的代表點。
        let crosswalk = V2::new(17.0, 10.0);
        let crossing_band = V2::new(17.0, 12.5);
        let island = V2::new(20.0, 10.0);
        let island_band = V2::new(18.7, 12.6);
        let sidewalk = V2::new(10.0, 10.0);
        let road = V2::new(17.0, 14.0);
        type Row = (V2, PedLight, Option<bool>, bool, Option<bool>, bool, u32);
        let mut rows: Vec<Row> = Vec::new();
        // (位置, 燈, 前記錄, 前島, 後記錄, 後島, 扣分)
        for p in [crosswalk, crossing_band] {
            rows.extend([
                (p, g, None, false, Some(true), false, 0),
                (p, f, None, false, Some(false), false, 1),
                (p, r, None, false, Some(false), false, 1),
                (p, g, Some(true), false, Some(true), false, 0),
                (p, f, Some(true), false, Some(true), false, 0),
                (p, r, Some(true), false, Some(true), false, 0),
                (p, r, Some(false), false, Some(false), false, 0),
                (p, g, Some(false), true, Some(true), false, 0),
                (p, f, Some(true), true, Some(true), false, 0),
                (p, f, Some(false), true, Some(false), false, 0),
                (p, r, Some(true), true, Some(false), false, 1),
            ]);
        }
        for p in [island, island_band] {
            rows.extend([
                (p, g, Some(true), false, Some(true), true, 0),
                (p, f, Some(true), false, Some(true), true, 0),
                (p, r, Some(true), true, None, false, 0),
                (p, r, Some(false), true, None, false, 0),
                (p, g, None, false, None, false, 0),
                (p, r, None, false, None, false, 0),
            ]);
        }
        for p in [sidewalk, road] {
            for l in [g, f, r] {
                rows.push((p, l, Some(true), true, None, false, 0));
                rows.push((p, l, Some(false), false, None, false, 0));
            }
        }
        for (i, &(p, l, rec, isl, want_rec, want_isl, red)) in rows.iter().enumerate() {
            let mut w = World::new(island_level(), Profile::ADULT);
            w.time = time(l);
            assert_eq!(w.ped_light(), l);
            w.ped.pos = p;
            w.crossing_on_green = rec;
            w.from_island = isl;
            w.track_crossing();
            assert_eq!(
                (w.crossing_on_green, w.from_island, w.score().red_light),
                (want_rec, want_isl, red),
                "第 {i} 列：{p:?} {l:?} 前 {rec:?}/{isl}"
            );
        }
    }

    /// 轉移表的「起點路緣」例外：紅燈時還在起點人行道或安全島的 ROAD_TOLERANCE 內，等於還沒出發，
    /// 記錄清掉、不扣分；離開起點路緣以後才轉紅的不受影響。
    #[test]
    fn track_crossing_start_curb() {
        // (位置, 燈, 起點路緣, 前記錄, 後記錄, 扣分)；都不是從島上出發。
        let rows = [
            (
                V2::new(15.5, 10.0),
                PedLight::Red,
                Some(0),
                Some(true),
                None,
                0,
            ),
            (
                V2::new(14.5, 12.5),
                PedLight::Red,
                Some(0),
                Some(true),
                None,
                0,
            ),
            (V2::new(15.5, 10.0), PedLight::Red, Some(0), None, None, 0),
            (
                V2::new(15.5, 10.0),
                PedLight::Flashing,
                Some(0),
                None,
                None,
                0,
            ),
            (
                V2::new(16.5, 10.0),
                PedLight::Flashing,
                Some(0),
                None,
                Some(false),
                1,
            ),
            (
                V2::new(21.5, 10.0),
                PedLight::Red,
                Some(1),
                Some(true),
                None,
                0,
            ),
            (
                V2::new(16.5, 10.0),
                PedLight::Red,
                Some(0),
                None,
                Some(false),
                1,
            ),
            (
                V2::new(15.5, 10.0),
                PedLight::Flashing,
                Some(0),
                Some(true),
                Some(true),
                0,
            ),
            (
                V2::new(17.0, 10.0),
                PedLight::Red,
                Some(0),
                Some(true),
                Some(true),
                0,
            ),
            (
                V2::new(15.5, 10.0),
                PedLight::Red,
                None,
                Some(true),
                Some(true),
                0,
            ),
        ];
        for (i, &(p, l, curb, rec, want, red)) in rows.iter().enumerate() {
            let mut w = World::new(island_level(), Profile::ADULT);
            w.time = if l == PedLight::Red { 7.0 } else { 4.0 };
            assert_eq!(w.ped_light(), l);
            w.ped.pos = p;
            w.crossing_on_green = rec;
            w.from_island = false;
            w.start_curb = curb;
            w.track_crossing();
            assert_eq!(
                (w.crossing_on_green, w.score().red_light),
                (want, red),
                "第 {i} 列：{p:?} {l:?} 起點路緣 {curb:?} 前 {rec:?}"
            );
        }
        // 站在一般人行道或安全島上都會記下起點路緣。
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(10.0, 10.0);
        w.track_crossing();
        assert_eq!(w.start_curb, Some(0));
        w.ped.pos = V2::new(20.0, 10.0);
        w.track_crossing();
        assert_eq!(w.start_curb, Some(1));
    }

    #[test]
    fn toe_on_crosswalk_then_waiting_through_red_is_jaywalk() {
        // 恆亮綠燈（0–2 秒）時只把腳尖踩上斑馬線（x 15.2），原地等到紅燈（3 秒）才走進車道：
        // 等於紅燈才出發，扣等綠燈的分，被撞判闖紅燈而不是綠燈秒數過短。
        // 車道放在 x 18，行人走出起點路緣的 1 公尺（x 16）以後才會被撞。
        let mut car = lane(0.0);
        car.route = vec![V2::new(18.0, -10.0), V2::new(18.0, 50.0)];
        let mut lv = level(vec![car], far_goal());
        lv.signal.ped_green = (0.0, 2.0);
        lv.signal.ped_flash_last = 0.0;
        lv.sidewalks = vec![rect(5.0, 8.0, 15.0, 12.0)];
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        walk_legs(&mut w, &[(0.0, &|p: V2| p.x >= 15.2, 0.0)]);
        while w.time < 3.0 {
            w.step(&PedInput::default());
        }
        assert_eq!(w.ped_light(), PedLight::Red);
        while w.outcome == Outcome::Running && w.time < 60.0 {
            let input = if w.ped.pos.x < 17.0 {
                FWD
            } else {
                PedInput::default()
            };
            w.step(&input);
        }
        assert_eq!(w.score().red_light, 1);
        assert!(
            matches!(
                w.outcome,
                Outcome::Dead {
                    kind: DeathKind::Jaywalk,
                    ..
                }
            ),
            "outcome = {:?}",
            w.outcome
        );
    }

    #[test]
    fn toe_on_crosswalk_then_back_to_sidewalk_does_not_count() {
        // 恆亮綠燈時只把腳尖踩上斑馬線（x 15.2），等到紅燈後退回人行道、沒過馬路：不扣等綠燈的分。
        let mut lv = level(vec![lane(0.0)], far_goal());
        lv.signal.ped_green = (0.0, 2.0);
        lv.signal.ped_flash_last = 0.0;
        lv.sidewalks = vec![rect(5.0, 8.0, 15.0, 12.0)];
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        walk_legs(
            &mut w,
            &[
                (0.0, &|p: V2| p.x >= 15.2, 0.0),
                (PI, &|p: V2| p.x <= 14.0, 3.0),
            ],
        );
        assert_eq!(w.ped_light(), PedLight::Red);
        assert_eq!(w.crossing_on_green, None);
        assert_eq!(w.score().red_light, 0);
    }

    #[test]
    fn toe_on_during_flashing_then_next_green_does_not_count() {
        // 閃綠燈（3–6 秒）時只把腳尖踩上斑馬線（x 15.2），等到下一輪恆亮綠燈（60 秒起）才走：
        // 閃綠燈時沒有出發，綠燈才出發，不扣等綠燈的分。
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        walk_legs(
            &mut w,
            &[
                (0.0, &|p: V2| p.x >= 15.2, 4.0),
                (0.0, &|p: V2| p.x >= 17.0, 60.5),
            ],
        );
        assert_eq!(w.ped_light(), PedLight::Green);
        assert_eq!(w.crossing_on_green, Some(true));
        assert_eq!(w.score().red_light, 0);
    }

    #[test]
    fn walking_past_start_curb_during_flashing_counts_once() {
        // 閃綠燈時從人行道走出起點路緣的 1 公尺（x 16.5）：閃綠燈才出發，扣一次等綠燈的分。
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        walk_legs(&mut w, &[(0.0, &|p: V2| p.x >= 16.5, 4.0)]);
        assert_eq!(w.ped_light(), PedLight::Flashing);
        assert_eq!(w.crossing_on_green, Some(false));
        assert_eq!(w.score().red_light, 1);
    }

    #[test]
    fn toe_off_island_waiting_through_red_is_red_start() {
        // 綠燈出發走到安全島，閃綠燈時只把腳尖踩上第二段（x 21.5），原地等到紅燈（7 秒）才走：
        // 島也是起點路緣，等於紅燈從島上出發，扣等綠燈的分。
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        walk_legs(
            &mut w,
            &[
                (0.0, &|p: V2| p.x >= 21.5, 0.0),
                (0.0, &|p: V2| p.x >= 22.3, 7.0),
            ],
        );
        assert_eq!(w.ped_light(), PedLight::Red);
        assert_eq!(w.crossing_on_green, Some(false));
        assert_eq!(w.score().red_light, 1);
    }

    #[test]
    fn walking_beside_crosswalk_on_red_counts() {
        // 紅燈時不踏上斑馬線，沿斑馬線外側 0.9 公尺（y 12.9，避開號誌桿）走過全程：一樣是紅燈過馬路，扣等綠燈的分。
        let mut w = score_world((59.0, 59.5));
        w.ped.pos = V2::new(14.5, 12.9);
        walk_legs(&mut w, &[(0.0, &|p: V2| p.x >= 19.5, 0.0)]);
        assert_eq!(w.score().red_light, 1);
    }

    #[test]
    fn waiting_beside_island_through_red_is_red_start() {
        // 恆亮綠燈踏上第一段，走到斑馬線北側、安全島旁的容許帶（不站上島），等過紅燈，
        // 下一輪閃綠燈才走回斑馬線：和在島上等過紅燈一樣，算紅燈出發、扣分。
        let mut w = World::new(island_level(), Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        walk_legs(
            &mut w,
            &[
                (0.0, &|p: V2| p.x >= 18.7, 0.0),
                (FRAC_PI_2, &|p: V2| p.y >= 12.6, 0.0),
                (-FRAC_PI_2, &|p: V2| p.y <= 10.0, 63.5),
            ],
        );
        assert!(w.level().crosswalks[0].contains(w.ped.pos));
        assert_eq!(w.ped_light(), PedLight::Flashing);
        assert_eq!(w.crossing_on_green, Some(false));
        assert_eq!(w.score().red_light, 1);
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

    /// 改窄視野角之後，側邊的車看不到也對不上眼：大客車停在停止線，行人在西邊 17 公尺，
    /// 朝向讓車身最靠近視線的一點偏 38 度：85 度（半角 42.5）看得到，70 度（半角 35）看不到。
    #[test]
    fn narrow_fov_hides_side_driver() {
        let mut w = one_bus_world(
            vec![V2::new(17.0, -20.0), V2::new(17.0, 50.0)],
            20.0,
            (30.0, 60.0),
        );
        w.ped.pos = V2::new(0.0, -6.0);
        for _ in 0..secs(8.0) {
            assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
        }
        assert!(w.vehicles[0].speed < STOPPED_SPEED, "大客車應已停下");
        assert!((w.fov() - FOV).abs() < 1e-6, "預設視野角是 vision::FOV");
        let obb = w.vehicles[0].obb();
        let max = std::iter::once(obb.center)
            .chain(obb.corners())
            .map(|p| (p - w.ped.pos).angle())
            .fold(f32::MIN, f32::max);
        w.ped.yaw = max + 38f32.to_radians();
        w.set_fov(85f32.to_radians());
        assert!(w.vehicle_visible(0), "85 度看得到");
        assert!(w.eye_contact(0), "85 度對得上眼");
        w.set_fov(70f32.to_radians());
        assert!(!w.vehicle_visible(0), "70 度看不到");
        assert!(!w.eye_contact(0), "70 度看不到就對不上眼");
    }

    /// 會禮讓、時速 54 公里的車道上站著一個行人（車還沒出現前就站在斑馬線上）。
    fn ped_in_fast_lane(night: Option<Night>) -> Outcome {
        let mut sp = lane(1.0);
        sp.speed = 15.0;
        // 路線起點拉遠，車出現時離斑馬線比煞車距離遠。
        sp.route[0] = V2::new(17.0, -40.0);
        let mut lv = level(vec![sp], far_goal());
        lv.night = night;
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(17.0, 10.0);
        for _ in 0..secs(10.0) {
            if *w.step(&PedInput::default()) != Outcome::Running {
                break;
            }
        }
        w.outcome
    }

    fn lamp_at(x: f32, y: f32, broken: bool) -> StreetLight {
        StreetLight {
            pos: V2::new(x, y),
            radius: 6.0,
            broken,
        }
    }

    /// 夜間暗處：車燈照到行人時已經停不住，會禮讓的車也撞上去；白天或站在亮著的路燈下就停得住。
    #[test]
    fn night_dark_ped_is_seen_too_late() {
        assert_eq!(ped_in_fast_lane(None), Outcome::Running, "白天會停");
        assert!(
            matches!(
                ped_in_fast_lane(Some(Night { lights: vec![] })),
                Outcome::Dead { .. }
            ),
            "暗處：車燈照到才看到，停不住"
        );
        let lit = Night {
            lights: vec![lamp_at(17.0, 10.0, false)],
        };
        assert_eq!(ped_in_fast_lane(Some(lit)), Outcome::Running, "路燈下會停");
        let broken = Night {
            lights: vec![lamp_at(17.0, 10.0, true)],
        };
        assert!(
            matches!(ped_in_fast_lane(Some(broken)), Outcome::Dead { .. }),
            "路燈壞了照樣是暗處"
        );
    }

    /// 夜間：駕駛在車燈裡看到行人、停下來之後就記得他；行人往旁邊走出車燈範圍，只要還在斑馬線上，車照樣等。
    #[test]
    fn night_driver_remembers_seen_ped() {
        let mut sp = lane(1.0);
        sp.route[0] = V2::new(17.0, -40.0);
        let mut lv = level(vec![sp], far_goal());
        lv.crosswalks = vec![rect(10.0, 8.0, 30.0, 12.0)];
        lv.night = Some(Night { lights: vec![] });
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(17.0, 10.0);
        for _ in 0..secs(10.0) {
            assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
        }
        assert!(w.vehicles[0].speed < STOPPED_SPEED, "車燈照到行人，車停下");
        let s = w.vehicles[0].s;
        // 走到車燈照不到的地方，還在斑馬線上。
        w.ped.pos = V2::new(23.0, 10.0);
        let obb = w.vehicles[0].obb();
        assert!(!crate::vision::in_headlights(&obb, w.ped.pos));
        for _ in 0..secs(3.0) {
            w.step(&PedInput::default());
        }
        assert!(
            (w.vehicles[0].s - s).abs() < 0.01,
            "看過的行人還在斑馬線上，車不該開走"
        );
        assert!(w.eye_contact(0) || !w.vehicle_visible(0));
        // 離開斑馬線之後就放行。
        w.ped.pos = V2::new(23.0, 20.0);
        for _ in 0..secs(3.0) {
            w.step(&PedInput::default());
        }
        assert!(w.vehicles[0].s > s + 1.0, "行人離開斑馬線後車就走");
    }

    /// 夜間：停在停止線的大客車旁、車燈照不到的暗處對不上眼；站在亮著的路燈下就對得上。
    #[test]
    fn night_eye_contact_needs_light() {
        let run = |night: Option<Night>| {
            let mut w = one_bus_world(
                vec![V2::new(17.0, -20.0), V2::new(17.0, 50.0)],
                20.0,
                (30.0, 60.0),
            );
            w.level.night = night;
            w.ped.pos = V2::new(14.5, -3.0);
            w.ped.yaw = 0.0;
            for _ in 0..secs(8.0) {
                assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
            }
            assert!(w.vehicles[0].speed < STOPPED_SPEED, "大客車應已停下");
            assert!(w.vehicle_visible(0), "行人應看得到車");
            w.eye_contact(0)
        };
        assert!(run(None), "白天對得上眼");
        assert!(!run(Some(Night { lights: vec![] })), "暗處對不上眼");
        assert!(run(Some(Night {
            lights: vec![lamp_at(14.5, -3.0, false)]
        })));
    }

    /// 夜間行人看車靠車燈：60 公尺外的車白天看不到，夜間看得到。
    #[test]
    fn night_cars_visible_farther() {
        let run = |night: Option<Night>| {
            let mut lv = level(vec![lane(0.0)], far_goal());
            lv.night = night;
            let mut w = World::new(lv, Profile::ADULT);
            while w.vehicles.is_empty() {
                w.step(&PedInput::default());
            }
            let front = w.vehicles[0].obb().center;
            w.ped.pos = front + V2::new(0.0, 60.0);
            w.ped.yaw = -std::f32::consts::FRAC_PI_2;
            w.vehicle_visible(0)
        };
        assert!(!run(None));
        assert!(run(Some(Night { lights: vec![] })));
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

    /// 違停廂型車擋在停著的車和行人之間：行人看得到車，駕駛看不到行人，對不上眼（#67）。
    #[test]
    fn parked_van_blocks_eye_contact() {
        // 車紅燈停在停止線（車頭 (17, 0)），廂型車在行人與車頭之間。
        let car = Spawner {
            route: vec![V2::new(17.0, -20.0), V2::new(17.0, 50.0)],
            interval: (100.0, 100.0),
            stop_line: 20.0,
            ..lane(1.0)
        };
        let mut lv = level(vec![car], far_goal());
        lv.signal.car_groups[0].green = (30.0, 60.0);
        lv.props = vec![Prop {
            kind: PropKind::ParkedVan,
            rect: rect(13.5, 0.5, 15.0, 3.5),
        }];
        let mut w = World::new(lv, Profile::ADULT);
        w.next_spawn[0] = 0.0;
        w.ped.pos = V2::new(12.0, 3.0);
        w.ped.yaw = (V2::new(17.0, 0.0) - w.ped.pos).angle();
        for _ in 0..secs(8.0) {
            assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
        }
        let v = &w.vehicles[0];
        assert!(v.speed < STOPPED_SPEED, "車應已停下");
        assert!(v.s > 17.0 && v.s <= 20.5, "車頭應在停止線前，s = {}", v.s);
        assert!(w.vehicle_visible(0), "行人應看得到車");
        assert!(!w.eye_contact(0), "駕駛被廂型車擋住，不該對上眼");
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
            reverse: None,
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

    /// 標題畫面掛很久（約 9 小時、約 6 天）後再走 60 秒，模擬時間也要前進約 60 秒（#74）。
    #[test]
    fn time_keeps_pace_after_days() {
        for start in [32_768.0_f32, 524_288.0] {
            let mut w = World::new(level(vec![], far_goal()), Profile::ADULT);
            w.time = start;
            for _ in 0..secs(60.0) {
                assert_eq!(*w.step(&PedInput::default()), Outcome::Running);
            }
            let moved = w.time - start;
            assert!(
                (moved - 60.0).abs() < 0.6,
                "從 {start} 秒走 60 秒只前進了 {moved} 秒"
            );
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

    // ---- 安全評分 ----

    /// 人行道 x 5–15、斑馬線 x 15–19（y 8–12），沒有車；行人站 (14.5, 10) 面向東。
    fn score_world(ped_green: (f32, f32)) -> World {
        let mut lv = level(vec![], far_goal());
        lv.signal.ped_green = ped_green;
        lv.sidewalks = vec![rect(5.0, 8.0, 15.0, 12.0)];
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        w
    }

    fn hold(w: &mut World, input: &PedInput, s: f32) {
        for _ in 0..secs(s) {
            w.step(input);
        }
    }

    const BACK: PedInput = PedInput {
        forward: -1.0,
        strafe: 0.0,
        turn: 0.0,
        put_phone_away: false,
    };

    #[test]
    fn score_starts_perfect() {
        let w = score_world((0.0, 60.0));
        assert_eq!(w.score(), Score::default());
    }

    #[test]
    fn stepping_on_crosswalk_on_green_is_fine() {
        let mut w = score_world((0.0, 60.0));
        hold(&mut w, &FWD, 2.0);
        assert!(
            w.level().crosswalks[0].contains(w.ped.pos),
            "應該走上斑馬線"
        );
        assert_eq!(w.score(), Score::default());
    }

    #[test]
    fn stepping_on_crosswalk_on_red_counts() {
        let mut w = score_world((59.0, 59.5));
        hold(&mut w, &FWD, 2.0);
        assert_eq!(w.score().red_light, 1);
        assert_eq!(w.score().points(), Score::MAX_POINTS - 1);
    }

    #[test]
    fn stepping_on_crosswalk_while_flashing_counts() {
        // 綠燈 0–5 秒、最後 8 秒閃爍：一開局就是閃爍，還沒上斑馬線的人不該再踏上去。
        let mut w = score_world((0.0, 5.0));
        assert_eq!(w.ped_light(), PedLight::Flashing);
        hold(&mut w, &FWD, 2.0);
        assert_eq!(w.score().red_light, 1);
    }

    #[test]
    fn red_light_counts_each_entry() {
        // 每次都走過起點路緣的 1 公尺（x 16）才算出發。
        let mut w = score_world((59.0, 59.5));
        hold(&mut w, &FWD, 2.0);
        assert!(w.ped.pos.x > 16.0, "應該走出起點路緣，x = {}", w.ped.pos.x);
        hold(&mut w, &BACK, 3.0);
        assert!(
            !w.level().crosswalks[0].contains(w.ped.pos),
            "應該退回人行道"
        );
        hold(&mut w, &FWD, 3.0);
        assert!(w.ped.pos.x > 16.0, "應該走出起點路緣，x = {}", w.ped.pos.x);
        assert_eq!(w.score().red_light, 2);
    }

    #[test]
    fn no_ped_signal_never_counts_red() {
        let mut lv = level(vec![], far_goal());
        lv.signal.ped_signal = false;
        lv.signal.ped_green = (0.0, 0.0);
        lv.sidewalks = vec![rect(5.0, 8.0, 15.0, 12.0)];
        let mut w = World::new(lv, Profile::ADULT);
        w.ped.pos = V2::new(14.5, 10.0);
        hold(&mut w, &FWD, 2.0);
        assert_eq!(w.score(), Score::default());
    }

    #[test]
    fn walking_into_road_counts_once_per_entry() {
        let mut w = score_world((0.0, 60.0));
        w.ped.yaw = std::f32::consts::FRAC_PI_2;
        hold(&mut w, &FWD, 3.0);
        assert!(w.ped.pos.y > 14.0, "應該走到車道上，y = {}", w.ped.pos.y);
        hold(&mut w, &FWD, 2.0);
        assert_eq!(w.score().road, 1, "一直待在車道上只算一次");
        hold(&mut w, &BACK, 3.0);
        hold(&mut w, &FWD, 3.0);
        assert_eq!(w.score().road, 2);
        assert_eq!(w.score().red_light, 0);
    }

    #[test]
    fn hugging_the_curb_is_not_road() {
        let mut w = score_world((0.0, 60.0));
        w.ped.yaw = std::f32::consts::FRAC_PI_2;
        hold(&mut w, &FWD, 2.0);
        assert!(
            w.ped.pos.y > 12.5 && w.ped.pos.y < 13.0,
            "y = {}",
            w.ped.pos.y
        );
        assert_eq!(w.score(), Score::default());
    }

    /// 車道 x = 17 北上的車（車速 9），車頭在 y = front_y；行人站在車道中央 (17, 10)。
    fn car_toward_ped(front_y: f32, yields: bool, speed: f32) -> World {
        let mut w = World::new(level(vec![lane(0.0)], far_goal()), Profile::ADULT);
        w.vehicles.clear();
        w.vehicle_spawner.clear();
        w.next_spawn = vec![f32::INFINITY];
        let mut v = Vehicle::from_spawner(&w.level.spawners[0], yields);
        // 路線從 y = -10 出發。
        v.set_s(front_y + 10.0);
        v.speed = speed;
        w.vehicles.push(v);
        w.vehicle_spawner.push(0);
        w.ped.pos = V2::new(17.0, 10.0);
        w
    }

    #[test]
    fn car_about_to_hit_counts_close_call_once() {
        let mut w = car_toward_ped(4.0, false, 9.0);
        w.step(&PedInput::default());
        assert_eq!(w.score().close_calls, 1);
        hold(&mut w, &PedInput::default(), 0.2);
        assert_eq!(w.outcome, Outcome::Running);
        assert_eq!(w.score().close_calls, 1, "同一次只算一次");
    }

    #[test]
    fn bus_offtracking_sweep_counts_close_call_before_hit() {
        // 大客車由西往東、以 (20, 10) 為圓心半徑 10 右轉往南。行人站在彎道內側半徑 7.5 公尺、60 度處，
        // 只有內輪差（後軸切進彎內）會掃到。被掃到之前就要算一次搶在車前。
        let center = V2::new(20.0, 10.0);
        let mut route = vec![V2::new(-20.0, 20.0)];
        for i in 0..=90 {
            let t = (i as f32).to_radians();
            route.push(center + V2::new(t.sin(), t.cos()) * 10.0);
        }
        route.push(V2::new(30.0, -30.0));
        let mut sp = lane(0.0);
        sp.kind = VehicleKind::Bus;
        sp.route = route;
        let mut w = World::new(level(vec![sp], far_goal()), Profile::ADULT);
        w.vehicles.clear();
        w.vehicle_spawner.clear();
        w.next_spawn = vec![f32::INFINITY];
        w.vehicles
            .push(Vehicle::from_spawner(&w.level.spawners[0], false));
        w.vehicle_spawner.push(0);
        let t = 60f32.to_radians();
        w.ped.pos = center + V2::new(t.sin(), t.cos()) * 7.5;
        let mut warned_running = false;
        while w.outcome == Outcome::Running && w.time < 30.0 {
            w.step(&PedInput::default());
            if w.outcome == Outcome::Running && w.score().close_calls > 0 {
                warned_running = true;
            }
        }
        assert!(
            matches!(w.outcome, Outcome::Dead { .. }),
            "內輪差應該掃到行人：{:?}",
            w.outcome
        );
        assert!(warned_running, "被掃到之前就該算搶在車前");
    }

    #[test]
    fn far_car_is_not_close_call() {
        let mut w = car_toward_ped(-10.0, false, 9.0);
        w.step(&PedInput::default());
        assert_eq!(w.score().close_calls, 0);
    }

    /// 倒車出格的車：路線 x = 17 北上；倒車路線從接點 (17, 5) 往東到 (27, 5)，
    /// 車頭在 (27, 5)、車尾約在 x 22.5，往西倒。行人站在車尾後方 1.5 公尺 (21, 5)。
    fn reversing_toward_ped(phase: Phase, speed: f32) -> World {
        let mut sp = lane(0.0);
        sp.reverse = Some(crate::level::Reverse {
            path: vec![V2::new(17.0, 5.0), V2::new(27.0, 5.0)],
            join: 15.0,
            drive_death: DeathKind::RightTurnNoYield,
        });
        let mut w = World::new(level(vec![sp], far_goal()), Profile::ADULT);
        w.vehicles.clear();
        w.vehicle_spawner.clear();
        w.next_spawn = vec![f32::INFINITY];
        let mut v = Vehicle::parked(&w.level.spawners[0], false, 100.0);
        v.phase = phase;
        v.speed = speed;
        w.vehicles.push(v);
        w.vehicle_spawner.push(0);
        w.ped.pos = V2::new(21.0, 5.0);
        w
    }

    #[test]
    fn reversing_car_about_to_hit_counts_close_call() {
        let mut w = reversing_toward_ped(Phase::Reversing { hold: 0.0 }, REVERSE_SPEED);
        w.step(&PedInput::default());
        assert_eq!(w.outcome, Outcome::Running);
        assert_eq!(w.score().close_calls, 1);
    }

    #[test]
    fn parked_car_is_not_close_call() {
        // 停在格子裡（還沒倒車）的車只是障礙。
        let mut w = reversing_toward_ped(Phase::Parked { wait: 100.0 }, 0.0);
        w.step(&PedInput::default());
        assert_eq!(w.score().close_calls, 0);
    }

    #[test]
    fn stopped_car_is_not_close_call() {
        // 停下的車（駕駛看到你了）就在面前，走到它前面不扣分。
        let mut w = car_toward_ped(9.0, true, 0.0);
        w.step(&PedInput::default());
        assert_eq!(w.score().close_calls, 0);
    }

    // ---- 高低差 ----

    /// 往東走 3 秒，路上 x 12.0–12.15 有一道高低差：輪椅被擋在前面，成年人照走過去。
    #[test]
    fn curb_stops_wheelchair_only() {
        let walk = |profile: Profile| {
            let mut lv = level(vec![], far_goal());
            lv.curbs = vec![rect(12.0, 0.0, 12.15, 40.0)];
            let mut w = World::new(lv, profile);
            for _ in 0..secs(3.0) {
                w.step(&FWD);
            }
            w.ped.pos.x
        };
        assert!(walk(Profile::ADULT) > 13.0, "成年人跨得過路緣");
        let x = walk(Profile::WHEELCHAIR);
        assert!(
            x <= 12.0 - Profile::WHEELCHAIR.radius + 1e-4,
            "輪椅應被高低差擋下：x = {x}"
        );
    }

    // ---- 手機分心 ----

    /// 沒有車的空地，行人站 (10, 10) 面向東。
    fn empty_world() -> World {
        World::new(level(vec![], far_goal()), Profile::ADULT)
    }

    /// 一直給 input，直到手機響（回 true）或過了 max 秒（回 false）。
    fn until_phone(w: &mut World, input: &PedInput, max: f32) -> bool {
        for _ in 0..secs(max) {
            if w.phone_up() {
                return true;
            }
            w.step(input);
        }
        w.phone_up()
    }

    const AWAY: PedInput = PedInput {
        forward: 0.0,
        strafe: 0.0,
        turn: 0.0,
        put_phone_away: true,
    };

    #[test]
    fn phone_off_by_default() {
        let mut w = World::new(level(vec![lane(0.5)], far_goal()), Profile::ADULT);
        for _ in 0..secs(60.0) {
            w.step(&PedInput::default());
            assert!(!w.phone_up(), "沒開手機卻響了");
            assert_eq!(w.phone_message(), None);
        }
    }

    #[test]
    fn phone_rings_within_interval() {
        for seed in 1..=50 {
            let mut lv = level(vec![], far_goal());
            lv.seed = seed;
            let mut w = World::new(lv, Profile::ADULT).with_phone();
            let t0 = w.time;
            assert!(!w.phone_up(), "seed {seed}：一開局就響");
            assert!(
                until_phone(&mut w, &PedInput::default(), PHONE_INTERVAL.1 + DT),
                "seed {seed}：{} 秒內沒響",
                PHONE_INTERVAL.1
            );
            let dt = w.time - t0;
            assert!(
                dt >= PHONE_INTERVAL.0 - DT,
                "seed {seed}：{dt} 秒就響，比 {} 秒早",
                PHONE_INTERVAL.0
            );
            assert_eq!(w.phone_message(), Some(0), "第一則訊息");
        }
    }

    #[test]
    fn phone_keeps_walk_speed() {
        // 手機的代價只在畫面與眼神接觸，不減速。
        let mut w = empty_world().with_phone();
        assert!(until_phone(&mut w, &PedInput::default(), 13.0));
        let x0 = w.ped.pos.x;
        for _ in 0..secs(1.0) {
            w.step(&FWD);
        }
        assert!(w.phone_up(), "沒收手機就一直拿著");
        let moved = w.ped.pos.x - x0;
        let want = Profile::ADULT.walk_speed;
        assert!((moved - want).abs() < 0.02, "一秒走了 {moved}，應約 {want}");
    }

    #[test]
    fn phone_blocks_eye_contact() {
        // 同 no_eye_contact_from_blind_spot：大客車紅燈停在停止線（紅燈到 30 秒），行人在左側面向東。
        let mut w = one_bus_world(
            vec![V2::new(17.0, -20.0), V2::new(17.0, 50.0)],
            20.0,
            (30.0, 60.0),
        )
        .with_phone();
        w.ped.pos = V2::new(14.5, -3.0);
        w.ped.yaw = 0.0;
        assert!(until_phone(&mut w, &PedInput::default(), 13.0));
        // 手機最早 6 秒響，再等到 8 秒大客車一定已停下。
        while w.time < 8.0 {
            w.step(&PedInput::default());
        }
        assert!(w.phone_up());
        assert!(w.vehicles[0].speed < STOPPED_SPEED, "大客車應已停下");
        assert!(w.vehicle_visible(0), "行人應看得到車");
        assert!(!w.eye_contact(0), "低頭看手機，對不上眼");
        w.step(&AWAY);
        assert!(!w.phone_up());
        assert!(w.eye_contact(0), "收起手機就對得上眼");
    }

    #[test]
    fn put_away_resets() {
        let mut w = empty_world().with_phone();
        assert!(until_phone(&mut w, &PedInput::default(), 13.0));
        w.step(&AWAY);
        assert!(!w.phone_up(), "按 F 就收起");
        assert_eq!(w.phone_message(), None);
        let t0 = w.time;
        assert!(
            until_phone(&mut w, &PedInput::default(), 13.0),
            "收起後還會再響"
        );
        assert!(
            w.time - t0 >= PHONE_INTERVAL.0 - DT,
            "收起後 {} 秒就又響",
            w.time - t0
        );
        assert_eq!(w.phone_message(), Some(1), "第二次響是下一則訊息");
        // 沒拿起手機時按 F 沒有作用，也不會讓計時重來。
        let mut v = empty_world().with_phone();
        let mut u = empty_world().with_phone();
        for _ in 0..secs(3.0) {
            v.step(&AWAY);
            u.step(&PedInput::default());
        }
        assert!(until_phone(&mut v, &PedInput::default(), 13.0));
        assert!(until_phone(&mut u, &PedInput::default(), 13.0));
        assert_eq!(v.time, u.time);
    }

    #[test]
    fn phone_is_reproducible() {
        let ring_times = || {
            let mut w = World::new(level(vec![lane(0.5)], far_goal()), Profile::ADULT).with_phone();
            let mut out = Vec::new();
            for _ in 0..3 {
                assert!(until_phone(&mut w, &PedInput::default(), 13.0));
                out.push(w.time);
                w.step(&AWAY);
            }
            (out, w.vehicles.iter().map(|v| v.s).collect::<Vec<_>>())
        };
        let (a, va) = ring_times();
        let (b, vb) = ring_times();
        assert_eq!(a, b);
        assert_eq!(va, vb);
        // 開手機不改變車流：同一關不開手機，同樣時間的車輛位置相同。
        let mut plain = World::new(level(vec![lane(0.5)], far_goal()), Profile::ADULT);
        let mut phone = World::new(level(vec![lane(0.5)], far_goal()), Profile::ADULT).with_phone();
        for _ in 0..secs(30.0) {
            plain.step(&PedInput::default());
            phone.step(&PedInput::default());
        }
        let s = |w: &World| w.vehicles.iter().map(|v| v.s).collect::<Vec<_>>();
        assert_eq!(s(&plain), s(&phone));
    }

    // ---- 倒車出停車格 ----

    /// 第 9 關：行人站在第一格停好的車正後方 1.2 公尺（駕駛的死角裡）不動，車倒出來就撞上，死因是倒車。
    #[test]
    fn reversing_car_hits_pedestrian_behind() {
        let lv = crate::level::load_level(crate::level::LEVEL9_RON).unwrap();
        let spot = lv.spawners[0]
            .reverse
            .as_ref()
            .unwrap()
            .path
            .last()
            .copied()
            .unwrap();
        for seed in 1..=10 {
            let mut lv = lv.clone();
            lv.seed = seed;
            let mut w = World::new(lv, Profile::ADULT);
            let parked = w
                .vehicles
                .iter()
                .filter(|v| v.route_span().is_none())
                .count();
            assert_eq!(parked, w.level().spawners.len(), "開局每一格都停著一台車");
            w.ped.pos = V2::new(spot.x, 12.8);
            for _ in 0..secs(80.0) {
                if *w.step(&PedInput::default()) != Outcome::Running {
                    break;
                }
            }
            assert!(
                matches!(
                    w.outcome,
                    Outcome::Dead {
                        kind: DeathKind::Reversing,
                        ..
                    }
                ),
                "seed {seed}：{:?}",
                w.outcome
            );
        }
    }

    /// 倒完車往前開的車撞到走在車道上的行人，死因是倒車路線設定的 drive_death，不是倒車。
    #[test]
    fn car_driving_off_after_reversing_is_not_reversing_death() {
        let lv = crate::level::load_level(crate::level::LEVEL9_RON).unwrap();
        let mut deaths = 0;
        for seed in 1..=20 {
            let mut lv = lv.clone();
            lv.seed = seed;
            let mut w = World::new(lv, Profile::ADULT);
            // 站在停車格東邊的車道上：倒車掃不到，只會被倒完往前開的車撞。
            w.ped.pos = V2::new(33.0, 9.0);
            for _ in 0..secs(120.0) {
                if *w.step(&PedInput::default()) != Outcome::Running {
                    break;
                }
            }
            if let Outcome::Dead { kind, .. } = w.outcome {
                assert_eq!(kind, DeathKind::NoSidewalk, "seed {seed}");
                deaths += 1;
            }
        }
        assert!(deaths > 0, "20 局都沒被往前開的車撞到");
    }

    /// 停在格子裡（還沒亮倒車燈）的車只是走不過去的障礙：走進車尾會被擋住，不會死。
    #[test]
    fn walking_into_parked_car_does_not_kill() {
        let lv = crate::level::load_level(crate::level::LEVEL9_RON).unwrap();
        for seed in 1..=10 {
            let mut lv = lv.clone();
            lv.seed = seed;
            let mut w = World::new(lv, Profile::ADULT);
            w.ped.pos = V2::new(12.6, 12.4);
            w.ped.yaw = std::f32::consts::FRAC_PI_2;
            let north = PedInput {
                forward: 1.0,
                ..Default::default()
            };
            for _ in 0..secs(1.0) {
                w.step(&north);
            }
            assert_eq!(w.outcome, Outcome::Running, "seed {seed}");
            let r = w.ped.profile.radius;
            assert!(
                w.vehicles
                    .iter()
                    .all(|v| !circle_hits_obb(w.ped.pos, r * 0.9, &v.obb())),
                "seed {seed}：行人走進了車身 {:?}",
                w.ped.pos
            );
        }
    }

    /// 違停廂型車：從第 7 關的起點看不到北上車道遠處的車，走到車頭旁探頭就看得到。
    #[test]
    fn parked_van_hides_northbound_lane() {
        use crate::vision::can_see;
        let lv = crate::level::load_level(crate::level::LEVEL7_RON).unwrap();
        let sight = lv.sight_blocked();
        let car = crate::geom::Obb {
            center: V2::new(21.6, -2.0),
            half: VehicleKind::Car.half_extents(),
            angle: std::f32::consts::FRAC_PI_2,
        };
        let look = (car.center - lv.start).angle();
        assert!(
            !can_see(lv.start, look, FOV, &car, &sight),
            "起點看得到被廂型車擋住的車"
        );
        let peek = V2::new(24.4, lv.start.y);
        let look = (car.center - peek).angle();
        assert!(can_see(peek, look, FOV, &car, &sight), "探頭還是看不到");
    }
}

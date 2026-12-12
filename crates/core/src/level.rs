//! 關卡格式：RON 解析與驗證。

use crate::death::DeathKind;
use crate::geom::{Rect, V2};
use crate::pedestrian::Profile;
use crate::signal::SignalPlan;
use crate::vehicle::{point_at, route_len};
use crate::vision::StreetLight;
use serde::Deserialize;
use std::fmt;

/// 第 1 關的 RON 原文，遊戲與測試共用。
pub const LEVEL1_RON: &str = include_str!("../../../assets/levels/01-right-turn.ron");

/// 第 2 關的 RON 原文。
pub const LEVEL2_RON: &str = include_str!("../../../assets/levels/02-left-turn.ron");

/// 第 3 關的 RON 原文。
pub const LEVEL3_RON: &str = include_str!("../../../assets/levels/03-arcade.ron");

/// 第 4 關的 RON 原文。
pub const LEVEL4_RON: &str = include_str!("../../../assets/levels/04-short-green.ron");

/// 第 5 關的 RON 原文。
pub const LEVEL5_RON: &str = include_str!("../../../assets/levels/05-no-signal.ron");

/// 第 6 關的 RON 原文。
pub const LEVEL6_RON: &str = include_str!("../../../assets/levels/06-big-vehicle.ron");

/// 第 7 關的 RON 原文。
pub const LEVEL7_RON: &str = include_str!("../../../assets/levels/07-parked-van.ron");

/// 第 8 關的 RON 原文。
pub const LEVEL8_RON: &str = include_str!("../../../assets/levels/08-no-sidewalk.ron");

/// 第 9 關的 RON 原文。
pub const LEVEL9_RON: &str = include_str!("../../../assets/levels/09-reversing.ron");

/// 第 10 關的 RON 原文。
pub const LEVEL10_RON: &str = include_str!("../../../assets/levels/10-night.ron");

/// 依關卡順序排列的 RON 原文；`LEVELS[0]` 就是 `LEVEL1_RON`。
pub const LEVELS: &[&str] = &[
    LEVEL1_RON,
    LEVEL2_RON,
    LEVEL3_RON,
    LEVEL4_RON,
    LEVEL5_RON,
    LEVEL6_RON,
    LEVEL7_RON,
    LEVEL8_RON,
    LEVEL9_RON,
    LEVEL10_RON,
];

/// 關卡總數。
pub fn level_count() -> usize {
    LEVELS.len()
}

/// 第 `index` 關（0 起算）的編號：關卡 id 開頭連續的數字（不限位數），例如 "05-no-signal" 是 5、"10-x" 是 10。
pub fn level_number_at(index: usize) -> Option<u32> {
    id_number(&load_level_at(index).ok()?.id)
}

/// id 開頭連續的數字（不限位數）；沒有數字開頭回 None。
fn id_number(id: &str) -> Option<u32> {
    let end = id.find(|c: char| !c.is_ascii_digit()).unwrap_or(id.len());
    id.get(..end)?.parse().ok()
}

/// 編號 `number` 的關卡索引（0 起算）；沒有這一關回 None。
pub fn level_index_for_number(number: u32) -> Option<usize> {
    (0..level_count()).find(|&i| level_number_at(i) == Some(number))
}

/// 載入第 `index` 關（0 起算）；超出範圍回 `LevelError::Invalid`。
pub fn load_level_at(index: usize) -> Result<LevelDef, LevelError> {
    match LEVELS.get(index) {
        Some(text) => load_level(text),
        None => invalid(format!("沒有第 {index} 號關卡（共 {} 關）", level_count())),
    }
}

/// 車種。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VehicleKind {
    Car,
    Scooter,
    Bus,
}

impl VehicleKind {
    /// 車身半長（沿行進方向）與半寬，單位公尺。
    pub fn half_extents(self) -> V2 {
        match self {
            VehicleKind::Car => V2::new(2.25, 0.9),
            VehicleKind::Scooter => V2::new(0.95, 0.35),
            VehicleKind::Bus => V2::new(6.0, 1.25),
        }
    }

    /// 前後軸距（公尺）。有軸距的車轉彎時後輪走在前輪內側（內輪差）；
    /// None 表示車身短到內輪差可忽略，車身直接貼著路線走。
    pub fn wheelbase(self) -> Option<f32> {
        match self {
            VehicleKind::Bus => Some(7.0),
            VehicleKind::Car | VehicleKind::Scooter => None,
        }
    }
}

/// 車輛產生器：沿固定路線，每隔一段隨機時間放出一台車。
#[derive(Clone, Debug, Deserialize)]
pub struct Spawner {
    pub kind: VehicleKind,
    /// 路線折線（地面座標）。
    pub route: Vec<V2>,
    /// 巡航速度（公尺/秒）。
    pub speed: f32,
    /// 兩台車之間的隨機間隔（秒）：(最短, 最長)。
    pub interval: (f32, f32),
    /// 看到行人時願意禮讓的機率。
    pub yield_chance: f32,
    /// 對應 SignalPlan.car_groups 的索引。
    pub signal_group: usize,
    /// 停止線位置，沿路線的距離（公尺）。
    pub stop_line: f32,
    /// 撞到玩家時的死因。
    pub death: DeathKind,
    /// 倒車出停車格：有的話，這個產生器開局時就放一台停在格子裡的車，
    /// 停 interval 內的隨機秒數後倒車出來，接上路線再往前開；之後不再放車。
    #[serde(default)]
    pub reverse: Option<Reverse>,
}

/// 倒車出停車格的路線。
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Reverse {
    /// 倒車時前保險桿走的折線，依車頭方向排列：第一點是倒完時前保險桿在路線上的位置（接點），
    /// 最後一點是停在格子裡時前保險桿的位置。倒車時沿這條線往回走（s 遞減）。
    pub path: Vec<V2>,
    /// 接點沿路線的距離（公尺）：倒完後從這裡往前開。
    pub join: f32,
    /// 倒完、往前開之後撞到人的死因（倒車時撞到人用產生器的 death）。
    pub drive_death: DeathKind,
}

/// 道具種類：路上的違停機車、攤販、雜物與違停廂型車。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropKind {
    ParkedScooter,
    Stall,
    Clutter,
    /// 違停的廂型車：比眼睛高，擋行人視線，也擋駕駛看行人。
    ParkedVan,
}

/// 一個道具：行人走不過去；攤販與違停廂型車擋視線（其他都矮於眼睛）。
#[derive(Clone, Debug, Deserialize)]
pub struct Prop {
    pub kind: PropKind,
    pub rect: Rect,
}

/// 夜間：路燈清單。駕駛只看得到被照亮的行人（路燈下或自己的車燈裡），行人看車燈看得比白天遠；
/// 規則見 docs/superpowers/specs/2026-12-11-night-level-design.md。
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Night {
    pub lights: Vec<StreetLight>,
}

/// 一個關卡的完整定義；地圖範圍為 (0,0)..size。
#[derive(Clone, Debug, Deserialize)]
pub struct LevelDef {
    pub id: String,
    pub title: String,
    pub intro: String,
    pub size: V2,
    pub start: V2,
    pub goal: Rect,
    pub blocked: Vec<Rect>,
    pub sidewalks: Vec<Rect>,
    pub crosswalks: Vec<Rect>,
    pub occluders: Vec<Rect>,
    /// 道具（違停機車、攤販、雜物）。
    #[serde(default)]
    pub props: Vec<Prop>,
    pub signal: SignalPlan,
    pub spawners: Vec<Spawner>,
    pub seed: u64,
    /// 開局前先空跑幾秒（秒，>= 0）：號誌、生車與車輛行駛照常推進，行人不參與。
    /// 玩家一開局看到的就是已經建立的車流，而不是空路。
    #[serde(default)]
    pub warm_up: f32,
    /// 開局時行人的朝向（弧度）：0 朝東、逆時針為正；沒寫時朝東。
    #[serde(default)]
    pub start_yaw: f32,
    /// 行人號誌桿的位置；空的話在每條斑馬線兩端各放一支。燈面朝向最近那條斑馬線的另一端。
    #[serde(default)]
    pub ped_signal_posts: Vec<V2>,
    /// 高低差：人行道、騎樓與車道之間沒有斜坡的路緣。輪椅（`Profile::needs_ramp`）當牆，
    /// 其他人跨得過去；沒畫到的路緣就是斜坡。
    #[serde(default)]
    pub curbs: Vec<Rect>,
    /// 斜坡：只是畫面，在路緣上畫黃色警示帶標出哪裡上下得去（市區道路及附屬工程設計標準第 20 條：
    /// 路面高低差變化位置應設置警示帶）。不擋任何人，不能和高低差重疊。
    #[serde(default)]
    pub ramps: Vec<Rect>,
    /// 夜間關卡的照明；沒寫（None）是白天，視線與禮讓走原本的規則。
    #[serde(default)]
    pub night: Option<Night>,

    /// 路邊：沒有人行道、照關卡設計只能走這裡的地方（人行道中斷時貼牆的車道邊緣、停車場停好的車後面的走道）。
    /// 不擋任何人；安全評分把它和人行道、斑馬線一樣當可以走的範圍，走在這裡不算走進車道。
    #[serde(default)]
    pub shoulders: Vec<Rect>,
}

/// 判斷兩條邊貼在一起時容許的浮點誤差（公尺）。
const EDGE_EPS: f32 = 1e-3;

/// 人行道 s 與斑馬線 c 有一條邊貼在一起（差距在 EDGE_EPS 內，且沿那條邊有重疊）。
fn touches(s: &Rect, c: &Rect) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() <= EDGE_EPS;
    let x_overlap = s.min.x < c.max.x && c.min.x < s.max.x;
    let y_overlap = s.min.y < c.max.y && c.min.y < s.max.y;
    (y_overlap && (near(s.max.x, c.min.x) || near(s.min.x, c.max.x)))
        || (x_overlap && (near(s.max.y, c.min.y) || near(s.min.y, c.max.y)))
}

/// 畫面把碰到地圖邊緣的建築與人行道往地圖外延伸多遠（公尺），讓路看起來繼續延伸。
/// 騎樓柱子從延伸後的起點排起，所以模擬（柱子擋路）也要用同一個值。
pub const SCENE_EXTEND: f32 = 30.0;
/// 騎樓最深幾公尺。
const ARCADE_DEPTH: f32 = 3.0;
/// 騎樓柱距（公尺）。
const PILLAR_SPACING: f32 = 4.0;
/// 騎樓柱子邊長（公尺）。
pub const PILLAR: f32 = 0.4;
/// 行人號誌桿的直徑（公尺）；擋路時當成這麼寬的正方形。
pub const SIGNAL_POLE: f32 = 0.12;

/// 碰到地圖邊緣的矩形往外延伸 SCENE_EXTEND。
pub fn extend_to_outside(r: &Rect, size: V2) -> Rect {
    let mut e = *r;
    if r.min.x <= 0.0 {
        e.min.x -= SCENE_EXTEND;
    }
    if r.min.y <= 0.0 {
        e.min.y -= SCENE_EXTEND;
    }
    if r.max.x >= size.x {
        e.max.x += SCENE_EXTEND;
    }
    if r.max.y >= size.y {
        e.max.y += SCENE_EXTEND;
    }
    e
}

/// 建築 b 緊鄰人行道 s 的那一段騎樓：(騎樓範圍, 柱子那一側往騎樓外的方向)。
fn arcade_strip(b: &Rect, s: &Rect) -> Option<(Rect, V2)> {
    let overlap = |a0: f32, a1: f32, b0: f32, b1: f32| (a0.max(b0), a1.min(b1));
    let (x0, x1) = overlap(b.min.x, b.max.x, s.min.x, s.max.x);
    let (y0, y1) = overlap(b.min.y, b.max.y, s.min.y, s.max.y);
    let depth = |w: f32| w.min(ARCADE_DEPTH);
    let r = |min: V2, max: V2| Rect { min, max };
    if s.min.x == b.max.x && y1 > y0 {
        let d = depth(s.max.x - s.min.x);
        Some((
            r(V2::new(b.max.x, y0), V2::new(b.max.x + d, y1)),
            V2::new(1.0, 0.0),
        ))
    } else if s.max.x == b.min.x && y1 > y0 {
        let d = depth(s.max.x - s.min.x);
        Some((
            r(V2::new(b.min.x - d, y0), V2::new(b.min.x, y1)),
            V2::new(-1.0, 0.0),
        ))
    } else if s.min.y == b.max.y && x1 > x0 {
        let d = depth(s.max.y - s.min.y);
        Some((
            r(V2::new(x0, b.max.y), V2::new(x1, b.max.y + d)),
            V2::new(0.0, 1.0),
        ))
    } else if s.max.y == b.min.y && x1 > x0 {
        let d = depth(s.max.y - s.min.y);
        Some((
            r(V2::new(x0, b.min.y - d), V2::new(x1, b.min.y)),
            V2::new(0.0, -1.0),
        ))
    } else {
        None
    }
}

/// 斑馬線 cw 上從 pos 那一端望向另一端的朝向（弧度）。
fn facing_across(cw: &Rect, pos: V2) -> f32 {
    let d = cw.max - cw.min;
    let c = cw.center();
    if d.x >= d.y {
        if pos.x < c.x {
            0.0
        } else {
            std::f32::consts::PI
        }
    } else if pos.y < c.y {
        std::f32::consts::FRAC_PI_2
    } else {
        -std::f32::consts::FRAC_PI_2
    }
}

/// 點 p 到矩形 r 的距離（在裡面為 0）。
fn dist_to_rect(p: V2, r: &Rect) -> f32 {
    let nearest = V2::new(p.x.clamp(r.min.x, r.max.x), p.y.clamp(r.min.y, r.max.y));
    (p - nearest).len()
}

impl LevelDef {
    /// 關卡的每一段騎樓：(騎樓範圍, 柱子中心)。建築與人行道和畫面一樣先往地圖外延伸 SCENE_EXTEND，
    /// 柱子排在騎樓外緣，沿騎樓長邊從延伸後的起點算起每 PILLAR_SPACING 一根，斑馬線前後不放。
    pub fn arcades(&self) -> Vec<(Rect, Vec<V2>)> {
        let lv = self;
        let blocked: Vec<Rect> = lv
            .blocked
            .iter()
            .map(|b| extend_to_outside(b, lv.size))
            .collect();
        let sidewalks: Vec<Rect> = lv
            .sidewalks
            .iter()
            .map(|s| extend_to_outside(s, lv.size))
            .collect();
        let mut out = Vec::new();
        for b in &blocked {
            for s in &sidewalks {
                let Some((strip, dir)) = arcade_strip(b, s) else {
                    continue;
                };
                let along_x = dir.y != 0.0;
                let (lo, hi) = if along_x {
                    (strip.min.x, strip.max.x)
                } else {
                    (strip.min.y, strip.max.y)
                };
                let edge = if dir.x > 0.0 {
                    strip.max.x - PILLAR
                } else if dir.x < 0.0 {
                    strip.min.x + PILLAR
                } else if dir.y > 0.0 {
                    strip.max.y - PILLAR
                } else {
                    strip.min.y + PILLAR
                };
                let mut pillars = Vec::new();
                let mut a = lo + PILLAR_SPACING / 2.0;
                while a < hi {
                    let p = if along_x {
                        V2::new(a, edge)
                    } else {
                        V2::new(edge, a)
                    };
                    if !lv.crosswalks.iter().any(|cw| cw.expand(1.0).contains(p)) {
                        pillars.push(p);
                    }
                    a += PILLAR_SPACING;
                }
                out.push((strip, pillars));
            }
        }
        out
    }

    /// 行人號誌桿的 (位置, 燈面朝向)：燈面朝向斑馬線另一端，給對面的行人看。
    /// 關卡有給 ped_signal_posts 就照它放，朝向最近那條斑馬線的另一端；
    /// 沒給就在每條斑馬線兩端的人行道上各放一支。沒有行人號誌的路口不放。
    pub fn signal_posts(&self) -> Vec<(V2, f32)> {
        let lv = self;
        if !lv.signal.ped_signal {
            return Vec::new();
        }
        if !lv.ped_signal_posts.is_empty() {
            return lv
                .ped_signal_posts
                .iter()
                .filter_map(|&p| {
                    let cw = lv
                        .crosswalks
                        .iter()
                        .min_by(|a, b| dist_to_rect(p, a).total_cmp(&dist_to_rect(p, b)))?;
                    Some((p, facing_across(cw, p)))
                })
                .collect();
        }
        lv.crosswalks
            .iter()
            .flat_map(|cw| {
                let d = cw.max - cw.min;
                // 每端先試預設那一側；那裡沒有人行道（例如人行道比斑馬線窄）就換斑馬線另一側（#73）。
                let ends = if d.x >= d.y {
                    [
                        [
                            V2::new(cw.min.x - 0.6, cw.min.y - 0.4),
                            V2::new(cw.max.x + 0.6, cw.min.y - 0.4),
                        ],
                        [
                            V2::new(cw.max.x + 0.6, cw.max.y + 0.4),
                            V2::new(cw.min.x - 0.6, cw.max.y + 0.4),
                        ],
                    ]
                } else {
                    [
                        [
                            V2::new(cw.max.x + 0.4, cw.min.y - 0.6),
                            V2::new(cw.min.x - 0.4, cw.min.y - 0.6),
                        ],
                        [
                            V2::new(cw.min.x - 0.4, cw.max.y + 0.6),
                            V2::new(cw.max.x + 0.4, cw.max.y + 0.6),
                        ],
                    ]
                };
                ends.map(|[a, b]| {
                    let on_sidewalk = |p: V2| lv.sidewalks.iter().any(|s| s.contains(p));
                    let p = if !on_sidewalk(a) && on_sidewalk(b) {
                        b
                    } else {
                        a
                    };
                    (p, facing_across(cw, p))
                })
            })
            .collect()
    }

    /// 人行道 s 是不是中央安全島：與兩條以上斑馬線都相鄰。
    pub fn is_island(&self, s: &Rect) -> bool {
        self.crosswalks.iter().filter(|c| touches(s, c)).count() >= 2
    }

    /// 行人走不過去的範圍：blocked、所有道具、地圖內的騎樓柱子與行人號誌桿。
    pub fn walk_blocked(&self) -> Vec<Rect> {
        let square = |p: V2, side: f32| {
            let h = V2::new(side / 2.0, side / 2.0);
            Rect {
                min: p - h,
                max: p + h,
            }
        };
        let map = Rect {
            min: V2::default(),
            max: self.size,
        };
        let overlaps = |r: &Rect| {
            r.min.x < map.max.x && map.min.x < r.max.x && r.min.y < map.max.y && map.min.y < r.max.y
        };
        let pillars = self
            .arcades()
            .into_iter()
            .flat_map(|(_, ps)| ps)
            .map(|p| square(p, PILLAR))
            .filter(overlaps);
        let poles = self
            .signal_posts()
            .into_iter()
            .map(|(p, _)| square(p, SIGNAL_POLE));
        self.blocked
            .iter()
            .copied()
            .chain(self.props.iter().map(|p| p.rect))
            .chain(pillars)
            .chain(poles)
            .collect()
    }

    /// 這個身體走不過去的範圍：walk_blocked，要斜坡的（輪椅）再加上高低差。
    pub fn walk_blocked_for(&self, profile: &Profile) -> Vec<Rect> {
        let mut out = self.walk_blocked();
        if profile.needs_ramp {
            out.extend(self.curbs.iter().copied());
        }
        out
    }

    /// 擋視線的範圍：occluders 加上攤販與違停廂型車；機車與雜物矮於眼睛，不擋。
    pub fn sight_blocked(&self) -> Vec<Rect> {
        self.occluders
            .iter()
            .copied()
            .chain(
                self.props
                    .iter()
                    .filter(|p| matches!(p.kind, PropKind::Stall | PropKind::ParkedVan))
                    .map(|p| p.rect),
            )
            .collect()
    }

    /// 擋住駕駛看行人的範圍：違停廂型車。建築與攤販不算（既有關卡的車流行為不變）。
    pub fn driver_view_blocked(&self) -> Vec<Rect> {
        self.props
            .iter()
            .filter(|p| p.kind == PropKind::ParkedVan)
            .map(|p| p.rect)
            .collect()
    }
}

/// 載入關卡失敗的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelError {
    /// RON 語法或欄位錯誤。
    Parse(String),
    /// 語法正確但內容不合理。
    Invalid(String),
}

impl fmt::Display for LevelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LevelError::Parse(m) | LevelError::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for LevelError {}

fn invalid<T>(msg: String) -> Result<T, LevelError> {
    Err(LevelError::Invalid(msg))
}

/// 解析關卡 RON 並驗證。
pub fn load_level(text: &str) -> Result<LevelDef, LevelError> {
    let level: LevelDef =
        ron::from_str(text).map_err(|e| LevelError::Parse(format!("關卡檔解析失敗：{e}")))?;
    validate(&level)?;
    Ok(level)
}

fn validate(lv: &LevelDef) -> Result<(), LevelError> {
    let in_map = |p: V2| p.x >= 0.0 && p.x <= lv.size.x && p.y >= 0.0 && p.y <= lv.size.y;
    let blocked_at = |p: V2| lv.blocked.iter().any(|b| b.contains(p));

    if !(lv.size.x.is_finite() && lv.size.y.is_finite() && lv.size.x > 0.0 && lv.size.y > 0.0) {
        return invalid("地圖大小必須是大於 0 的有限數".into());
    }
    if !in_map(lv.start) {
        return invalid("起點不在地圖範圍內".into());
    }
    if blocked_at(lv.start) {
        return invalid("起點在不可通行區域內".into());
    }
    if !(lv.goal.min.x < lv.goal.max.x && lv.goal.min.y < lv.goal.max.y) {
        return invalid("終點的範圍必須滿足 min < max".into());
    }
    let goal_center = lv.goal.center();
    if !in_map(goal_center) {
        return invalid("終點中心不在地圖範圍內".into());
    }
    if blocked_at(goal_center) {
        return invalid("終點中心在不可通行區域內".into());
    }

    for (i, p) in lv.props.iter().enumerate() {
        let r = &p.rect;
        if !(r.min.x < r.max.x && r.min.y < r.max.y) {
            return invalid(format!("道具 {i} 的範圍必須滿足 min < max"));
        }
        if !(in_map(r.min) && in_map(r.max)) {
            return invalid(format!("道具 {i} 不在地圖範圍內"));
        }
        if r.expand(Profile::ADULT.radius).contains(lv.start) {
            return invalid(format!("道具 {i} 蓋住起點（含行人半徑）"));
        }
        if r.contains(goal_center) {
            return invalid(format!("道具 {i} 蓋住終點中心"));
        }
    }

    for (i, r) in lv.curbs.iter().enumerate() {
        if !(r.min.x < r.max.x && r.min.y < r.max.y) {
            return invalid(format!("高低差 {i} 的範圍必須滿足 min < max"));
        }
        if !(in_map(r.min) && in_map(r.max)) {
            return invalid(format!("高低差 {i} 不在地圖範圍內"));
        }
        if r.expand(Profile::WHEELCHAIR.radius).contains(lv.start) {
            return invalid(format!("高低差 {i} 蓋住起點（含輪椅半徑）"));
        }
        if r.contains(goal_center) {
            return invalid(format!("高低差 {i} 蓋住終點中心"));
        }
    }

    for (i, r) in lv.shoulders.iter().enumerate() {
        if !(r.min.x < r.max.x && r.min.y < r.max.y) {
            return invalid(format!("路邊 {i} 的範圍必須滿足 min < max"));
        }
        if !(in_map(r.min) && in_map(r.max)) {
            return invalid(format!("路邊 {i} 不在地圖範圍內"));
        }
    }

    for (i, r) in lv.ramps.iter().enumerate() {
        if !(r.min.x < r.max.x && r.min.y < r.max.y) {
            return invalid(format!("斜坡 {i} 的範圍必須滿足 min < max"));
        }
        if !(in_map(r.min) && in_map(r.max)) {
            return invalid(format!("斜坡 {i} 不在地圖範圍內"));
        }
        let overlaps = |c: &Rect| {
            r.min.x < c.max.x && c.min.x < r.max.x && r.min.y < c.max.y && c.min.y < r.max.y
        };
        if let Some(j) = lv.curbs.iter().position(overlaps) {
            return invalid(format!("斜坡 {i} 和高低差 {j} 重疊"));
        }
    }

    if let Some(night) = &lv.night {
        for (i, l) in night.lights.iter().enumerate() {
            if !(l.radius.is_finite() && l.radius > 0.0) {
                return invalid(format!("路燈 {i} 的照亮半徑必須是大於 0 的有限數"));
            }
            if !in_map(l.pos) {
                return invalid(format!("路燈 {i} 不在地圖範圍內"));
            }
        }
    }

    if !lv.warm_up.is_finite() || lv.warm_up < 0.0 {
        return invalid("暖機秒數必須是 >= 0 的有限數".into());
    }
    if !lv.start_yaw.is_finite() {
        return invalid("開局朝向必須是有限數".into());
    }
    if let Some(i) = lv.ped_signal_posts.iter().position(|&p| !in_map(p)) {
        return invalid(format!("行人號誌桿 {i} 不在地圖範圍內"));
    }

    let sig = &lv.signal;
    if !(sig.cycle.is_finite() && sig.cycle > 0.0) {
        return invalid("號誌週期必須是大於 0 的有限數".into());
    }
    let (pg0, pg1) = sig.ped_green;
    if sig.ped_signal && !(pg0.is_finite() && pg0 < pg1 && pg1 <= sig.cycle) {
        return invalid("行人綠燈區間必須滿足 起點 < 終點 <= 週期".into());
    }
    if !(sig.ped_flash_last.is_finite() && sig.ped_flash_last >= 0.0) {
        return invalid("行人綠燈閃爍秒數必須是 >= 0 的有限數".into());
    }
    if sig.ped_signal && sig.ped_flash_last >= pg1 - pg0 {
        return invalid("行人綠燈閃爍秒數必須小於綠燈長度".into());
    }
    for (i, g) in sig.car_groups.iter().enumerate() {
        let (g0, g1) = g.green;
        if !(g.yellow.is_finite() && g.yellow >= 0.0) {
            return invalid(format!("車流群組 {i} 的黃燈秒數必須是 >= 0 的有限數"));
        }
        if !(g0.is_finite() && g0 < g1 && g1 + g.yellow <= sig.cycle) {
            return invalid(format!(
                "車流群組 {i} 的綠燈與黃燈必須滿足 起點 < 終點，且終點 + 黃燈 <= 週期"
            ));
        }
    }

    for (i, sp) in lv.spawners.iter().enumerate() {
        if sp.route.len() < 2 {
            return invalid(format!("產生器 {i} 的路線至少要 2 個點"));
        }
        if !(sp.speed.is_finite() && sp.speed > 0.0) {
            return invalid(format!("產生器 {i} 的車速必須是大於 0 的有限數"));
        }
        if !(sp.stop_line.is_finite() && (0.0..=route_len(&sp.route)).contains(&sp.stop_line)) {
            return invalid(format!("產生器 {i} 的停止線必須在路線範圍內"));
        }
        if !(0.0..=1.0).contains(&sp.yield_chance) {
            return invalid(format!("產生器 {i} 的禮讓機率必須在 0 到 1 之間"));
        }
        if sp.signal_group >= sig.car_groups.len() {
            return invalid(format!(
                "產生器 {i} 的號誌群組 {} 不存在（共 {} 組）",
                sp.signal_group,
                sig.car_groups.len()
            ));
        }
        if !(sp.interval.0 > 0.0 && sp.interval.0 <= sp.interval.1 && sp.interval.1.is_finite()) {
            return invalid(format!(
                "產生器 {i} 的間隔必須是有限數，且滿足 0 < 最短 <= 最長"
            ));
        }
        if let Some(rev) = &sp.reverse {
            validate_reverse(i, sp, rev)?;
        }
    }
    Ok(())
}

/// 倒車路線：至少兩點、接點在路線範圍內且和路線上那一點重合、倒完時車頭朝路線方向；
/// 有軸距的車（大客車）不倒車。
fn validate_reverse(i: usize, sp: &Spawner, rev: &Reverse) -> Result<(), LevelError> {
    if sp.kind.wheelbase().is_some() {
        return invalid(format!("產生器 {i}：有軸距的車不能倒車"));
    }
    if rev.path.len() < 2 || route_len(&rev.path) <= 0.0 {
        return invalid(format!("產生器 {i} 的倒車路線至少要 2 個不同的點"));
    }
    if !(rev.join.is_finite() && (0.0..=route_len(&sp.route)).contains(&rev.join)) {
        return invalid(format!("產生器 {i} 的倒車接點必須在路線範圍內"));
    }
    let (at, heading) = point_at(&sp.route, rev.join);
    let (start, start_heading) = point_at(&rev.path, 0.0);
    if (at - start).len() > 0.05 {
        return invalid(format!(
            "產生器 {i} 的倒車路線第一點 {start:?} 必須在路線的接點 {at:?} 上"
        ));
    }
    // 弧線用折線近似，第一段和切線差半個折角；容許約 6 度。
    if crate::geom::angle_diff(heading, start_heading).abs() > 0.1 {
        return invalid(format!("產生器 {i} 的倒車路線在接點的方向必須和路線相同"));
    }
    // sim 只看接點前 REVERSE_AHEAD 內有沒有來車才倒車；倒車時車身（前保險桿走倒車路線，
    // 加上半車寬）伸到接點前的部分不能超出這個範圍，不然會倒進沒看到的來車。
    let dir = crate::geom::V2::from_angle(heading);
    let ahead = rev
        .path
        .iter()
        .map(|&p| (p - at).dot(dir))
        .fold(0.0_f32, f32::max);
    let reach = ahead + sp.kind.half_extents().y;
    if reach > crate::vehicle::REVERSE_AHEAD {
        return invalid(format!(
            "產生器 {i} 的倒車路線伸到接點前 {reach:.1} 公尺（含半車寬），超過 REVERSE_AHEAD"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(yield_chance: f32, group: usize, route: &str) -> String {
        format!(
            r#"(
    id: "t",
    title: "測試",
    intro: "測試關",
    size: (x: 40.0, y: 40.0),
    start: (x: 5.0, y: 5.0),
    goal: (min: (x: 30.0, y: 30.0), max: (x: 35.0, y: 35.0)),
    blocked: [],
    sidewalks: [],
    crosswalks: [],
    occluders: [],
    signal: (
        cycle: 60.0,
        ped_green: (0.0, 20.0),
        ped_flash_last: 8.0,
        car_groups: [(green: (0.0, 20.0), yellow: 3.0)],
    ),
    spawners: [(
        kind: car,
        route: {route},
        speed: 9.0,
        interval: (4.0, 9.0),
        yield_chance: {yield_chance:?},
        signal_group: {group},
        stop_line: 5.0,
        death: right_turn_no_yield,
    )],
    seed: 1,
)"#
        )
    }

    const ROUTE2: &str = "[(x: 0.0, y: 0.0), (x: 10.0, y: 0.0)]";

    #[test]
    fn minimal_level_loads() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).expect("應該能載入");
        assert_eq!(lv.spawners.len(), 1);
        assert_eq!(lv.spawners[0].death, DeathKind::RightTurnNoYield);
        assert_eq!(lv.warm_up, 0.0, "沒寫 warm_up 時預設 0");
    }

    #[test]
    fn negative_or_nan_warm_up_is_invalid() {
        for bad in ["-1.0", "NaN", "inf"] {
            let t =
                text(0.5, 0, ROUTE2).replace("seed: 1,", &format!("seed: 1,\n    warm_up: {bad},"));
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "warm_up = {bad}"
            );
        }
        let t = text(0.5, 0, ROUTE2).replace("seed: 1,", "seed: 1,\n    warm_up: 45.0,");
        assert_eq!(load_level(&t).expect("應該能載入").warm_up, 45.0);
    }

    #[test]
    fn prop_covering_start_is_invalid() {
        let with = |rect: &str| {
            text(0.5, 0, ROUTE2).replace(
                "seed: 1,",
                &format!("seed: 1,\n    props: [(kind: stall, rect: {rect})],"),
            )
        };
        let ok = with("(min: (x: 20.0, y: 20.0), max: (x: 22.0, y: 22.0))");
        let lv = load_level(&ok).expect("應該能載入");
        assert_eq!(lv.props.len(), 1);
        assert_eq!(lv.walk_blocked().len(), 1);
        assert_eq!(lv.sight_blocked().len(), 1);
        for bad in [
            "(min: (x: 4.0, y: 4.0), max: (x: 6.0, y: 6.0))",
            "(min: (x: 31.0, y: 31.0), max: (x: 34.0, y: 34.0))",
            "(min: (x: 38.0, y: 38.0), max: (x: 42.0, y: 42.0))",
            "(min: (x: 20.0, y: 20.0), max: (x: 20.0, y: 22.0))",
        ] {
            assert!(
                matches!(load_level(&with(bad)), Err(LevelError::Invalid(_))),
                "rect = {bad}"
            );
        }
    }

    #[test]
    fn prop_touching_start_within_radius_is_invalid() {
        let with = |rect: &str| {
            text(0.5, 0, ROUTE2).replace(
                "seed: 1,",
                &format!("seed: 1,\n    props: [(kind: stall, rect: {rect})],"),
            )
        };
        // 起點 (5,5)，半徑 0.3：道具邊緣離起點 0.2 公尺，行人一開局就卡住。
        assert!(matches!(
            load_level(&with("(min: (x: 5.2, y: 4.0), max: (x: 7.0, y: 6.0))")),
            Err(LevelError::Invalid(_))
        ));
        assert!(
            load_level(&with("(min: (x: 5.4, y: 4.0), max: (x: 7.0, y: 6.0))")).is_ok(),
            "離起點超過半徑就合法"
        );
    }

    /// 夜間（night）沒寫時是白天；寫了就照路燈清單載入，壞掉的路燈預設 false。
    #[test]
    fn night_is_optional_and_loads_lights() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).unwrap();
        assert!(lv.night.is_none(), "沒寫 night 時是白天");
        let t = text(0.5, 0, ROUTE2).replace(
            "seed: 1,",
            "seed: 1,\n    night: Some((lights: [(pos: (x: 10.0, y: 10.0), radius: 6.0), (pos: (x: 20.0, y: 10.0), radius: 6.0, broken: true)])),",
        );
        let lv = load_level(&t).expect("應該能載入");
        let night = lv.night.expect("有寫 night");
        assert_eq!(night.lights.len(), 2);
        assert!(!night.lights[0].broken);
        assert!(night.lights[1].broken);
    }

    #[test]
    fn bad_street_light_is_invalid() {
        for bad in [
            "(pos: (x: 10.0, y: 10.0), radius: 0.0)",
            "(pos: (x: 10.0, y: 10.0), radius: NaN)",
            "(pos: (x: 50.0, y: 10.0), radius: 6.0)",
        ] {
            let t = text(0.5, 0, ROUTE2).replace(
                "seed: 1,",
                &format!("seed: 1,\n    night: Some((lights: [{bad}])),"),
            );
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "路燈 {bad}"
            );
        }
    }

    /// 路邊（shoulders）沒寫時是空的；寫了要在地圖內、min < max，不擋任何人。
    #[test]
    fn shoulders_default_empty_and_validated() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).unwrap();
        assert!(lv.shoulders.is_empty(), "沒寫 shoulders 時預設空");
        let with = |r: &str| {
            text(0.5, 0, ROUTE2).replace("seed: 1,", &format!("seed: 1,\n    shoulders: [{r}],"))
        };
        let lv = load_level(&with("(min: (x: 20.0, y: 0.0), max: (x: 21.0, y: 40.0))"))
            .expect("應該能載入");
        assert_eq!(lv.shoulders.len(), 1);
        assert_eq!(
            lv.walk_blocked().len(),
            load_level(&text(0.5, 0, ROUTE2))
                .unwrap()
                .walk_blocked()
                .len()
        );
        assert!(load_level(&with("(min: (x: 21.0, y: 0.0), max: (x: 20.0, y: 40.0))")).is_err());
        assert!(load_level(&with("(min: (x: 20.0, y: 0.0), max: (x: 21.0, y: 99.0))")).is_err());
    }

    /// 高低差（curbs）沒寫時是空的；寫了只擋要斜坡的身體（輪椅），其他人照走。
    #[test]
    fn curbs_block_only_wheelchair() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).unwrap();
        assert!(lv.curbs.is_empty(), "沒寫 curbs 時預設空");
        let t = text(0.5, 0, ROUTE2).replace(
            "seed: 1,",
            "seed: 1,\n    curbs: [(min: (x: 20.0, y: 0.0), max: (x: 20.2, y: 40.0))],",
        );
        let lv = load_level(&t).expect("應該能載入");
        assert_eq!(lv.curbs.len(), 1);
        let n = lv.walk_blocked().len();
        assert_eq!(lv.walk_blocked_for(&Profile::ADULT).len(), n);
        assert_eq!(lv.walk_blocked_for(&Profile::PARENT).len(), n);
        let w = lv.walk_blocked_for(&Profile::WHEELCHAIR);
        assert_eq!(w.len(), n + 1);
        assert!(w.contains(&lv.curbs[0]));
    }

    /// 斜坡（ramps）只是畫面上的警示帶，不擋任何人；不能和高低差重疊、要在地圖內。
    #[test]
    fn ramps_are_visual_only() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).unwrap();
        assert!(lv.ramps.is_empty(), "沒寫 ramps 時預設空");
        let with = |ramp: &str| {
            text(0.5, 0, ROUTE2).replace(
                "seed: 1,",
                &format!(
                    "seed: 1,\n    curbs: [(min: (x: 20.0, y: 0.0), max: (x: 20.2, y: 20.0))],\n    ramps: [{ramp}],"
                ),
            )
        };
        let lv = load_level(&with("(min: (x: 20.0, y: 20.0), max: (x: 20.3, y: 24.0))"))
            .expect("貼著高低差的斜坡合法");
        assert_eq!(lv.ramps.len(), 1);
        assert_eq!(
            lv.walk_blocked_for(&Profile::WHEELCHAIR).len(),
            lv.walk_blocked().len() + lv.curbs.len(),
            "斜坡不擋路"
        );
        for bad in [
            "(min: (x: 20.0, y: 19.0), max: (x: 20.3, y: 24.0))",
            "(min: (x: 20.3, y: 20.0), max: (x: 20.0, y: 24.0))",
            "(min: (x: 20.0, y: 38.0), max: (x: 20.3, y: 41.0))",
        ] {
            assert!(
                matches!(load_level(&with(bad)), Err(LevelError::Invalid(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn bad_curb_is_invalid() {
        for curb in [
            // min 不小於 max
            "(min: (x: 20.2, y: 0.0), max: (x: 20.0, y: 40.0))",
            // 超出地圖
            "(min: (x: 20.0, y: -1.0), max: (x: 20.2, y: 40.0))",
            // 蓋住起點（含輪椅半徑）
            "(min: (x: 5.2, y: 0.0), max: (x: 5.4, y: 10.0))",
            // 蓋住終點中心
            "(min: (x: 32.0, y: 30.0), max: (x: 33.0, y: 35.0))",
        ] {
            let t = text(0.5, 0, ROUTE2)
                .replace("seed: 1,", &format!("seed: 1,\n    curbs: [{curb}],"));
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "{curb}"
            );
        }
    }

    #[test]
    fn id_number_reads_all_leading_digits() {
        assert_eq!(id_number("05-no-signal"), Some(5));
        assert_eq!(id_number("10-x"), Some(10));
        assert_eq!(id_number("123-x"), Some(123));
        assert_eq!(id_number("x-1"), None);
        assert_eq!(id_number(""), None);
    }

    #[test]
    fn bad_speed_is_invalid() {
        for bad in ["0.0", "-3.0", "NaN", "inf"] {
            let t = text(0.5, 0, ROUTE2).replace("speed: 9.0", &format!("speed: {bad}"));
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "speed = {bad}"
            );
        }
    }

    #[test]
    fn stop_line_must_be_on_route() {
        for bad in ["-1.0", "10.5", "NaN"] {
            let t = text(0.5, 0, ROUTE2).replace("stop_line: 5.0", &format!("stop_line: {bad}"));
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "stop_line = {bad}"
            );
        }
        for ok in ["0.0", "10.0"] {
            let t = text(0.5, 0, ROUTE2).replace("stop_line: 5.0", &format!("stop_line: {ok}"));
            assert!(load_level(&t).is_ok(), "stop_line = {ok}");
        }
    }

    #[test]
    fn touches_tolerates_float_error() {
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect {
            min: V2::new(x0, y0),
            max: V2::new(x1, y1),
        };
        let s = r(0.0, 0.0, 10.0, 4.0);
        assert!(touches(&s, &r(10.0, 1.0, 14.0, 3.0)));
        assert!(touches(&s, &r(10.0004, 1.0, 14.0, 3.0)), "浮點誤差內算相鄰");
        assert!(touches(&s, &r(2.0, 3.9996, 6.0, 8.0)), "浮點誤差內算相鄰");
        assert!(
            !touches(&s, &r(10.1, 1.0, 14.0, 3.0)),
            "隔 0.1 公尺不算相鄰"
        );
        assert!(
            !touches(&s, &r(10.0, 5.0, 14.0, 8.0)),
            "沿邊沒有重疊不算相鄰"
        );
    }

    #[test]
    fn start_yaw_defaults_to_zero() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).expect("應該能載入");
        assert_eq!(lv.start_yaw, 0.0, "沒寫 start_yaw 時預設 0（朝東）");
        let t = text(0.5, 0, ROUTE2).replace("seed: 1,", "seed: 1,\n    start_yaw: 1.5707964,");
        assert_eq!(
            load_level(&t).expect("應該能載入").start_yaw,
            std::f32::consts::FRAC_PI_2
        );
        for bad in ["NaN", "inf"] {
            let t = text(0.5, 0, ROUTE2)
                .replace("seed: 1,", &format!("seed: 1,\n    start_yaw: {bad},"));
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "start_yaw = {bad}"
            );
        }
    }

    #[test]
    fn only_median_is_island() {
        let lv = load_level(LEVEL4_RON).unwrap();
        let islands: Vec<&Rect> = lv.sidewalks.iter().filter(|s| lv.is_island(s)).collect();
        assert_eq!(islands.len(), 1);
        assert_eq!((islands[0].min.x, islands[0].max.x), (28.0, 30.0));
        for text in [
            LEVEL1_RON, LEVEL2_RON, LEVEL3_RON, LEVEL5_RON, LEVEL6_RON, LEVEL7_RON, LEVEL8_RON,
            LEVEL9_RON,
        ] {
            let lv = load_level(text).unwrap();
            assert!(!lv.sidewalks.iter().any(|s| lv.is_island(s)), "{}", lv.id);
        }
    }

    /// 騎樓柱子與行人號誌桿和畫面上一樣擋路：每根地圖內的柱子、每支號誌桿的中心都在 walk_blocked 裡。
    #[test]
    fn pillars_and_poles_block_walking() {
        let mut pillars = 0;
        let mut poles = 0;
        for text in LEVELS {
            let lv = load_level(text).unwrap();
            let blocked = lv.walk_blocked();
            let inside = |p: V2| p.x > 0.0 && p.x < lv.size.x && p.y > 0.0 && p.y < lv.size.y;
            for p in lv
                .arcades()
                .into_iter()
                .flat_map(|(_, ps)| ps)
                .filter(|&p| inside(p))
            {
                assert!(
                    blocked.iter().any(|r| r.contains(p)),
                    "{}：柱子 {p:?} 不擋路",
                    lv.id
                );
                pillars += 1;
            }
            for (p, _) in lv.signal_posts() {
                assert!(
                    blocked.iter().any(|r| r.contains(p)),
                    "{}：號誌桿 {p:?} 不擋路",
                    lv.id
                );
                poles += 1;
            }
            // 起點與終點中心不能被柱子或號誌桿蓋住。
            let r = crate::pedestrian::Profile::ADULT.radius;
            for q in [lv.start, lv.goal.center()] {
                assert!(
                    !blocked.iter().any(|b| b.expand(r).contains(q)),
                    "{}：{q:?} 被擋住",
                    lv.id
                );
            }
        }
        assert!(pillars > 0 && poles > 0, "柱子 {pillars}、號誌桿 {poles}");
    }

    /// 號誌桿立在人行道上（畫面上桿底放在人行道高度）：每關每支號誌桿都落在某塊 sidewalks 裡（#73）。
    #[test]
    fn signal_posts_stand_on_sidewalks() {
        let mut off = Vec::new();
        for text in LEVELS {
            let lv = load_level(text).unwrap();
            for (p, _) in lv.signal_posts() {
                if !lv.sidewalks.iter().any(|s| s.contains(p)) {
                    off.push((lv.id.clone(), p));
                }
            }
        }
        assert!(off.is_empty(), "號誌桿不在人行道上：{off:?}");
    }

    #[test]
    fn ped_signal_posts_default_empty() {
        let lv = load_level(&text(0.5, 0, ROUTE2)).expect("應該能載入");
        assert!(
            lv.ped_signal_posts.is_empty(),
            "沒寫 ped_signal_posts 時預設空的"
        );
        let t = text(0.5, 0, ROUTE2).replace(
            "seed: 1,",
            "seed: 1,\n    ped_signal_posts: [(x: 12.0, y: 3.0)],",
        );
        assert_eq!(
            load_level(&t).expect("應該能載入").ped_signal_posts,
            vec![V2::new(12.0, 3.0)]
        );
        let t = text(0.5, 0, ROUTE2).replace(
            "seed: 1,",
            "seed: 1,\n    ped_signal_posts: [(x: 50.0, y: 3.0)],",
        );
        assert!(
            matches!(load_level(&t), Err(LevelError::Invalid(_))),
            "號誌桿在地圖外應該不合法"
        );
    }

    /// inf、負數、反向的終點等寫錯的數值都在載入時擋下（#75）。
    #[test]
    fn non_finite_or_out_of_range_numbers_are_invalid() {
        for (from, to) in [
            (
                "goal: (min: (x: 30.0, y: 30.0), max: (x: 35.0, y: 35.0))",
                "goal: (min: (x: 35.0, y: 35.0), max: (x: 30.0, y: 30.0))",
            ),
            ("ped_flash_last: 8.0,", "ped_flash_last: -5.0,"),
            ("ped_flash_last: 8.0,", "ped_flash_last: 30.0,"),
            ("ped_flash_last: 8.0,", "ped_flash_last: NaN,"),
            ("cycle: 60.0,", "cycle: inf,"),
            ("yellow: 3.0", "yellow: -3.0"),
            ("yellow: 3.0", "yellow: NaN"),
            ("interval: (4.0, 9.0),", "interval: (4.0, inf),"),
            ("size: (x: 40.0, y: 40.0)", "size: (x: inf, y: 40.0)"),
            ("size: (x: 40.0, y: 40.0)", "size: (x: 40.0, y: inf)"),
        ] {
            let t = text(0.5, 0, ROUTE2).replace(from, to);
            assert_ne!(t, text(0.5, 0, ROUTE2), "沒換到：{from}");
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "{to} 應該被擋下"
            );
        }
        // 有行人號誌、不閃爍（0）合法。
        let t = text(0.5, 0, ROUTE2).replace("ped_flash_last: 8.0,", "ped_flash_last: 0.0,");
        assert!(load_level(&t).is_ok());
        // 沒有行人號誌時不檢查閃爍秒數是否小於綠燈長度（綠燈區間 (0, 0)）。
        let t = text(0.5, 0, ROUTE2)
            .replace("ped_green: (0.0, 20.0),", "ped_green: (0.0, 0.0),")
            .replace(
                "ped_flash_last: 8.0,",
                "ped_flash_last: 8.0,\n        ped_signal: false,",
            );
        assert!(load_level(&t).is_ok(), "{:?}", load_level(&t));
    }

    #[test]
    fn always_green_group_is_valid() {
        let t = text(0.5, 0, ROUTE2).replace(
            "car_groups: [(green: (0.0, 20.0), yellow: 3.0)]",
            "car_groups: [(green: (0.0, 60.0), yellow: 0.0)]",
        );
        assert!(load_level(&t).is_ok());
    }

    #[test]
    fn ped_green_not_checked_without_ped_signal() {
        let t = text(0.5, 0, ROUTE2).replace("ped_green: (0.0, 20.0),", "ped_green: (0.0, 0.0),");
        assert!(matches!(load_level(&t), Err(LevelError::Invalid(_))));
        let t = t.replace(
            "ped_flash_last: 8.0,",
            "ped_flash_last: 8.0,\n        ped_signal: false,",
        );
        assert!(load_level(&t).is_ok());
    }

    /// 違停廂型車擋行人視線也擋駕駛視線；違停機車都不擋。
    #[test]
    fn parked_van_blocks_sight_and_driver_view() {
        let van = "props: [(kind: parked_van, rect: (min: (x: 20.0, y: 5.0), max: (x: 22.0, y: 11.0))), (kind: parked_scooter, rect: (min: (x: 25.0, y: 5.0), max: (x: 26.0, y: 7.0)))],\n    signal:";
        let t = text(0.5, 0, ROUTE2).replace("signal:", van);
        let lv = load_level(&t).expect("應該能載入");
        let van_rect = lv.props[0].rect;
        assert!(lv.sight_blocked().contains(&van_rect));
        assert_eq!(lv.driver_view_blocked(), vec![van_rect]);
        assert!(lv.walk_blocked().contains(&van_rect), "廂型車也擋路");
        assert!(!lv.sight_blocked().contains(&lv.props[1].rect));
    }

    /// 倒車路線：第一點要在路線的接點上、方向相同；大客車不倒車。
    #[test]
    fn reverse_path_is_validated() {
        let ok = "death: right_turn_no_yield,\n        reverse: Some((path: [(x: 4.0, y: 0.0), (x: 6.0, y: 0.0), (x: 6.0, y: 5.0)], join: 4.0, drive_death: no_sidewalk)),";
        let t = text(0.5, 0, ROUTE2).replace("death: right_turn_no_yield,", ok);
        let lv = load_level(&t).expect("應該能載入");
        assert_eq!(lv.spawners[0].reverse.as_ref().unwrap().join, 4.0);
        assert!(
            load_level(&text(0.5, 0, ROUTE2)).unwrap().spawners[0]
                .reverse
                .is_none()
        );
        for bad in [
            // 第一點不在接點上
            "reverse: Some((path: [(x: 5.0, y: 0.0), (x: 6.0, y: 0.0)], join: 4.0, drive_death: no_sidewalk)),",
            // 方向和路線相反
            "reverse: Some((path: [(x: 4.0, y: 0.0), (x: 2.0, y: 0.0)], join: 4.0, drive_death: no_sidewalk)),",
            // 接點超出路線
            "reverse: Some((path: [(x: 40.0, y: 0.0), (x: 42.0, y: 0.0)], join: 40.0, drive_death: no_sidewalk)),",
            // 只有一點
            "reverse: Some((path: [(x: 4.0, y: 0.0)], join: 4.0, drive_death: no_sidewalk)),",
            // 倒車路線超出接點太多（8 公尺加半車寬 0.9 > REVERSE_AHEAD）：
            // sim 判斷能不能倒車只看接點前 REVERSE_AHEAD 內的來車，超出的部分會被沒看到的車撞上
            "reverse: Some((path: [(x: 4.0, y: 0.0), (x: 12.0, y: 0.0), (x: 12.0, y: 5.0)], join: 4.0, drive_death: no_sidewalk)),",
        ] {
            let t = text(0.5, 0, ROUTE2).replace(
                "death: right_turn_no_yield,",
                &format!("death: right_turn_no_yield,\n        {bad}"),
            );
            assert!(
                matches!(load_level(&t), Err(LevelError::Invalid(_))),
                "{bad}"
            );
        }
        let bus = text(0.5, 0, ROUTE2)
            .replace("kind: car", "kind: bus")
            .replace("death: right_turn_no_yield,", ok);
        assert!(
            matches!(load_level(&bus), Err(LevelError::Invalid(_))),
            "大客車不倒車"
        );
    }

    #[test]
    fn yield_chance_out_of_range_is_invalid() {
        assert!(matches!(
            load_level(&text(1.5, 0, ROUTE2)),
            Err(LevelError::Invalid(_))
        ));
    }

    #[test]
    fn bad_signal_group_is_invalid() {
        assert!(matches!(
            load_level(&text(0.5, 5, ROUTE2)),
            Err(LevelError::Invalid(_))
        ));
    }

    #[test]
    fn one_point_route_is_invalid() {
        assert!(matches!(
            load_level(&text(0.5, 0, "[(x: 0.0, y: 0.0)]")),
            Err(LevelError::Invalid(_))
        ));
    }

    #[test]
    fn garbage_is_parse_error() {
        assert!(matches!(load_level("not ron"), Err(LevelError::Parse(_))));
    }

    #[test]
    fn start_inside_blocked_is_invalid() {
        let t = text(0.5, 0, ROUTE2).replace(
            "blocked: []",
            "blocked: [(min: (x: 0.0, y: 0.0), max: (x: 9.0, y: 9.0))]",
        );
        assert!(matches!(load_level(&t), Err(LevelError::Invalid(_))));
    }

    #[test]
    fn bad_signal_timing_is_invalid() {
        let t = text(0.5, 0, ROUTE2).replace("yellow: 3.0", "yellow: 50.0");
        assert!(matches!(load_level(&t), Err(LevelError::Invalid(_))));
    }

    #[test]
    fn bad_interval_is_invalid() {
        let t = text(0.5, 0, ROUTE2).replace("interval: (4.0, 9.0)", "interval: (9.0, 4.0)");
        assert!(matches!(load_level(&t), Err(LevelError::Invalid(_))));
    }
}

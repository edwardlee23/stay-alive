//! 關卡格式：RON 解析與驗證。

use crate::death::DeathKind;
use crate::geom::{Rect, V2};
use crate::pedestrian::Profile;
use crate::signal::SignalPlan;
use crate::vehicle::route_len;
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

/// 依關卡順序排列的 RON 原文；`LEVELS[0]` 就是 `LEVEL1_RON`。
pub const LEVELS: &[&str] = &[
    LEVEL1_RON, LEVEL2_RON, LEVEL3_RON, LEVEL4_RON, LEVEL5_RON, LEVEL6_RON,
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
}

/// 道具種類：路上的違停機車、攤販與雜物。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PropKind {
    ParkedScooter,
    Stall,
    Clutter,
}

/// 一個道具：行人走不過去；只有攤販擋視線（其他都矮於眼睛）。
#[derive(Clone, Debug, Deserialize)]
pub struct Prop {
    pub kind: PropKind,
    pub rect: Rect,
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

impl LevelDef {
    /// 人行道 s 是不是中央安全島：與兩條以上斑馬線都相鄰。
    pub fn is_island(&self, s: &Rect) -> bool {
        self.crosswalks.iter().filter(|c| touches(s, c)).count() >= 2
    }

    /// 行人走不過去的範圍：blocked 加上所有道具。
    pub fn walk_blocked(&self) -> Vec<Rect> {
        self.blocked
            .iter()
            .copied()
            .chain(self.props.iter().map(|p| p.rect))
            .collect()
    }

    /// 擋視線的範圍：occluders 加上攤販；機車與雜物矮於眼睛，不擋。
    pub fn sight_blocked(&self) -> Vec<Rect> {
        self.occluders
            .iter()
            .copied()
            .chain(
                self.props
                    .iter()
                    .filter(|p| p.kind == PropKind::Stall)
                    .map(|p| p.rect),
            )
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

    if !(lv.size.x > 0.0 && lv.size.y > 0.0) {
        return invalid("地圖大小必須大於 0".into());
    }
    if !in_map(lv.start) {
        return invalid("起點不在地圖範圍內".into());
    }
    if blocked_at(lv.start) {
        return invalid("起點在不可通行區域內".into());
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
    if sig.cycle.is_nan() || sig.cycle <= 0.0 {
        return invalid("號誌週期必須大於 0".into());
    }
    let (pg0, pg1) = sig.ped_green;
    if sig.ped_signal && !(pg0 < pg1 && pg1 <= sig.cycle) {
        return invalid("行人綠燈區間必須滿足 起點 < 終點 <= 週期".into());
    }
    for (i, g) in sig.car_groups.iter().enumerate() {
        let (g0, g1) = g.green;
        if !(g0 < g1 && g1 + g.yellow <= sig.cycle) {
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
        if !(sp.interval.0 > 0.0 && sp.interval.0 <= sp.interval.1) {
            return invalid(format!("產生器 {i} 的間隔必須滿足 0 < 最短 <= 最長"));
        }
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
        for text in [LEVEL1_RON, LEVEL2_RON, LEVEL3_RON, LEVEL5_RON, LEVEL6_RON] {
            let lv = load_level(text).unwrap();
            assert!(!lv.sidewalks.iter().any(|s| lv.is_island(s)), "{}", lv.id);
        }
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

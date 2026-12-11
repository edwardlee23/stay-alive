//! 關卡模式的安全評分：只評安全行為，不計時（計時會獎勵搶快，與遊戲要教的相反）。
//!
//! 三項，各算違規次數，沒有違規的項目得 1 分，滿分 `Score::MAX_POINTS`：
//! - 等綠燈：有行人號誌時，踏上斑馬線那一步的行人燈是紅燈或閃爍就算一次。
//!   行人綠燈閃爍時，還沒進入斑馬線的人不該再踏上去。綠燈出發，同一個綠燈週期內走過安全島接著走下一段
//!   是同一次穿越，閃綠燈時踏上下一段不扣分（和死因判定同一套，見 `World::track_crossing`）。
//!   起點路緣：紅燈或閃綠燈時還在出發的人行道或安全島 `ROAD_TOLERANCE` 內（只把腳尖踩上斑馬線）算還沒出發，
//!   不扣分；紅燈或閃綠燈時再往前走出這 1 公尺才扣，等到下一輪恆亮綠燈才走、退回人行道都不扣。
//!   綠燈時腳尖踩上去、等到紅燈才走也一樣扣。
//!   踩出斑馬線側邊 `ROAD_TOLERANCE` 以內仍算同一次穿越；離開斑馬線超過 1 公尺就算另一次穿越。
//!   沒有行人號誌的關卡這項不會扣分。
//! - 不走進車道：行人中心不在人行道、斑馬線或關卡宣告的路邊上，且離它們都超過 `ROAD_TOLERANCE`，
//!   每走進去一次算一次。騎樓被佔時貼著路緣繞過去不算；人行道中斷或停車場沒有人行道時，
//!   關卡用 `LevelDef::shoulders` 標出只能走的路邊，走在那裡也不算。
//! - 不搶在車前：行駛中、沒在煞車的車在 `CLOSE_CALL_SECS` 秒內會撞上行人，每次進入這種狀態算一次。
//!   車已經在煞車或停下，表示駕駛看到你了，走到它前面不扣分。
//!
//! 評分對任意關卡通用，不依關卡 id 或關卡數寫死。

use crate::geom::{Rect, V2};
use serde::{Deserialize, Serialize};

/// 離人行道、斑馬線或關卡宣告的路邊多遠以內還不算走進車道（公尺）；
/// 踩出斑馬線側邊這麼近以內也還算同一次穿越，離開超過這個距離就算另一次穿越；
/// 紅燈或閃綠燈時還在起點路緣這麼近以內算還沒出發（見 `World::track_crossing`）。
pub const ROAD_TOLERANCE: f32 = 1.0;
/// 行駛中的車幾秒內會撞上行人，就算搶在它前面（秒）。
pub const CLOSE_CALL_SECS: f32 = 1.0;

/// 一局的安全評分：各項違規次數。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Score {
    /// 行人紅燈或綠燈閃爍時踏上斑馬線的次數（紅燈或閃綠燈時走出起點路緣 `ROAD_TOLERANCE` 才算踏上）。
    pub red_light: u32,
    /// 走進車道（離人行道、斑馬線或關卡宣告的路邊都超過 ROAD_TOLERANCE）的次數。
    pub road: u32,
    /// 搶在行駛中、沒在煞車的車前面的次數。
    pub close_calls: u32,
}

impl Score {
    /// 滿分。
    pub const MAX_POINTS: u32 = 3;

    /// 得分：沒有違規的項目各 1 分。
    pub fn points(&self) -> u32 {
        [self.red_light, self.road, self.close_calls]
            .iter()
            .filter(|&&n| n == 0)
            .count() as u32
    }

    /// 全部違規次數。
    pub fn violations(&self) -> u32 {
        self.red_light + self.road + self.close_calls
    }

    /// 是不是滿分。
    pub fn is_perfect(&self) -> bool {
        self.points() == Self::MAX_POINTS
    }

    /// 比 other 好：得分較高，同分時違規次數較少。
    pub fn better_than(&self, other: &Score) -> bool {
        (self.points(), std::cmp::Reverse(self.violations()))
            > (other.points(), std::cmp::Reverse(other.violations()))
    }
}

/// 點 p 到矩形 r 的距離（在裡面為 0）。
fn dist_to_rect(p: V2, r: &Rect) -> f32 {
    let nearest = V2::new(p.x.clamp(r.min.x, r.max.x), p.y.clamp(r.min.y, r.max.y));
    (p - nearest).len()
}

/// p 是不是在車道上：不在任何人行道、斑馬線或關卡宣告的路邊（`LevelDef::shoulders`）上，
/// 且離它們都超過 ROAD_TOLERANCE。沒有任何可以比的範圍時一律不算。
pub fn in_road(p: V2, sidewalks: &[Rect], crosswalks: &[Rect], shoulders: &[Rect]) -> bool {
    let mut areas = sidewalks
        .iter()
        .chain(crosswalks)
        .chain(shoulders)
        .peekable();
    areas.peek().is_some() && areas.all(|r| dist_to_rect(p, r) > ROAD_TOLERANCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: V2::new(x0, y0),
            max: V2::new(x1, y1),
        }
    }

    #[test]
    fn perfect_has_max_points() {
        let s = Score::default();
        assert_eq!(s.points(), Score::MAX_POINTS);
        assert!(s.is_perfect());
    }

    #[test]
    fn each_kind_of_violation_costs_one_point() {
        for s in [
            Score {
                red_light: 1,
                ..Score::default()
            },
            Score {
                road: 3,
                ..Score::default()
            },
            Score {
                close_calls: 2,
                ..Score::default()
            },
        ] {
            assert_eq!(s.points(), Score::MAX_POINTS - 1, "{s:?}");
            assert!(!s.is_perfect());
        }
        let all = Score {
            red_light: 1,
            road: 1,
            close_calls: 1,
        };
        assert_eq!(all.points(), 0);
    }

    #[test]
    fn better_than_prefers_points_then_fewer_violations() {
        let perfect = Score::default();
        let one = Score {
            road: 1,
            ..Score::default()
        };
        let many = Score {
            road: 4,
            ..Score::default()
        };
        let two_kinds = Score {
            red_light: 1,
            road: 1,
            close_calls: 0,
        };
        assert!(perfect.better_than(&one));
        assert!(one.better_than(&many), "同分時違規少的比較好");
        assert!(many.better_than(&two_kinds), "得分高的比較好");
        assert!(!one.better_than(&one), "一樣不算比較好");
    }

    #[test]
    fn road_tolerance_around_sidewalks_and_crosswalks() {
        let sidewalks = [rect(0.0, 0.0, 3.0, 10.0)];
        let crosswalks = [rect(3.0, 4.0, 10.0, 6.0)];
        assert!(
            !in_road(V2::new(1.0, 1.0), &sidewalks, &crosswalks, &[]),
            "人行道上"
        );
        assert!(
            !in_road(V2::new(6.0, 5.0), &sidewalks, &crosswalks, &[]),
            "斑馬線上"
        );
        assert!(
            !in_road(V2::new(3.9, 1.0), &sidewalks, &crosswalks, &[]),
            "貼著路緣（0.9 公尺內）不算"
        );
        assert!(
            !in_road(V2::new(6.0, 6.9), &sidewalks, &crosswalks, &[]),
            "斑馬線旁邊一點點不算"
        );
        assert!(
            in_road(V2::new(4.5, 1.0), &sidewalks, &crosswalks, &[]),
            "走進車道"
        );
        assert!(
            in_road(V2::new(6.0, 8.0), &sidewalks, &crosswalks, &[]),
            "斑馬線外穿越"
        );
        assert!(
            !in_road(V2::new(50.0, 50.0), &[], &[], &[]),
            "沒有可比的範圍"
        );
    }

    #[test]
    fn shoulders_count_as_walkable() {
        // 人行道中斷的地方，關卡宣告的路邊（貼牆的車道邊緣、停車場走道）不算走進車道。
        let sidewalks = [rect(0.0, 0.0, 3.0, 4.0)];
        let shoulders = [rect(2.0, 4.0, 3.0, 16.0)];
        let p = V2::new(2.5, 10.0);
        assert!(in_road(p, &sidewalks, &[], &[]));
        assert!(!in_road(p, &sidewalks, &[], &shoulders));
        assert!(
            in_road(V2::new(-3.0, 10.0), &sidewalks, &[], &shoulders),
            "離路邊太遠仍算"
        );
    }
}

//! 死因種類：每種對應一個教學用的危險情境。

use serde::{Deserialize, Serialize};

/// 玩家被撞死的原因分類。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeathKind {
    RightTurnNoYield,
    LeftTurnNoYield,
    ArcadeBlocked,
    ShortGreen,
    NoPedSignal,
    Jaywalk,
    BlindSpot,
    /// 從違停車後面走出來，駕駛和行人互相看不到。
    ParkedBlocksView,
    /// 沒有人行道，走在路邊被同向車擦撞。
    NoSidewalk,
    /// 被倒車出停車格的車撞到。
    Reversing,
    /// 夜間站在沒有照明的暗處，駕駛的車燈照到時已經停不住。
    Unlit,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_uses_snake_case() {
        let k: DeathKind = ron::from_str("right_turn_no_yield").unwrap();
        assert_eq!(k, DeathKind::RightTurnNoYield);
        let k: DeathKind = ron::from_str("blind_spot").unwrap();
        assert_eq!(k, DeathKind::BlindSpot);
        let k: DeathKind = ron::from_str("jaywalk").unwrap();
        assert_eq!(k, DeathKind::Jaywalk);
        let k: DeathKind = ron::from_str("parked_blocks_view").unwrap();
        assert_eq!(k, DeathKind::ParkedBlocksView);
        let k: DeathKind = ron::from_str("no_sidewalk").unwrap();
        assert_eq!(k, DeathKind::NoSidewalk);
        let k: DeathKind = ron::from_str("reversing").unwrap();
        assert_eq!(k, DeathKind::Reversing);
        let k: DeathKind = ron::from_str("unlit").unwrap();
        assert_eq!(k, DeathKind::Unlit);
    }
}

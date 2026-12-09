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
    }
}

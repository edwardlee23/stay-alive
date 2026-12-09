use stay_alive_core::death::DeathKind;
use stay_alive_core::geom::segment_hits_rect;
use stay_alive_core::level::{LEVEL1_RON, load_level};

#[test]
fn level1_loads_and_right_turn_crosses_crosswalk() {
    let lv = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    let cw = lv.crosswalks[0];
    let hit = lv.spawners.iter().any(|sp| {
        sp.death == DeathKind::RightTurnNoYield
            && sp
                .route
                .windows(2)
                .any(|w| segment_hits_rect(w[0], w[1], &cw))
    });
    assert!(hit, "至少一個右轉車路線要穿過第一個斑馬線");
}

#[test]
fn level1_matches_include_str_path() {
    let text = include_str!("../../../assets/levels/01-right-turn.ron");
    assert!(load_level(text).is_ok());
}

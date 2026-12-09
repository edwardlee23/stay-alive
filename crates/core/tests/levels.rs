use stay_alive_core::death::DeathKind;
use stay_alive_core::facts::{FACTS_TOML, load_factbook};
use stay_alive_core::level::{LevelError, level_count, level_number_at, load_level_at};

#[test]
fn every_level_loads() {
    for i in 0..level_count() {
        let r = load_level_at(i);
        assert!(r.is_ok(), "第 {i} 關載入失敗：{:?}", r.err());
    }
}

#[test]
fn level_ids_unique_and_ordered() {
    // 用開頭的數字比大小，字串比較在第 10 關以後會排錯（"10-x" < "9-x"）。
    let nums: Vec<u32> = (0..level_count())
        .map(|i| level_number_at(i).unwrap_or_else(|| panic!("第 {i} 關的 id 沒有數字開頭")))
        .collect();
    for w in nums.windows(2) {
        assert!(
            w[0] < w[1],
            "關卡編號應依序嚴格遞增：{} 之後是 {}",
            w[0],
            w[1]
        );
    }
}

#[test]
fn every_death_kind_has_copy() {
    let book = load_factbook(FACTS_TOML).expect("facts.toml 應該能載入");
    for i in 0..level_count() {
        let lv = load_level_at(i).unwrap();
        // 有行人號誌的關卡：綠燈踏上斑馬線、紅燈時被撞，死因是 ShortGreen，不看產生器。
        let short_green = lv.signal.ped_signal.then_some(DeathKind::ShortGreen);
        for kind in lv.spawners.iter().map(|sp| sp.death).chain(short_green) {
            let copy = book
                .death(kind)
                .unwrap_or_else(|| panic!("{}：{kind:?} 沒有死亡文案", lv.id));
            for id in &copy.fact_ids {
                assert!(book.fact(id).is_some(), "{}：找不到數據 {id}", lv.id);
            }
        }
    }
}

#[test]
fn out_of_range_level_is_error() {
    assert!(matches!(
        load_level_at(level_count()),
        Err(LevelError::Invalid(_))
    ));
}

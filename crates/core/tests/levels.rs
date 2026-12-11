use stay_alive_core::death::DeathKind;
use stay_alive_core::facts::{FACTS_TOML, load_factbook};
use stay_alive_core::geom::obb_hits_obb;
use stay_alive_core::level::{LevelError, level_count, level_number_at, load_level_at};
use stay_alive_core::pedestrian::{PedInput, Profile};
use stay_alive_core::sim::{DT, Outcome, World};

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
fn every_signal_group_is_used() {
    for i in 0..level_count() {
        let lv = load_level_at(i).unwrap();
        for g in 0..lv.signal.car_groups.len() {
            assert!(
                lv.spawners.iter().any(|sp| sp.signal_group == g),
                "{}：車流群組 {g} 沒有產生器用到",
                lv.id
            );
        }
    }
}

#[test]
fn every_death_kind_has_copy() {
    let book = load_factbook(FACTS_TOML).expect("facts.toml 應該能載入");
    for i in 0..level_count() {
        let lv = load_level_at(i).unwrap();
        // 有行人號誌的關卡：綠燈踏上斑馬線、紅燈時被撞，死因是 ShortGreen，不看產生器。
        let short_green = lv.signal.ped_signal.then_some(DeathKind::ShortGreen);
        // 倒完往前開的車撞到人用倒車路線的 drive_death。
        let drive = lv
            .spawners
            .iter()
            .filter_map(|sp| sp.reverse.as_ref().map(|r| r.drive_death));
        for kind in lv
            .spawners
            .iter()
            .map(|sp| sp.death)
            .chain(drive)
            .chain(short_green)
        {
            let copy = book
                .death(kind)
                .unwrap_or_else(|| panic!("{}：{kind:?} 沒有死亡文案", lv.id));
            for id in &copy.fact_ids {
                assert!(book.fact(id).is_some(), "{}：找不到數據 {id}", lv.id);
            }
        }
    }
}

/// 每一關、每個 seed 跑 240 秒（行人站在起點不動）：任何時刻都不該有兩台車的車身重疊。
/// 路線部分重疊（右轉匯入、左轉穿過對向車道）的關卡，幾何要讓車身不重疊（車輛只跟同路線前車）。
#[test]
fn vehicles_never_overlap() {
    let mut bad = Vec::new();
    for i in 0..level_count() {
        let mut lv = load_level_at(i).unwrap();
        for seed in 1..=10 {
            lv.seed = seed;
            let mut w = World::new(lv.clone(), Profile::ADULT);
            let mut steps = 0;
            for _ in 0..(240.0 / DT) as usize {
                if *w.step(&PedInput::default()) != Outcome::Running {
                    break;
                }
                let obbs: Vec<_> = w.vehicles.iter().map(|v| v.obb()).collect();
                let hit = (0..obbs.len())
                    .any(|a| (a + 1..obbs.len()).any(|b| obb_hits_obb(&obbs[a], &obbs[b])));
                if hit {
                    steps += 1;
                }
            }
            if steps > 0 {
                bad.push(format!("{} seed {seed}：{steps} 步", lv.id));
            }
        }
    }
    assert!(bad.is_empty(), "車身重疊：{bad:?}");
}

#[test]
fn out_of_range_level_is_error() {
    assert!(matches!(
        load_level_at(level_count()),
        Err(LevelError::Invalid(_))
    ));
}

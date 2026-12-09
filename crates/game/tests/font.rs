//! 字型覆蓋測試：遊戲會顯示的每個字，內嵌字型都要有字形。

use stay_alive_core::facts::{FACTS_TOML, load_factbook};
use stay_alive_core::level::{LEVEL1_RON, load_level};
use std::collections::BTreeSet;

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Cubic_11.ttf");

#[test]
fn font_covers_all_game_text() {
    let face = ttf_parser::Face::parse(FONT, 0).expect("字型應該能解析");

    let book = load_factbook(FACTS_TOML).expect("facts.toml 應該能載入");
    let mut texts: Vec<String> = Vec::new();
    for f in &book.facts {
        texts.extend(
            [
                &f.id,
                &f.text,
                &f.source_name,
                &f.source_url,
                &f.period,
                &f.verified_on,
            ]
            .map(String::clone),
        );
    }
    for d in &book.deaths {
        texts.extend(d.headlines.iter().cloned());
        texts.extend(d.driver_lines.iter().cloned());
        texts.extend(d.fact_ids.iter().cloned());
        texts.push(d.tip.clone());
    }
    let level = load_level(LEVEL1_RON).expect("第 1 關應該能載入");
    texts.push(level.title);
    texts.push(level.intro);
    texts.extend(stay_alive::ui_strings().iter().map(|s| s.to_string()));

    let missing: BTreeSet<char> = texts
        .iter()
        .flat_map(|s| s.chars())
        .filter(|c| !c.is_whitespace())
        .filter(|&c| face.glyph_index(c).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "字型缺字：{}",
        missing.iter().collect::<String>()
    );
}

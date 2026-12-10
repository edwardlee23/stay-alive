//! 字型覆蓋測試：遊戲會顯示的每個字，內嵌字型都要有字形。

use stay_alive_core::facts::{FACTS_TOML, load_factbook};
use stay_alive_core::level::{level_count, load_level_at};
use stay_alive_core::story::load_story;
use std::collections::BTreeSet;

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Cubic_11.ttf");

fn face() -> ttf_parser::Face<'static> {
    ttf_parser::Face::parse(FONT, 0).expect("字型應該能解析")
}

/// texts 裡字型沒有字形的字元；半形空白與換行不需要字形，略過。
fn missing_glyphs<S: AsRef<str>>(face: &ttf_parser::Face, texts: &[S]) -> BTreeSet<char> {
    texts
        .iter()
        .flat_map(|s| s.as_ref().chars())
        .filter(|&c| c != ' ' && c != '\n')
        .filter(|&c| face.glyph_index(c).is_none())
        .collect()
}

#[test]
fn missing_glyphs_reports_absent_char() {
    let missing = missing_glyphs(&face(), &["測試\u{E000}龘"]);
    assert_eq!(missing, BTreeSet::from(['\u{E000}', '龘']));
}

#[test]
fn font_covers_all_game_text() {
    let book = load_factbook(FACTS_TOML).expect("facts.toml 應該能載入");
    // 選關畫面列出每一關的標題與簡介。
    let levels: Vec<_> = (0..level_count())
        .map(|i| load_level_at(i).expect("每一關都應該能載入"))
        .collect();
    let mut texts: Vec<String> = book.all_strings().into_iter().map(String::from).collect();
    // 畫面顯示的是解碼後的網址，字型要有中文字形。
    texts.extend(book.facts.iter().map(|f| f.display_url()));
    for level in &levels {
        texts.push(level.title.clone());
        texts.push(level.intro.clone());
    }
    texts.extend(stay_alive::ui_strings().iter().map(|s| s.to_string()));
    // 劇情模式：章名、開場、串場、章末、手機訊息與角色名。
    let story = load_story().expect("chapters.ron 應該能載入");
    texts.extend(story.all_strings().into_iter().map(String::from));

    let missing = missing_glyphs(&face(), &texts);
    assert!(
        missing.is_empty(),
        "字型缺字：{}",
        missing.iter().collect::<String>()
    );
}

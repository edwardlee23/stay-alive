//! 字型覆蓋測試：遊戲會顯示的每個字，內嵌的子集字型都要有字形；子集只含用到的字、改用新名稱。
//!
//! 子集字型 `assets/fonts/stay-alive-pixel.ttf` 由 `uv run scripts/subset-font.py` 從完整的
//! Cubic 11 產生：先執行本檔被忽略的 `write_charset` 寫出字集 `assets/fonts/charset.txt`，
//! 再用 fontTools 子集化並改名。文字有增減時這裡的測試會失敗，重跑腳本即可。

use stay_alive_core::facts::{FACTS_TOML, load_factbook};
use stay_alive_core::level::{level_count, load_level_at};
use stay_alive_core::story::load_story;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 遊戲內嵌的子集字型（與 `crates/game/src/lib.rs` 同一個檔案）。
const FONT: &[u8] = include_bytes!("../../../assets/fonts/stay-alive-pixel.ttf");

/// 子集字型的字集檔，每行最多這麼多字。
const CHARSET_LINE: usize = 64;

/// 上游宣告的保留字型名稱（Reserved Font Name）：修改版本不能用。
const RESERVED_NAMES: [&str; 4] = ["Cubic", "俐方體", "俐方体", "俐方"];

fn face() -> ttf_parser::Face<'static> {
    ttf_parser::Face::parse(FONT, 0).expect("字型應該能解析")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn charset_path() -> PathBuf {
    repo_root().join("assets/fonts/charset.txt")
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

/// 資料檔與介面字串：數據、關卡標題與簡介、介面文字、劇情。
fn game_texts() -> Vec<String> {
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
    texts
}

/// Rust 原始碼裡字串與字元字面值中的非 ASCII 字元（`\u{…}` 跳脫會解碼）。跳過註解，
/// 也跳過 `#[cfg(test)]` 標記的那一個項目（到它的 `;` 或配對的 `}` 為止），之後的程式碼照收；
/// 標在 match arm、欄位或 variant 上的 `#[cfg(test)]` 不跳過（寧可多收字）。
/// 程式裡直接組出的畫面文字（例如全形空白分隔的標題）不在 ui_strings，靠這裡收進字集。
fn literal_chars(src: &str) -> BTreeSet<char> {
    let cs: Vec<char> = src.chars().collect();
    let attr: Vec<char> = "#[cfg(test)]".chars().collect();
    let mut out = BTreeSet::new();
    // 正在跳過 #[cfg(test)] 項目時為 true；depth 是該項目裡的大括號層數。
    let mut skipping = false;
    let mut depth = 0usize;
    let mut i = 0;
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let keep = |out: &mut BTreeSet<char>, skipping: bool, c: char| {
        if !skipping && !c.is_ascii() {
            out.insert(c);
        }
    };
    while i < cs.len() {
        let c = cs[i];
        let next = cs.get(i + 1).copied();
        if cs[i..].starts_with(&attr) {
            i += attr.len();
            // 只跳過項目（mod、fn 等）；標在 match arm、欄位或 variant 上的不跳，免得一路跳到外層的 }。
            if !skipping && item_follows(&cs, i) {
                skipping = true;
                depth = 0;
            }
        } else if c == '/' && next == Some('/') {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            while i + 1 < cs.len() && !(cs[i] == '*' && cs[i + 1] == '/') {
                i += 1;
            }
            i += 2;
        } else if c == 'r' && (i == 0 || !ident(cs[i - 1])) && matches!(next, Some('"') | Some('#'))
        {
            // 原始字串 r"…" 或 r#"…"#：沒有跳脫。
            let mut j = i + 1;
            let mut hashes = 0;
            while cs.get(j) == Some(&'#') {
                hashes += 1;
                j += 1;
            }
            if cs.get(j) != Some(&'"') {
                i += 1;
                continue;
            }
            j += 1;
            while j < cs.len() {
                if cs[j] == '"' && (1..=hashes).all(|k| cs.get(j + k) == Some(&'#')) {
                    j += hashes;
                    break;
                }
                keep(&mut out, skipping, cs[j]);
                j += 1;
            }
            i = j + 1;
        } else if c == '"' {
            i += 1;
            while i < cs.len() && cs[i] != '"' {
                if cs[i] == '\\' {
                    let (ch, after) = unescape(&cs, i);
                    keep(&mut out, skipping, ch);
                    i = after;
                } else {
                    keep(&mut out, skipping, cs[i]);
                    i += 1;
                }
            }
            i += 1;
        } else if c == '\'' {
            // 字元字面值 'X' 或 '\n'、'\u{…}'；其餘是生命週期標記。
            match (next, cs.get(i + 2)) {
                (Some('\\'), _) => {
                    let (ch, after) = unescape(&cs, i + 1);
                    keep(&mut out, skipping, ch);
                    i = after + 1;
                }
                (Some(ch), Some('\'')) => {
                    keep(&mut out, skipping, ch);
                    i += 3;
                }
                _ => i += 1,
            }
        } else {
            if skipping {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth = depth.saturating_sub(1);
                        skipping = depth > 0;
                    }
                    ';' if depth == 0 => skipping = false,
                    _ => {}
                }
            }
            i += 1;
        }
    }
    out
}

/// cs[i..] 略過空白與其他 `#[...]` 屬性後，是不是以項目關鍵字開頭。
fn item_follows(cs: &[char], mut i: usize) -> bool {
    const ITEM_KEYWORDS: [&str; 14] = [
        "mod", "fn", "use", "impl", "const", "static", "struct", "enum", "pub", "trait", "type",
        "unsafe", "async", "extern",
    ];
    loop {
        while cs.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        if cs.get(i) == Some(&'#') && cs.get(i + 1) == Some(&'[') {
            let mut depth = 0usize;
            while let Some(&c) = cs.get(i) {
                i += 1;
                match c {
                    '[' => depth += 1,
                    ']' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        } else {
            break;
        }
    }
    let word: String = cs[i.min(cs.len())..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || **c == '_')
        .collect();
    ITEM_KEYWORDS.contains(&word.as_str())
}

/// cs[i] 是反斜線：回傳跳脫代表的字元（`\u{…}` 解碼）與跳脫之後的位置。
fn unescape(cs: &[char], i: usize) -> (char, usize) {
    if cs.get(i + 1) == Some(&'u') && cs.get(i + 2) == Some(&'{') {
        let close = (i + 3..cs.len())
            .find(|&k| cs[k] == '}')
            .expect("\\u{ 跳脫應該有右大括號");
        let hex: String = cs[i + 3..close].iter().filter(|&&c| c != '_').collect();
        let ch = u32::from_str_radix(&hex, 16)
            .ok()
            .and_then(char::from_u32)
            .expect("\\u{…} 應該是合法的字元");
        (ch, close + 1)
    } else {
        (cs.get(i + 1).copied().unwrap_or('\\'), i + 2)
    }
}

/// core 與 game 兩個 crate 的原始碼字面值。
fn source_literal_chars() -> BTreeSet<char> {
    let root = repo_root();
    let mut out = BTreeSet::new();
    for dir in ["crates/core/src", "crates/game/src"] {
        let paths = rust_files(&root.join(dir));
        assert!(!paths.is_empty(), "{dir} 沒有原始碼");
        for p in paths {
            let src = std::fs::read_to_string(&p).expect("原始碼應該能讀");
            out.extend(literal_chars(&src));
        }
    }
    out
}

/// dir 底下（含子目錄）的 .rs 檔，依路徑排序。
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).expect("原始碼目錄應該能讀") {
        let path = entry.expect("目錄項目").path();
        if path.is_dir() {
            paths.extend(rust_files(&path));
        } else if path.extension().is_some_and(|e| e == "rs") {
            paths.push(path);
        }
    }
    paths.sort();
    paths
}

/// 子集字型要涵蓋的字：可列印 ASCII（數字、秒數、天數等動態字串）、資料檔與介面字串、原始碼字面值。
fn needed_chars() -> BTreeSet<char> {
    let mut set: BTreeSet<char> = (' '..='~').collect();
    set.extend(game_texts().iter().flat_map(|s| s.chars()));
    set.extend(source_literal_chars());
    set.retain(|c| !c.is_control());
    set
}

fn read_charset() -> BTreeSet<char> {
    std::fs::read_to_string(charset_path())
        .expect("assets/fonts/charset.txt 應該存在：執行 uv run scripts/subset-font.py")
        .chars()
        .filter(|&c| c != '\n' && c != '\r')
        .collect()
}

/// 字型 cmap 裡所有對應到字形的字元。
fn font_chars(face: &ttf_parser::Face) -> BTreeSet<char> {
    let mut out = BTreeSet::new();
    let cmap = face.tables().cmap.expect("字型應該有 cmap");
    for sub in cmap.subtables {
        if !sub.is_unicode() {
            continue;
        }
        sub.codepoints(|cp| {
            if let Some(c) = char::from_u32(cp)
                && sub.glyph_index(cp).is_some_and(|g| g.0 != 0)
            {
                out.insert(c);
            }
        });
    }
    out
}

#[test]
fn missing_glyphs_reports_absent_char() {
    let missing = missing_glyphs(&face(), &["過馬路\u{E000}龘"]);
    assert_eq!(missing, BTreeSet::from(['\u{E000}', '龘']));
}

#[test]
fn literal_chars_skips_comments_and_lifetimes() {
    let src = "// 註解\nfn f<'a>(x: &'a str) { let s = \"測試\\\"引號\"; /* 區塊 */ let c = '字';\n\
               let r = r#\"原始\"#; let n = '\\n'; }\n#[cfg(test)]\nmod tests { const T: &str = \"略過\"; }";
    assert_eq!(
        literal_chars(src),
        BTreeSet::from(['測', '試', '引', '號', '字', '原', '始'])
    );
}

#[test]
fn literal_chars_decodes_unicode_escapes() {
    let src = r#"fn f() { let s = "\u{946B}字"; let c = '\u{9F98}'; let a = "\u{41}"; }"#;
    assert_eq!(literal_chars(src), BTreeSet::from(['鑫', '字', '龘']));
}

#[test]
fn literal_chars_skips_only_the_test_item() {
    let src = r#"#[cfg(test)] use x::y; fn a() { "前" }
#[cfg(test)]
mod tests { fn t() { let s = "}"; let c = '{'; "略過" } }
fn b() { "後" }"#;
    assert_eq!(literal_chars(src), BTreeSet::from(['前', '後']));
}

#[test]
fn literal_chars_keeps_text_after_test_only_match_arm() {
    let src = r#"fn f(x: K) -> &'static str { match x { #[cfg(test)] K::A => "略", K::B => "字" } }
#[cfg(test)] #[allow(dead_code)] fn t() { "測" }
fn g() { "後" }"#;
    assert_eq!(literal_chars(src), BTreeSet::from(['略', '字', '後']));
}

#[test]
fn rust_files_recurses_into_subdirectories() {
    let dir = std::env::temp_dir().join(format!("stay-alive-font-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).expect("建暫存目錄");
    for f in ["a.rs", "sub/b.rs", "c.txt"] {
        std::fs::write(dir.join(f), "").expect("寫暫存檔");
    }
    let found: Vec<_> = rust_files(&dir)
        .iter()
        .map(|p| p.strip_prefix(&dir).expect("在暫存目錄裡").to_path_buf())
        .collect();
    std::fs::remove_dir_all(&dir).expect("刪暫存目錄");
    assert_eq!(
        found,
        [PathBuf::from("a.rs"), Path::new("sub").join("b.rs")]
    );
}

#[test]
fn font_covers_all_game_text() {
    let missing = missing_glyphs(&face(), &game_texts());
    assert!(
        missing.is_empty(),
        "字型缺字：{}（執行 uv run scripts/subset-font.py 重產子集）",
        missing.iter().collect::<String>()
    );
}

#[test]
fn font_covers_source_literals_and_ascii() {
    let mut want: BTreeSet<char> = (' '..='~').collect();
    want.extend(source_literal_chars());
    let missing = missing_glyphs(&face(), &[want.iter().collect::<String>()]);
    assert!(
        missing.is_empty(),
        "字型缺字：{}（執行 uv run scripts/subset-font.py 重產子集）",
        missing.iter().collect::<String>()
    );
}

#[test]
fn charset_file_matches_game_text() {
    let want = needed_chars();
    let have = read_charset();
    let added: String = want.difference(&have).collect();
    let removed: String = have.difference(&want).collect();
    assert!(
        added.is_empty() && removed.is_empty(),
        "charset.txt 過期：缺「{added}」、多「{removed}」（執行 uv run scripts/subset-font.py）"
    );
}

#[test]
fn subset_font_has_only_charset() {
    let have = font_chars(&face());
    let want = read_charset();
    let extra: String = have.difference(&want).collect();
    let missing: String = want.difference(&have).collect();
    assert!(
        extra.is_empty() && missing.is_empty(),
        "子集字型與 charset.txt 不符：多「{extra}」、缺「{missing}」（執行 uv run scripts/subset-font.py）"
    );
}

#[test]
fn subset_font_does_not_use_reserved_names() {
    use ttf_parser::name_id;
    let face = face();
    let ids = [
        name_id::FAMILY,
        name_id::UNIQUE_ID,
        name_id::FULL_NAME,
        name_id::POST_SCRIPT_NAME,
        name_id::TYPOGRAPHIC_FAMILY,
        name_id::TYPOGRAPHIC_SUBFAMILY,
        name_id::COMPATIBLE_FULL,
        name_id::WWS_FAMILY,
        name_id::WWS_SUBFAMILY,
    ];
    let mut family = None;
    for name in face.names() {
        if !ids.contains(&name.name_id) {
            continue;
        }
        let s = name
            .to_string()
            .unwrap_or_else(|| String::from_utf8_lossy(name.name).into_owned());
        for reserved in RESERVED_NAMES {
            assert!(
                !s.contains(reserved),
                "name ID {} 用了保留名稱「{reserved}」：{s}",
                name.name_id
            );
        }
        if name.name_id == name_id::FAMILY {
            family = Some(s);
        }
    }
    assert_eq!(family.as_deref(), Some("Stay Alive Pixel"));
}

/// 重寫字集檔；由 `scripts/subset-font.py` 呼叫：
/// `cargo test -p stay-alive --test font -- --ignored write_charset`。
#[test]
#[ignore = "產生 assets/fonts/charset.txt，由 scripts/subset-font.py 呼叫"]
fn write_charset() {
    let chars: Vec<char> = needed_chars().into_iter().collect();
    let mut out = String::new();
    for line in chars.chunks(CHARSET_LINE) {
        out.extend(line);
        out.push('\n');
    }
    std::fs::write(charset_path(), out).expect("charset.txt 應該能寫");
}

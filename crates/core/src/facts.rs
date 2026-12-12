//! 事故數據與死亡文案：TOML 解析與驗證。

use crate::death::DeathKind;
use serde::Deserialize;
use std::fmt;

/// 數據檔原文，遊戲與測試共用。
pub const FACTS_TOML: &str = include_str!("../../../assets/data/facts.toml");

/// 一筆有來源的統計數據。
#[derive(Clone, Debug, Deserialize)]
pub struct Fact {
    pub id: String,
    /// 顯示在死亡畫面的句子。
    pub text: String,
    pub source_name: String,
    /// 實際讀到這個數字的頁面，必須是 https。
    pub source_url: String,
    /// 資料期間，例如「2024 年全年」。
    pub period: String,
    /// 最後查證日期，YYYY-MM-DD。
    pub verified_on: String,
}

impl Fact {
    /// 給玩家看的網址：把百分比編碼的非 ASCII 位元組（例如中文）解回文字。
    /// 只解 %80 以上的序列；%20、%26 這類 ASCII 保持編碼，網址語意不變。
    /// 解出來不是合法 UTF-8 時，原樣回傳。
    pub fn display_url(&self) -> String {
        decode_non_ascii(&self.source_url)
    }
}

fn decode_non_ascii(url: &str) -> String {
    let b = url.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            && v >= 0x80
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| url.to_string())
}

/// 一種死因的死亡畫面文案。
#[derive(Clone, Debug, Deserialize)]
pub struct DeathCopy {
    pub kind: DeathKind,
    /// 諷刺新聞標題。
    pub headlines: Vec<String>,
    /// 撞人的駕駛對行人罵的話。
    pub driver_lines: Vec<String>,
    /// 要顯示的數據，對應 Fact.id。
    pub fact_ids: Vec<String>,
    /// 安全提示。
    pub tip: String,
}

/// 數據檔全部內容。
#[derive(Clone, Debug, Deserialize)]
pub struct FactBook {
    pub facts: Vec<Fact>,
    pub deaths: Vec<DeathCopy>,
}

/// 載入數據檔失敗的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FactError {
    /// TOML 語法或欄位錯誤。
    Parse(String),
    /// 語法正確但內容不合理。
    Invalid(String),
}

impl fmt::Display for FactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FactError::Parse(m) | FactError::Invalid(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for FactError {}

/// 解析數據檔 TOML 並驗證。
pub fn load_factbook(text: &str) -> Result<FactBook, FactError> {
    let book: FactBook =
        toml::from_str(text).map_err(|e| FactError::Parse(format!("數據檔解析失敗：{e}")))?;
    validate(&book)?;
    Ok(book)
}

fn invalid<T>(msg: String) -> Result<T, FactError> {
    Err(FactError::Invalid(msg))
}

/// YYYY-MM-DD，且月、日落在該月的範圍內。
fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| -> Option<u32> {
        b[r.clone()]
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| s[r].parse().ok())
            .flatten()
    };
    let (Some(y), Some(m), Some(d)) = (digits(0..4), digits(5..7), digits(8..10)) else {
        return false;
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&d)
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn validate(book: &FactBook) -> Result<(), FactError> {
    for (i, f) in book.facts.iter().enumerate() {
        if blank(&f.id) {
            return invalid(format!("第 {i} 筆數據缺少 id"));
        }
        if book.facts[..i].iter().any(|g| g.id == f.id) {
            return invalid(format!("數據 id「{}」重複", f.id));
        }
        if blank(&f.text) || blank(&f.source_name) || blank(&f.period) {
            return invalid(format!(
                "數據「{}」的內容、來源名稱與資料期間都不能空白",
                f.id
            ));
        }
        if !f.source_url.starts_with("https://") {
            return invalid(format!("數據「{}」的來源網址必須以 https:// 開頭", f.id));
        }
        if !is_iso_date(&f.verified_on) {
            return invalid(format!(
                "數據「{}」的查證日期「{}」必須是 YYYY-MM-DD",
                f.id, f.verified_on
            ));
        }
    }
    for (i, d) in book.deaths.iter().enumerate() {
        if book.deaths[..i].iter().any(|e| e.kind == d.kind) {
            return invalid(format!("死因 {:?} 的文案重複", d.kind));
        }
        if d.headlines.is_empty() || d.headlines.iter().any(|h| blank(h)) {
            return invalid(format!("死因 {:?} 的新聞標題不能是空的", d.kind));
        }
        if d.driver_lines.is_empty() || d.driver_lines.iter().any(|l| blank(l)) {
            return invalid(format!("死因 {:?} 的駕駛台詞不能是空的", d.kind));
        }
        if blank(&d.tip) {
            return invalid(format!("死因 {:?} 的安全提示不能空白", d.kind));
        }
        if d.fact_ids.is_empty() {
            return invalid(format!("死因 {:?} 的真實統計不能是空的", d.kind));
        }
        if let Some(id) = d.fact_ids.iter().find(|id| book.fact(id).is_none()) {
            return invalid(format!("死因 {:?} 引用了不存在的數據「{id}」", d.kind));
        }
    }
    Ok(())
}

impl FactBook {
    /// 某種死因的文案。
    pub fn death(&self, kind: DeathKind) -> Option<&DeathCopy> {
        self.deaths.iter().find(|d| d.kind == kind)
    }

    /// 依 id 找數據。
    pub fn fact(&self, id: &str) -> Option<&Fact> {
        self.facts.iter().find(|f| f.id == id)
    }

    /// 所有數據與死亡文案的字串，供字型覆蓋測試逐字檢查。
    pub fn all_strings(&self) -> Vec<&str> {
        let mut all = Vec::new();
        for f in &self.facts {
            all.extend([
                f.id.as_str(),
                &f.text,
                &f.source_name,
                &f.source_url,
                &f.period,
                &f.verified_on,
            ]);
        }
        for d in &self.deaths {
            all.extend(d.headlines.iter().map(String::as_str));
            all.extend(d.driver_lines.iter().map(String::as_str));
            all.extend(d.fact_ids.iter().map(String::as_str));
            all.push(&d.tip);
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact_with_url(url: &str) -> Fact {
        Fact {
            id: "a".into(),
            text: "t".into(),
            source_name: "s".into(),
            source_url: url.into(),
            period: "p".into(),
            verified_on: "2026-12-09".into(),
        }
    }

    #[test]
    fn display_url_decodes_chinese() {
        let f = fact_with_url(
            "https://roadsafety.tw/AccCauseOrder?type=%E5%A4%A7%E5%9E%8B%E8%BB%8A%E5%B7%A6%E5%8F%B3%E8%BD%89",
        );
        assert_eq!(
            f.display_url(),
            "https://roadsafety.tw/AccCauseOrder?type=大型車左右轉"
        );
        assert!(f.source_url.contains("%E5"), "原始網址不變");
    }

    #[test]
    fn display_url_keeps_ascii_escapes_and_bad_utf8() {
        assert_eq!(
            fact_with_url("https://a.org/?q=a%20b%26c%2").display_url(),
            "https://a.org/?q=a%20b%26c%2"
        );
        assert_eq!(
            fact_with_url("https://a.org/?q=%E5%A4").display_url(),
            "https://a.org/?q=%E5%A4"
        );
        assert_eq!(
            fact_with_url("https://a.org/").display_url(),
            "https://a.org/"
        );
    }

    fn text(url: &str, date: &str, fact_id: &str, driver_lines: &str) -> String {
        format!(
            r#"
[[facts]]
id = "a"
text = "測試數據"
source_name = "測試來源"
source_url = "{url}"
period = "2024 年全年"
verified_on = "{date}"

[[deaths]]
kind = "right_turn_no_yield"
headlines = ["標題"]
driver_lines = {driver_lines}
fact_ids = ["{fact_id}"]
tip = "提示"
"#
        )
    }

    const LINES: &str = r#"["幹！"]"#;

    #[test]
    fn all_strings_covers_every_text_field() {
        let book = load_factbook(&text("https://example.org/", "2026-12-09", "a", LINES))
            .expect("範例應該合法");
        let all = book.all_strings();
        for want in [
            "a",
            "測試數據",
            "測試來源",
            "https://example.org/",
            "2024 年全年",
            "2026-12-09",
            "標題",
            "幹！",
            "提示",
        ] {
            assert!(all.contains(&want), "all_strings 少了「{want}」：{all:?}");
        }
    }

    #[test]
    fn sample_is_valid() {
        let book = load_factbook(&text("https://example.org/", "2026-12-09", "a", LINES))
            .expect("範例應該合法");
        assert_eq!(book.fact("a").unwrap().text, "測試數據");
        assert!(book.death(DeathKind::RightTurnNoYield).is_some());
        assert!(book.death(DeathKind::BlindSpot).is_none());
    }

    #[test]
    fn real_factbook_is_valid() {
        let book = load_factbook(FACTS_TOML).expect("facts.toml 應該能載入");
        for kind in [
            DeathKind::RightTurnNoYield,
            DeathKind::LeftTurnNoYield,
            DeathKind::NoPedSignal,
            DeathKind::Jaywalk,
        ] {
            assert!(book.death(kind).is_some(), "{kind:?} 缺少死亡文案");
        }
    }

    #[test]
    fn rejects_http_url() {
        let r = load_factbook(&text("http://example.org/", "2026-12-09", "a", LINES));
        assert!(matches!(r, Err(FactError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn rejects_unknown_fact_id() {
        let r = load_factbook(&text("https://example.org/", "2026-12-09", "b", LINES));
        assert!(matches!(r, Err(FactError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn rejects_bad_date() {
        for date in [
            "2026-12-9",
            "2026/12/09",
            "20261209",
            "2026-13-01",
            "2026-12-32",
            "２０２６-12-09",
        ] {
            let r = load_factbook(&text("https://example.org/", date, "a", LINES));
            assert!(matches!(r, Err(FactError::Invalid(_))), "{date}：{r:?}");
        }
    }

    #[test]
    fn rejects_duplicate_fact_id() {
        let mut t = text("https://example.org/", "2026-12-09", "a", LINES);
        t.push_str(
            r#"
[[facts]]
id = "a"
text = "重複"
source_name = "測試來源"
source_url = "https://example.org/"
period = "2024 年全年"
verified_on = "2026-12-09"
"#,
        );
        let r = load_factbook(&t);
        assert!(matches!(r, Err(FactError::Invalid(_))), "{r:?}");
    }

    #[test]
    fn rejects_empty_headlines_tip_driver_lines_and_fact_ids() {
        let base = text("https://example.org/", "2026-12-09", "a", LINES);
        let cases = [
            base.replace(r#"headlines = ["標題"]"#, "headlines = []"),
            base.replace(r#"tip = "提示""#, r#"tip = "  ""#),
            base.replace(r#"fact_ids = ["a"]"#, "fact_ids = []"),
            text("https://example.org/", "2026-12-09", "a", "[]"),
        ];
        for t in cases {
            let r = load_factbook(&t);
            assert!(matches!(r, Err(FactError::Invalid(_))), "{t}\n{r:?}");
        }
    }
}

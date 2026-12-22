use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::literals::s;

use super::strbuf::{parse_i64, StrBuf};

#[derive(Debug, Clone)]
pub enum TomlVal {
    Str(String),
    Int(i64),
    Bool(bool),
    Arr(Vec<TomlVal>),
}

impl TomlVal {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            TomlVal::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            TomlVal::Int(v) => Some(*v),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            TomlVal::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_str_vec(&self) -> Vec<String> {
        match self {
            TomlVal::Arr(v) => v
                .iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionKind {
    Root,
    Table(String),
    ArrayTable(String),
}

#[derive(Debug, Clone)]
pub struct TomlSection {
    pub kind: SectionKind,
    pub entries: Vec<(String, TomlVal)>,
}

pub fn parse_toml_sections(input: &str) -> Result<Vec<TomlSection>, String> {
    let mut sections = vec![TomlSection {
        kind: SectionKind::Root,
        entries: Vec::new(),
    }];

    let lines: Vec<&str> = input.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let line_no = idx + 1;
        let line = strip_comment(lines[idx]).trim();
        idx += 1;
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") && line.ends_with("]]") {
            sections.push(TomlSection {
                kind: SectionKind::ArrayTable(String::from(line[2..line.len() - 2].trim())),
                entries: Vec::new(),
            });
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            sections.push(TomlSection {
                kind: SectionKind::Table(String::from(line[1..line.len() - 1].trim())),
                entries: Vec::new(),
            });
            continue;
        }
        let Some((k, v_raw)) = line.split_once('=') else {
            return Err(syntax_error(line_no));
        };
        let key = String::from(k.trim());
        let mut val_str = String::from(v_raw.trim());
        while val_str.starts_with('[') && !is_bracket_balanced(&val_str) && idx < lines.len() {
            val_str.push(' ');
            val_str.push_str(strip_comment(lines[idx]).trim());
            idx += 1;
        }
        let val = parse_value(&val_str, 0).ok_or_else(|| syntax_error(line_no))?;
        if let Some(sec) = sections.last_mut() {
            sec.entries.push((key, val));
        }
    }
    Ok(sections)
}

fn syntax_error(line_no: usize) -> String {
    let mut b = StrBuf::new();
    b.push_str(s!("設定檔第 "))
        .push_u64(line_no as u64)
        .push_str(s!(" 行格式錯誤"));
    b.into_string()
}

/// Tracks whether a scan sits inside a "..." or '...' string, so the scans below only react to
/// `#`, `[`, `]` and `,` outside one
#[derive(Default)]
struct Quotes {
    dq: bool,
    sq: bool,
    esc: bool,
}

impl Quotes {
    /// Feeds one char; true when it is outside every string and is not itself a quote
    fn outside(&mut self, ch: char) -> bool {
        if self.esc {
            self.esc = false;
        } else if self.dq {
            match ch {
                '\\' => self.esc = true,
                '"' => self.dq = false,
                _ => {}
            }
        } else if self.sq {
            self.sq = ch != '\'';
        } else {
            match ch {
                '"' => self.dq = true,
                '\'' => self.sq = true,
                _ => return true,
            }
        }
        false
    }
}

fn strip_comment(line: &str) -> &str {
    let mut q = Quotes::default();
    for (i, ch) in line.char_indices() {
        if q.outside(ch) && ch == '#' {
            return &line[..i];
        }
    }
    line
}

fn is_bracket_balanced(s: &str) -> bool {
    let mut q = Quotes::default();
    let mut depth = 0i32;
    for ch in s.chars() {
        if q.outside(ch) {
            match ch {
                '[' => depth += 1,
                ']' => depth -= 1,
                _ => {}
            }
        }
    }
    depth <= 0
}

/// Splits on the commas outside strings and nested arrays
fn split_items(inner: &str) -> Vec<&str> {
    let mut q = Quotes::default();
    let (mut depth, mut start) = (0i32, 0usize);
    let mut items = Vec::new();
    for (i, ch) in inner.char_indices() {
        if !q.outside(ch) {
            continue;
        }
        match ch {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                items.push(&inner[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(&inner[start..]);
    items
}

const MAX_TOML_DEPTH: u32 = 32;

fn parse_value(s: &str, depth: u32) -> Option<TomlVal> {
    if depth > MAX_TOML_DEPTH {
        return None;
    }
    let s = s.trim();
    if s == "true" {
        return Some(TomlVal::Bool(true));
    }
    if s == "false" {
        return Some(TomlVal::Bool(false));
    }
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        return Some(TomlVal::Str(unescape_dq(&s[1..s.len() - 1])));
    }
    if s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2 {
        return Some(TomlVal::Str(String::from(&s[1..s.len() - 1])));
    }
    if s.starts_with('[') && s.ends_with(']') {
        let mut items = Vec::new();
        for t in split_items(&s[1..s.len() - 1]) {
            if !t.trim().is_empty() {
                items.push(parse_value(t, depth + 1)?);
            }
        }
        return Some(TomlVal::Arr(items));
    }
    let clean: String = s.chars().filter(|&c| c != '_').collect();
    parse_i64(&clean).map(TomlVal::Int)
}

fn unescape_dq(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(o) => out.push(o),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_toml_deep_array_rejected() {
        let mut s = String::from("a = ");
        for _ in 0..40 {
            s.push('[');
        }
        for _ in 0..40 {
            s.push(']');
        }
        assert!(parse_toml_sections(&s).is_err());
    }

    #[test]
    fn test_toml_scans_skip_quoted_text() {
        let src = "# head\n[[bots]]\nads = [\n  \"a # b, [c]\", 'd\"e', # tail\n  [\"x\", \"y\"],\n]\nn = 1_000 # c\n";
        let secs = parse_toml_sections(src).unwrap();
        let entries = &secs[1].entries;
        let TomlVal::Arr(ads) = &entries[0].1 else {
            panic!("ads is not an array");
        };
        assert_eq!(ads[0].as_str(), Some("a # b, [c]"));
        assert_eq!(ads[1].as_str(), Some("d\"e"));
        assert_eq!(ads[2].as_str_vec(), ["x", "y"]);
        assert_eq!(entries[1].1.as_i64(), Some(1000));
    }

    #[test]
    fn test_toml_error_names_the_line() {
        let err = parse_toml_sections("a = 1\n\nb = nope\n").unwrap_err();
        assert_eq!(err, "設定檔第 3 行格式錯誤");
    }

    proptest! {
        #[test]
        fn prop_toml_never_panics(src in "[\\[\\]\"'#=,\\\\ \na-z0-9_-]{0,80}|\\PC{0,80}") {
            let _ = parse_toml_sections(&src);
        }
    }
}

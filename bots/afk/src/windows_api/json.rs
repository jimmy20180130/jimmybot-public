use alloc::string::String;
use alloc::vec::Vec;

use crate::literals::s;

use super::strbuf::{parse_f64, parse_hex_u16, StrBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn obj(entries: Vec<(&str, Json)>) -> Self {
        Json::Obj(
            entries
                .into_iter()
                .map(|(k, v)| (String::from(k), v))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|(k, _)| k == key).map(|(_, val)| val),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Num(n) if *n >= 0.0 => Some(*n as u64),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }

    pub fn to_json_string(&self) -> String {
        let mut out = StrBuf::new();
        self.write_to(&mut out);
        out.into_string()
    }

    fn write_to(&self, out: &mut StrBuf) {
        match self {
            Json::Null => {
                out.push_str("null");
            }
            Json::Bool(b) => {
                out.push_bool(*b);
            }
            Json::Num(n) => {
                let i = *n as i64;
                if (*n - i as f64).abs() < 1e-9 && n.abs() < 9.0e15 {
                    out.push_i64(i);
                } else {
                    out.push_f64(*n, 2);
                }
            }
            Json::Str(s) => write_escaped_str(s, out),
            Json::Arr(arr) => {
                out.push_ch('[');
                for (i, v) in arr.iter().enumerate() {
                    if i > 0 {
                        out.push_ch(',');
                    }
                    v.write_to(out);
                }
                out.push_ch(']');
            }
            Json::Obj(pairs) => {
                out.push_ch('{');
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push_ch(',');
                    }
                    write_escaped_str(k, out);
                    out.push_ch(':');
                    v.write_to(out);
                }
                out.push_ch('}');
            }
        }
    }
}

fn write_escaped_str(s: &str, out: &mut StrBuf) {
    out.push_ch('"');
    for ch in s.chars() {
        match ch {
            '"' => {
                out.push_str("\\\"");
            }
            '\\' => {
                out.push_str("\\\\");
            }
            '\n' => {
                out.push_str("\\n");
            }
            '\r' => {
                out.push_str("\\r");
            }
            '\t' => {
                out.push_str("\\t");
            }
            c if (c as u32) < 0x20 => {
                out.push_str("\\u");
                out.push_hex_u16(c as u16);
            }
            c => {
                out.push_ch(c);
            }
        }
    }
    out.push_ch('"');
}

const MAX_JSON_DEPTH: u32 = 64;

/// One error for every malformed input: no caller acts on which part was wrong
pub fn parse_json(src: &str) -> Result<Json, String> {
    let mut p = Parser {
        src,
        b: src.as_bytes(),
        i: 0,
    };
    p.parse_val(0)
        .ok_or_else(|| String::from(s!("JSON 格式錯誤")))
}

struct Parser<'a> {
    src: &'a str,
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn parse_val(&mut self, depth: u32) -> Option<Json> {
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => Some(Json::Str(self.parse_str()?)),
            b'{' => self.parse_obj(depth + 1),
            b'[' => self.parse_arr(depth + 1),
            b't' => self.expect_lit(b"true", Json::Bool(true)),
            b'f' => self.expect_lit(b"false", Json::Bool(false)),
            b'n' => self.expect_lit(b"null", Json::Null),
            b'-' | b'0'..=b'9' => self.parse_num(),
            _ => None,
        }
    }
    fn expect_lit(&mut self, lit: &[u8], val: Json) -> Option<Json> {
        if !self.b[self.i..].starts_with(lit) {
            return None;
        }
        self.i += lit.len();
        Some(val)
    }
    fn parse_num(&mut self) -> Option<Json> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while self.i < self.b.len()
            && matches!(
                self.b[self.i],
                b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'
            )
        {
            self.i += 1;
        }
        parse_f64(&self.src[start..self.i]).map(Json::Num)
    }
    fn parse_str(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = String::new();
        while self.i < self.b.len() {
            let b = self.b[self.i];
            if b == b'"' {
                self.i += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.i += 1;
                let esc = self.peek()?;
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0C'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.read_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.i + 6 <= self.b.len()
                            && &self.b[self.i..self.i + 2] == b"\\u"
                        {
                            self.i += 2;
                            let low = self.read_hex4()?;
                            if (0xDC00..=0xDFFF).contains(&low) {
                                let cp = 0x10000
                                    + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            } else if let Some(ch) = char::from_u32(low as u32) {
                                out.push(ch);
                            }
                        } else if let Some(ch) = char::from_u32(code as u32) {
                            out.push(ch);
                        }
                    }
                    _ => out.push(esc as char),
                }
            } else {
                // Copy the whole run up to the next quote or backslash; going char by char re-checked
                // the UTF-8 of the rest of the input each time, O(n^2) on long chat JSON. get() is None
                // only when a backslash before a multi-byte char left i inside it
                let end = self.b[self.i..]
                    .iter()
                    .position(|&c| c == b'"' || c == b'\\')
                    .map_or(self.b.len(), |n| self.i + n);
                out.push_str(self.src.get(self.i..end)?);
                self.i = end;
            }
        }
        None
    }
    fn read_hex4(&mut self) -> Option<u16> {
        let hex = self.src.get(self.i..self.i + 4)?;
        self.i += 4;
        parse_hex_u16(hex)
    }
    fn parse_arr(&mut self, depth: u32) -> Option<Json> {
        self.i += 1;
        let mut arr = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b']') {
                self.i += 1;
                return Some(Json::Arr(arr));
            }
            arr.push(self.parse_val(depth)?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    return Some(Json::Arr(arr));
                }
                _ => return None,
            }
        }
    }
    fn parse_obj(&mut self, depth: u32) -> Option<Json> {
        self.i += 1;
        let mut pairs = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(b'}') {
                self.i += 1;
                return Some(Json::Obj(pairs));
            }
            if self.peek() != Some(b'"') {
                return None;
            }
            let k = self.parse_str()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.i += 1;
            let v = self.parse_val(depth)?;
            pairs.push((k, v));
            self.skip_ws();
            match self.peek()? {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    return Some(Json::Obj(pairs));
                }
                _ => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use proptest::prelude::*;

    #[test]
    fn test_json_roundtrip() {
        let j = Json::obj(vec![
            ("hello", Json::Str(String::from("廢土 \"bot\"\n"))),
            ("n", Json::Num(12345.0)),
            ("arr", Json::Arr(vec![Json::Bool(true), Json::Null])),
        ]);
        let s = j.to_json_string();
        assert_eq!(parse_json(&s).unwrap(), j);
    }

    #[test]
    fn test_json_invalid_surrogate_pair_no_panic() {
        let v = parse_json(r#""\uD800\u0041""#).unwrap();
        assert_eq!(v, Json::Str(String::from("A")));
    }

    #[test]
    fn test_json_long_string_parses_in_linear_time() {
        // The old char-by-char copy re-validated the rest of the input per char: tens of seconds here
        let long = String::from("\"") + &"廢".repeat(300_000) + "\"";
        let start = std::time::Instant::now();
        assert!(matches!(parse_json(&long), Ok(Json::Str(s)) if s.len() == 900_000));
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn test_json_errors_are_one_message() {
        for bad in ["", "{", "[1,", "\"abc", "tru", "{\"a\" 1}", "\"\\\u{e9}\""] {
            assert_eq!(parse_json(bad).unwrap_err(), "JSON 格式錯誤", "{bad:?}");
        }
    }

    #[test]
    fn test_json_deep_nesting_rejected() {
        let nested = "[".repeat(100) + &"]".repeat(100);
        assert!(parse_json(&nested).is_err());
    }

    fn any_json() -> impl Strategy<Value = Json> {
        // Integers below 9e15 only: to_json_string writes any other number with two decimals
        let leaf = prop_oneof![
            Just(Json::Null),
            any::<bool>().prop_map(Json::Bool),
            (-8_999_999_999_999_999i64..9_000_000_000_000_000).prop_map(|n| Json::Num(n as f64)),
            any::<String>().prop_map(Json::Str),
        ];
        leaf.prop_recursive(4, 32, 6, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..6).prop_map(Json::Arr),
                prop::collection::vec((any::<String>(), inner), 0..6).prop_map(Json::Obj),
            ]
        })
    }

    proptest! {
        #[test]
        fn prop_json_round_trips(v in any_json()) {
            prop_assert_eq!(parse_json(&v.to_json_string()), Ok(v));
        }

        #[test]
        fn prop_json_never_panics(src in "[\\[\\]{}\",:0-9a-zA-F\\\\. eE+-]{0,48}|\\PC{0,48}") {
            let _ = parse_json(&src);
        }
    }
}

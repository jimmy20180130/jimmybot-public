use alloc::string::String;
use alloc::vec::Vec;

use super::codec::PacketReader;
use super::nbt::{read_nbt, NbtTag};
use crate::windows_api::json::{parse_json, Json};
use crate::windows_api::strbuf::{parse_hex_u16, StrBuf};

const BOLD: &str = "\x1b[1m";
const RESET: &str = "\x1b[0m";

#[derive(Debug, Clone, Default)]
pub struct ChatComponent {
    pub plain: String,
    pub ansi: String,
}

pub fn read_text_component(
    r: &mut PacketReader<'_>,
    protocol: i32,
) -> Result<ChatComponent, String> {
    if protocol >= 765 {
        Ok(from_nbt(&read_nbt(r, true)?))
    } else {
        Ok(from_json_str(&r.read_string()?))
    }
}

pub fn from_json_str(s: &str) -> ChatComponent {
    match parse_json(s) {
        Ok(v) => from_json_value(&v),
        Err(_) => ChatComponent {
            plain: strip_legacy_codes(s),
            ansi: legacy_to_ansi(s),
        },
    }
}

pub fn from_json_value(v: &Json) -> ChatComponent {
    render_with(|plain, ansi| render_json(v, plain, ansi, ""))
}

pub fn from_nbt(tag: &NbtTag) -> ChatComponent {
    render_with(|plain, ansi| render_nbt(tag, plain, ansi, ""))
}

fn render_with(render: impl FnOnce(&mut String, &mut String)) -> ChatComponent {
    let mut plain = String::new();
    let mut ansi = String::new();
    render(&mut plain, &mut ansi);
    if !ansi.is_empty() {
        ansi.push_str(RESET);
    }
    ChatComponent {
        plain: strip_legacy_codes(&plain),
        ansi,
    }
}

fn color_to_ansi(color: &str) -> String {
    let s = match color.to_ascii_lowercase().as_str() {
        "black" => "\x1b[30m",
        "dark_blue" => "\x1b[34m",
        "dark_green" => "\x1b[32m",
        "dark_aqua" => "\x1b[36m",
        "dark_red" => "\x1b[31m",
        "dark_purple" => "\x1b[35m",
        "gold" => "\x1b[33m",
        "gray" => "\x1b[37m",
        "dark_gray" => "\x1b[90m",
        "blue" => "\x1b[94m",
        "green" => "\x1b[92m",
        "aqua" => "\x1b[96m",
        "red" => "\x1b[91m",
        "light_purple" => "\x1b[95m",
        "yellow" => "\x1b[93m",
        "white" => "\x1b[97m",
        // Require ASCII before byte-slicing so 7-byte UTF-8 strings (e.g. "#你好") cannot panic.
        hex if hex.starts_with('#') && hex.len() == 7 && hex.is_ascii() => {
            if let (Some(r), Some(g), Some(b)) = (
                parse_hex_u16(&hex[1..3]),
                parse_hex_u16(&hex[3..5]),
                parse_hex_u16(&hex[5..7]),
            ) {
                let mut sb = StrBuf::new();
                sb.push_str("\x1b[38;2;")
                    .push_u64(r as u64)
                    .push_ch(';')
                    .push_u64(g as u64)
                    .push_ch(';')
                    .push_u64(b as u64)
                    .push_ch('m');
                return sb.into_string();
            }
            ""
        }
        _ => "",
    };
    String::from(s)
}

pub fn strip_legacy_codes(s: &str) -> String {
    rewrite_legacy_codes(s, |_| "")
}

fn legacy_to_ansi(s: &str) -> String {
    rewrite_legacy_codes(s, legacy_code_to_ansi)
}

/// Copies `s`, replacing each `§x` formatting code with what `replace` returns for `x`
fn rewrite_legacy_codes(s: &str, replace: impl Fn(char) -> &'static str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            if let Some(code) = chars.next() {
                out.push_str(replace(code));
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn legacy_code_to_ansi(code: char) -> &'static str {
    match code.to_ascii_lowercase() {
        '0' => "\x1b[30m",
        '1' => "\x1b[34m",
        '2' => "\x1b[32m",
        '3' => "\x1b[36m",
        '4' => "\x1b[31m",
        '5' => "\x1b[35m",
        '6' => "\x1b[33m",
        '7' => "\x1b[37m",
        '8' => "\x1b[90m",
        '9' => "\x1b[94m",
        'a' => "\x1b[92m",
        'b' => "\x1b[96m",
        'c' => "\x1b[91m",
        'd' => "\x1b[95m",
        'e' => "\x1b[93m",
        'f' => "\x1b[97m",
        'l' => BOLD,
        'o' => "\x1b[3m",
        'n' => "\x1b[4m",
        'm' => "\x1b[9m",
        'r' => RESET,
        _ => "",
    }
}

fn render_json(v: &Json, plain: &mut String, ansi: &mut String, inherited: &str) {
    match v {
        Json::Str(s) => push_styled(plain, ansi, inherited, s),
        Json::Arr(arr) => {
            for item in arr {
                render_json(item, plain, ansi, inherited);
            }
        }
        Json::Obj(_) => {
            let style = component_style(
                inherited,
                v.get("color").and_then(Json::as_str),
                v.get("bold").and_then(Json::as_bool) == Some(true),
            );
            if let Some(t) = v.get("text").and_then(Json::as_str) {
                if !t.is_empty() {
                    push_styled(plain, ansi, &style, t);
                }
            } else if let Some(tr) = v.get("translate").and_then(Json::as_str) {
                let fb = v.get("fallback").and_then(Json::as_str).unwrap_or(tr);
                let with_args: Vec<ChatComponent> = v
                    .get("with")
                    .and_then(Json::as_arr)
                    .map(|a| a.iter().map(from_json_value).collect())
                    .unwrap_or_default();
                let (p, a) = format_translation(fb, &with_args, &style);
                plain.push_str(&p);
                ansi.push_str(&a);
            }
            if let Some(extra) = v.get("extra").and_then(Json::as_arr) {
                for item in extra {
                    render_json(item, plain, ansi, &style);
                }
            }
        }
        Json::Num(n) => push_number(plain, ansi, *n as i64),
        Json::Bool(b) => {
            let s = if *b { "true" } else { "false" };
            plain.push_str(s);
            ansi.push_str(s);
        }
        Json::Null => {}
    }
}

fn render_nbt(tag: &NbtTag, plain: &mut String, ansi: &mut String, inherited: &str) {
    match tag {
        NbtTag::String(s) => push_styled(plain, ansi, inherited, s),
        NbtTag::List(items) => {
            for item in items {
                render_nbt(item, plain, ansi, inherited);
            }
        }
        NbtTag::Compound(_) => {
            let style = component_style(
                inherited,
                tag.get("color").and_then(NbtTag::as_str),
                tag.get("bold").and_then(NbtTag::as_bool) == Some(true),
            );
            // Vanilla writes a text-only component's text under the empty key
            if let Some(t) = tag
                .get("text")
                .or_else(|| tag.get(""))
                .and_then(NbtTag::as_str)
            {
                if !t.is_empty() {
                    push_styled(plain, ansi, &style, t);
                }
            } else if let Some(tr) = tag.get("translate").and_then(NbtTag::as_str) {
                let fb = tag.get("fallback").and_then(NbtTag::as_str).unwrap_or(tr);
                let with_args: Vec<ChatComponent> = match tag.get("with") {
                    Some(NbtTag::List(arr)) => arr.iter().map(from_nbt).collect(),
                    _ => Vec::new(),
                };
                let (p, a) = format_translation(fb, &with_args, &style);
                plain.push_str(&p);
                ansi.push_str(&a);
            }
            if let Some(NbtTag::List(extra)) = tag.get("extra") {
                for item in extra {
                    render_nbt(item, plain, ansi, &style);
                }
            }
        }
        NbtTag::Int(v) => push_number(plain, ansi, *v as i64),
        NbtTag::Byte(v) => push_number(plain, ansi, *v as i64),
        _ => {}
    }
}

fn component_style(inherited: &str, color: Option<&str>, bold: bool) -> String {
    let mut style = String::from(inherited);
    if let Some(c) = color {
        style.push_str(&color_to_ansi(c));
    }
    if bold {
        style.push_str(BOLD);
    }
    style
}

fn push_styled(plain: &mut String, ansi: &mut String, style: &str, text: &str) {
    plain.push_str(text);
    ansi.push_str(style);
    ansi.push_str(&legacy_to_ansi(text));
}

fn push_number(plain: &mut String, ansi: &mut String, n: i64) {
    let mut sb = StrBuf::new();
    sb.push_i64(n);
    plain.push_str(&sb.s);
    ansi.push_str(&sb.s);
}

fn format_translation(key: &str, with: &[ChatComponent], style: &str) -> (String, String) {
    let template = match key {
        "chat.type.text" => "<%s> %s",
        "chat.type.announcement" => "[%s] %s",
        "chat.type.emote" => "* %s %s",
        "commands.message.display.incoming" => "%s whispers to you: %s",
        "commands.message.display.outgoing" => "You whisper to %s: %s",
        "multiplayer.player.joined" => "%s joined the game",
        "multiplayer.player.left" => "%s left the game",
        other => other,
    };

    if !template.contains('%') && !with.is_empty() {
        let mut p = String::from(template);
        let mut a = String::from(style);
        a.push_str(template);
        for w in with {
            p.push(' ');
            p.push_str(&w.plain);
            a.push(' ');
            a.push_str(&w.ansi);
        }
        return (p, a);
    }

    let mut plain = String::new();
    let mut ansi = String::from(style);
    let mut arg_idx = 0usize;
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'%' {
                plain.push('%');
                ansi.push('%');
                i += 2;
                continue;
            }
            if bytes[i + 1] == b's' {
                if let Some(arg) = with.get(arg_idx) {
                    plain.push_str(&arg.plain);
                    ansi.push_str(&arg.ansi);
                    ansi.push_str(style);
                }
                arg_idx += 1;
                i += 2;
                continue;
            }
            if (b'1'..=b'9').contains(&bytes[i + 1])
                && i + 3 < bytes.len()
                && bytes[i + 2] == b'$'
                && bytes[i + 3] == b's'
            {
                let pos = (bytes[i + 1] - b'1') as usize;
                if let Some(arg) = with.get(pos) {
                    plain.push_str(&arg.plain);
                    ansi.push_str(&arg.ansi);
                    ansi.push_str(style);
                }
                i += 4;
                continue;
            }
        }
        let Some(ch) = template[i..].chars().next() else {
            break;
        };
        plain.push(ch);
        ansi.push(ch);
        i += ch.len_utf8();
    }
    (plain, ansi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_non_ascii_hex_color_and_zero_placeholder() {
        let c1 = from_json_str(r##"{"color":"#你好","text":"hi"}"##);
        assert_eq!(c1.plain, "hi");

        let c2 = from_json_str(r#"{"translate":"%0$s","with":["x"]}"#);
        assert_eq!(c2.plain, "%0$s");
    }

    #[test]
    fn test_json_and_nbt_components_render_alike() {
        let json = from_json_str(
            r#"{"text":"a","color":"red","bold":true,"extra":["§ab",{"translate":"chat.type.text","with":["x","y"]}]}"#,
        );
        let s = |v: &str| NbtTag::String(String::from(v));
        let entry = |k: &str, v: NbtTag| (String::from(k), v);
        let nbt = from_nbt(&NbtTag::Compound(alloc::vec![
            entry("text", s("a")),
            entry("color", s("red")),
            entry("bold", NbtTag::Byte(1)),
            entry(
                "extra",
                NbtTag::List(alloc::vec![
                    s("§ab"),
                    NbtTag::Compound(alloc::vec![
                        entry("translate", s("chat.type.text")),
                        entry("with", NbtTag::List(alloc::vec![s("x"), s("y")])),
                    ]),
                ]),
            ),
        ]));
        let style = "\x1b[91m\x1b[1m";
        let ansi = alloc::format!(
            "{style}a{style}\x1b[92mb{style}<x\x1b[0m{style}> y\x1b[0m{style}\x1b[0m"
        );
        assert_eq!(json.plain, "ab<x> y");
        assert_eq!(json.ansi, ansi);
        assert_eq!(nbt.plain, json.plain);
        assert_eq!(nbt.ansi, json.ansi);
    }

    use proptest::prelude::*;

    const KEYS: &[&str] = &[
        "text",
        "translate",
        "with",
        "extra",
        "color",
        "bold",
        "fallback",
    ];
    /// Placeholders, legacy codes and hex colors are where the renderer indexes and slices
    const TEXT: &str = "[a-z0-9%$§#. ]{0,12}";

    fn arb_json_component() -> impl Strategy<Value = String> {
        TEXT.prop_map(|s| format!("\"{s}\""))
            .prop_recursive(4, 32, 4, |inner| {
                prop_oneof![
                    prop::collection::vec(inner.clone(), 0..4)
                        .prop_map(|v| format!("[{}]", v.join(","))),
                    prop::collection::vec((prop::sample::select(KEYS), inner), 0..4).prop_map(
                        |fields| {
                            let fields: Vec<String> =
                                fields.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
                            format!("{{{}}}", fields.join(","))
                        }
                    ),
                ]
            })
    }

    fn arb_nbt_component() -> impl Strategy<Value = NbtTag> {
        prop_oneof![
            TEXT.prop_map(NbtTag::String),
            any::<i8>().prop_map(NbtTag::Byte),
            any::<i32>().prop_map(NbtTag::Int),
        ]
        .prop_recursive(4, 32, 4, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..4).prop_map(NbtTag::List),
                prop::collection::vec((prop::sample::select(KEYS), inner), 0..4).prop_map(
                    |fields| {
                        NbtTag::Compound(
                            fields
                                .into_iter()
                                .map(|(k, v)| (String::from(k), v))
                                .collect(),
                        )
                    }
                ),
            ]
        })
    }

    proptest! {
        #[test]
        fn prop_text_rendering_never_panics(
            json in arb_json_component(),
            nbt in arb_nbt_component(),
            raw in any::<String>(),
        ) {
            let _ = from_json_str(&json);
            let _ = from_nbt(&nbt);
            let _ = from_json_str(&raw);
        }
    }
}

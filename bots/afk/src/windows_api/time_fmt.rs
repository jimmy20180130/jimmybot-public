use alloc::string::String;
use alloc::vec::Vec;

use crate::literals::s;

use super::strbuf::StrBuf;
use super::win32;

pub fn now_unix_secs() -> u64 {
    win32::unix_secs()
}

pub fn now_unix_millis() -> i64 {
    win32::unix_millis()
}

/// Days since 1970-01-01 to (year, month, day), from
/// http://howardhinnant.github.io/date_algorithms.html#civil_from_days
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u32, d as u32)
}

pub fn now_taipei() -> String {
    let secs = now_unix_secs() as i64 + 8 * 3600;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400) as u32;
    let (y, m, d) = civil_from_days(days);
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let mut b = StrBuf::with_cap(19);
    b.push_u32_pad(y as u32, 4)
        .push_ch('-')
        .push_u32_pad(m, 2)
        .push_ch('-')
        .push_u32_pad(d, 2)
        .push_ch(' ')
        .push_u32_pad(hh, 2)
        .push_ch(':')
        .push_u32_pad(mm, 2)
        .push_ch(':')
        .push_u32_pad(ss, 2);
    b.into_string()
}

pub fn format_uuid_dashed(b: &[u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(36);
    for (i, &byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xF) as usize] as char);
    }
    out
}

pub fn format_uuid_simple(b: &[u8; 16]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for &byte in b {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xF) as usize] as char);
    }
    out
}

pub fn parse_uuid(s: &str) -> Result<[u8; 16], String> {
    let hex: Vec<u8> = s.bytes().filter(|&b| b != b'-').collect();
    let mut out = [0u8; 16];
    if hex.len() != 32 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err(String::from(s!("玩家 UUID 格式錯誤")));
    }
    for (byte, pair) in out.iter_mut().zip(hex.chunks_exact(2)) {
        *byte = (hex_val(pair[0]) << 4) | hex_val(pair[1]);
    }
    Ok(out)
}

/// Caller has checked b is an ASCII hex digit
fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        _ => (b | 0x20) - b'a' + 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_uuid_round_trip_and_one_error() {
        let id = *b"\x00\x1f\xa0\xff\x12\x34\x56\x78\x9a\xbc\xde\xf0\x0f\xf0\xab\xcd";
        assert_eq!(parse_uuid(&format_uuid_dashed(&id)), Ok(id));
        assert_eq!(parse_uuid(&format_uuid_simple(&id).to_uppercase()), Ok(id));
        for bad in [
            "",
            "001fa0ff",
            "001fa0ff12345678 9abcdef00ff0abcd",
            "g01fa0ff123456789abcdef00ff0abcd",
        ] {
            assert_eq!(
                parse_uuid(bad).unwrap_err(),
                "玩家 UUID 格式錯誤",
                "{bad:?}"
            );
        }
    }

    #[test]
    fn test_civil_from_days_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_819), (2027, 1, 1));
    }
}

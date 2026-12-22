use crate::literals::s;

use crate::windows_api::strbuf::StrBuf;
use crate::windows_api::time_fmt;
use crate::windows_api::win32;

/// Appends 開 or 關; a helper because an `s!` string cannot outlive its statement
pub fn push_on_off(b: &mut StrBuf, on: bool) -> &mut StrBuf {
    if on {
        b.push_str(s!("開"))
    } else {
        b.push_str(s!("關"))
    }
}

#[inline(never)]
pub fn print_line(s: &str) {
    let mut b = StrBuf::with_cap(s.len() + 1);
    b.push_str(s).push_ch('\n');
    win32::write_stdout(&b.s);
}

#[inline(never)]
fn log_with(prefix: &str, suffix: &str, m: &str, stderr: bool) {
    let ts = time_fmt::now_taipei();
    let mut b = StrBuf::with_cap(ts.len() + m.len() + prefix.len() + suffix.len() + 4);
    b.push_ch('[')
        .push_str(&ts)
        .push_str(prefix)
        .push_str(m)
        .push_str(suffix);
    if stderr {
        win32::write_stderr(&b.s);
    } else {
        win32::write_stdout(&b.s);
    }
}

#[inline(never)]
pub fn info(msg: &str) {
    log_with("] \x1b[36m[INFO]\x1b[0m ", "\n", msg, false);
}

#[inline(never)]
pub fn warn(msg: &str) {
    log_with("] \x1b[33m[WARN]\x1b[0m \x1b[33m", "\x1b[0m\n", msg, false);
}

#[inline(never)]
pub fn error(msg: &str) {
    log_with("] \x1b[31m[ERROR]\x1b[0m \x1b[31m", "\x1b[0m\n", msg, true);
}

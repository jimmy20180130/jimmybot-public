use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::ptr;

use crate::literals::s;

use super::strbuf::{parse_u64, StrBuf};
use super::win32::to_wide;

type HInternet = *mut c_void;

const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;
const MAX_HTTP_BODY: usize = 4 * 1024 * 1024;

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        user_agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        proxy_bypass: *const u16,
        flags: u32,
    ) -> HInternet;
    fn WinHttpSetTimeouts(h: HInternet, r: i32, c: i32, s: i32, rv: i32) -> i32;
    fn WinHttpConnect(s: HInternet, host: *const u16, port: u16, res: u32) -> HInternet;
    fn WinHttpOpenRequest(
        c: HInternet,
        verb: *const u16,
        path: *const u16,
        ver: *const u16,
        ref_: *const u16,
        acc: *const *const u16,
        flags: u32,
    ) -> HInternet;
    fn WinHttpAddRequestHeaders(r: HInternet, h: *const u16, len: u32, mods: u32) -> i32;
    fn WinHttpSendRequest(
        r: HInternet,
        h: *const u16,
        hl: u32,
        opt: *const c_void,
        ol: u32,
        tl: u32,
        ctx: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(r: HInternet, res: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        r: HInternet,
        lvl: u32,
        name: *const u16,
        buf: *mut c_void,
        len: *mut u32,
        idx: *mut u32,
    ) -> i32;
    fn WinHttpReadData(r: HInternet, buf: *mut c_void, len: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: HInternet) -> i32;
}

struct HandleGuard(HInternet);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

pub struct HttpResponse {
    pub status: u32,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// HTTPS only: every endpoint afk calls carries a login token, so plain http is refused rather than sent in the clear
fn parse_https_url(url: &str) -> Result<(&str, u16, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| String::from(s!("只支援 https 網址")))?;

    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) => {
            let pn = parse_u64(p)
                .filter(|pn| (1..=65535).contains(pn))
                .ok_or_else(|| String::from(s!("網址的連接埠錯誤")))?;
            (h, pn as u16)
        }
        None => (host_port, 443),
    };
    if host.is_empty() {
        return Err(String::from(s!("網址缺少主機名稱")));
    }
    Ok((host, port, path))
}

pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<HttpResponse, String> {
    let (host, port, path) = parse_https_url(url)?;

    let ua = to_wide(s!("mcf-afk/0.3"));
    let session = unsafe {
        let h = WinHttpOpen(
            ua.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        );
        if h.is_null() {
            WinHttpOpen(
                ua.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        } else {
            h
        }
    };
    if session.is_null() {
        return Err(String::from(s!("無法啟動 HTTP 連線")));
    }
    let _sg = HandleGuard(session);
    unsafe { WinHttpSetTimeouts(session, 15_000, 15_000, 15_000, 30_000) };

    let host_w = to_wide(host);
    let conn = unsafe { WinHttpConnect(session, host_w.as_ptr(), port, 0) };
    if conn.is_null() {
        return Err(String::from(s!("HTTP 連線失敗: 無法連到主機")));
    }
    let _cg = HandleGuard(conn);

    let verb_w = to_wide(method);
    let path_w = to_wide(path);
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        )
    };
    if req.is_null() {
        return Err(String::from(s!("HTTP 連線失敗: 無法建立請求")));
    }
    let _rg = HandleGuard(req);

    for (k, v) in headers {
        let mut hb = StrBuf::new();
        hb.push_str(k).push_str(": ").push_str(v).push_str("\r\n");
        let hw = to_wide(&hb.s);
        unsafe {
            WinHttpAddRequestHeaders(
                req,
                hw.as_ptr(),
                (hw.len() - 1) as u32,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }
    }

    let (bptr, blen) = match body {
        Some(b) => (b.as_ptr() as *const c_void, b.len() as u32),
        None => (ptr::null(), 0),
    };
    if unsafe { WinHttpSendRequest(req, ptr::null(), 0, bptr, blen, blen, 0) } == 0 {
        return Err(String::from(s!("HTTP 連線失敗: 無法送出請求")));
    }
    if unsafe { WinHttpReceiveResponse(req, ptr::null_mut()) } == 0 {
        return Err(String::from(s!("HTTP 連線失敗: 沒有收到回應")));
    }

    let mut status: u32 = 0;
    let mut slen: u32 = 4;
    let mut idx: u32 = 0;
    unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32) as *mut c_void,
            &mut slen,
            &mut idx,
        );
    }

    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        if unsafe {
            WinHttpReadData(
                req,
                chunk.as_mut_ptr() as *mut c_void,
                chunk.len() as u32,
                &mut read,
            )
        } == 0
        {
            return Err(String::from(s!("HTTP 連線失敗: 回應讀取中斷")));
        }
        if read == 0 {
            break;
        }
        if read as usize > MAX_HTTP_BODY.saturating_sub(out.len()) {
            return Err(String::from(s!("HTTP 回應過大")));
        }
        out.extend_from_slice(&chunk[..read as usize]);
    }
    Ok(HttpResponse { status, body: out })
}

pub fn url_encode_form(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut out = String::new();
    for (i, (k, v)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push('&');
        }
        percent_encode(k, &mut out);
        out.push('=');
        percent_encode(v, &mut out);
    }
    out.into_bytes()
}

fn percent_encode(s: &str, out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xF) as usize] as char);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_parse_https_url_rejects_bad_urls() {
        assert_eq!(
            parse_https_url("https://example.com:8443/path").unwrap(),
            ("example.com", 8443, "/path")
        );
        assert_eq!(
            parse_https_url("https://example.com").unwrap(),
            ("example.com", 443, "/")
        );
        assert!(parse_https_url("https://example.com:0/path").is_err());
        assert!(parse_https_url("https://example.com:70000/path").is_err());
        assert!(parse_https_url("https:///path").is_err());
        assert!(parse_https_url("http://example.com/path").is_err());
    }

    fn percent_decode(s: &str) -> String {
        let mut out = Vec::new();
        let mut rest = s.as_bytes();
        while let Some((&b, tail)) = rest.split_first() {
            if b == b'%' {
                out.push(
                    u8::from_str_radix(core::str::from_utf8(&tail[..2]).unwrap(), 16).unwrap(),
                );
                rest = &tail[2..];
            } else {
                out.push(b);
                rest = tail;
            }
        }
        String::from_utf8(out).unwrap()
    }

    proptest! {
        #[test]
        fn prop_form_body_decodes_to_the_same_pairs(pairs in prop::collection::vec((any::<String>(), any::<String>()), 0..4)) {
            let refs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let body = String::from_utf8(url_encode_form(&refs)).unwrap();
            let decoded: Vec<(String, String)> = body
                .split('&')
                .filter(|_| !body.is_empty())
                .map(|kv| kv.split_once('=').unwrap())
                .map(|(k, v)| (percent_decode(k), percent_decode(v)))
                .collect();
            prop_assert_eq!(decoded, pairs);
        }
    }
}

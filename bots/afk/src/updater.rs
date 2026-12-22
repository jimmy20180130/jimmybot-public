//! Self-update from the GitHub releases: find the newest afk release, check the download against SHA256SUMS, swap the
//! exe and start it. Any failure leaves the running version in place.
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::ptr;

use crate::logger;
use crate::windows_api::crypto_win::random_u8;
use crate::windows_api::json::{parse_json, Json};
use crate::windows_api::strbuf::parse_u64;
use crate::windows_api::win32::{self, to_wide, WaitKeyResult};
use crate::windows_api::winhttp::request;

// bet and afk share the repo, so "latest" may be the other bot: only the tag prefix tells them apart
const RELEASES_URL: &str =
    "https://api.github.com/repos/jimmy20180130/jimmybot-public/releases?per_page=100";
const DOWNLOAD_PREFIX: &str = "https://github.com/jimmy20180130/jimmybot-public/releases/download/";
const TAG_PREFIX: &str = "afk-v";
const EXE: &str = "mcf-afk.exe";
const SUMS: &str = "SHA256SUMS";
const ATTEMPTS: u32 = 3;
const BACKOFF_MS: u32 = 500;
const ASK_MS: u64 = 10_000;
/// A new version that ends with an error this soon does not work on this computer
const TRIAL_MS: u32 = 5_000;

const BCRYPT_SHA256_ALG_HANDLE: usize = 0x41;
const WAIT_OBJECT_0: u32 = 0;
const INFINITE: u32 = u32::MAX;
const MAX_PATH_UNITS: usize = 32_768;
/// Bytes of the Win64 STARTUPINFOW, all zero apart from its first field, which holds this size
const STARTUP_INFO_SIZE: usize = 104;

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptHash(
        algorithm: usize,
        secret: *const u8,
        secret_len: u32,
        input: *const u8,
        input_len: u32,
        output: *mut u8,
        output_len: u32,
    ) -> i32;
}

#[repr(C)]
struct ProcessInformation {
    process: *mut c_void,
    thread: *mut c_void,
    process_id: u32,
    thread_id: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleFileNameW(module: *const c_void, buf: *mut u16, len: u32) -> u32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetCommandLineW() -> *const u16;
    fn CreateProcessW(
        app: *const u16,
        command_line: *mut u16,
        process_sec: *const c_void,
        thread_sec: *const c_void,
        inherit_handles: i32,
        flags: u32,
        env: *const c_void,
        dir: *const u16,
        startup: *const u64,
        info: *mut ProcessInformation,
    ) -> i32;
    fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    fn GetExitCodeProcess(h: *mut c_void, code: *mut u32) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
}

/// Major, minor, patch, then the release candidate number: a finished version is above all its candidates
type Version = (u64, u64, u64, u64);
const FINISHED: u64 = u64::MAX;

fn parse_version(text: &str) -> Option<Version> {
    let (numbers, candidate) = match text.split_once("-rc.") {
        Some((numbers, n)) => (numbers, parse_u64(n)?),
        None => (text, FINISHED),
    };
    let mut parts = numbers.split('.').map(parse_u64);
    let version = (parts.next()??, parts.next()??, parts.next()??, candidate);
    parts.next().is_none().then_some(version)
}

struct Release<'a> {
    version: Version,
    tag: &'a str,
    assets: &'a [Json],
}

/// The newest afk release above `current`; candidates are only offered to someone who already runs one
fn pick_release(releases: &Json, current: Version) -> Option<Release<'_>> {
    releases
        .as_arr()?
        .iter()
        .filter_map(|r| {
            let tag = r.get("tag_name")?.as_str()?;
            Some(Release {
                version: parse_version(tag.strip_prefix(TAG_PREFIX)?)?,
                tag,
                assets: r.get("assets")?.as_arr()?,
            })
        })
        .filter(|r| r.version > current && (r.version.3 == FINISHED || current.3 != FINISHED))
        .max_by_key(|r| r.version)
}

fn asset_url<'a>(release: &Release<'a>, name: &str) -> Result<&'a str, String> {
    release
        .assets
        .iter()
        .find(|a| a.get("name").and_then(Json::as_str) == Some(name))
        .and_then(|a| a.get("browser_download_url")?.as_str())
        .filter(|url| url.starts_with(DOWNLOAD_PREFIX))
        .ok_or_else(|| [release.tag, " 沒有 ", name].concat())
}

/// Retries connection errors and 5xx, waiting twice as long each time plus jitter; asking again changes no other status
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let mut attempt = 0;
    loop {
        attempt += 1;
        let (error, can_retry) = match request("GET", url, &[], None) {
            Ok(r) if r.status == 200 => return Ok(r.body),
            Ok(r) => (String::from("GitHub 沒有給檔案"), r.status >= 500),
            Err(e) => (e, true),
        };
        if !can_retry || attempt == ATTEMPTS {
            return Err(error);
        }
        let wait = BACKOFF_MS << (attempt - 1);
        win32::sleep_ms(wait + wait * u32::from(random_u8()) / 256);
    }
}

fn sha256_hex(data: &[u8]) -> Result<String, String> {
    let mut hash = [0u8; 32];
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            ptr::null(),
            0,
            data.as_ptr(),
            data.len() as u32,
            hash.as_mut_ptr(),
            hash.len() as u32,
        )
    };
    if status < 0 {
        return Err(String::from("無法計算 SHA-256"));
    }
    let digit = |n: u8| char::from(b"0123456789abcdef"[usize::from(n)]);
    Ok(hash
        .iter()
        .flat_map(|b| [digit(b >> 4), digit(b & 15)])
        .collect())
}

/// Fails unless `sums` lists `data` as the exe
fn check_sum(sums: &str, data: &[u8]) -> Result<(), String> {
    let actual = sha256_hex(data)?;
    let listed = sums
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(_, file)| file.trim_start_matches([' ', '*']) == EXE);
    match listed {
        Some((sum, _)) if sum == actual => Ok(()),
        _ => Err(String::from(
            "下載的檔案和 SHA256SUMS 不符，可能被改過，沒有更新",
        )),
    }
}

fn rename(from: &str, to: &str) -> Result<(), String> {
    if unsafe { MoveFileExW(to_wide(from).as_ptr(), to_wide(to).as_ptr(), 0) } == 0 {
        return Err(["無法把 ", from, " 改名成 ", to].concat());
    }
    Ok(())
}

fn delete(path: &str) {
    unsafe { DeleteFileW(to_wide(path).as_ptr()) };
}

/// Puts `data` at `exe` and calls `start`; when the swap or `start` fails, the old file is back at `exe`.
/// Windows lets a running exe be renamed, but not overwritten.
fn swap_exe<T>(
    exe: &str,
    data: &[u8],
    start: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let new = [exe, ".new"].concat();
    let old = [exe, ".old"].concat();
    let swapped = win32::write_file_bytes(&new, data).and_then(|()| {
        delete(&old);
        rename(exe, &old)?;
        rename(&new, exe).and_then(|()| start()).inspect_err(|_| {
            delete(exe);
            if let Err(e) = rename(&old, exe) {
                logger::error(&e);
            }
        })
    });
    if swapped.is_err() {
        delete(&new);
    }
    swapped
}

fn exe_path() -> Result<String, String> {
    let mut buf = alloc::vec![0u16; MAX_PATH_UNITS];
    let len = unsafe { GetModuleFileNameW(ptr::null(), buf.as_mut_ptr(), buf.len() as u32) };
    if len == 0 || len as usize >= buf.len() {
        return Err(String::from("找不到程式自己的位置"));
    }
    String::from_utf16(&buf[..len as usize]).map_err(|_| String::from("程式的路徑有無法處理的字元"))
}

/// Runs `exe` in this window with the same arguments and returns its process handle once it has survived the trial
fn start_exe(exe: &str) -> Result<*mut c_void, String> {
    let mut startup = [0u64; STARTUP_INFO_SIZE / 8];
    startup[0] = STARTUP_INFO_SIZE as u64;
    let mut info = ProcessInformation {
        process: ptr::null_mut(),
        thread: ptr::null_mut(),
        process_id: 0,
        thread_id: 0,
    };
    // CreateProcessW may write to the command line, so it gets a copy
    let mut command_line = unsafe {
        let raw = GetCommandLineW();
        let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
        core::slice::from_raw_parts(raw, len + 1).to_vec()
    };
    let started = unsafe {
        CreateProcessW(
            to_wide(exe).as_ptr(),
            command_line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            1,
            0,
            ptr::null(),
            ptr::null(),
            startup.as_ptr(),
            &mut info,
        )
    };
    if started == 0 {
        return Err(String::from("新版本無法啟動"));
    }
    unsafe { CloseHandle(info.thread) };
    if unsafe { WaitForSingleObject(info.process, TRIAL_MS) } == WAIT_OBJECT_0
        && exit_code(info.process) != 0
    {
        unsafe { CloseHandle(info.process) };
        return Err(String::from("新版本啟動後立即結束"));
    }
    Ok(info.process)
}

/// Waits for the process to end
fn exit_code(process: *mut c_void) -> u32 {
    let mut code = 1;
    unsafe {
        WaitForSingleObject(process, INFINITE);
        GetExitCodeProcess(process, &mut code);
    }
    code
}

fn update(exe: &str) -> Result<(), String> {
    let current = parse_version(env!("CARGO_PKG_VERSION")).ok_or("版本號格式錯誤")?;
    let releases = parse_json(&String::from_utf8_lossy(&fetch(RELEASES_URL)?))?;
    let Some(release) = pick_release(&releases, current) else {
        return Ok(());
    };
    logger::info(
        &[
            "發現新版本 ",
            release.tag,
            "，10 秒內按任意鍵更新，不按就先用目前的版本...",
        ]
        .concat(),
    );
    if win32::wait_any_key_ms(ASK_MS) != WaitKeyResult::Pressed {
        return Ok(());
    }
    logger::info("正在下載更新...");
    let sums = fetch(asset_url(&release, SUMS)?)?;
    let data = fetch(asset_url(&release, EXE)?)?;
    check_sum(&String::from_utf8_lossy(&sums), &data)?;
    logger::info("下載完成，正在啟動新版本...");
    let process = swap_exe(exe, &data, || start_exe(exe))?;
    // Ending now would hand the window back to cmd, which would then fight the new version for the keyboard
    unsafe { win32::ExitProcess(exit_code(process)) }
}

/// Asks whether to install a newer release; returns when there is none, the user declines or the update fails
pub fn update_if_newer() {
    let result = exe_path().and_then(|exe| {
        delete(&[&exe, ".old"].concat());
        update(&exe)
    });
    if let Err(e) = result {
        logger::warn(&["更新失敗，先用目前的版本: ", &e].concat());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const HELLO_SUM: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn release(tag: &str) -> Json {
        let asset = |name: &str, url: String| {
            Json::obj(vec![
                ("name", Json::Str(name.into())),
                ("browser_download_url", Json::Str(url)),
            ])
        };
        Json::obj(vec![
            ("tag_name", Json::Str(tag.into())),
            (
                "assets",
                Json::Arr(vec![
                    asset(EXE, [DOWNLOAD_PREFIX, tag, "/", EXE].concat()),
                    asset(SUMS, "https://example.com/SHA256SUMS".into()),
                ]),
            ),
        ])
    }

    fn tag_of(version: Version) -> String {
        let (a, b, c, rc) = version;
        match rc {
            FINISHED => format!("afk-v{a}.{b}.{c}"),
            _ => format!("afk-v{a}.{b}.{c}-rc.{rc}"),
        }
    }

    fn any_version() -> impl Strategy<Value = Version> {
        (
            0..3u64,
            0..12u64,
            0..12u64,
            prop_oneof![Just(FINISHED), 0..12u64],
        )
    }

    proptest! {
        #[test]
        fn prop_picks_the_newest_afk_release_the_user_may_get(versions in prop::collection::vec(any_version(), 0..8), current in any_version()) {
            let mut all: Vec<Json> = versions.iter().map(|&v| release(&tag_of(v))).collect();
            all.extend(["bet-v99.0.0", "v.99.0.0", "afk-v99.0", "afk-v99.0.0.1", "afk-vx.y.z"].map(release));
            let wanted = versions.iter().copied()
                .filter(|v| *v > current && (v.3 == FINISHED || current.3 != FINISHED)).max();
            prop_assert_eq!(pick_release(&Json::Arr(all), current).map(|r| r.version), wanted);
        }

        #[test]
        fn prop_a_changed_download_is_refused(mut data in prop::collection::vec(any::<u8>(), 1..200), at in any::<prop::sample::Index>(), flip in 1..=255u8) {
            let sums = format!("{}  other.exe\n{}  {EXE}\n", "0".repeat(64), sha256_hex(&data).unwrap());
            prop_assert!(check_sum(&sums, &data).is_ok());
            let i = at.index(data.len());
            data[i] ^= flip;
            prop_assert!(check_sum(&sums, &data).is_err());
        }
    }

    #[test]
    fn test_sha256_and_a_missing_sum() {
        assert_eq!(sha256_hex(b"hello").unwrap(), HELLO_SUM);
        assert!(check_sum(&format!("{HELLO_SUM}  other.exe\n"), b"hello").is_err());
        assert!(check_sum(&format!("{HELLO_SUM} *{EXE}\r\n"), b"hello").is_ok());
    }

    #[test]
    fn test_only_this_repos_downloads_are_used() {
        let releases = Json::Arr(vec![release("afk-v9.0.0")]);
        let found = pick_release(&releases, (3, 0, 0, FINISHED)).unwrap();
        assert!(asset_url(&found, EXE).is_ok());
        assert!(asset_url(&found, SUMS).is_err());
        assert!(asset_url(&found, "missing").is_err());
    }

    #[test]
    fn test_a_failed_start_puts_the_old_exe_back() {
        let exe = [&win32::temp_dir(), "mcf-afk-swap-test.exe"].concat();
        let read = |suffix: &str| win32::read_file_to_string(&[&exe, suffix].concat()).ok();
        win32::write_file_bytes(&exe, b"old").unwrap();

        let failed: Result<(), String> = swap_exe(&exe, b"new", || {
            assert_eq!(read("").as_deref(), Some("new"));
            Err("broken".into())
        });
        assert_eq!(failed, Err("broken".into()));
        assert_eq!(
            (read("").as_deref(), read(".new"), read(".old")),
            (Some("old"), None, None)
        );

        assert_eq!(swap_exe(&exe, b"new", || Ok(7)), Ok(7));
        assert_eq!(
            (read("").as_deref(), read(".old").as_deref()),
            (Some("new"), Some("old"))
        );
        for suffix in ["", ".old"] {
            win32::delete_file(&[&exe, suffix].concat());
        }
    }
}

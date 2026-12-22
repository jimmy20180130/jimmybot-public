use alloc::string::String;
use alloc::vec::Vec;

use crate::literals::s;

use crate::config::{split_host_port, BotConfig, Config};
use crate::logger;
use crate::protocol::version::ProtocolVersion;
use crate::windows_api::strbuf::{parse_u64, StrBuf};
use crate::windows_api::win32::{self, WaitKeyResult};

fn prompt_line(prompt: &str) -> String {
    win32::write_stdout(prompt);
    let mut s = String::new();
    let _ = win32::read_stdin_line(&mut s);
    String::from(s.trim())
}

fn show(label: &str, value: &str) {
    let mut l = StrBuf::new();
    l.push_str(label).push_str(value);
    logger::print_line(&l.s);
}

fn ask_value(label: &str, cur: &str) -> String {
    let unset = s!("(未設定)");
    let mut p = StrBuf::new();
    p.push_str(label)
        .push_str(s!(" [目前: "))
        .push_str(if cur.is_empty() { unset } else { cur })
        .push_str(s!("] (Enter 保留，-清除): "));
    let ans = prompt_line(&p.s);
    if ans.is_empty() {
        String::from(cur)
    } else if ans == "-" {
        String::new()
    } else {
        ans
    }
}

fn join_csv(list: &[String]) -> String {
    let mut b = StrBuf::new();
    for (i, s) in list.iter().enumerate() {
        if i > 0 {
            b.push_str(", ");
        }
        b.push_str(s);
    }
    b.into_string()
}

fn split_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in raw.split(|c: char| c == ',' || c.is_whitespace()) {
        let t = part.trim();
        if !t.is_empty() {
            out.push(String::from(t));
        }
    }
    out
}

fn on_off(v: bool) -> &'static str {
    if v {
        "開"
    } else {
        "關"
    }
}

/// Returns `Ok(Some(cfg))` to start, or `Ok(None)` if user pressed Ctrl+C to exit.
#[inline(never)]
pub fn run_setup(config_path: &str) -> Result<Option<Config>, String> {
    let existing = if win32::path_exists(config_path) {
        match Config::load(config_path) {
            Ok(c) => Some(c),
            Err(e) => {
                logger::warn(&e);
                None
            }
        }
    } else {
        None
    };

    let Some(cfg) = existing else {
        logger::warn(s!("未偵測到有效設定檔，進入設定選單"));
        let c = run_wizard(Config::default(), config_path)?;
        return Ok(Some(c));
    };

    logger::info(s!("5 秒內按任意鍵進入設定選單..."));
    match win32::wait_any_key_ms(5000) {
        WaitKeyResult::CtrlC => Ok(None),
        WaitKeyResult::Pressed => {
            let c = run_wizard(cfg, config_path)?;
            Ok(Some(c))
        }
        WaitKeyResult::Timeout | WaitKeyResult::NotTty => Ok(Some(cfg)),
    }
}

#[inline(never)]
fn run_wizard(mut cfg: Config, config_path: &str) -> Result<Config, String> {
    loop {
        let unset = s!("(未設定)");
        logger::print_line(s!("\n=== 廢土掛機機器人 設定 ==="));

        let wl = join_csv(&cfg.minecraft.whitelist);
        show(
            s!("1. 白名單 (whitelist): "),
            if wl.is_empty() { unset } else { &wl },
        );
        show(
            s!("2. 雜訊過濾 (filter_noise): "),
            on_off(cfg.minecraft.filter_noise),
        );
        show(
            s!("3. 返回分流指令 (server): "),
            cfg.server.as_deref().unwrap_or(unset),
        );
        show(
            s!("4. 返回地標指令 (warp): "),
            cfg.warp.as_deref().unwrap_or(unset),
        );

        let mut l5 = StrBuf::new();
        l5.push_str(s!("5. Minecraft 機器人 (共 "))
            .push_u64(cfg.bots.len() as u64)
            .push_str(s!(" 隻)"));
        logger::print_line(&l5.s);
        logger::print_line(s!("0. 儲存並啟動"));

        match prompt_line(s!("請選擇: ")).as_str() {
            "1" => {
                let raw = ask_value(s!("白名單玩家 ID (空白或逗號分隔)"), &wl);
                cfg.minecraft.whitelist = split_list(&raw);
            }
            "2" => {
                cfg.minecraft.filter_noise = !cfg.minecraft.filter_noise;
            }
            "3" => {
                let v = ask_value(
                    s!("返回分流指令 (例 /server server97)"),
                    cfg.server.as_deref().unwrap_or(""),
                );
                cfg.server = if v.is_empty() { None } else { Some(v) };
            }
            "4" => {
                let v = ask_value(
                    s!("返回地標指令 (例 /homes afk)"),
                    cfg.warp.as_deref().unwrap_or(""),
                );
                cfg.warp = if v.is_empty() { None } else { Some(v) };
            }
            "5" => bots_menu(&mut cfg),
            "0" => {
                if let Err(e) = cfg.validate() {
                    logger::warn(&e);
                    continue;
                }
                cfg.save(config_path)?;
                let mut m = StrBuf::new();
                m.push_str(s!("設定已儲存至 ")).push_str(config_path);
                logger::info(&m.s);
                return Ok(cfg);
            }
            _ => {}
        }
    }
}

#[inline(never)]
fn bots_menu(cfg: &mut Config) {
    loop {
        let unnamed = s!("(未命名)");
        logger::print_line(s!("\n--- Minecraft 機器人列表 ---"));
        for (i, b) in cfg.bots.iter().enumerate() {
            let mut l = StrBuf::new();
            l.push_u64((i + 1) as u64)
                .push_str(". ")
                .push_str(if b.username.is_empty() {
                    unnamed
                } else {
                    &b.username
                })
                .push_str(" (")
                .push_str(&b.host)
                .push_str(") [MC ")
                .push_str(&b.version)
                .push_ch(']');
            logger::print_line(&l.s);
        }
        logger::print_line(s!("a. 新增機器人"));
        logger::print_line(s!("0. 返回"));

        let ch = prompt_line(s!("請選擇: "));
        if ch == "0" {
            break;
        }
        if ch.eq_ignore_ascii_case("a") {
            let mut nb = BotConfig::default();
            nb.host = String::from(s!("mcfallout.net"));
            nb.version = String::from("26.3");
            cfg.bots.push(nb);
            let idx = cfg.bots.len() - 1;
            edit_bot_menu(cfg, idx);
        } else if let Some(n) = parse_u64(&ch) {
            let n = n as usize;
            if n >= 1 && n <= cfg.bots.len() {
                edit_bot_menu(cfg, n - 1);
            }
        }
    }
}

#[inline(never)]
fn show_bot(idx: usize, b: &BotConfig) {
    let mut hdr = StrBuf::new();
    hdr.push_str(s!("\n--- 編輯機器人 #"))
        .push_u64((idx + 1) as u64)
        .push_str(" ---");
    logger::print_line(&hdr.s);

    show(s!("1. 帳號代號 (username): "), &b.username);
    let mut host = StrBuf::new();
    host.push_str(&b.host);
    if b.port != 25565 {
        host.push_ch(':').push_u64(b.port as u64);
    }
    show(s!("2. 伺服器 (host): "), &host.s);
    show(s!("3. Minecraft 版本 (1.20~26.3): "), &b.version);
    show(
        s!("4. 物理引擎 (physics_enabled): "),
        on_off(b.physics_enabled),
    );
    show(s!("5. 自動吃食物 (auto_eat): "), on_off(b.auto_eat));
    show(
        s!("6. TPA 自動處理 (tpa_auto_handle): "),
        on_off(b.tpa_auto_handle),
    );
    let global = s!("跟隨全域");
    let filter = match b.filter_noise {
        None => global,
        Some(v) => on_off(v),
    };
    show(s!("7. 雜訊過濾 (filter_noise): "), filter);
    show(
        s!("8. 被傳送自動返回 (summon_auto_return): "),
        on_off(b.summon_auto_return),
    );

    logger::print_line(s!("d. 刪除此機器人"));
    logger::print_line(s!("0. 返回"));
}

#[inline(never)]
fn edit_bot_menu(cfg: &mut Config, idx: usize) {
    while idx < cfg.bots.len() {
        show_bot(idx, &cfg.bots[idx]);
        let b = &mut cfg.bots[idx];
        match prompt_line(s!("請選擇: ")).as_str() {
            "0" => break,
            "1" => {
                let v = ask_value(s!("帳號代號 (用於區分 Microsoft 快取)"), &b.username);
                if !v.is_empty() {
                    b.username = v;
                }
            }
            "2" => {
                let v = ask_value(s!("伺服器位址 (例 mcfallout.net 或 domain:port)"), &b.host);
                if !v.is_empty() {
                    (b.host, b.port) = match split_host_port(&v) {
                        Some((h, p)) => (String::from(h), p),
                        None => (v, 25565),
                    };
                }
            }
            "3" => {
                let v = ask_value(s!("Minecraft 版本 (如 1.20.1 / 1.21.4 / 26.3)"), &b.version);
                if ProtocolVersion::parse(&v).is_ok() {
                    b.version = v;
                } else {
                    logger::warn(s!("不支援的版本，僅支援 1.20 ~ 26.3"));
                }
            }
            "4" => b.physics_enabled = !b.physics_enabled,
            "5" => b.auto_eat = !b.auto_eat,
            "6" => b.tpa_auto_handle = !b.tpa_auto_handle,
            "7" => {
                b.filter_noise = match b.filter_noise {
                    None => Some(true),
                    Some(true) => Some(false),
                    Some(false) => None,
                };
            }
            "8" => b.summon_auto_return = !b.summon_auto_return,
            "d" | "D"
                if prompt_line(s!("確定要刪除此機器人? (y/N): ")).eq_ignore_ascii_case("y") =>
            {
                cfg.bots.remove(idx);
                break;
            }
            _ => {}
        }
    }
}

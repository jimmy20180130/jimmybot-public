#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), no_main)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod auth;
mod autoeat;
mod bot;
mod config;
mod literals;
mod logger;
mod mcf;
mod physics;
mod protocol;
mod setup;
mod updater;
mod windows_api;
mod world;
mod world_data;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use literals::s;

use bot::{spawn_bot, BotCommand, BotHandle};
use config::Config;
use protocol::version::ProtocolVersion;
use windows_api::strbuf::{parse_u64, StrBuf};
use windows_api::win32;

#[cfg(not(test))]
#[panic_handler]
fn panic_handler(_: &core::panic::PanicInfo) -> ! {
    unsafe { win32::ExitProcess(1) }
}

#[cfg(not(test))]
#[no_mangle]
pub extern "system" fn mainCRTStartup() -> ! {
    win32::init_console();
    let code = match run() {
        Ok(()) => 0,
        Err(e) => {
            logger::error(&e);
            1
        }
    };
    unsafe { win32::ExitProcess(code) }
}

#[cfg(test)]
fn main() {}

/// Gives each bot thread time to log that it stopped before the process exits
const SHUTDOWN_GRACE_MS: u32 = 300;

fn run() -> Result<(), String> {
    let args = win32::get_args();
    let user_args: &[String] = if args.len() > 1 { &args[1..] } else { &[] };

    if user_args.iter().any(|a| a == s!("-h") || a == s!("--help")) {
        logger::print_line(
            &StrBuf::new()
                .push_str(s!("mcf-afk v"))
                .push_str(env!("CARGO_PKG_VERSION"))
                .push_str(s!(" — 廢土掛機機器人 (MC 1.20 ~ 26.3)"))
                .s,
        );
        logger::print_line(s!("用法: mcf-afk [config.toml] [--check-config]"));
        return Ok(());
    }

    let default_path = String::from(s!("config.toml"));
    let config_path = user_args
        .iter()
        .find(|a| !a.starts_with('-'))
        .unwrap_or(&default_path);

    let check_only = user_args.iter().any(|a| a == s!("--check-config"));
    if !check_only {
        logger::info(
            &StrBuf::new()
                .push_str(s!("正在開始執行由 Jimmy 開發的 [廢土掛機機器人 v"))
                .push_str(env!("CARGO_PKG_VERSION"))
                .push_ch(']')
                .s,
        );
    }
    let cfg = if check_only {
        Arc::new(Config::load(config_path)?)
    } else {
        match setup::run_setup(config_path)? {
            Some(c) => Arc::new(c),
            None => return Ok(()),
        }
    };
    if !check_only {
        updater::update_if_newer();
    }

    let db = world_data::world_data();

    if check_only {
        let mut b = StrBuf::new();
        b.push_str(s!("設定驗證通過: 共 "))
            .push_u64(cfg.bots.len() as u64)
            .push_str(s!(" 隻 Bot，支援 Minecraft 1.20 ~ 26.3 ("))
            .push_u64(db.versions.len() as u64)
            .push_str(s!(" 個協定版本，"))
            .push_u64(db.shapes.len() as u64)
            .push_str(s!(" 個碰撞形狀)"));
        logger::print_line(&b.s);
        for (i, bot) in cfg.bots.iter().enumerate() {
            let v = ProtocolVersion::parse(&bot.version)?;
            let mut l = StrBuf::new();
            l.push_str("  #")
                .push_u64((i + 1) as u64)
                .push_str(": ")
                .push_str(&bot.username)
                .push_str(" -> ")
                .push_str(&bot.host)
                .push_ch(':')
                .push_u64(bot.port as u64)
                .push_str(" | MC ")
                .push_str(v.canonical_name)
                .push_str(" (proto ")
                .push_i64(v.protocol as i64)
                .push_str(s!(") | 物理: "))
                .push_bool(bot.physics_enabled)
                .push_str(s!(" 自動吃: "))
                .push_bool(bot.auto_eat)
                .push_str(" TPA: ")
                .push_bool(bot.tpa_auto_handle)
                .push_str(s!(" 雜訊過濾: "))
                .push_bool(cfg.effective_filter_noise(bot));
            logger::print_line(&l.s);
        }
        return Ok(());
    }

    logger::info(s!("輸入 help 查看指令，格式: <編號>: <訊息或指令>"));

    let mut handles: Vec<BotHandle> = Vec::with_capacity(cfg.bots.len());
    for (idx, bot_cfg) in cfg.bots.iter().cloned().enumerate() {
        handles.push(spawn_bot(idx, cfg.clone(), bot_cfg));
    }

    let mut raw_line = String::new();
    while win32::read_stdin_line(&mut raw_line) {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if line.eq_ignore_ascii_case(s!("quit")) || line.eq_ignore_ascii_case(s!("exit")) {
            logger::info(s!("正在關閉所有機器人..."));
            for h in &handles {
                h.tx.send(BotCommand::Shutdown);
            }
            win32::sleep_ms(SHUTDOWN_GRACE_MS);
            break;
        }

        if line.eq_ignore_ascii_case(s!("help")) {
            logger::print_line(s!("指令: list | <編號>: <訊息/指令> | <編號>: status | physics on/off | autoeat on/off | noise on/off | reconnect | quit"));
            continue;
        }

        if line.eq_ignore_ascii_case(s!("list")) {
            for h in &handles {
                log_list_line(h);
            }
            continue;
        }

        let Some((idx_s, msg_raw)) = line.split_once(':') else {
            logger::info(s!("用法: <編號>: <訊息或指令>  例: 1: /homes afk"));
            continue;
        };
        let Some(idx_u) = parse_u64(idx_s) else {
            continue;
        };
        let idx = idx_u as usize;
        let msg = msg_raw.trim();
        if idx == 0 || idx > handles.len() {
            logger::warn(s!("無效的機器人編號"));
            continue;
        }

        let h = &handles[idx - 1];
        if let Some(cmd) = console_command(msg) {
            h.tx.send(cmd);
        } else {
            h.tx.send(BotCommand::Say(String::from(msg)));
            let mut b = StrBuf::new();
            b.push_str(s!("已排程送出給 Bot "))
                .push_u64(idx_u)
                .push_str(": ")
                .push_str(msg);
            logger::info(&b.s);
        }
    }

    Ok(())
}

/// The per-bot console command `msg` names, or None when it is chat to send; an if chain because `s!` cannot be
/// a match pattern
fn console_command(msg: &str) -> Option<BotCommand> {
    let is = |word: &str| msg.eq_ignore_ascii_case(word);
    Some(if is(s!("status")) {
        BotCommand::PrintStatus
    } else if is(s!("physics on")) {
        BotCommand::SetPhysics(true)
    } else if is(s!("physics off")) {
        BotCommand::SetPhysics(false)
    } else if is(s!("autoeat on")) {
        BotCommand::SetAutoEat(true)
    } else if is(s!("autoeat off")) {
        BotCommand::SetAutoEat(false)
    } else if is(s!("noise on")) {
        BotCommand::SetNoiseFilter(true)
    } else if is(s!("noise off")) {
        BotCommand::SetNoiseFilter(false)
    } else if is(s!("reconnect")) {
        BotCommand::Reconnect
    } else {
        return None;
    })
}

/// One bot's line in the console's `list` output
fn log_list_line(h: &BotHandle) {
    let s = h.snapshot.lock().clone();
    let mut b = StrBuf::new();
    b.push_str(&h.label);
    if s.connected {
        b.push_str(s!(" 線上"));
    } else {
        b.push_str(s!(" 離線"));
    }
    b.push_str(" | MC ")
        .push_str(&s.version)
        .push_str(" | (")
        .push_f64(s.pos.x, 1)
        .push_str(", ")
        .push_f64(s.pos.y, 1)
        .push_str(", ")
        .push_f64(s.pos.z, 1)
        .push_str(s!(") | 血: "))
        .push_f64(s.health as f64, 0)
        .push_str(s!(" 飽: "))
        .push_i64(s.food as i64)
        .push_str(s!(" | 物理: "));
    logger::push_on_off(&mut b, s.physics_enabled).push_str(s!(" 自動吃: "));
    logger::push_on_off(&mut b, s.auto_eat);
    logger::info(&b.s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_console_commands_ignore_case_and_the_rest_is_chat() {
        assert!(matches!(
            console_command("Physics OFF"),
            Some(BotCommand::SetPhysics(false))
        ));
        assert!(matches!(
            console_command("reconnect"),
            Some(BotCommand::Reconnect)
        ));
        assert!(console_command("/homes afk").is_none());
    }
}

mod chat;
mod session;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::AtomicBool;

use crate::literals::s;

use crate::auth::authenticate_microsoft;
use crate::config::{Advertisement, BotConfig, Config};
use crate::logger;
use crate::mcf::TabInfo;
use crate::physics::math::Vec3;
use crate::protocol::version::ProtocolVersion;
use crate::windows_api::crypto_win::random_u8;
use crate::windows_api::strbuf::StrBuf;
use crate::windows_api::time_fmt::format_uuid_dashed;
use crate::windows_api::win32::{self, Channel, Mutex};

/// Gap between two bots' first logins, so the accounts do not all hit Microsoft at once
const START_STAGGER_MS: u64 = 3000;
/// A session that lasted this long was healthy, so the next failure starts the backoff over
const STABLE_SESSION_MS: u64 = 60_000;
/// How often a waiting bot checks for Shutdown or Reconnect
const COMMAND_POLL_MS: u64 = 200;

#[derive(Debug, Clone)]
pub enum BotCommand {
    Say(String),
    SetPhysics(bool),
    SetAutoEat(bool),
    SetNoiseFilter(bool),
    PrintStatus,
    Reconnect,
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct BotRuntimeSnapshot {
    pub connected: bool,
    pub version: String,
    pub pos: Vec3,
    pub on_ground: bool,
    pub health: f32,
    pub food: i32,
    pub physics_enabled: bool,
    pub auto_eat: bool,
    pub chunks_loaded: usize,
    pub tab_info: Option<TabInfo>,
}

pub struct BotHandle {
    pub label: String,
    pub tx: Arc<Channel<BotCommand>>,
    pub snapshot: Arc<Mutex<BotRuntimeSnapshot>>,
}

pub fn spawn_bot(index: usize, root_cfg: Arc<Config>, cfg: BotConfig) -> BotHandle {
    let cmd_ch = Arc::new(Channel::new());
    let mut lb = StrBuf::new();
    lb.push_ch('[')
        .push_u64((index + 1) as u64)
        .push_ch('@')
        .push_str(&cfg.username)
        .push_ch(']');
    let label = lb.into_string();

    let snapshot = Arc::new(Mutex::new(BotRuntimeSnapshot {
        connected: false,
        version: cfg.version.clone(),
        pos: Vec3::ZERO,
        on_ground: false,
        health: 20.0,
        food: 20,
        physics_enabled: cfg.physics_enabled,
        auto_eat: cfg.auto_eat,
        chunks_loaded: 0,
        tab_info: None,
    }));

    let bot = Bot {
        label: label.clone(),
        whitelist: root_cfg.merged_whitelist(&cfg),
        ads: root_cfg.merged_ads(&cfg),
        return_cmds: root_cfg
            .effective_server(&cfg)
            .into_iter()
            .chain(root_cfg.effective_warp(&cfg))
            .collect(),
        flags: LiveFlags {
            physics_enabled: AtomicBool::new(cfg.physics_enabled),
            auto_eat: AtomicBool::new(cfg.auto_eat),
            filter_noise: AtomicBool::new(root_cfg.effective_filter_noise(&cfg)),
        },
        cfg,
        cmd_ch: cmd_ch.clone(),
        snapshot: snapshot.clone(),
    };
    win32::spawn_thread(move || bot.supervise(index));

    BotHandle {
        label,
        tx: cmd_ch,
        snapshot,
    }
}

/// Settings the console can flip while the bot runs
struct LiveFlags {
    physics_enabled: AtomicBool,
    auto_eat: AtomicBool,
    filter_noise: AtomicBool,
}

/// One bot thread's state that outlives each connection
struct Bot {
    label: String,
    cfg: BotConfig,
    whitelist: Vec<String>,
    ads: Vec<Advertisement>,
    /// Sent after a Logger summon to get back: the configured server, then the warp
    return_cmds: Vec<String>,
    flags: LiveFlags,
    cmd_ch: Arc<Channel<BotCommand>>,
    snapshot: Arc<Mutex<BotRuntimeSnapshot>>,
}

enum SessionExit {
    Shutdown,
    ReconnectNow,
    Disconnected(String),
}

impl Bot {
    /// A log line that starts with this bot's label
    fn line(&self) -> StrBuf {
        let mut b = StrBuf::new();
        b.push_str(&self.label);
        b
    }

    fn supervise(&self, index: usize) {
        let ver = match ProtocolVersion::parse(&self.cfg.version) {
            Ok(v) => v,
            Err(e) => {
                logger::error(&self.line().push_str(s!(" 版本錯誤: ")).push_str(&e).s);
                return;
            }
        };

        if index > 0 && wait_or_shutdown(&self.cmd_ch, index as u64 * START_STAGGER_MS) {
            return;
        }

        let mut attempt: u32 = 0;
        loop {
            logger::info(
                &self
                    .line()
                    .push_str(s!(" 驗證 Microsoft 帳號 ("))
                    .push_str(&self.cfg.host)
                    .push_ch(':')
                    .push_u64(self.cfg.port as u64)
                    .push_str(" / MC ")
                    .push_str(ver.canonical_name)
                    .push_str(")...")
                    .s,
            );

            let account = match authenticate_microsoft(&self.cfg.username) {
                Ok(a) => {
                    logger::info(
                        &self
                            .line()
                            .push_str(s!(" Microsoft 登入成功: "))
                            .push_str(&a.username)
                            .push_str(" (")
                            .push_str(&format_uuid_dashed(&a.uuid))
                            .push_ch(')')
                            .s,
                    );
                    a
                }
                Err(e) => {
                    logger::error(&self.line().push_str(s!(" 認證失敗: ")).push_str(&e).s);
                    if !self.cfg.auto_reconnect {
                        return;
                    }
                    let delay_ms = reconnect_delay_ms(attempt, random_u8());
                    attempt = attempt.saturating_add(1);
                    if wait_or_shutdown(&self.cmd_ch, delay_ms) {
                        return;
                    }
                    continue;
                }
            };

            let started_ms = win32::tick_ms();
            let exit = session::run(self, ver, &account);
            self.snapshot.lock().connected = false;
            match exit {
                Ok(SessionExit::Shutdown) => {
                    logger::info(&self.line().push_str(s!(" 已停止")).s);
                    return;
                }
                Ok(SessionExit::ReconnectNow) => {
                    attempt = 0;
                    continue;
                }
                Ok(SessionExit::Disconnected(reason)) => {
                    logger::warn(&self.line().push_str(s!(" 已斷線: ")).push_str(&reason).s);
                }
                Err(e) => logger::error(&self.line().push_str(s!(" 連線中斷: ")).push_str(&e).s),
            }

            if !self.cfg.auto_reconnect {
                return;
            }
            if win32::tick_ms().saturating_sub(started_ms) > STABLE_SESSION_MS {
                attempt = 0;
            }
            let delay_ms = reconnect_delay_ms(attempt, random_u8());
            attempt = attempt.saturating_add(1);
            logger::warn(
                &self
                    .line()
                    .push_str(s!(" 將於 "))
                    .push_u64((delay_ms + 500) / 1000)
                    .push_str(s!(" 秒後重連..."))
                    .s,
            );
            if wait_or_shutdown(&self.cmd_ch, delay_ms) {
                return;
            }
        }
    }

    /// Logs that a console command turned the `name` feature on or off
    fn log_toggle(&self, name: &str, on: bool) {
        let mut b = self.line();
        b.push_ch(' ').push_str(name);
        if on {
            b.push_str(s!("已開啟"));
        } else {
            b.push_str(s!("已關閉"));
        }
        logger::info(&b.s);
    }

    fn log_status(&self) {
        let s = self.snapshot.lock().clone();
        let mut b = self.line();
        b.push_str(" Ver:")
            .push_str(&s.version)
            .push_str(" (")
            .push_f64(s.pos.x, 1)
            .push_str(", ")
            .push_f64(s.pos.y, 1)
            .push_str(", ")
            .push_f64(s.pos.z, 1)
            .push_str(s!(") 著地: "))
            .push_bool(s.on_ground)
            .push_str(s!(" 血: "))
            .push_f64(s.health as f64, 1)
            .push_str(s!(" 飽: "))
            .push_i64(s.food as i64)
            .push_str(s!(" 物理: "))
            .push_bool(s.physics_enabled)
            .push_str(s!(" 區塊: "))
            .push_u64(s.chunks_loaded as u64);
        if let Some(t) = &s.tab_info {
            if let Some(id) = t.server_id {
                b.push_str(s!(" 分流: ")).push_u64(id as u64);
            }
            if let Some(w) = &t.world {
                b.push_ch('-').push_str(w);
            }
            if let Some(e) = t.emeralds {
                b.push_str(s!(" 綠: ")).push_u64(e);
            }
            if let Some(c) = t.coins {
                b.push_str(s!(" 錠: ")).push_u64(c);
            }
        }
        logger::info(&b.s);
    }
}

/// 5 s doubling up to 60 s, times a random 80% to 120% so a server restart does not
/// bring every bot back in the same second
fn reconnect_delay_ms(attempt: u32, jitter_byte: u8) -> u64 {
    let base_ms = (5u64 << attempt.min(4)).min(60) * 1000;
    let pct = 80 + (jitter_byte as u64 * 40) / 255;
    (base_ms * pct / 100).clamp(5_000, 60_000)
}

/// Waits `ms`; true when told to shut down, false on timeout or Reconnect
fn wait_or_shutdown(ch: &Channel<BotCommand>, ms: u64) -> bool {
    let deadline = win32::tick_ms().saturating_add(ms);
    loop {
        let now = win32::tick_ms();
        if now >= deadline {
            break;
        }
        let rem = (deadline - now).min(COMMAND_POLL_MS) as u32;
        if let Some(cmd) = ch.recv_timeout_ms(rem) {
            match cmd {
                BotCommand::Shutdown => return true,
                BotCommand::Reconnect => return false,
                _ => {}
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reconnect_delay_has_jitter_and_bounds() {
        for attempt in 0..8 {
            let lo = reconnect_delay_ms(attempt, 0);
            let hi = reconnect_delay_ms(attempt, 255);
            assert!((5_000..=60_000).contains(&lo));
            assert!((5_000..=60_000).contains(&hi));
            assert!(hi > lo, "attempt={attempt} lo={lo} hi={hi}");
        }
    }
}

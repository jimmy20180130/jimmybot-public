use alloc::collections::VecDeque;
use alloc::string::String;
use core::sync::atomic::Ordering;

use crate::literals::s;

use super::Bot;
use crate::logger;
use crate::mcf::{self, McfEvent};
use crate::windows_api::win32;

/// Shortest gap between two chat lines the bot sends
const CHAT_GAP_MS: u64 = 1100;
/// How long chat waits while the server syncs the player; the log line says 10 seconds too
const SYNC_PAUSE_MS: u64 = 10_000;

/// Chat lines waiting to go out, one per CHAT_GAP_MS
#[derive(Default)]
pub(super) struct ChatOut {
    queue: VecDeque<String>,
    next_send_ms: u64,
    /// The server drops what it gets while it syncs the player, so the last line is sent again
    last_sent: Option<String>,
}

impl ChatOut {
    pub(super) fn push(&mut self, line: String) {
        self.queue.push_back(line);
    }

    /// The next line, once the gap since the previous one has passed
    pub(super) fn take_due(&mut self, now: u64) -> Option<&str> {
        if now < self.next_send_ms {
            return None;
        }
        let line = self.queue.pop_front()?;
        self.next_send_ms = now.saturating_add(CHAT_GAP_MS);
        Some(self.last_sent.insert(line).as_str())
    }
}

/// Logs a chat line and answers the server's TPA, summon and sync messages
pub(super) fn handle_chat(bot: &Bot, plain: &str, ansi: &str, out: &mut ChatOut) {
    if let Some(event) = mcf::parse_message(plain, &bot.whitelist) {
        on_event(bot, event, ansi, out);
    } else if !(bot.flags.filter_noise.load(Ordering::Relaxed) && mcf::is_noise(plain))
        && !plain.trim().is_empty()
    {
        log_chat(bot, ansi);
    }
}

fn on_event(bot: &Bot, event: McfEvent, ansi: &str, out: &mut ChatOut) {
    match event {
        McfEvent::IgnoredReportMessage => {}
        McfEvent::TeleportRequest { player, accepted } => {
            log_chat(bot, ansi);
            if bot.cfg.tpa_auto_handle {
                let mut b = bot.line();
                b.push_str(s!(" TPA ")).push_str(&player);
                let reply = if accepted {
                    b.push_str(s!(" -> 接受 "));
                    String::from(s!("/tok"))
                } else {
                    b.push_str(s!(" -> 拒絕 "));
                    String::from(s!("/tno"))
                };
                logger::info(&b.push_str(&reply).s);
                out.queue.push_front(reply);
            }
        }
        McfEvent::SummonedByLogger { server_id } => {
            logger::warn(
                &bot.line()
                    .push_str(s!(" 被 Logger 傳送至 server"))
                    .push_u64(server_id as u64)
                    .s,
            );
            if bot.cfg.summon_auto_return {
                out.queue.extend(bot.return_cmds.iter().cloned());
            }
        }
        McfEvent::PlayerSyncing => {
            logger::warn(&bot.line().push_str(s!(" 同步人物資料中，暫停指令 10 秒")).s);
            out.next_send_ms = win32::tick_ms() + SYNC_PAUSE_MS;
            if let Some(last) = out.last_sent.take() {
                out.queue.push_front(last);
            }
        }
        McfEvent::ReceivedEmeralds {
            sender,
            amount,
            total,
        } => log_received(bot, &sender, s!(" 綠寶石 +"), amount, total),
        McfEvent::ReceivedCoins {
            sender,
            amount,
            total,
        } => log_received(bot, &sender, s!(" 村民錠 +"), amount, total),
        McfEvent::Whisper => log_chat(bot, ansi),
    }
}

fn log_chat(bot: &Bot, ansi: &str) {
    logger::info(&bot.line().push_ch(' ').push_str(ansi).s);
}

fn log_received(bot: &Bot, sender: &str, currency: &str, amount: u64, total: u64) {
    logger::info(
        &bot.line()
            .push_str(s!(" 收到 "))
            .push_str(sender)
            .push_str(currency)
            .push_u64(amount)
            .push_str(s!(" (總: "))
            .push_u64(total)
            .push_ch(')')
            .s,
    );
}

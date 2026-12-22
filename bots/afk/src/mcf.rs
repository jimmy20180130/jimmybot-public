use alloc::string::String;

use crate::protocol::text::strip_legacy_codes;
use crate::windows_api::strbuf::parse_u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabInfo {
    pub server_id: Option<u32>,
    pub world: Option<String>,
    pub emeralds: Option<u64>,
    pub coins: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McfEvent {
    TeleportRequest {
        player: String,
        accepted: bool,
    },
    SummonedByLogger {
        server_id: u32,
    },
    PlayerSyncing,
    Whisper,
    ReceivedEmeralds {
        sender: String,
        amount: u64,
        total: u64,
    },
    ReceivedCoins {
        sender: String,
        amount: u64,
        total: u64,
    },
    IgnoredReportMessage,
}

pub fn parse_comma_u64(s: &str) -> Option<u64> {
    let mut val = 0u64;
    let mut any = false;
    for b in s.trim().bytes() {
        match b {
            b'0'..=b'9' => {
                val = val.checked_mul(10)?.checked_add((b - b'0') as u64)?;
                any = true;
            }
            b',' => {}
            _ => return None,
        }
    }
    if any {
        Some(val)
    } else {
        None
    }
}

fn is_mc_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub fn is_whitelisted(player: &str, whitelist: &[String]) -> bool {
    whitelist.iter().any(|w| w.eq_ignore_ascii_case(player))
}

// Everything below matches server text; keep it verbatim (AutoCorrect off to end of file).
// autocorrect-disable
pub fn is_noise(plain_text: &str) -> bool {
    let t = plain_text.trim();
    if t.is_empty() {
        return true;
    }
    if t.starts_with("[閒聊]") || t.starts_with("[公共]") {
        return true;
    }
    if let Some(rest) = t.strip_prefix("[系統]") {
        let r = rest.trim_start();
        if r.starts_with("你的訊息已加入報表")
            || r.starts_with("您的訊息沒有玩家看見")
            || r.starts_with("你進入具有 [訪客權限] 的領地。")
            || r.starts_with("綠寶石資產已達標！")
            || (r.starts_with("優惠") && r.contains("消失"))
            || (r.starts_with("您有 ") && r.contains(" 封未讀取的信件"))
            || (r.starts_with("新玩家 ") && r.contains(" 加入了廢土伺服器"))
            || (r.starts_with("村民錠 ") && r.contains("於村綠交易所(/pool)"))
            || (r.starts_with('<') && r.contains("提供了") && r.contains("小幫手提示"))
        {
            return true;
        }
    }
    if t.contains("沒回應 — [把剛才") && t.ends_with("句寄成信]") {
        return true;
    }
    if let Some(name) = t.strip_suffix(" drowned") {
        if (3..=16).contains(&name.len()) && is_mc_ident(name) {
            return true;
        }
    }
    false
}

pub fn parse_message(plain_text: &str, whitelist: &[String]) -> Option<McfEvent> {
    let text = strip_legacy_codes(plain_text);
    let trimmed = text.trim();

    if trimmed.contains("[系統] 無法取得 saraun 的玩家資料，您打錯ID了嗎?")
        || trimmed.contains("[您 -> saraun] ")
        || trimmed.contains("[SaRaun -> 您] ")
    {
        return Some(McfEvent::IgnoredReportMessage);
    }

    if let Some(after_sys) = trimmed.strip_prefix("[系統]") {
        let rest = after_sys.trim_start();
        if rest.starts_with("正在同步人物資料中") {
            return Some(McfEvent::PlayerSyncing);
        }

        if let Some((pid, after_pid)) = split_first_word(rest) {
            if is_mc_ident(pid) {
                let tail = after_pid.trim_start();
                if (tail.starts_with("想要你傳送到")
                    && tail.contains("該玩家")
                    && tail.contains("的位置"))
                    || (tail.starts_with("想要傳送到")
                        && tail.contains("你")
                        && tail.contains("的位置"))
                {
                    return Some(McfEvent::TeleportRequest {
                        player: String::from(pid),
                        accepted: is_whitelisted(pid, whitelist),
                    });
                }
            }
        }

        if let Some(r) = rest.strip_prefix("您收到了") {
            let r = r.trim_start();
            if let Some((sender, after_sender)) = split_first_word(r) {
                let a = after_sender.trim_start();
                if let Some(after_tag) = a.strip_prefix("轉帳的") {
                    if let Some((amt_s, after_amt)) = after_tag.split_once("綠寶石") {
                        if let Some((_, after_tot)) = after_amt.split_once("目前擁有") {
                            if let Some((tot_s, _)) = after_tot.split_once("綠寶石") {
                                if let (Some(amount), Some(total)) =
                                    (parse_comma_u64(amt_s), parse_comma_u64(tot_s))
                                {
                                    return Some(McfEvent::ReceivedEmeralds {
                                        sender: String::from(sender),
                                        amount,
                                        total,
                                    });
                                }
                            }
                        }
                    }
                } else if let Some(after_tag) = a.strip_prefix("送來的") {
                    if let Some((amt_s, after_amt)) = after_tag.split_once("村民錠") {
                        if let Some((_, after_tot)) = after_amt.split_once("目前擁有") {
                            if let Some((tot_s, _)) = after_tot.split_once("村民錠") {
                                if let (Some(amount), Some(total)) =
                                    (parse_comma_u64(amt_s), parse_comma_u64(tot_s))
                                {
                                    return Some(McfEvent::ReceivedCoins {
                                        sender: String::from(sender),
                                        amount,
                                        total,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some((_, after)) = trimmed.split_once("Summoned to server") {
        if let Some((digits, _)) = after.split_once(" by Logger") {
            if let Some(server_id) = parse_u64(digits) {
                return Some(McfEvent::SummonedByLogger {
                    server_id: server_id as u32,
                });
            }
        }
    }

    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some((inside, _)) = rest.split_once(']') {
            let arrow = inside.split_once("->").or_else(|| inside.split_once('→'));
            if let Some((lhs, rhs)) = arrow {
                let sender = lhs.trim();
                let target = rhs.trim();
                if is_mc_ident(sender) && (target == "您" || target == "你") {
                    return Some(McfEvent::Whisper);
                }
            }
        }
    }

    None
}

fn split_first_word(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    match s.find(|c: char| c.is_whitespace()) {
        Some(idx) => Some((&s[..idx], &s[idx..])),
        None => Some((s, "")),
    }
}

pub fn parse_tablist(header_plain: &str) -> Option<TabInfo> {
    let clean = strip_legacy_codes(header_plain);

    let (server_id, world) = if let Some((_, after)) = clean.split_once("分流") {
        let digits_len = after.bytes().take_while(|b| b.is_ascii_digit()).count();
        let digits = &after[..digits_len];
        let rest = &after[digits_len..];
        let w = rest.strip_prefix('-').and_then(|r| {
            ["主世界", "地獄", "終界"]
                .into_iter()
                .find(|&name| r.starts_with(name))
                .map(String::from)
        });
        (parse_u64(digits).map(|v| v as u32), w)
    } else {
        (None, None)
    };

    let emeralds = clean.split_once("綠寶石").and_then(|(_, after)| {
        let (_, after_dollar) = after.split_once('＄').or_else(|| after.split_once('$'))?;
        let (num_s, _) = after_dollar.split_once('元')?;
        parse_comma_u64(num_s)
    });

    let coins = clean.split_once("村民錠").and_then(|(_, after)| {
        let (num_s, _) = after.split_once('個')?;
        parse_comma_u64(num_s)
    });

    if server_id.is_none() && emeralds.is_none() && coins.is_none() {
        return None;
    }

    Some(TabInfo {
        server_id,
        world,
        emeralds,
        coins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn test_tpa_whitelist_and_reject() {
        let wl = vec![String::from("Steve")];
        assert_eq!(
            parse_message("[系統] Steve 想要你傳送到 該玩家 的位置", &wl),
            Some(McfEvent::TeleportRequest {
                player: String::from("Steve"),
                accepted: true,
            })
        );
        assert_eq!(
            parse_message("[系統] steve 想要傳送到 你 的位置", &wl),
            Some(McfEvent::TeleportRequest {
                player: String::from("steve"),
                accepted: true,
            })
        );
        assert_eq!(
            parse_message("[系統] Stranger99 想要傳送到 你 的位置", &wl),
            Some(McfEvent::TeleportRequest {
                player: String::from("Stranger99"),
                accepted: false,
            })
        );
    }

    #[test]
    fn test_summon_and_syncing() {
        assert_eq!(
            parse_message("Summoned to server97 by Logger", &[]),
            Some(McfEvent::SummonedByLogger { server_id: 97 })
        );
        assert_eq!(
            parse_message("[系統] 正在同步人物資料中，請稍候", &[]),
            Some(McfEvent::PlayerSyncing)
        );
    }

    #[test]
    fn test_tablist_parsing() {
        let header = "§6廢土伺服器\n§e分流97-主世界\n§a綠寶石 ＄13,981,583元\n§b村民錠 1,600個";
        let info = parse_tablist(header).expect("should parse tablist");
        assert_eq!(info.server_id, Some(97));
        assert_eq!(info.world.as_deref(), Some("主世界"));
        assert_eq!(info.emeralds, Some(13_981_583));
        assert_eq!(info.coins, Some(1_600));
    }

    #[test]
    fn test_noise_filter() {
        assert!(is_noise("[閒聊] Player: 大家好"));
        assert!(is_noise("[公共] 賣東西"));
        assert!(is_noise("[系統] 您有 3 封未讀取的信件"));
        assert!(!is_noise("[系統] Steve 想要傳送到 你 的位置"));
        assert!(!is_noise("[Steve -> 您] hello"));
    }
}

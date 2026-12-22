use alloc::string::String;
use alloc::vec::Vec;

use crate::literals::s;

use crate::logger;
use crate::protocol::version::ProtocolVersion;
use crate::windows_api::strbuf::StrBuf;
use crate::windows_api::toml_mini::{parse_toml_sections, SectionKind, TomlVal};
use crate::windows_api::win32;

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub server: Option<String>,
    pub warp: Option<String>,
    pub minecraft: MinecraftConfig,
    pub advertisement: Vec<Advertisement>,
    pub bots: Vec<BotConfig>,
}

#[derive(Debug, Clone, Default)]
pub struct MinecraftConfig {
    pub whitelist: Vec<String>,
    pub filter_noise: bool,
}

#[derive(Debug, Clone)]
pub struct Advertisement {
    pub text: String,
    pub interval: u64,
}

#[derive(Debug, Clone)]
pub struct BotConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub version: String,
    pub auth: String,
    pub whitelist: Vec<String>,
    pub physics_enabled: bool,
    pub auto_eat: bool,
    pub auto_eat_threshold: i32,
    pub auto_respawn: bool,
    pub auto_reconnect: bool,
    pub tpa_auto_handle: bool,
    pub summon_auto_return: bool,
    pub filter_noise: Option<bool>,
    pub server: Option<String>,
    pub warp: Option<String>,
    pub advertisement: Vec<Advertisement>,
}

impl Default for BotConfig {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 25565,
            username: String::new(),
            version: String::new(),
            auth: String::from("microsoft"),
            whitelist: Vec::new(),
            physics_enabled: true,
            auto_eat: true,
            auto_eat_threshold: 16,
            auto_respawn: true,
            auto_reconnect: true,
            tpa_auto_handle: true,
            summon_auto_return: true,
            filter_noise: None,
            server: None,
            warp: None,
            advertisement: Vec::new(),
        }
    }
}

impl Config {
    #[inline(never)]
    pub fn load(path: &str) -> Result<Self, String> {
        let raw = win32::read_file_to_string(path).map_err(|_| {
            let mut b = StrBuf::new();
            b.push_str(s!("找不到或無法讀取設定檔: ")).push_str(path);
            b.into_string()
        })?;
        Self::parse(&raw)
    }

    fn parse(raw: &str) -> Result<Self, String> {
        let mut cfg = Config::default();
        for sec in parse_toml_sections(raw)? {
            match sec.kind {
                SectionKind::Root => {
                    for (k, v) in sec.entries {
                        match k.as_str() {
                            "server" => cfg.server = v.as_str().map(String::from),
                            "warp" => cfg.warp = v.as_str().map(String::from),
                            _ => {}
                        }
                    }
                }
                SectionKind::Table(ref name) if name == "minecraft" => {
                    for (k, v) in sec.entries {
                        match k.as_str() {
                            "whitelist" => cfg.minecraft.whitelist = v.as_str_vec(),
                            "filter_noise" => {
                                cfg.minecraft.filter_noise = v.as_bool().unwrap_or(false)
                            }
                            _ => {}
                        }
                    }
                }
                SectionKind::ArrayTable(ref name) if name == "advertisement" => {
                    cfg.advertisement.extend(parse_ad(sec.entries));
                }
                SectionKind::ArrayTable(ref name) if name == "bots" => {
                    cfg.bots.push(parse_bot(sec.entries));
                }
                SectionKind::ArrayTable(ref name) if name == "bots.advertisement" => {
                    if let Some(last_bot) = cfg.bots.last_mut() {
                        last_bot.advertisement.extend(parse_ad(sec.entries));
                    }
                }
                _ => {}
            }
        }

        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.bots.is_empty() {
            return Err(String::from(s!("config.toml 需要至少一個 [[bots]]")));
        }
        for bot in &self.bots {
            if bot.host.trim().is_empty() || bot.username.trim().is_empty() {
                return Err(String::from(s!("Bot 的 host 與 username 不能為空")));
            }
            if !bot.auth.eq_ignore_ascii_case("microsoft") {
                return Err(String::from(s!(
                    "僅支援 Microsoft 正版登入 (auth = \"microsoft\")"
                )));
            }
            ProtocolVersion::parse(&bot.version)?;
            if !(0..=20).contains(&bot.auto_eat_threshold) {
                return Err(String::from(s!("auto_eat_threshold 必須在 0..=20 之間")));
            }
        }
        Ok(())
    }

    pub fn merged_whitelist(&self, bot: &BotConfig) -> Vec<String> {
        let mut out = Vec::with_capacity(self.minecraft.whitelist.len() + bot.whitelist.len());
        for w in self.minecraft.whitelist.iter().chain(bot.whitelist.iter()) {
            if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(w)) {
                out.push(w.clone());
            }
        }
        out
    }

    pub fn merged_ads(&self, bot: &BotConfig) -> Vec<Advertisement> {
        let mut out = self.advertisement.clone();
        out.extend(bot.advertisement.clone());
        out.retain(|a| !a.text.trim().is_empty() && a.interval > 0);
        out
    }

    pub fn effective_filter_noise(&self, bot: &BotConfig) -> bool {
        bot.filter_noise.unwrap_or(self.minecraft.filter_noise)
    }

    pub fn effective_server(&self, bot: &BotConfig) -> Option<String> {
        bot.server.clone().or_else(|| self.server.clone())
    }

    pub fn effective_warp(&self, bot: &BotConfig) -> Option<String> {
        bot.warp.clone().or_else(|| self.warp.clone())
    }

    #[inline(never)]
    pub fn save(&self, path: &str) -> Result<(), String> {
        win32::write_file_bytes(path, self.to_toml().as_bytes())
    }

    fn to_toml(&self) -> String {
        let mut b = StrBuf::new();
        if let Some(ref s) = self.server {
            if !s.is_empty() {
                b.push_str("server = ");
                push_toml_str(&mut b, s);
                b.push_ch('\n');
            }
        }
        if let Some(ref w) = self.warp {
            if !w.is_empty() {
                b.push_str("warp = ");
                push_toml_str(&mut b, w);
                b.push_ch('\n');
            }
        }
        b.push_str("\n[minecraft]\nwhitelist = ");
        push_toml_str_arr(&mut b, &self.minecraft.whitelist);
        b.push_str("\nfilter_noise = ")
            .push_bool(self.minecraft.filter_noise)
            .push_ch('\n');

        for ad in &self.advertisement {
            b.push_str("\n[[advertisement]]\ntext = ");
            push_toml_str(&mut b, &ad.text);
            b.push_str("\ninterval = ")
                .push_u64(ad.interval)
                .push_ch('\n');
        }

        for bot in &self.bots {
            b.push_str("\n[[bots]]\nhost = ");
            push_toml_str(&mut b, &bot.host);
            b.push_str("\nport = ").push_u64(bot.port as u64);
            b.push_str("\nusername = ");
            push_toml_str(&mut b, &bot.username);
            b.push_str("\nversion = ");
            push_toml_str(&mut b, &bot.version);
            b.push_str("\nwhitelist = ");
            push_toml_str_arr(&mut b, &bot.whitelist);
            b.push_str("\nphysics_enabled = ")
                .push_bool(bot.physics_enabled);
            b.push_str("\nauto_eat = ").push_bool(bot.auto_eat);
            b.push_str("\nauto_eat_threshold = ")
                .push_i64(bot.auto_eat_threshold as i64);
            b.push_str("\nauto_respawn = ").push_bool(bot.auto_respawn);
            b.push_str("\nauto_reconnect = ")
                .push_bool(bot.auto_reconnect);
            b.push_str("\ntpa_auto_handle = ")
                .push_bool(bot.tpa_auto_handle);
            b.push_str("\nsummon_auto_return = ")
                .push_bool(bot.summon_auto_return);
            if let Some(fn_v) = bot.filter_noise {
                b.push_str("\nfilter_noise = ").push_bool(fn_v);
            }
            if let Some(ref s) = bot.server {
                if !s.is_empty() {
                    b.push_str("\nserver = ");
                    push_toml_str(&mut b, s);
                }
            }
            if let Some(ref w) = bot.warp {
                if !w.is_empty() {
                    b.push_str("\nwarp = ");
                    push_toml_str(&mut b, w);
                }
            }
            b.push_ch('\n');
            for ad in &bot.advertisement {
                b.push_str("\n  [[bots.advertisement]]\n  text = ");
                push_toml_str(&mut b, &ad.text);
                b.push_str("\n  interval = ")
                    .push_u64(ad.interval)
                    .push_ch('\n');
            }
        }
        b.into_string()
    }
}

/// None when the text is empty or the interval is not positive: such an ad would never be sent
fn parse_ad(entries: Vec<(String, TomlVal)>) -> Option<Advertisement> {
    let mut text = String::new();
    let mut interval = 0u64;
    for (k, v) in entries {
        match k.as_str() {
            "text" => text = String::from(v.as_str().unwrap_or("")),
            "interval" => interval = v.as_i64().unwrap_or(0).max(0) as u64,
            _ => {}
        }
    }
    (!text.is_empty() && interval > 0).then_some(Advertisement { text, interval })
}

fn parse_bot(entries: Vec<(String, TomlVal)>) -> BotConfig {
    let mut bot = BotConfig::default();
    let mut has_explicit_port = false;
    for (k, v) in entries {
        match k.as_str() {
            "host" => bot.host = String::from(v.as_str().unwrap_or("").trim()),
            "port" => {
                let raw_port = v.as_i64().unwrap_or(25565);
                if (1..=65535).contains(&raw_port) {
                    bot.port = raw_port as u16;
                } else {
                    logger::warn(s!(
                        "config.toml 的 port 超出有效範圍 (1~65535)，改用預設值 25565"
                    ));
                    bot.port = 25565;
                }
                has_explicit_port = true;
            }
            "username" => bot.username = String::from(v.as_str().unwrap_or("").trim()),
            "version" => bot.version = String::from(v.as_str().unwrap_or("").trim()),
            "auth" => bot.auth = String::from(v.as_str().unwrap_or("microsoft").trim()),
            "whitelist" => bot.whitelist = v.as_str_vec(),
            "physics_enabled" | "physicsEnabled" => {
                bot.physics_enabled = v.as_bool().unwrap_or(true)
            }
            "auto_eat" | "autoEat" => bot.auto_eat = v.as_bool().unwrap_or(true),
            "auto_eat_threshold" => {
                bot.auto_eat_threshold =
                    v.as_i64()
                        .unwrap_or(16)
                        .clamp(i32::MIN as i64, i32::MAX as i64) as i32
            }
            "auto_respawn" | "autoRespawn" => bot.auto_respawn = v.as_bool().unwrap_or(true),
            "auto_reconnect" | "autoReconnect" => bot.auto_reconnect = v.as_bool().unwrap_or(true),
            "tpa_auto_handle" => bot.tpa_auto_handle = v.as_bool().unwrap_or(true),
            "summon_auto_return" => bot.summon_auto_return = v.as_bool().unwrap_or(true),
            "filter_noise" => bot.filter_noise = v.as_bool(),
            "server" => bot.server = v.as_str().map(String::from),
            "warp" => bot.warp = v.as_str().map(String::from),
            _ => {}
        }
    }
    // "host:port" in host sets the port unless port is also given
    if let Some((h, p)) = split_host_port(&bot.host).map(|(h, p)| (String::from(h), p)) {
        bot.host = h;
        if !has_explicit_port {
            bot.port = p;
        }
    }
    bot
}

/// None for a bare host, a port outside 1..=65535, or an IPv6 address (two or more ':'), which stays whole
pub fn split_host_port(raw: &str) -> Option<(&str, u16)> {
    let (h, p) = raw.rsplit_once(':')?;
    let port = p.parse::<u16>().ok().filter(|&n| n > 0)?;
    (!h.contains(':')).then_some((h.trim(), port))
}

fn push_toml_str(b: &mut StrBuf, s: &str) {
    b.push_ch('"');
    for ch in s.chars() {
        match ch {
            '\\' => b.push_str("\\\\"),
            '"' => b.push_str("\\\""),
            '\n' => b.push_str("\\n"),
            '\r' => b.push_str("\\r"),
            _ => b.push_ch(ch),
        };
    }
    b.push_ch('"');
}

fn push_toml_str_arr(b: &mut StrBuf, list: &[String]) {
    b.push_ch('[');
    for (i, item) in list.iter().enumerate() {
        if i > 0 {
            b.push_str(", ");
        }
        push_toml_str(b, item);
    }
    b.push_ch(']');
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_parse_multi_bot_toml_and_ads() {
        let sample = r#"
debug = true
server = "/server server97"
warp = "/homes afk"

[minecraft]
whitelist = ["Steve", "Friend1"]
filter_noise = true

[[advertisement]]
text = "global ad"
interval = 600000

[[bots]]
host = "sg.mcfallout.net"
port = 25565
username = "bot1"
version = "1.20.1"
physics_enabled = false
whitelist = ["Extra1"]

  [[bots.advertisement]]
  text = "bot1 ad"
  interval = 300000

[[bots]]
host = "proxy-net-nrt.mcfallout.net"
username = "bot2"
version = "26.3"
physics_enabled = true
filter_noise = false
"#;
        let mut tmp = win32::temp_dir();
        tmp.push_str("mcf_afk_test_cfg.toml");
        win32::write_file_bytes(&tmp, sample.as_bytes()).unwrap();
        let cfg = Config::load(&tmp).unwrap();
        win32::delete_file(&tmp);

        assert_eq!(cfg.bots.len(), 2);
        assert!(!cfg.bots[0].physics_enabled);
        assert!(cfg.bots[1].physics_enabled);
        assert!(cfg.effective_filter_noise(&cfg.bots[0]));
        assert!(!cfg.effective_filter_noise(&cfg.bots[1]));
        assert_eq!(cfg.merged_whitelist(&cfg.bots[0]).len(), 3);
        assert_eq!(cfg.merged_ads(&cfg.bots[0]).len(), 2);
        assert_eq!(cfg.merged_ads(&cfg.bots[1]).len(), 1);

        let mut tmp2 = win32::temp_dir();
        tmp2.push_str("mcf_afk_test_cfg_save.toml");
        cfg.save(&tmp2).unwrap();
        let cfg2 = Config::load(&tmp2).unwrap();
        win32::delete_file(&tmp2);
        assert_eq!(cfg2.bots.len(), 2);
        assert_eq!(cfg2.bots[0].username, "bot1");
        assert_eq!(cfg2.bots[1].version, "26.3");
        assert_eq!(cfg2.server.as_deref(), Some("/server server97"));
        assert_eq!(cfg2.warp.as_deref(), Some("/homes afk"));
    }

    #[test]
    fn test_invalid_port_falls_back_and_overflow_threshold_rejected() {
        let bad_port = r#"
[[bots]]
host = "mcfallout.net"
port = 70000
username = "bot1"
version = "26.3"
"#;
        let mut p1 = win32::temp_dir();
        p1.push_str("mcf_afk_test_bad_port.toml");
        win32::write_file_bytes(&p1, bad_port.as_bytes()).unwrap();
        let cfg = Config::load(&p1).unwrap();
        win32::delete_file(&p1);
        assert_eq!(cfg.bots[0].port, 25565);

        let bad_thresh = r#"
[[bots]]
host = "mcfallout.net"
username = "bot1"
version = "26.3"
auto_eat_threshold = 4294967306
"#;
        let mut p2 = win32::temp_dir();
        p2.push_str("mcf_afk_test_bad_thresh.toml");
        win32::write_file_bytes(&p2, bad_thresh.as_bytes()).unwrap();
        let res = Config::load(&p2);
        win32::delete_file(&p2);
        assert!(res.is_err());
    }

    #[test]
    fn test_split_host_port_keeps_ipv6_and_bad_ports_whole() {
        assert_eq!(
            split_host_port("mcfallout.net:25566"),
            Some(("mcfallout.net", 25566))
        );
        for whole in [
            "mcfallout.net",
            "::1",
            "fe80::1:25565",
            "host:0",
            "host:70000",
            "host:x",
        ] {
            assert_eq!(split_host_port(whole), None, "{whole}");
        }
    }

    /// TOML-significant characters next to arbitrary text, so the escaping is exercised
    fn text() -> impl Strategy<Value = String> {
        prop_oneof!["[a-z0-9 \"'\\\\#\\[\\],=\n\r\t]{0,10}", any::<String>()]
    }

    /// Ads and server or warp overrides with empty text are dropped on load
    fn nonempty_text() -> impl Strategy<Value = String> {
        text().prop_filter("empty text is dropped", |s| !s.is_empty())
    }

    fn ad() -> impl Strategy<Value = Advertisement> {
        (nonempty_text(), 1..=i64::MAX as u64)
            .prop_map(|(text, interval)| Advertisement { text, interval })
    }

    /// parse_bot trims host, username and version, and validate rejects an empty host or username
    fn trimmed_text() -> impl Strategy<Value = String> {
        text()
            .prop_map(|s| String::from(s.trim()))
            .prop_filter("validate rejects an empty value", |s| !s.is_empty())
    }

    fn bot() -> impl Strategy<Value = BotConfig> {
        let host = trimmed_text().prop_filter("a ':' in host is a port", |s| !s.contains(':'));
        let version = prop::sample::select(vec!["1.20", "1.21.4", "26.3"]).prop_map(String::from);
        let names = (host, 1..=65535u16, trimmed_text(), version);
        let flags = (any::<[bool; 6]>(), 0..=20i32, any::<Option<bool>>());
        let overrides = (
            prop::option::of(nonempty_text()),
            prop::option::of(nonempty_text()),
            prop::collection::vec(text(), 0..3),
            prop::collection::vec(ad(), 0..3),
        );
        (names, flags, overrides).prop_map(
            |(
                (host, port, username, version),
                (b, auto_eat_threshold, filter_noise),
                (server, warp, whitelist, advertisement),
            )| {
                BotConfig {
                    host,
                    port,
                    username,
                    version,
                    whitelist,
                    physics_enabled: b[0],
                    auto_eat: b[1],
                    auto_eat_threshold,
                    auto_respawn: b[2],
                    auto_reconnect: b[3],
                    tpa_auto_handle: b[4],
                    summon_auto_return: b[5],
                    filter_noise,
                    server,
                    warp,
                    advertisement,
                    // to_toml does not write auth: Microsoft is the only login
                    ..BotConfig::default()
                }
            },
        )
    }

    fn config() -> impl Strategy<Value = Config> {
        (
            prop::option::of(nonempty_text()),
            prop::option::of(nonempty_text()),
            prop::collection::vec(text(), 0..3),
            any::<bool>(),
            prop::collection::vec(ad(), 0..3),
            prop::collection::vec(bot(), 1..3),
        )
            .prop_map(
                |(server, warp, whitelist, filter_noise, advertisement, bots)| Config {
                    server,
                    warp,
                    minecraft: MinecraftConfig {
                        whitelist,
                        filter_noise,
                    },
                    advertisement,
                    bots,
                },
            )
    }

    proptest! {
        #[test]
        fn prop_saved_config_loads_back_unchanged(cfg in config()) {
            let loaded = Config::parse(&cfg.to_toml()).unwrap();
            prop_assert_eq!(format!("{loaded:?}"), format!("{cfg:?}"));
        }

        #[test]
        fn prop_split_host_port_reads_only_the_last_group(
            host in "[a-z0-9.-]{1,12}",
            group in "[0-9a-f]{0,4}",
            port in 1..=65535u16,
        ) {
            let (v4, v6) = (format!("{host}:{port}"), format!("{group}:{host}:{port}"));
            prop_assert_eq!(split_host_port(&v4), Some((host.as_str(), port)));
            // Two ':' or more is an IPv6 address, whose last group must not be taken as a port
            prop_assert_eq!(split_host_port(&v6), None);
        }
    }
}

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use crate::literals::s;

use super::chat::{handle_chat, ChatOut};
use super::{Bot, BotCommand, SessionExit};
use crate::auth::{join_session_server, MinecraftAccount};
use crate::autoeat::{AutoEatAction, AutoEatState, HOTBAR_SLOTS};
use crate::logger;
use crate::mcf;
use crate::physics::math::{BlockPos, Vec3};
use crate::physics::{MovePacket, PlayerPhysics};
use crate::protocol::codec::{PacketReader, PacketWriter};
use crate::protocol::frame::PacketConn;
use crate::protocol::packet_ids::*;
use crate::protocol::packets;
use crate::protocol::text::{from_json_str, read_text_component};
use crate::protocol::version::ProtocolVersion;
use crate::windows_api::crypto_win::{
    generate_shared_secret, minecraft_server_hash, rsa_encrypt_der,
};
use crate::windows_api::strbuf::StrBuf;
use crate::windows_api::win32::{self, TcpStream};
use crate::world::World;
use crate::world_data::world_data;

/// Minecraft's game tick, 20 per second
const TICK_MS: u64 = 50;
/// Longest wait for a packet, so console commands still get picked up quickly
const MAX_RECV_WAIT_MS: u64 = 20;
/// From the first spawn to the first round of ads
const FIRST_AD_DELAY_MS: u64 = 8000;
/// The chunk rate the bot asks for after each batch; the server paces chunk sending by it
const CHUNKS_PER_TICK: f32 = 20.0;
const GAME_MODE_SPECTATOR: u8 = 3;
/// Handshake "next state" value that asks for login
const INTENT_LOGIN: i32 = 2;

// Login packet ids are the same in every supported version: https://minecraft.wiki/w/Java_Edition_protocol#Login
const LOGIN_DISCONNECT: i32 = 0x00;
const LOGIN_ENCRYPTION_REQUEST: i32 = 0x01;
const LOGIN_SUCCESS: i32 = 0x02;
const LOGIN_SET_COMPRESSION: i32 = 0x03;
const LOGIN_PLUGIN_REQUEST: i32 = 0x04;
const LOGIN_COOKIE_REQUEST: i32 = 0x05;
const LOGIN_PLUGIN_RESPONSE: i32 = 0x02;

pub(super) fn run(
    bot: &Bot,
    ver: ProtocolVersion,
    account: &MinecraftAccount,
) -> Result<SessionExit, String> {
    let mut conn = connect(bot)?;
    if let Some(reason) = log_in(bot, &mut conn, ver, account)? {
        return Ok(SessionExit::Disconnected(reason));
    }
    let mut session = Session::new(bot, conn, ver);
    if session.state == ConnState::Configuration {
        session.send_client_information(CC_CLIENT_INFORMATION)?;
    }
    session.run()
}

fn connect(bot: &Bot) -> Result<PacketConn, String> {
    let cfg = &bot.cfg;
    let (host, port) = win32::resolve_minecraft_srv(&cfg.host, cfg.port);
    if host != cfg.host || port != cfg.port {
        logger::info(
            &bot.line()
                .push_str(s!(" SRV 解析: "))
                .push_str(&cfg.host)
                .push_str(" -> ")
                .push_str(&host)
                .push_ch(':')
                .push_u64(port as u64)
                .s,
        );
    }
    Ok(PacketConn::new(TcpStream::connect(&host, port)?))
}

/// Handshake and login up to Login Success; Ok(Some(reason)) when the server turns the bot away
fn log_in(
    bot: &Bot,
    conn: &mut PacketConn,
    ver: ProtocolVersion,
    account: &MinecraftAccount,
) -> Result<Option<String>, String> {
    let protocol = ver.protocol;
    conn.send_raw(&packets::encode_handshake(
        protocol,
        &bot.cfg.host,
        bot.cfg.port,
        INTENT_LOGIN,
    ))?;
    conn.send_raw(&packets::encode_login_start(
        protocol,
        &account.username,
        account.uuid,
    ))?;

    loop {
        let (pkt_id, body) = conn.recv_packet_blocking()?;
        match pkt_id {
            LOGIN_DISCONNECT => {
                let raw = PacketReader::new(&body).read_string().unwrap_or_default();
                return Ok(Some(from_json_str(&raw).plain));
            }
            LOGIN_ENCRYPTION_REQUEST => {
                let req = packets::decode_encryption_request(protocol, &body)?;
                let secret = generate_shared_secret()?;
                if req.should_authenticate {
                    let hash = minecraft_server_hash(&req.server_id, &secret, &req.public_key);
                    join_session_server(account, &hash)?;
                }
                let es = rsa_encrypt_der(&req.public_key, &secret)?;
                let et = rsa_encrypt_der(&req.public_key, &req.verify_token)?;
                conn.send_raw(&packets::encode_encryption_response(&es, &et))?;
                conn.enable_encryption(&secret);
            }
            LOGIN_SUCCESS => {
                logger::info(
                    &bot.line()
                        .push_str(s!(" 已登入 "))
                        .push_str(&bot.cfg.host)
                        .push_str(" (MC ")
                        .push_str(ver.canonical_name)
                        .push_str(" / ")
                        .push_str(&account.username)
                        .push_ch(')')
                        .s,
                );
                if ver.has_configuration_state() {
                    conn.send_raw(&packets::encode_login_acknowledged())?;
                }
                return Ok(None);
            }
            LOGIN_SET_COMPRESSION => conn.set_compression(PacketReader::new(&body).read_varint()?),
            LOGIN_PLUGIN_REQUEST => {
                // The bot speaks no plugin channel, so every query gets "not understood"
                let message_id = PacketReader::new(&body).read_varint()?;
                let mut w = PacketWriter::with_id(LOGIN_PLUGIN_RESPONSE);
                w.write_varint(message_id);
                w.write_bool(false);
                conn.send_raw(&w.into_bytes())?;
            }
            LOGIN_COOKIE_REQUEST if protocol >= 766 => {
                let key = PacketReader::new(&body).read_string()?;
                conn.send_raw(&packets::encode_login_cookie_response(&key))?;
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConnState {
    Configuration,
    Play,
}

/// Id table columns, as (request, reply), of what both the configuration and the play state must answer
struct Replies {
    keep_alive: (usize, usize),
    ping: (usize, usize),
    cookie: (usize, usize),
    resource_pack: (usize, usize),
}

const CONFIGURATION_REPLIES: Replies = Replies {
    keep_alive: (CS_KEEP_ALIVE, CC_KEEP_ALIVE),
    ping: (CS_PING, CC_PONG),
    cookie: (CS_COOKIE_REQUEST, CC_COOKIE_RESPONSE),
    resource_pack: (CS_RESOURCE_PACK_PUSH, CC_RESOURCE_PACK),
};

const PLAY_REPLIES: Replies = Replies {
    keep_alive: (PS_KEEP_ALIVE, PC_KEEP_ALIVE),
    ping: (PS_PING, PC_PONG),
    cookie: (PS_COOKIE_REQUEST, PC_COOKIE_RESPONSE),
    resource_pack: (PS_RESOURCE_PACK_PUSH, PC_RESOURCE_PACK),
};

/// One connection, from Login Success to disconnect
struct Session<'a> {
    bot: &'a Bot,
    conn: PacketConn,
    ver: ProtocolVersion,
    protocol: i32,
    ids: PktTable,
    state: ConnState,
    world: World,
    physics: PlayerPhysics,
    autoeat: AutoEatState,
    my_entity_id: i32,
    use_item_seq: i32,
    spawned_once: bool,
    sent_player_loaded: bool,
    pending_disable_fly: bool,
    in_bundle: bool,
    chat: ChatOut,
    /// When each of `bot.ads` goes out next; u64::MAX until the first spawn
    ad_next_ms: Vec<u64>,
    next_tick_ms: u64,
}

impl<'a> Session<'a> {
    fn new(bot: &'a Bot, conn: PacketConn, ver: ProtocolVersion) -> Self {
        let protocol = ver.protocol;
        Self {
            bot,
            conn,
            ver,
            protocol,
            ids: packet_ids_for(protocol),
            state: if ver.has_configuration_state() {
                ConnState::Configuration
            } else {
                ConnState::Play
            },
            world: World::new(protocol),
            physics: PlayerPhysics::default(),
            autoeat: AutoEatState::new(
                bot.flags.auto_eat.load(Ordering::Relaxed),
                bot.cfg.auto_eat_threshold,
            ),
            my_entity_id: -1,
            use_item_seq: 1,
            spawned_once: false,
            sent_player_loaded: false,
            pending_disable_fly: false,
            in_bundle: false,
            chat: ChatOut::default(),
            ad_next_ms: vec![u64::MAX; bot.ads.len()],
            next_tick_ms: win32::tick_ms().saturating_add(TICK_MS),
        }
    }

    fn run(&mut self) -> Result<SessionExit, String> {
        self.bot.snapshot.lock().connected = true;
        loop {
            if let Some(exit) = self.handle_commands() {
                return Ok(exit);
            }

            let wait_ms = self
                .next_tick_ms
                .saturating_sub(win32::tick_ms())
                .clamp(1, MAX_RECV_WAIT_MS);
            if let Some((pkt_id, body)) = self.conn.recv_packet_timeout(wait_ms as u32)? {
                let exit = match self.state {
                    ConnState::Configuration => self.on_configuration_packet(pkt_id, &body)?,
                    ConnState::Play => self.on_play_packet(pkt_id, &body)?,
                };
                if let Some(exit) = exit {
                    return Ok(exit);
                }
            }

            let now = win32::tick_ms();
            if now >= self.next_tick_ms {
                self.next_tick_ms = now.saturating_add(TICK_MS);
                if self.state == ConnState::Play && !self.in_bundle {
                    self.tick(now)?;
                }
            }
        }
    }

    fn handle_commands(&mut self) -> Option<SessionExit> {
        let bot = self.bot;
        while let Some(cmd) = bot.cmd_ch.try_recv() {
            match cmd {
                BotCommand::Shutdown => return Some(SessionExit::Shutdown),
                BotCommand::Reconnect => return Some(SessionExit::ReconnectNow),
                BotCommand::Say(msg) => self.chat.push(msg),
                BotCommand::SetPhysics(on) => {
                    bot.flags.physics_enabled.store(on, Ordering::Relaxed);
                    if !on {
                        self.physics.velocity = Vec3::ZERO;
                    }
                    bot.log_toggle(s!("物理"), on);
                }
                BotCommand::SetAutoEat(on) => {
                    bot.flags.auto_eat.store(on, Ordering::Relaxed);
                    bot.log_toggle(s!("自動吃"), on);
                }
                BotCommand::SetNoiseFilter(on) => {
                    bot.flags.filter_noise.store(on, Ordering::Relaxed);
                    bot.log_toggle(s!("雜訊過濾"), on);
                }
                BotCommand::PrintStatus => bot.log_status(),
            }
        }
        None
    }

    fn physics_on(&self) -> bool {
        self.bot.flags.physics_enabled.load(Ordering::Relaxed)
    }

    /// Sends the packet in column `idx` of this version's id table, when the version has it
    fn send_known(
        &mut self,
        idx: usize,
        encode: impl FnOnce(i32) -> Vec<u8>,
    ) -> Result<bool, String> {
        let Some(id) = self.ids.get(idx) else {
            return Ok(false);
        };
        self.conn.send_raw(&encode(id))?;
        Ok(true)
    }

    fn send_client_information(&mut self, idx: usize) -> Result<bool, String> {
        let protocol = self.protocol;
        self.send_known(idx, |id| packets::encode_client_information(id, protocol))
    }

    /// Answers keep-alive, ping, cookie and resource pack requests; false when `pkt_id` is none of them
    fn answer_request(&mut self, pkt_id: i32, body: &[u8], r: &Replies) -> Result<bool, String> {
        let (ids, protocol) = (self.ids, self.protocol);
        if ids.eq(pkt_id, r.keep_alive.0) {
            let id = PacketReader::new(body).read_i64()?;
            self.send_known(r.keep_alive.1, |p| packets::encode_keep_alive(p, id))?;
        } else if ids.eq(pkt_id, r.ping.0) {
            let id = PacketReader::new(body).read_i32()?;
            self.send_known(r.ping.1, |p| packets::encode_pong(p, id))?;
        } else if ids.eq(pkt_id, r.cookie.0) {
            let key = PacketReader::new(body).read_string()?;
            self.send_known(r.cookie.1, |p| {
                packets::encode_cookie_response_none(p, &key)
            })?;
        } else if ids.eq(pkt_id, r.resource_pack.0) {
            let pack = if protocol >= 765 {
                PacketReader::new(body).read_uuid().ok()
            } else {
                None
            };
            self.send_known(r.resource_pack.1, |p| {
                packets::encode_resource_pack_response(p, protocol, pack)
            })?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn disconnect_reason(&self, body: &[u8]) -> SessionExit {
        let reason =
            read_text_component(&mut PacketReader::new(body), self.protocol).unwrap_or_default();
        SessionExit::Disconnected(reason.plain)
    }

    fn on_configuration_packet(
        &mut self,
        pkt_id: i32,
        body: &[u8],
    ) -> Result<Option<SessionExit>, String> {
        if self.answer_request(pkt_id, body, &CONFIGURATION_REPLIES)? {
            return Ok(None);
        }
        let ids = self.ids;
        if ids.eq(pkt_id, CS_SELECT_KNOWN_PACKS) {
            self.send_known(
                CC_SELECT_KNOWN_PACKS,
                packets::encode_select_known_packs_empty,
            )?;
        } else if ids.eq(pkt_id, CS_CODE_OF_CONDUCT) {
            self.send_known(CC_ACCEPT_CODE_OF_CONDUCT, packets::encode_empty)?;
        } else if ids.eq(pkt_id, CS_REGISTRY_DATA) {
            if let Some(dims) = packets::parse_dimension_registry_from_packet(self.protocol, body) {
                self.world.dimension_types = dims;
            }
        } else if ids.eq(pkt_id, CS_FINISH_CONFIGURATION) {
            self.send_known(CC_FINISH_CONFIGURATION, packets::encode_empty)?;
            self.state = ConnState::Play;
            self.sent_player_loaded = false;
        } else if ids.eq(pkt_id, CS_DISCONNECT) {
            return Ok(Some(self.disconnect_reason(body)));
        }
        Ok(None)
    }

    fn on_play_packet(&mut self, pkt_id: i32, body: &[u8]) -> Result<Option<SessionExit>, String> {
        if self.answer_request(pkt_id, body, &PLAY_REPLIES)? {
            return Ok(None);
        }
        let (ids, protocol) = (self.ids, self.protocol);
        if ids.eq(pkt_id, PS_BUNDLE_DELIMITER) {
            self.in_bundle = !self.in_bundle;
        } else if ids.eq(pkt_id, PS_START_CONFIGURATION) {
            self.send_known(PC_CONFIGURATION_ACKNOWLEDGED, packets::encode_empty)?;
            self.state = ConnState::Configuration;
            self.world.clear_chunks();
            self.physics.position_synced = false;
            self.sent_player_loaded = false;
            self.send_client_information(CC_CLIENT_INFORMATION)?;
        } else if ids.eq(pkt_id, PS_DISCONNECT) {
            return Ok(Some(self.disconnect_reason(body)));
        } else if ids.eq(pkt_id, PS_LOGIN) {
            self.on_play_login(body)?;
        } else if ids.eq(pkt_id, PS_RESPAWN) {
            if let Ok(info) = packets::decode_play_respawn(protocol, body) {
                self.physics.effects.clear();
                self.enter_dimension(
                    info.dimension_id,
                    info.dimension_name.as_deref(),
                    info.game_mode,
                );
            }
        } else if ids.eq(pkt_id, PS_PLAYER_POSITION) {
            self.on_player_position(body)?;
        } else if ids.eq(pkt_id, PS_SET_ENTITY_MOTION) {
            if let Ok((eid, vx, vy, vz)) = packets::decode_entity_motion(protocol, body) {
                if eid == self.my_entity_id && self.physics_on() {
                    self.physics.velocity = Vec3::new(vx, vy, vz);
                }
            }
        } else if ids.eq(pkt_id, PS_EXPLODE) {
            if self.physics_on() {
                if let Ok(Some((kx, ky, kz))) = packets::decode_explosion_knockback(protocol, body)
                {
                    self.physics.velocity += Vec3::new(kx, ky, kz);
                }
            }
        } else if ids.eq(pkt_id, PS_PLAYER_ABILITIES) {
            self.on_player_abilities(body)?;
        } else if ids.eq(pkt_id, PS_UPDATE_MOB_EFFECT) {
            if let Ok((eid, Some(k), amp)) = packets::decode_mob_effect_update(protocol, body) {
                if eid == self.my_entity_id {
                    self.physics.effects.insert(k, amp);
                }
            }
        } else if ids.eq(pkt_id, PS_REMOVE_MOB_EFFECT) {
            if let Ok((eid, Some(k))) = packets::decode_mob_effect_remove(protocol, body) {
                if eid == self.my_entity_id {
                    self.physics.effects.remove(&k);
                }
            }
        } else if ids.eq(pkt_id, PS_UPDATE_ATTRIBUTES) {
            let _ = packets::apply_update_attributes(
                protocol,
                body,
                self.my_entity_id,
                &mut self.physics.attributes,
            );
        } else if ids.eq(pkt_id, PS_CHUNK_BATCH_FINISHED) {
            if let Some(p) = packets::encode_chunk_batch_received(protocol, CHUNKS_PER_TICK) {
                self.conn.send_raw(&p)?;
            }
        } else if ids.eq(pkt_id, PS_LEVEL_CHUNK_WITH_LIGHT) {
            if self.physics_on() {
                let _ = self.world.decode_chunk_packet(body);
            }
        } else if ids.eq(pkt_id, PS_FORGET_LEVEL_CHUNK) {
            let mut r = PacketReader::new(body);
            if protocol >= 764 {
                if let Ok(p) = r.read_i64() {
                    self.world.unload_chunk(p as i32, (p >> 32) as i32);
                }
            } else if let (Ok(cx), Ok(cz)) = (r.read_i32(), r.read_i32()) {
                self.world.unload_chunk(cx, cz);
            }
        } else if ids.eq(pkt_id, PS_BLOCK_UPDATE) {
            if self.physics_on() {
                let mut r = PacketReader::new(body);
                if let (Ok((x, y, z)), Ok(sid)) = (r.read_block_pos(), r.read_varint()) {
                    self.world
                        .set_block_state(BlockPos::new(x, y, z), sid as u32);
                }
            }
        } else if ids.eq(pkt_id, PS_SECTION_BLOCKS_UPDATE) {
            if self.physics_on() {
                let _ = self.world.decode_section_blocks_update(body);
            }
        } else if ids.eq(pkt_id, PS_SET_HEALTH) {
            self.on_set_health(body)?;
        } else if ids.eq(pkt_id, PS_SET_HELD_SLOT) {
            let mut r = PacketReader::new(body);
            let slot = if protocol >= 768 {
                r.read_varint().unwrap_or(0) as u8
            } else {
                r.read_u8().unwrap_or(0)
            };
            if slot < HOTBAR_SLOTS {
                self.autoeat.held_slot = slot;
            }
        } else if ids.eq(pkt_id, PS_CONTAINER_SET_SLOT) {
            if let Ok((wid, slot, item)) = packets::decode_set_slot(protocol, body) {
                if wid == 0 && slot >= 0 {
                    self.autoeat.set_slot(slot as usize, item);
                }
            }
        } else if ids.eq(pkt_id, PS_SET_PLAYER_INVENTORY) {
            if let Ok((slot, item)) = packets::decode_set_player_inventory(protocol, body) {
                self.autoeat.set_player_inv_slot(slot, item);
            }
        } else if ids.eq(pkt_id, PS_CONTAINER_SET_CONTENT) {
            if let Ok((0, items)) = packets::decode_set_content_pre_components(protocol, body) {
                for (i, item) in items.into_iter().enumerate() {
                    self.autoeat.set_slot(i, item);
                }
            }
        } else if ids.eq(pkt_id, PS_TAB_LIST) {
            if let Ok((header, _)) = packets::decode_tab_list(protocol, body) {
                if let Some(tab) = mcf::parse_tablist(&header.plain) {
                    self.bot.snapshot.lock().tab_info = Some(tab);
                }
            }
        } else if ids.eq(pkt_id, PS_SYSTEM_CHAT) {
            // An overlay line is the action bar, not chat
            if let Ok((c, false)) = packets::decode_system_chat(protocol, body) {
                handle_chat(self.bot, &c.plain, &c.ansi, &mut self.chat);
            }
        } else if ids.eq(pkt_id, PS_DISGUISED_CHAT) {
            if let Ok(c) = packets::decode_disguised_chat(protocol, body) {
                handle_chat(self.bot, &c.plain, &c.ansi, &mut self.chat);
            }
        } else if ids.eq(pkt_id, PS_PLAYER_CHAT) {
            if let Ok(c) = packets::decode_player_chat(protocol, body) {
                handle_chat(self.bot, &c.plain, &c.ansi, &mut self.chat);
            }
        }
        Ok(None)
    }

    fn on_play_login(&mut self, body: &[u8]) -> Result<(), String> {
        let Ok(info) = packets::decode_play_login(self.protocol, body) else {
            return Ok(());
        };
        self.my_entity_id = info.entity_id;
        if let Some(dims) = info.codec_dims {
            self.world.dimension_types = dims;
        }
        self.enter_dimension(
            info.dimension_id,
            info.dimension_name.as_deref(),
            info.game_mode,
        );
        if !self.ver.has_configuration_state() {
            self.send_client_information(PC_CLIENT_INFORMATION)?;
        }
        Ok(())
    }

    /// Sizes the world for the dimension a login or respawn names
    fn enter_dimension(&mut self, id: Option<i32>, name: Option<&str>, game_mode: u8) {
        let is_nether = match (id, name) {
            (Some(id), _) => self.world.apply_dimension_by_id(id),
            (None, Some(name)) => self.world.apply_dimension_by_name(name),
            (None, None) => false,
        };
        // Lava flows faster in the nether
        self.physics.fast_lava = is_nether;
        self.physics.spectator = game_mode == GAME_MODE_SPECTATOR;
        self.world.clear_chunks();
    }

    fn on_player_position(&mut self, body: &[u8]) -> Result<(), String> {
        let protocol = self.protocol;
        let Ok(tp) = packets::decode_player_position(protocol, body) else {
            return Ok(());
        };
        let has_new_format = self.ver.has_new_player_position_and_flags();
        self.physics.apply_server_teleport(
            Vec3::new(tp.x, tp.y, tp.z),
            Vec3::new(tp.dx, tp.dy, tp.dz),
            tp.yaw,
            tp.pitch,
            tp.flags,
            has_new_format,
        );
        let p = &self.physics;
        self.conn.send_raw(&packets::encode_accept_teleportation(
            protocol,
            tp.teleport_id,
            p.pos.x,
            p.pos.y,
            p.pos.z,
            p.yaw,
            p.pitch,
        ))?;
        if !has_new_format {
            self.conn.send_raw(&packets::encode_move_packet(
                protocol,
                MovePacket::PosRot {
                    x: p.pos.x,
                    y: p.pos.y,
                    z: p.pos.z,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    on_ground: false,
                    horizontal_collision: false,
                },
            ))?;
        }
        if self.ver.has_player_loaded() && !self.sent_player_loaded {
            self.sent_player_loaded = self.send_known(PC_PLAYER_LOADED, packets::encode_empty)?;
        }
        if self.pending_disable_fly && !self.physics.spectator {
            self.pending_disable_fly = false;
            self.physics.abilities.flying = false;
            self.conn
                .send_raw(&packets::encode_player_abilities(protocol, false))?;
        }
        if !self.spawned_once {
            self.spawned_once = true;
            self.on_first_spawn();
        }
        Ok(())
    }

    fn on_first_spawn(&mut self) {
        let p = self.physics.pos;
        let mut b = self.bot.line();
        b.push_str(s!(" 地圖已載入 ("))
            .push_f64(p.x, 1)
            .push_str(", ")
            .push_f64(p.y, 1)
            .push_str(", ")
            .push_f64(p.z, 1)
            .push_str(s!(") 物理: "));
        logger::push_on_off(&mut b, self.physics_on());
        logger::info(&b.s);

        // Every bot says this once per connection (owner, 2026-12-13). `bun run build afk` sets JIMMYBOT_COMMIT, and
        // cargo rebuilds when it changes; a plain cargo build has none and says dev
        let mut online = StrBuf::new();
        online
            .push_str(s!("Jimmy Bot 已上線 (afk-"))
            .push_str(env!("CARGO_PKG_VERSION"))
            .push_ch('-')
            .push_str(match option_env!("JIMMYBOT_COMMIT") {
                Some(commit) => commit,
                None => "dev",
            })
            .push_ch(')');
        self.chat.push(online.into_string());
        self.ad_next_ms.fill(win32::tick_ms() + FIRST_AD_DELAY_MS);
    }

    fn on_player_abilities(&mut self, body: &[u8]) -> Result<(), String> {
        let Ok(mut abilities) = packets::decode_player_abilities(body) else {
            return Ok(());
        };
        if abilities.flying && !self.physics.spectator {
            abilities.flying = false;
            self.conn
                .send_raw(&packets::encode_player_abilities(self.protocol, false))?;
            if !self.physics.position_synced {
                self.pending_disable_fly = true;
            }
            logger::info(
                &self
                    .bot
                    .line()
                    .push_str(s!(" 偵測到飛行狀態，已自動關閉飛行"))
                    .s,
            );
        }
        self.physics.abilities = abilities;
        Ok(())
    }

    fn on_set_health(&mut self, body: &[u8]) -> Result<(), String> {
        let Ok((health, food, _)) = packets::decode_set_health(body) else {
            return Ok(());
        };
        self.autoeat.health = health;
        self.autoeat.food = food;
        if health <= 0.0 && self.bot.cfg.auto_respawn {
            logger::warn(&self.bot.line().push_str(s!(" 偵測到死亡，自動重生中...")).s);
            self.conn
                .send_raw(&packets::encode_client_command_respawn(self.protocol))?;
        }
        Ok(())
    }

    fn tick(&mut self, now: u64) -> Result<(), String> {
        let physics_on = self.physics_on();
        self.autoeat.enabled = self.bot.flags.auto_eat.load(Ordering::Relaxed);
        self.physics.using_item = self.autoeat.is_eating();
        if let Some(mp) = self.physics.tick(&self.world, physics_on) {
            self.conn
                .send_raw(&packets::encode_move_packet(self.protocol, mp))?;
        }
        self.tick_autoeat()?;
        if self.ver.has_client_tick_end() && self.physics.position_synced {
            self.send_known(PC_CLIENT_TICK_END, packets::encode_empty)?;
        }

        for (ad, next_at) in self.bot.ads.iter().zip(&mut self.ad_next_ms) {
            if now >= *next_at {
                self.chat.push(ad.text.clone());
                *next_at = now.saturating_add(ad.interval);
            }
        }
        if let Some(line) = self.chat.take_due(now) {
            self.conn
                .send_raw(&packets::encode_chat_or_command(self.protocol, line))?;
        }

        let mut s = self.bot.snapshot.lock();
        s.pos = self.physics.pos;
        s.on_ground = self.physics.on_ground;
        s.health = self.autoeat.health;
        s.food = self.autoeat.food;
        s.physics_enabled = physics_on;
        s.auto_eat = self.autoeat.enabled;
        s.chunks_loaded = self.world.chunks.len();
        Ok(())
    }

    fn tick_autoeat(&mut self) -> Result<(), String> {
        let protocol = self.protocol;
        match self.autoeat.tick(world_data().for_protocol(protocol)) {
            Some(AutoEatAction::StartEating {
                switch_to_slot,
                hand,
                ..
            }) => {
                if let Some(slot) = switch_to_slot {
                    self.hold_slot(slot)?;
                }
                self.use_item_seq = self.use_item_seq.wrapping_add(1);
                self.conn.send_raw(&packets::encode_use_item(
                    protocol,
                    hand,
                    self.use_item_seq,
                    self.physics.yaw,
                    self.physics.pitch,
                ))?;
                logger::info(
                    &self
                        .bot
                        .line()
                        .push_str(s!(" 自動進食 (飽: "))
                        .push_i64(self.autoeat.food as i64)
                        .push_ch(')')
                        .s,
                );
            }
            Some(AutoEatAction::FinishEating { restore_slot }) => {
                self.conn
                    .send_raw(&packets::encode_release_use_item(protocol))?;
                if let Some(slot) = restore_slot {
                    self.hold_slot(slot)?;
                }
            }
            None => {}
        }
        Ok(())
    }

    fn hold_slot(&mut self, slot: u8) -> Result<(), String> {
        self.autoeat.held_slot = slot;
        self.conn
            .send_raw(&packets::encode_set_carried_item(self.protocol, slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // answer_request reads the request before it looks up the reply id, which is only
    // safe while every version that has the request also has its reply
    #[test]
    fn test_every_request_has_its_reply() {
        for &protocol in ProtocolVersion::all_protocols() {
            let ids = packet_ids_for(protocol);
            for r in [&CONFIGURATION_REPLIES, &PLAY_REPLIES] {
                for (request, reply) in [r.keep_alive, r.ping, r.cookie, r.resource_pack] {
                    assert_eq!(
                        ids.get(request).is_some(),
                        ids.get(reply).is_some(),
                        "protocol {protocol} column {request}"
                    );
                }
            }
        }
    }
}

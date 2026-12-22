use alloc::string::String;
use alloc::vec::Vec;

use super::codec::{PacketReader, PacketWriter};
use super::nbt::{read_nbt, NbtTag};
use super::packet_ids::*;
use super::text::{read_text_component, ChatComponent};
use crate::physics::{EffectKind, MovePacket, PlayerAbilities, PlayerAttributes};
use crate::windows_api::time_fmt::now_unix_millis;
use crate::world::{DimensionBounds, MIN_HEIGHT};

type Result<T> = core::result::Result<T, String>;
type Uuid = [u8; 16];
/// An inventory slot as (item id, count), None when empty
pub type SlotItem = Option<(i32, i32)>;

pub fn encode_handshake(protocol: i32, host: &str, port: u16, next_state: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(0x00);
    w.write_varint(protocol);
    w.write_string(host);
    w.write_u16(port);
    w.write_varint(next_state);
    w.into_bytes()
}

pub fn encode_login_start(protocol: i32, username: &str, uuid: Uuid) -> Vec<u8> {
    let mut w = PacketWriter::with_id(0x00);
    w.write_string(username);
    if protocol == 763 {
        w.write_bool(true);
    }
    w.write_uuid(uuid);
    w.into_bytes()
}

pub struct EncryptionRequest {
    pub server_id: String,
    pub public_key: Vec<u8>,
    pub verify_token: Vec<u8>,
    pub should_authenticate: bool,
}

pub fn decode_encryption_request(protocol: i32, body: &[u8]) -> Result<EncryptionRequest> {
    let mut r = PacketReader::new(body);
    let server_id = r.read_string()?;
    let public_key = r.read_byte_array()?;
    let verify_token = r.read_byte_array()?;
    let should_authenticate = if protocol >= 766 && r.remaining() > 0 {
        r.read_bool()?
    } else {
        true
    };
    Ok(EncryptionRequest {
        server_id,
        public_key,
        verify_token,
        should_authenticate,
    })
}

pub fn encode_encryption_response(enc_secret: &[u8], enc_token: &[u8]) -> Vec<u8> {
    let mut w = PacketWriter::with_id(0x01);
    w.write_byte_array(enc_secret);
    w.write_byte_array(enc_token);
    w.into_bytes()
}

pub fn encode_login_acknowledged() -> Vec<u8> {
    PacketWriter::with_id(0x03).into_bytes()
}

pub fn encode_login_cookie_response(key: &str) -> Vec<u8> {
    let mut w = PacketWriter::with_id(0x04);
    w.write_string(key);
    w.write_bool(false);
    w.into_bytes()
}

pub fn encode_client_information(packet_id: i32, protocol: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_id);
    w.write_string("zh_tw");
    w.write_u8(8);
    w.write_varint(0);
    w.write_bool(true);
    w.write_u8(0x7F);
    w.write_varint(1);
    w.write_bool(false);
    w.write_bool(true);
    if protocol >= 768 {
        w.write_varint(0);
    }
    w.into_bytes()
}

pub fn encode_keep_alive(packet_id: i32, id: i64) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_id);
    w.write_i64(id);
    w.into_bytes()
}

pub fn encode_pong(packet_id: i32, id: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_id);
    w.write_i32(id);
    w.into_bytes()
}

pub fn encode_empty(packet_id: i32) -> Vec<u8> {
    PacketWriter::with_id(packet_id).into_bytes()
}

pub fn encode_cookie_response_none(packet_id: i32, key: &str) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_id);
    w.write_string(key);
    w.write_bool(false);
    w.into_bytes()
}

pub fn encode_select_known_packs_empty(packet_id: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_id);
    w.write_varint(0);
    w.into_bytes()
}

pub fn encode_resource_pack_response(packet_id: i32, protocol: i32, uuid: Option<Uuid>) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_id);
    if protocol >= 765 {
        w.write_uuid(uuid.unwrap_or([0u8; 16]));
    }
    w.write_varint(0);
    w.into_bytes()
}

pub fn parse_dimension_registry_from_packet(
    protocol: i32,
    body: &[u8],
) -> Option<Vec<(String, DimensionBounds)>> {
    let mut r = PacketReader::new(body);
    if protocol >= 766 {
        let reg_id = r.read_string().ok()?;
        if reg_id.strip_prefix("minecraft:").unwrap_or(&reg_id) != "dimension_type" {
            return None;
        }
        let count = r.read_varint().ok()?;
        let mut dims = Vec::with_capacity((count.max(0) as usize).min(64));
        for _ in 0..count {
            let entry_name = r.read_string().ok()?;
            let has_nbt = r.read_bool().ok()?;
            let mut bounds = DimensionBounds::for_name(&entry_name);
            if has_nbt {
                if let Ok(tag) = read_nbt(&mut r, true) {
                    apply_nbt_dim_fields(&tag, &mut bounds);
                }
            }
            dims.push((entry_name, bounds));
        }
        Some(dims)
    } else {
        extract_dims_from_codec_nbt(&read_nbt(&mut r, true).ok()?)
    }
}

pub fn extract_dims_from_codec_nbt(root: &NbtTag) -> Option<Vec<(String, DimensionBounds)>> {
    let dt = root
        .get("minecraft:dimension_type")
        .or_else(|| root.get("dimension_type"))?;
    let list = match dt.get("value")? {
        NbtTag::List(v) => v,
        _ => return None,
    };
    let mut dims = Vec::new();
    for item in list {
        let name = String::from(
            item.get("name")
                .and_then(|t| t.as_str())
                .unwrap_or("minecraft:overworld"),
        );
        let mut bounds = DimensionBounds::for_name(&name);
        if let Some(el) = item.get("element") {
            apply_nbt_dim_fields(el, &mut bounds);
        }
        dims.push((name, bounds));
    }
    Some(dims)
}

fn apply_nbt_dim_fields(tag: &NbtTag, bounds: &mut DimensionBounds) {
    if let Some(v) = tag.get("min_y").and_then(|t| t.as_i32()) {
        bounds.min_y = DimensionBounds::clamp_min_y(v);
    }
    if let Some(h) = tag.get("height").and_then(|t| t.as_i32()) {
        // A height under the minimum is broken data, so the name's default stays
        if h >= MIN_HEIGHT {
            bounds.height = DimensionBounds::clamp_height(h);
        }
    }
    if let Some(u) = tag.get("ultrawarm").and_then(|t| t.as_bool()) {
        bounds.is_nether = u;
    }
}

pub struct LoginInfo {
    pub entity_id: i32,
    pub dimension_id: Option<i32>,
    pub dimension_name: Option<String>,
    pub game_mode: u8,
    pub codec_dims: Option<Vec<(String, DimensionBounds)>>,
}

pub fn decode_play_login(protocol: i32, body: &[u8]) -> Result<LoginInfo> {
    let mut r = PacketReader::new(body);
    let entity_id = r.read_i32()?;
    let _ = r.read_bool()?;

    if protocol == 763 {
        let game_mode = r.read_u8()?;
        let _ = r.read_i8()?;
        let n = r.read_varint()?;
        for _ in 0..n {
            let _ = r.read_string()?;
        }
        let codec_dims = extract_dims_from_codec_nbt(&read_nbt(&mut r, false)?);
        let dim_type_name = r.read_string()?;
        let _ = r.read_string()?;
        return Ok(LoginInfo {
            entity_id,
            dimension_id: None,
            dimension_name: Some(dim_type_name),
            game_mode,
            codec_dims,
        });
    }

    let n = r.read_varint()?;
    for _ in 0..n {
        let _ = r.read_string()?;
    }
    let _ = r.read_varint()?;
    let _ = r.read_varint()?;
    let _ = r.read_varint()?;
    let _ = r.read_bool()?;
    let _ = r.read_bool()?;
    let _ = r.read_bool()?;
    let (dimension_id, dimension_name, game_mode) = decode_spawn_info(protocol, &mut r)?;
    Ok(LoginInfo {
        entity_id,
        dimension_id,
        dimension_name,
        game_mode,
        codec_dims: None,
    })
}

pub struct RespawnInfo {
    pub dimension_id: Option<i32>,
    pub dimension_name: Option<String>,
    pub game_mode: u8,
}

pub fn decode_play_respawn(protocol: i32, body: &[u8]) -> Result<RespawnInfo> {
    let mut r = PacketReader::new(body);
    let (dimension_id, dimension_name, game_mode) = decode_spawn_info(protocol, &mut r)?;
    Ok(RespawnInfo {
        dimension_id,
        dimension_name,
        game_mode,
    })
}

fn decode_spawn_info(
    protocol: i32,
    r: &mut PacketReader<'_>,
) -> Result<(Option<i32>, Option<String>, u8)> {
    if protocol >= 766 {
        let dim_id = r.read_varint()?;
        let dim_name = r.read_string()?;
        let _ = r.read_i64()?;
        let game_mode = if protocol >= 777 {
            r.read_varint()? as u8
        } else {
            r.read_u8()?
        };
        Ok((Some(dim_id), Some(dim_name), game_mode))
    } else {
        let dim_type = r.read_string()?;
        let _ = r.read_string()?;
        let _ = r.read_i64()?;
        let game_mode = r.read_u8()?;
        Ok((None, Some(dim_type), game_mode))
    }
}

pub struct PlayerPositionPacket {
    pub teleport_id: i32,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub dx: f64,
    pub dy: f64,
    pub dz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub flags: u32,
}

pub fn decode_player_position(protocol: i32, body: &[u8]) -> Result<PlayerPositionPacket> {
    let mut r = PacketReader::new(body);
    if protocol >= 768 {
        let teleport_id = r.read_varint()?;
        let x = r.read_f64()?;
        let y = r.read_f64()?;
        let z = r.read_f64()?;
        let dx = r.read_f64()?;
        let dy = r.read_f64()?;
        let dz = r.read_f64()?;
        let yaw = r.read_f32()?;
        let pitch = r.read_f32()?;
        let flags = r.read_i32()? as u32;
        Ok(PlayerPositionPacket {
            teleport_id,
            x,
            y,
            z,
            dx,
            dy,
            dz,
            yaw,
            pitch,
            flags,
        })
    } else {
        let x = r.read_f64()?;
        let y = r.read_f64()?;
        let z = r.read_f64()?;
        let yaw = r.read_f32()?;
        let pitch = r.read_f32()?;
        let flags = r.read_u8()? as u32;
        let teleport_id = r.read_varint()?;
        Ok(PlayerPositionPacket {
            teleport_id,
            x,
            y,
            z,
            dx: 0.0,
            dy: 0.0,
            dz: 0.0,
            yaw,
            pitch,
            flags,
        })
    }
}

pub fn decode_entity_motion(protocol: i32, body: &[u8]) -> Result<(i32, f64, f64, f64)> {
    let mut r = PacketReader::new(body);
    let eid = r.read_varint()?;
    if protocol >= 773 {
        let (vx, vy, vz) = r.read_lp_vec3()?;
        Ok((eid, vx, vy, vz))
    } else {
        Ok((
            eid,
            r.read_i16()? as f64 / 8000.0,
            r.read_i16()? as f64 / 8000.0,
            r.read_i16()? as f64 / 8000.0,
        ))
    }
}

pub fn decode_explosion_knockback(protocol: i32, body: &[u8]) -> Result<Option<(f64, f64, f64)>> {
    if protocol < 768 {
        return Ok(None);
    }
    let mut r = PacketReader::new(body);
    let _ = (r.read_f64()?, r.read_f64()?, r.read_f64()?);
    if protocol >= 773 {
        let _ = (r.read_f32()?, r.read_i32()?);
    }
    if !r.read_bool()? {
        return Ok(None);
    }
    Ok(Some((r.read_f64()?, r.read_f64()?, r.read_f64()?)))
}

pub fn decode_player_abilities(body: &[u8]) -> Result<PlayerAbilities> {
    let mut r = PacketReader::new(body);
    let f = r.read_u8()?;
    let flying_speed = r.read_f32()?;
    let _ = r.read_f32()?;
    Ok(PlayerAbilities {
        flying: (f & 2) != 0,
        flying_speed,
    })
}

pub fn decode_set_health(body: &[u8]) -> Result<(f32, i32, f32)> {
    let mut r = PacketReader::new(body);
    Ok((r.read_f32()?, r.read_varint()?, r.read_f32()?))
}

pub fn decode_system_chat(protocol: i32, body: &[u8]) -> Result<(ChatComponent, bool)> {
    let mut r = PacketReader::new(body);
    Ok((
        read_text_component(&mut r, protocol)?,
        r.read_bool().unwrap_or(false),
    ))
}

pub fn decode_disguised_chat(protocol: i32, body: &[u8]) -> Result<ChatComponent> {
    let mut r = PacketReader::new(body);
    read_text_component(&mut r, protocol)
}

pub fn decode_player_chat(protocol: i32, body: &[u8]) -> Result<ChatComponent> {
    let mut r = PacketReader::new(body);
    if protocol >= 770 {
        let _ = r.read_varint()?;
    }
    let _ = r.read_uuid()?;
    let _ = r.read_varint()?;
    if r.read_bool()? {
        r.skip(256)?;
    }
    let body_text = r.read_string()?;
    let _ = (r.read_i64()?, r.read_i64()?);
    let prev = r.read_varint()?;
    for _ in 0..prev {
        if r.read_varint()? == 0 {
            r.skip(256)?;
        }
    }
    if r.read_bool().unwrap_or(false) {
        if let Ok(comp) = read_text_component(&mut r, protocol) {
            if !comp.plain.is_empty() {
                return Ok(comp);
            }
        }
    }
    Ok(ChatComponent {
        plain: body_text.clone(),
        ansi: body_text,
    })
}

pub fn decode_tab_list(protocol: i32, body: &[u8]) -> Result<(ChatComponent, ChatComponent)> {
    let mut r = PacketReader::new(body);
    Ok((
        read_text_component(&mut r, protocol)?,
        read_text_component(&mut r, protocol)?,
    ))
}

pub fn decode_set_slot(protocol: i32, body: &[u8]) -> Result<(i32, i16, SlotItem)> {
    let mut r = PacketReader::new(body);
    let wid = if protocol >= 768 {
        r.read_varint()?
    } else {
        r.read_i8()? as i32
    };
    let _ = r.read_varint()?;
    let slot = r.read_i16()?;
    Ok((wid, slot, read_slot_id_and_count(protocol, &mut r)?))
}

pub fn decode_set_player_inventory(protocol: i32, body: &[u8]) -> Result<(i32, SlotItem)> {
    let mut r = PacketReader::new(body);
    let slot = r.read_varint()?;
    Ok((slot, read_slot_id_and_count(protocol, &mut r)?))
}

fn read_slot_id_and_count(protocol: i32, r: &mut PacketReader<'_>) -> Result<SlotItem> {
    if protocol >= 766 {
        let count = r.read_varint()?;
        if count <= 0 {
            return Ok(None);
        }
        Ok(Some((r.read_varint()?, count)))
    } else {
        if !r.read_bool()? {
            return Ok(None);
        }
        Ok(Some((r.read_varint()?, r.read_i8()? as i32)))
    }
}

pub fn decode_set_content_pre_components(
    protocol: i32,
    body: &[u8],
) -> Result<(i32, Vec<SlotItem>)> {
    let mut r = PacketReader::new(body);
    let wid = if protocol >= 768 {
        r.read_varint()?
    } else {
        r.read_u8()? as i32
    };
    let _ = r.read_varint()?;
    let count = r.read_varint()?;
    let mut items = Vec::new();
    if protocol < 766 {
        for _ in 0..count {
            if !r.read_bool()? {
                items.push(None);
            } else {
                let id = r.read_varint()?;
                let cnt = r.read_i8()? as i32;
                let _ = read_nbt(&mut r, protocol >= 764)?;
                items.push(Some((id, cnt)));
            }
        }
    } else {
        for _ in 0..count {
            let cnt = r.read_varint()?;
            if cnt <= 0 {
                items.push(None);
            } else {
                let id = r.read_varint()?;
                let added = r.read_varint()?;
                let removed = r.read_varint()?;
                if added == 0 && removed == 0 {
                    items.push(Some((id, cnt)));
                } else {
                    break;
                }
            }
        }
    }
    Ok((wid, items))
}

pub fn decode_mob_effect_update(
    protocol: i32,
    body: &[u8],
) -> Result<(i32, Option<EffectKind>, u8)> {
    let mut r = PacketReader::new(body);
    let eid = r.read_varint()?;
    let eff = r.read_varint()?;
    let amp = if protocol >= 766 {
        r.read_varint()? as u8
    } else {
        r.read_i8()? as u8
    };
    Ok((eid, map_mob_effect_id(protocol, eff), amp))
}

pub fn decode_mob_effect_remove(protocol: i32, body: &[u8]) -> Result<(i32, Option<EffectKind>)> {
    let mut r = PacketReader::new(body);
    Ok((
        r.read_varint()?,
        map_mob_effect_id(protocol, r.read_varint()?),
    ))
}

fn map_mob_effect_id(protocol: i32, id: i32) -> Option<EffectKind> {
    match if protocol >= 766 {
        id.wrapping_add(1)
    } else {
        id
    } {
        1 => Some(EffectKind::Speed),
        2 => Some(EffectKind::Slowness),
        8 => Some(EffectKind::JumpBoost),
        25 => Some(EffectKind::Levitation),
        28 => Some(EffectKind::SlowFalling),
        30 => Some(EffectKind::DolphinsGrace),
        _ => None,
    }
}

pub fn apply_update_attributes(
    protocol: i32,
    body: &[u8],
    my_entity_id: i32,
    attrs: &mut PlayerAttributes,
) -> Result<()> {
    let mut r = PacketReader::new(body);
    if r.read_varint()? != my_entity_id {
        return Ok(());
    }
    let count = r.read_varint()?;
    for _ in 0..count {
        let key_name: String = if protocol >= 766 {
            String::from(map_attribute_id(protocol, r.read_varint()?))
        } else {
            r.read_string()?
        };
        let base = r.read_f64()?;
        let mc = r.read_varint()?;
        let (mut add_v, mut mb, mut mt) = (0.0f64, 0.0f64, 1.0f64);
        for _ in 0..mc {
            if protocol >= 767 {
                let _ = r.read_string()?;
            } else {
                let _ = r.read_uuid()?;
            }
            let amt = r.read_f64()?;
            match r.read_u8()? {
                0 => add_v += amt,
                1 => mb += amt,
                2 => mt *= 1.0 + amt,
                _ => {}
            }
        }
        let val = (base + add_v) * (1.0 + mb) * mt;
        if !val.is_finite() {
            continue;
        }
        let k = key_name.strip_prefix("minecraft:").unwrap_or(&key_name);
        let k = k.strip_prefix("generic.").unwrap_or(k);
        match k {
            "movement_speed" => attrs.movement_speed = val.clamp(0.0, 1024.0),
            "gravity" => attrs.gravity = val.clamp(-1.0, 1.0),
            "step_height" => attrs.step_height = val.clamp(0.0, 10.0),
            "jump_strength" => attrs.jump_strength = val.clamp(0.0, 32.0),
            "water_movement_efficiency" => attrs.water_movement_efficiency = val.clamp(0.0, 1.0),
            "sneaking_speed" => attrs.sneaking_speed = val.clamp(0.0, 1.0),
            "scale" => attrs.scale = val.clamp(0.0625, 16.0),
            _ => {}
        }
    }
    Ok(())
}

fn map_attribute_id(protocol: i32, id: i32) -> &'static str {
    if protocol >= 776 {
        match id {
            18 => "gravity",
            19 => "jump_strength",
            26 => "movement_speed",
            30 => "scale",
            31 => "sneaking_speed",
            33 => "step_height",
            37 => "water_movement_efficiency",
            _ => "",
        }
    } else if protocol >= 768 {
        match id {
            14 => "gravity",
            15 => "jump_strength",
            22 => "movement_speed",
            25 => "scale",
            26 => "sneaking_speed",
            28 => "step_height",
            32 => "water_movement_efficiency",
            _ => "",
        }
    } else {
        match id {
            10 => "gravity",
            11 => "jump_strength",
            18 => "movement_speed",
            20 => "scale",
            21 => "step_height",
            28 => "sneaking_speed",
            29 => "water_movement_efficiency",
            _ => "",
        }
    }
}

pub fn encode_accept_teleportation(
    protocol: i32,
    tp_id: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    pitch: f32,
) -> Vec<u8> {
    let mut w = PacketWriter::with_id(
        packet_ids_for(protocol)
            .get(PC_ACCEPT_TELEPORTATION)
            .unwrap_or(0),
    );
    w.write_varint(tp_id);
    if protocol >= 777 {
        w.write_f64(x);
        w.write_f64(y);
        w.write_f64(z);
        w.write_f32(yaw);
        w.write_f32(pitch);
    }
    w.into_bytes()
}

pub fn encode_chunk_batch_received(protocol: i32, cpt: f32) -> Option<Vec<u8>> {
    let mut w = PacketWriter::with_id(packet_ids_for(protocol).get(PC_CHUNK_BATCH_RECEIVED)?);
    w.write_f32(cpt);
    Some(w.into_bytes())
}

pub fn encode_client_command_respawn(protocol: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_ids_for(protocol).get(PC_CLIENT_COMMAND).unwrap_or(0));
    w.write_varint(0);
    w.into_bytes()
}

pub fn encode_move_packet(protocol: i32, pkt: MovePacket) -> Vec<u8> {
    let ids = packet_ids_for(protocol);
    let fb = |og: bool, hc: bool| -> u8 {
        if protocol >= 768 {
            u8::from(og) | (u8::from(hc) << 1)
        } else {
            u8::from(og)
        }
    };
    match pkt {
        MovePacket::PosRot {
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
            horizontal_collision,
        } => {
            let mut w = PacketWriter::with_id(ids.get(PC_MOVE_PLAYER_POS_ROT).unwrap_or(0));
            w.write_f64(x);
            w.write_f64(y);
            w.write_f64(z);
            w.write_f32(yaw);
            w.write_f32(pitch);
            w.write_u8(fb(on_ground, horizontal_collision));
            w.into_bytes()
        }
        MovePacket::Pos {
            x,
            y,
            z,
            on_ground,
            horizontal_collision,
        } => {
            let mut w = PacketWriter::with_id(ids.get(PC_MOVE_PLAYER_POS).unwrap_or(0));
            w.write_f64(x);
            w.write_f64(y);
            w.write_f64(z);
            w.write_u8(fb(on_ground, horizontal_collision));
            w.into_bytes()
        }
        MovePacket::Rot {
            yaw,
            pitch,
            on_ground,
            horizontal_collision,
        } => {
            let mut w = PacketWriter::with_id(ids.get(PC_MOVE_PLAYER_ROT).unwrap_or(0));
            w.write_f32(yaw);
            w.write_f32(pitch);
            w.write_u8(fb(on_ground, horizontal_collision));
            w.into_bytes()
        }
        MovePacket::StatusOnly {
            on_ground,
            horizontal_collision,
        } => {
            let mut w = PacketWriter::with_id(ids.get(PC_MOVE_PLAYER_STATUS_ONLY).unwrap_or(0));
            w.write_u8(fb(on_ground, horizontal_collision));
            w.into_bytes()
        }
    }
}

pub fn encode_chat_or_command(protocol: i32, text: &str) -> Vec<u8> {
    let ids = packet_ids_for(protocol);
    let now_ms = now_unix_millis();
    if let Some(cmd) = text.strip_prefix('/') {
        let mut w = PacketWriter::with_id(ids.get(PC_CHAT_COMMAND).unwrap_or(0));
        w.write_string(cmd);
        if protocol <= 765 {
            w.write_i64(now_ms);
            w.write_i64(0);
            w.write_varint(0);
            w.write_varint(0);
            w.write_bytes(&[0u8; 3]);
        }
        w.into_bytes()
    } else {
        let mut w = PacketWriter::with_id(ids.get(PC_CHAT).unwrap_or(0));
        w.write_string(text);
        w.write_i64(now_ms);
        w.write_i64(0);
        w.write_bool(false);
        w.write_varint(0);
        w.write_bytes(&[0u8; 3]);
        if protocol >= 770 {
            w.write_u8(0);
        }
        w.into_bytes()
    }
}

pub fn encode_set_carried_item(protocol: i32, slot: u8) -> Vec<u8> {
    let mut w = PacketWriter::with_id(
        packet_ids_for(protocol)
            .get(PC_SET_CARRIED_ITEM)
            .unwrap_or(0),
    );
    w.write_i16(slot as i16);
    w.into_bytes()
}

pub fn encode_use_item(protocol: i32, hand: i32, seq: i32, yaw: f32, pitch: f32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_ids_for(protocol).get(PC_USE_ITEM).unwrap_or(0));
    w.write_varint(hand);
    w.write_varint(seq);
    if protocol >= 767 {
        w.write_f32(yaw);
        w.write_f32(pitch);
    }
    w.into_bytes()
}

pub fn encode_player_abilities(protocol: i32, flying: bool) -> Vec<u8> {
    let mut w = PacketWriter::with_id(
        packet_ids_for(protocol)
            .get(PC_PLAYER_ABILITIES)
            .unwrap_or(0x28),
    );
    w.write_u8(if flying { 0x02 } else { 0x00 });
    w.into_bytes()
}

pub fn encode_release_use_item(protocol: i32) -> Vec<u8> {
    let mut w = PacketWriter::with_id(packet_ids_for(protocol).get(PC_PLAYER_ACTION).unwrap_or(0));
    // MC 26.3 (777+) inserted CHANGE_DESTROY_DIRECTION at action 1, shifting RELEASE_USE_ITEM from 5 to 6.
    w.write_varint(if protocol >= 777 { 6 } else { 5 });
    w.write_block_pos(0, 0, 0);
    w.write_u8(0);
    w.write_varint(0);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_accept_teleportation_26_3_and_older() {
        let old = encode_accept_teleportation(776, 42, 1.5, 64.0, -2.5, 90.0, 15.0);
        let mut r = PacketReader::new(&old);
        assert_eq!(r.read_varint().unwrap(), 0x00);
        assert_eq!(r.read_varint().unwrap(), 42);
        assert_eq!(r.remaining(), 0);

        let new = encode_accept_teleportation(777, 42, 1.5, 64.0, -2.5, 90.0, 15.0);
        let mut r = PacketReader::new(&new);
        assert_eq!(r.read_varint().unwrap(), 0x00);
        assert_eq!(r.read_varint().unwrap(), 42);
        assert_eq!(r.read_f64().unwrap(), 1.5);
        assert_eq!(r.read_f64().unwrap(), 64.0);
        assert_eq!(r.read_f64().unwrap(), -2.5);
        assert_eq!(r.read_f32().unwrap(), 90.0);
        assert_eq!(r.read_f32().unwrap(), 15.0);
        assert_eq!(r.remaining(), 0);

        let rel_old = encode_release_use_item(776);
        let mut r = PacketReader::new(&rel_old);
        let _ = r.read_varint().unwrap();
        assert_eq!(r.read_varint().unwrap(), 5);

        let rel_new = encode_release_use_item(777);
        let mut r = PacketReader::new(&rel_new);
        let _ = r.read_varint().unwrap();
        assert_eq!(r.read_varint().unwrap(), 6);

        // Verify PC_PLAYER_ABILITIES = PC_PLAYER_ACTION - 1 across all 15 protocols 763..=777
        for p in 763..=777 {
            let ids = packet_ids_for(p);
            assert_eq!(
                ids.get(PC_PLAYER_ABILITIES).unwrap() + 1,
                ids.get(PC_PLAYER_ACTION).unwrap()
            );
            let pkt = encode_player_abilities(p, false);
            let mut r = PacketReader::new(&pkt);
            assert_eq!(
                r.read_varint().unwrap(),
                ids.get(PC_PLAYER_ABILITIES).unwrap()
            );
            assert_eq!(r.read_u8().unwrap(), 0x00);
        }
    }

    #[test]
    fn test_untrusted_dimension_bounds_clamped() {
        let mut w = PacketWriter::new();
        w.write_string("minecraft:dimension_type");
        w.write_varint(1);
        w.write_string("minecraft:custom");
        w.write_bool(true);
        // Nameless compound NBT: { min_y: i32::MAX, height: i32::MAX }
        w.write_u8(10);
        w.write_u8(3);
        w.write_u16(5);
        w.write_bytes(b"min_y");
        w.write_i32(i32::MAX);
        w.write_u8(3);
        w.write_u16(6);
        w.write_bytes(b"height");
        w.write_i32(i32::MAX);
        w.write_u8(0);

        let dims = parse_dimension_registry_from_packet(766, &w.into_bytes()).unwrap();
        let mut world = crate::world::World::new(766);
        world.dimension_types = dims;
        world.apply_dimension_by_id(0);
        assert!(world.section_count() <= 254);
        assert_eq!(
            world.get_block_state(crate::physics::math::BlockPos::new(0, 0, 0)),
            0
        );
    }

    #[test]
    fn test_update_attributes_ignores_nan() {
        let mut w = PacketWriter::new();
        w.write_varint(1);
        w.write_varint(1);
        w.write_varint(18); // movement_speed on 766
        w.write_f64(f64::NAN);
        w.write_varint(0);
        let mut attrs = PlayerAttributes::default();
        apply_update_attributes(766, &w.into_bytes(), 1, &mut attrs).unwrap();
        assert!(attrs.movement_speed.is_finite());
    }

    #[test]
    fn test_mob_effect_max_id_no_overflow() {
        let mut w = PacketWriter::new();
        w.write_varint(1);
        w.write_varint(i32::MAX);
        w.write_varint(0);
        let (_, eff, _) = decode_mob_effect_update(766, &w.into_bytes()).unwrap();
        assert!(eff.is_none());
    }
}

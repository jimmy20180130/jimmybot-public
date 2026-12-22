use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::physics::math::BlockPos;
use crate::protocol::codec::PacketReader;
use crate::protocol::nbt::read_nbt;
use crate::windows_api::strbuf::floor_f64;
use crate::world_data::{world_data, BlockPhysicsEntry, FluidInfo, VersionRegistry};

type Result<T> = core::result::Result<T, String>;

#[derive(Debug, Clone)]
pub enum ChunkSection {
    Uniform(u32),
    Full(Box<[u32; 4096]>),
}

impl ChunkSection {
    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u32 {
        match self {
            ChunkSection::Uniform(v) => *v,
            ChunkSection::Full(arr) => arr[(y << 8) | (z << 4) | x],
        }
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, state_id: u32) {
        let idx = (y << 8) | (z << 4) | x;
        match self {
            ChunkSection::Uniform(v) => {
                if *v == state_id {
                    return;
                }
                let mut arr = Box::new([*v; 4096]);
                arr[idx] = state_id;
                *self = ChunkSection::Full(arr);
            }
            ChunkSection::Full(arr) => arr[idx] = state_id,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChunkColumn {
    pub sections: Vec<ChunkSection>,
}

/// Vanilla's dimension_type limits on min_y and height: https://minecraft.wiki/w/Dimension_type
const MIN_Y_LIMIT: i32 = 2032;
pub const MIN_HEIGHT: i32 = 16;
const MAX_HEIGHT: i32 = 4064;

#[derive(Debug, Clone, Copy)]
pub struct DimensionBounds {
    pub min_y: i32,
    pub height: i32,
    pub is_nether: bool,
}

impl DimensionBounds {
    const OVERWORLD: Self = Self {
        min_y: -64,
        height: 384,
        is_nether: false,
    };
    const END: Self = Self {
        min_y: 0,
        height: 256,
        is_nether: false,
    };
    const NETHER: Self = Self {
        min_y: 0,
        height: 256,
        is_nether: true,
    };

    /// Vanilla's bounds for a dimension the server names but does not describe
    pub fn for_name(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        if name.contains("nether") {
            Self::NETHER
        } else if name.contains("end") {
            Self::END
        } else {
            Self::OVERWORLD
        }
    }

    pub fn clamp_min_y(min_y: i32) -> i32 {
        min_y.clamp(-MIN_Y_LIMIT, MIN_Y_LIMIT)
    }

    pub fn clamp_height(height: i32) -> i32 {
        height.clamp(MIN_HEIGHT, MAX_HEIGHT)
    }
}

pub struct World {
    pub protocol: i32,
    pub min_y: i32,
    pub height: i32,
    /// Sorted by `(cx, cz)` for O(log N) binary search with zero HashMap overhead!
    pub chunks: Vec<((i32, i32), ChunkColumn)>,
    pub dimension_types: Vec<(String, DimensionBounds)>,
}

fn strip_namespace(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

impl World {
    pub fn new(protocol: i32) -> Self {
        let overworld = DimensionBounds::OVERWORLD;
        Self {
            protocol,
            min_y: overworld.min_y,
            height: overworld.height,
            chunks: Vec::new(),
            dimension_types: [
                ("minecraft:overworld", overworld),
                ("minecraft:overworld_caves", overworld),
                ("minecraft:the_end", DimensionBounds::END),
                ("minecraft:the_nether", DimensionBounds::NETHER),
            ]
            .into_iter()
            .map(|(name, bounds)| (String::from(name), bounds))
            .collect(),
        }
    }

    #[inline]
    pub fn registry(&self) -> &'static VersionRegistry {
        world_data().for_protocol(self.protocol)
    }

    #[cfg(test)]
    pub fn set_dimension_bounds(&mut self, min_y: i32, height: i32) {
        self.apply_bounds(DimensionBounds {
            min_y,
            height,
            is_nether: false,
        });
    }

    /// Returns whether the dimension is the nether
    fn apply_bounds(&mut self, b: DimensionBounds) -> bool {
        self.min_y = DimensionBounds::clamp_min_y(b.min_y);
        self.height = DimensionBounds::clamp_height(b.height);
        b.is_nether
    }

    pub fn apply_dimension_by_id(&mut self, id: i32) -> bool {
        match self.dimension_types.get(id as usize) {
            Some(&(_, b)) => self.apply_bounds(b),
            None => false,
        }
    }

    pub fn apply_dimension_by_name(&mut self, name: &str) -> bool {
        let name = strip_namespace(name);
        let bounds = self
            .dimension_types
            .iter()
            .find(|(k, _)| strip_namespace(k) == name)
            .map_or_else(|| DimensionBounds::for_name(name), |&(_, b)| b);
        self.apply_bounds(bounds)
    }

    pub fn clear_chunks(&mut self) {
        self.chunks.clear();
    }

    /// Ok(index) of a loaded chunk, or Err(index) where it would be inserted
    #[inline]
    fn find_chunk(&self, cx: i32, cz: i32) -> core::result::Result<usize, usize> {
        self.chunks.binary_search_by_key(&(cx, cz), |&(k, _)| k)
    }

    pub fn unload_chunk(&mut self, cx: i32, cz: i32) {
        if let Ok(i) = self.find_chunk(cx, cz) {
            self.chunks.remove(i);
        }
    }

    fn get_chunk(&self, cx: i32, cz: i32) -> Option<&ChunkColumn> {
        self.find_chunk(cx, cz).ok().map(|i| &self.chunks[i].1)
    }

    fn insert_chunk(&mut self, cx: i32, cz: i32, col: ChunkColumn) {
        match self.find_chunk(cx, cz) {
            Ok(i) => self.chunks[i].1 = col,
            Err(i) => self.chunks.insert(i, ((cx, cz), col)),
        }
    }

    #[inline]
    pub fn is_chunk_loaded_at(&self, x: f64, z: f64) -> bool {
        let cx = (floor_f64(x) as i32).div_euclid(16);
        let cz = (floor_f64(z) as i32).div_euclid(16);
        self.get_chunk(cx, cz).is_some()
    }

    #[inline]
    pub fn section_count(&self) -> usize {
        (self.height / 16).max(1) as usize
    }

    /// Where `pos` sits: chunk column, section index and the x, y, z inside the section;
    /// None above or below the world
    #[inline]
    fn locate(&self, pos: BlockPos) -> Option<((i32, i32), usize, [usize; 3])> {
        let y = pos.y.checked_sub(self.min_y)?;
        if y < 0 || y >= self.height {
            return None;
        }
        let column = (pos.x.div_euclid(16), pos.z.div_euclid(16));
        let local = [
            pos.x.rem_euclid(16) as usize,
            (y % 16) as usize,
            pos.z.rem_euclid(16) as usize,
        ];
        Some((column, (y / 16) as usize, local))
    }

    #[inline]
    pub fn get_block_state(&self, pos: BlockPos) -> u32 {
        let Some(((cx, cz), section, [x, y, z])) = self.locate(pos) else {
            return 0;
        };
        self.get_chunk(cx, cz)
            .and_then(|chunk| chunk.sections.get(section))
            .map_or(0, |s| s.get(x, y, z))
    }

    #[inline]
    pub fn get_block_entry(&self, pos: BlockPos) -> BlockPhysicsEntry {
        self.registry().block_entry(self.get_block_state(pos))
    }

    #[inline]
    pub fn get_fluid_state(&self, pos: BlockPos) -> FluidInfo {
        self.get_block_entry(pos).fluid()
    }

    /// Sets one block, creating an all-air column when its chunk is not loaded yet
    pub fn set_block_state(&mut self, pos: BlockPos, state_id: u32) {
        let Some(((cx, cz), section, [x, y, z])) = self.locate(pos) else {
            return;
        };
        let idx = match self.find_chunk(cx, cz) {
            Ok(i) => i,
            Err(i) => {
                let empty = ChunkColumn {
                    sections: vec![ChunkSection::Uniform(0); self.section_count()],
                };
                self.chunks.insert(i, ((cx, cz), empty));
                i
            }
        };
        if let Some(s) = self.chunks[idx].1.sections.get_mut(section) {
            s.set(x, y, z, state_id);
        }
    }

    #[inline(never)]
    pub fn decode_chunk_packet(&mut self, body: &[u8]) -> Result<(i32, i32)> {
        let mut r = PacketReader::new(body);
        let cx = r.read_i32()?;
        let cz = r.read_i32()?;

        if self.protocol >= 770 {
            let hm_count = r.read_varint()?;
            if !(0..=64).contains(&hm_count) {
                return Err(String::from("hm_count"));
            }
            for _ in 0..hm_count {
                let _ = r.read_varint()?;
                let longs_len = r.read_varint()?;
                if !(0..=1024).contains(&longs_len) {
                    return Err(String::from("hm_len"));
                }
                if longs_len > 0 {
                    r.skip((longs_len as usize) * 8)?;
                }
            }
        } else {
            let _ = read_nbt(&mut r, self.protocol >= 764)?;
        }

        let data_len = r.read_varint()?;
        if data_len < 0 {
            return Err(String::from("chunk len"));
        }
        let chunk_bytes = r.read_bytes(data_len as usize)?;
        let mut cr = PacketReader::new(&chunk_bytes);

        let num_sections = self.section_count();
        let mut sections = Vec::with_capacity(num_sections);
        let has_len = self.protocol < 770;
        let has_fluid_count = self.protocol >= 775;

        for _ in 0..num_sections {
            if cr.remaining() == 0 {
                sections.push(ChunkSection::Uniform(0));
                continue;
            }
            let _ = cr.read_i16()?;
            if has_fluid_count {
                let _ = cr.read_i16()?;
            }
            let sec = read_block_paletted(&mut cr, has_len)?;
            skip_biome_paletted(&mut cr, has_len)?;
            sections.push(sec);
        }

        self.insert_chunk(cx, cz, ChunkColumn { sections });
        Ok((cx, cz))
    }

    pub fn decode_section_blocks_update(&mut self, body: &[u8]) -> Result<()> {
        let mut r = PacketReader::new(body);
        let sec_pos = r.read_i64()?;
        let sec_x = (sec_pos >> 42) as i32;
        let sec_z = ((sec_pos << 22) >> 42) as i32;
        let sec_y = ((sec_pos << 44) >> 44) as i32;
        let count = r.read_varint()?;
        for _ in 0..count {
            let packed = r.read_varlong()? as u64;
            let state_id = (packed >> 12) as u32;
            let lx = ((packed >> 8) & 0xF) as i32;
            let lz = ((packed >> 4) & 0xF) as i32;
            let ly = (packed & 0xF) as i32;
            self.set_block_state(
                BlockPos::new(sec_x * 16 + lx, sec_y * 16 + ly, sec_z * 16 + lz),
                state_id,
            );
        }
        Ok(())
    }
}

fn read_block_paletted(r: &mut PacketReader<'_>, has_len: bool) -> Result<ChunkSection> {
    let bpe = r.read_u8()?;
    if bpe == 0 {
        let val = r.read_varint()? as u32;
        if has_len {
            let n = r.read_varint()?;
            if !(0..=4096).contains(&n) {
                return Err(String::from("longs"));
            }
            if n > 0 {
                r.skip((n as usize) * 8)?;
            }
        }
        return Ok(ChunkSection::Uniform(val));
    }

    let palette = if bpe <= 8 {
        let plen = r.read_varint()?;
        if !(0..=4096).contains(&plen) {
            return Err(String::from("palette"));
        }
        let mut p = Vec::with_capacity(plen as usize);
        for _ in 0..plen {
            p.push(r.read_varint()? as u32);
        }
        Some(p)
    } else {
        None
    };

    if bpe > 32 {
        return Err(String::from("bpe"));
    }
    let eff_bpe = if bpe < 4 { 4 } else { bpe };
    let epl = 64usize / (eff_bpe as usize);
    let expected = 4096usize.div_ceil(epl);
    let longs_len = if has_len {
        let n = r.read_varint()?;
        if !(0..=4096).contains(&n) {
            return Err(String::from("longs"));
        }
        n as usize
    } else {
        expected
    };
    let mut longs = Vec::with_capacity(longs_len);
    for _ in 0..longs_len {
        longs.push(r.read_u64()?);
    }

    let mut arr = Box::new([0u32; 4096]);
    let mask = (1u64 << eff_bpe) - 1;
    for i in 0..4096usize {
        let raw = longs.get(i / epl).map_or(0, |&w| {
            ((w >> ((i % epl) * eff_bpe as usize)) & mask) as u32
        });
        arr[i] = match &palette {
            Some(p) => p.get(raw as usize).copied().unwrap_or(0),
            None => raw,
        };
    }
    Ok(ChunkSection::Full(arr))
}

fn skip_biome_paletted(r: &mut PacketReader<'_>, has_len: bool) -> Result<()> {
    let bpe = r.read_u8()?;
    if bpe == 0 {
        let _ = r.read_varint()?;
        if has_len {
            let n = r.read_varint()?;
            if !(0..=1024).contains(&n) {
                return Err(String::from("biome_len"));
            }
            if n > 0 {
                r.skip((n as usize) * 8)?;
            }
        }
        return Ok(());
    }
    if bpe > 32 {
        return Err(String::from("biome_bpe"));
    }
    if bpe <= 3 {
        let plen = r.read_varint()?;
        if !(0..=1024).contains(&plen) {
            return Err(String::from("biome_pal"));
        }
        for _ in 0..plen {
            let _ = r.read_varint()?;
        }
    }
    let epl = 64usize / (bpe as usize);
    let expected = 64usize.div_ceil(epl);
    let longs_len = if has_len {
        let n = r.read_varint()?;
        if !(0..=1024).contains(&n) {
            return Err(String::from("biome_longs"));
        }
        n as usize
    } else {
        expected
    };
    if longs_len > 0 {
        r.skip(longs_len * 8)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::codec::PacketWriter;

    #[test]
    fn test_decode_chunk_both_pre_and_post_1_21_5() {
        let mut w769 = World::new(769);
        w769.set_dimension_bounds(0, 32);
        let mut cd = PacketWriter::new();
        cd.write_i16(4096);
        cd.write_u8(0);
        cd.write_varint(1);
        cd.write_varint(0);
        cd.write_u8(0);
        cd.write_varint(0);
        cd.write_varint(0);
        cd.write_i16(0);
        cd.write_u8(0);
        cd.write_varint(0);
        cd.write_varint(0);
        cd.write_u8(0);
        cd.write_varint(0);
        cd.write_varint(0);
        let mut pkt769 = PacketWriter::new();
        pkt769.write_i32(2);
        pkt769.write_i32(-3);
        pkt769.write_u8(10);
        pkt769.write_u8(0);
        pkt769.write_byte_array(&cd.into_bytes());
        w769.decode_chunk_packet(&pkt769.into_bytes()).unwrap();
        assert_eq!(w769.get_block_state(BlockPos::new(32, 0, -48)), 1);
        assert_eq!(w769.get_block_state(BlockPos::new(32, 16, -48)), 0);

        let mut w774 = World::new(774);
        w774.set_dimension_bounds(0, 32);
        let mut cd_774 = PacketWriter::new();
        cd_774.write_i16(4096);
        cd_774.write_u8(0);
        cd_774.write_varint(1);
        cd_774.write_u8(0);
        cd_774.write_varint(0);
        cd_774.write_i16(0);
        cd_774.write_u8(0);
        cd_774.write_varint(0);
        cd_774.write_u8(0);
        cd_774.write_varint(0);
        let mut pkt774 = PacketWriter::new();
        pkt774.write_i32(3);
        pkt774.write_i32(4);
        pkt774.write_varint(0);
        pkt774.write_byte_array(&cd_774.into_bytes());
        w774.decode_chunk_packet(&pkt774.into_bytes()).unwrap();
        assert_eq!(w774.get_block_state(BlockPos::new(48, 15, 64)), 1);
        assert_eq!(w774.get_block_state(BlockPos::new(48, 16, 64)), 0);

        // MC 26.1+ (775..=777) ChunkSectionType26_1: nonAirBlocksCount(i16) + fluidCount(i16)
        let mut w776 = World::new(776);
        w776.set_dimension_bounds(0, 32);
        let mut cd2 = PacketWriter::new();
        cd2.write_i16(4096);
        cd2.write_i16(128);
        cd2.write_u8(0);
        cd2.write_varint(1);
        cd2.write_u8(0);
        cd2.write_varint(0);
        cd2.write_i16(0);
        cd2.write_i16(0);
        cd2.write_u8(0);
        cd2.write_varint(0);
        cd2.write_u8(0);
        cd2.write_varint(0);
        let mut pkt776 = PacketWriter::new();
        pkt776.write_i32(5);
        pkt776.write_i32(7);
        pkt776.write_varint(0);
        pkt776.write_byte_array(&cd2.into_bytes());
        w776.decode_chunk_packet(&pkt776.into_bytes()).unwrap();
        assert_eq!(w776.get_block_state(BlockPos::new(80, 15, 112)), 1);
        assert_eq!(w776.get_block_state(BlockPos::new(80, 16, 112)), 0);
    }
}

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::windows_api::win32::Mutex;
use crate::windows_api::zlib::zlib_decompress;

static RAW_WORLD_DATA: &[u8] = include_bytes!("world_data.bin.zlib");

pub const FLAG_IS_AIR: u16 = 1 << 0;
pub const FLAG_IS_FULL_CUBE: u16 = 1 << 1;
pub const FLAG_IS_EMPTY_SHAPE: u16 = 1 << 2;
pub const FLAG_CLIMBABLE: u16 = 1 << 3;
pub const FLAG_SCAFFOLDING: u16 = 1 << 4;
pub const FLAG_COBWEB: u16 = 1 << 5;
pub const FLAG_SWEET_BERRY: u16 = 1 << 6;
pub const FLAG_POWDER_SNOW: u16 = 1 << 7;
pub const FLAG_SLIME_BOUNCE: u16 = 1 << 8;
pub const FLAG_BED_BOUNCE: u16 = 1 << 9;
pub const FLAG_BUBBLE_UP: u16 = 1 << 10;
pub const FLAG_BUBBLE_DOWN: u16 = 1 << 11;
pub const FLAG_ICE: u16 = 1 << 12;
pub const FLAG_BLOCKS_MOTION: u16 = 1 << 13;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluidKind {
    Empty = 0,
    Water = 1,
    Lava = 2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FluidInfo {
    pub kind: FluidKind,
    pub amount: u8,
    pub falling: bool,
}

impl FluidInfo {
    pub const EMPTY: Self = Self {
        kind: FluidKind::Empty,
        amount: 0,
        falling: false,
    };
    pub fn is_empty(self) -> bool {
        self.kind == FluidKind::Empty || self.amount == 0
    }
    pub fn own_height(self) -> f32 {
        if self.is_empty() {
            0.0
        } else {
            self.amount as f32 / 9.0
        }
    }
    pub fn affects_flow(self, other: FluidInfo) -> bool {
        other.is_empty() || other.kind == self.kind
    }
}

#[derive(Debug, Clone, Copy)]
pub struct BlockPhysicsEntry {
    pub shape_id: u16,
    pub flags: u16,
    pub packed_fsj: u8,
    pub fluid_packed: u8,
}

impl BlockPhysicsEntry {
    pub const AIR: Self = Self {
        shape_id: 0,
        flags: FLAG_IS_AIR | FLAG_IS_EMPTY_SHAPE,
        packed_fsj: 0,
        fluid_packed: 0,
    };
    #[inline]
    pub fn is_air(self) -> bool {
        (self.flags & FLAG_IS_AIR) != 0
    }
    #[inline]
    pub fn is_full_cube(self) -> bool {
        (self.flags & FLAG_IS_FULL_CUBE) != 0
    }
    #[inline]
    pub fn is_empty_shape(self) -> bool {
        (self.flags & FLAG_IS_EMPTY_SHAPE) != 0
    }
    #[inline]
    pub fn is_climbable(self) -> bool {
        (self.flags & FLAG_CLIMBABLE) != 0
    }
    #[inline]
    pub fn is_scaffolding(self) -> bool {
        (self.flags & FLAG_SCAFFOLDING) != 0
    }
    #[inline]
    pub fn is_cobweb(self) -> bool {
        (self.flags & FLAG_COBWEB) != 0
    }
    #[inline]
    pub fn is_sweet_berry_bush(self) -> bool {
        (self.flags & FLAG_SWEET_BERRY) != 0
    }
    #[inline]
    pub fn is_powder_snow(self) -> bool {
        (self.flags & FLAG_POWDER_SNOW) != 0
    }
    #[inline]
    pub fn is_slime_block(self) -> bool {
        (self.flags & FLAG_SLIME_BOUNCE) != 0
    }
    #[inline]
    pub fn is_bed(self) -> bool {
        (self.flags & FLAG_BED_BOUNCE) != 0
    }
    #[inline]
    pub fn is_bubble_up(self) -> bool {
        (self.flags & FLAG_BUBBLE_UP) != 0
    }
    #[inline]
    pub fn is_bubble_down(self) -> bool {
        (self.flags & FLAG_BUBBLE_DOWN) != 0
    }
    #[inline]
    pub fn is_ice(self) -> bool {
        (self.flags & FLAG_ICE) != 0
    }
    #[inline]
    pub fn blocks_motion(self) -> bool {
        (self.flags & FLAG_BLOCKS_MOTION) != 0
    }

    #[inline]
    pub fn friction(self) -> f32 {
        match (self.packed_fsj >> 4) & 0x3 {
            1 => 0.8,
            2 => 0.98,
            3 => 0.989,
            _ => 0.6,
        }
    }
    #[inline]
    pub fn speed_factor(self) -> f32 {
        if ((self.packed_fsj >> 2) & 0x3) == 1 {
            0.4
        } else {
            1.0
        }
    }
    #[inline]
    pub fn jump_factor(self) -> f32 {
        if (self.packed_fsj & 0x3) == 1 {
            0.5
        } else {
            1.0
        }
    }
    #[inline]
    pub fn fluid(self) -> FluidInfo {
        let kind = match self.fluid_packed & 0x3 {
            1 => FluidKind::Water,
            2 => FluidKind::Lava,
            _ => return FluidInfo::EMPTY,
        };
        FluidInfo {
            kind,
            amount: (self.fluid_packed >> 2) & 0xF,
            falling: ((self.fluid_packed >> 6) & 0x1) != 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct FoodInfo {
    pub item_id: u16,
    pub effective_quality_x10: u16,
    pub fast_eat: bool,
}

pub struct VersionRegistry {
    pub protocol: i32,
    state_tbl_idx: usize,
    food_tbl_idx: usize,
}

impl VersionRegistry {
    #[inline]
    pub fn block_entry(&self, state_id: u32) -> BlockPhysicsEntry {
        let db = world_data();
        db.state_tables[self.state_tbl_idx]
            .get(state_id as usize)
            .and_then(|&idx| db.entries.get(idx as usize).copied())
            .unwrap_or(BlockPhysicsEntry::AIR)
    }

    #[inline]
    pub fn shape_boxes(&self, shape_id: u16) -> &[[f64; 6]] {
        let db = world_data();
        db.shapes
            .get(shape_id as usize)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    #[cfg(test)]
    #[inline]
    pub fn total_block_states(&self) -> usize {
        world_data().state_tables[self.state_tbl_idx].len()
    }

    #[inline]
    pub fn food_info(&self, item_id: i32) -> Option<FoodInfo> {
        if item_id < 0 || item_id > u16::MAX as i32 {
            return None;
        }
        let target = item_id as u16;
        let tbl = &world_data().food_tables[self.food_tbl_idx];
        tbl.binary_search_by_key(&target, |f| f.item_id)
            .ok()
            .map(|i| tbl[i])
    }
}

pub struct WorldDataDb {
    pub shapes: Vec<Vec<[f64; 6]>>,
    pub entries: Vec<BlockPhysicsEntry>,
    pub state_tables: Vec<Vec<u16>>,
    pub food_tables: Vec<Vec<FoodInfo>>,
    pub versions: Vec<VersionRegistry>,
}

impl WorldDataDb {
    pub fn for_protocol(&self, protocol: i32) -> &VersionRegistry {
        self.versions
            .iter()
            .find(|v| v.protocol == protocol)
            .unwrap_or_else(|| self.versions.last().unwrap())
    }
}

static DB_PTR: AtomicPtr<WorldDataDb> = AtomicPtr::new(core::ptr::null_mut());
static DB_LOCK: Mutex<()> = Mutex::new(());

pub fn world_data() -> &'static WorldDataDb {
    let p = DB_PTR.load(Ordering::Acquire);
    if !p.is_null() {
        return unsafe { &*p };
    }
    let _g = DB_LOCK.lock();
    let p = DB_PTR.load(Ordering::Acquire);
    if !p.is_null() {
        return unsafe { &*p };
    }
    let db = Box::into_raw(Box::new(load_world_data()));
    DB_PTR.store(db, Ordering::Release);
    unsafe { &*db }
}

fn load_world_data() -> WorldDataDb {
    let raw = zlib_decompress(RAW_WORLD_DATA).unwrap();
    let mut pos = 4usize; // skip "MCF2"

    let read_u8 = |p: &mut usize| -> u8 {
        let v = raw[*p];
        *p += 1;
        v
    };
    let read_u16 = |p: &mut usize| -> u16 {
        let v = u16::from_le_bytes([raw[*p], raw[*p + 1]]);
        *p += 2;
        v
    };
    let read_vi = |p: &mut usize| -> usize {
        let mut val = 0usize;
        let mut shift = 0u32;
        loop {
            let b = raw[*p];
            *p += 1;
            val |= ((b & 0x7F) as usize) << shift;
            if (b & 0x80) == 0 {
                return val;
            }
            shift += 7;
        }
    };

    let shape_count = read_vi(&mut pos);
    let mut shapes = Vec::with_capacity(shape_count);
    for _ in 0..shape_count {
        let n = read_u8(&mut pos) as usize;
        let mut boxes = Vec::with_capacity(n);
        for _ in 0..n {
            let mut b = [0.0f64; 6];
            for item in &mut b {
                *item = read_u8(&mut pos) as f64 / 32.0;
            }
            boxes.push(b);
        }
        shapes.push(boxes);
    }

    let entry_count = read_vi(&mut pos);
    let mut entries = Vec::with_capacity(entry_count);
    for _ in 0..entry_count {
        let shape_id = read_u16(&mut pos);
        let flags = read_u16(&mut pos);
        let packed_fsj = read_u8(&mut pos);
        let fluid_packed = read_u8(&mut pos);
        entries.push(BlockPhysicsEntry {
            shape_id,
            flags,
            packed_fsj,
            fluid_packed,
        });
    }

    let st_count = read_vi(&mut pos);
    let mut state_tables = Vec::with_capacity(st_count);
    for _ in 0..st_count {
        let n_states = read_vi(&mut pos);
        let n_rle = read_vi(&mut pos);
        let mut tbl = Vec::with_capacity(n_states);
        for _ in 0..n_rle {
            let eid = read_vi(&mut pos) as u16;
            let run = read_vi(&mut pos);
            tbl.resize(tbl.len() + run, eid);
        }
        state_tables.push(tbl);
    }

    let ft_count = read_vi(&mut pos);
    let mut food_tables = Vec::with_capacity(ft_count);
    for _ in 0..ft_count {
        let n = read_vi(&mut pos);
        let mut foods = Vec::with_capacity(n);
        for _ in 0..n {
            let item_id = read_vi(&mut pos) as u16;
            let eff = read_vi(&mut pos) as u16;
            let fast = read_u8(&mut pos) != 0;
            foods.push(FoodInfo {
                item_id,
                effective_quality_x10: eff,
                fast_eat: fast,
            });
        }
        food_tables.push(foods);
    }

    let ver_count = read_u8(&mut pos) as usize;
    let mut versions = Vec::with_capacity(ver_count);
    for _ in 0..ver_count {
        let proto = read_u16(&mut pos) as i32;
        let state_tbl_idx = read_u8(&mut pos) as usize;
        let food_tbl_idx = read_u8(&mut pos) as usize;
        versions.push(VersionRegistry {
            protocol: proto,
            state_tbl_idx,
            food_tbl_idx,
        });
    }

    WorldDataDb {
        shapes,
        entries,
        state_tables,
        food_tables,
        versions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::version::ProtocolVersion;

    #[test]
    fn test_all_15_protocols_loaded() {
        let db = world_data();
        for &p in ProtocolVersion::all_protocols() {
            let reg = db.for_protocol(p);
            assert_eq!(reg.protocol, p);
            assert!(reg.total_block_states() > 20_000, "proto={p}");
            assert!(reg.block_entry(0).is_air(), "proto={p}");
            let stone = reg.block_entry(1);
            assert!(stone.is_full_cube(), "proto={p}");
            assert!((stone.friction() - 0.6).abs() < 1e-6);
        }
    }
}

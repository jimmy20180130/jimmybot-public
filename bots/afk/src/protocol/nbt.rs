use alloc::string::String;
use alloc::vec::Vec;

use super::codec::PacketReader;

type Result<T> = core::result::Result<T, String>;

/// A list or array length comes from the server, so it only sizes the first allocation up to this; a forged
/// length then fails on EOF instead of reserving gigabytes
const MAX_PREALLOCATED_ITEMS: usize = 4096;
/// Deeper nesting than this is malformed or hostile, and stops the recursion before the stack runs out
const MAX_DEPTH: usize = 512;

#[derive(Debug, Clone, PartialEq)]
pub enum NbtTag {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    List(Vec<NbtTag>),
    Compound(Vec<(String, NbtTag)>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl NbtTag {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            NbtTag::String(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            NbtTag::Byte(v) => Some(*v as i32),
            NbtTag::Short(v) => Some(*v as i32),
            NbtTag::Int(v) => Some(*v),
            NbtTag::Long(v) => Some(*v as i32),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            NbtTag::Byte(v) => Some(*v != 0),
            _ => None,
        }
    }
    pub fn get(&self, key: &str) -> Option<&NbtTag> {
        match self {
            NbtTag::Compound(v) => v.iter().find(|(k, _)| k == key).map(|(_, val)| val),
            _ => None,
        }
    }
}

pub fn read_nbt(r: &mut PacketReader<'_>, network_nameless: bool) -> Result<NbtTag> {
    let tag_type = r.read_u8()?;
    if tag_type == 0 {
        return Ok(NbtTag::End);
    }
    if !network_nameless {
        let _ = read_nbt_string(r)?;
    }
    read_payload(r, tag_type, 0)
}

fn read_nbt_string(r: &mut PacketReader<'_>) -> Result<String> {
    let len = r.read_u16()? as usize;
    let bytes = r.read_bytes(len)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_payload(r: &mut PacketReader<'_>, tag_type: u8, depth: usize) -> Result<NbtTag> {
    if depth > MAX_DEPTH {
        return Err(String::from("nbt"));
    }
    Ok(match tag_type {
        0 => NbtTag::End,
        1 => NbtTag::Byte(r.read_i8()?),
        2 => NbtTag::Short(r.read_i16()?),
        3 => NbtTag::Int(r.read_i32()?),
        4 => NbtTag::Long(r.read_i64()?),
        5 => NbtTag::Float(r.read_f32()?),
        6 => NbtTag::Double(r.read_f64()?),
        7 => {
            let len = r.read_i32()?;
            if len < 0 {
                return Err(String::from("nbt"));
            }
            let bytes = r.read_bytes(len as usize)?;
            NbtTag::ByteArray(bytes.into_iter().map(|b| b as i8).collect())
        }
        8 => NbtTag::String(read_nbt_string(r)?),
        9 => {
            let elem_type = r.read_u8()?;
            let len = r.read_i32()?;
            if len <= 0 {
                return Ok(NbtTag::List(Vec::new()));
            }
            if elem_type == 0 {
                // TAG_End consumes 0 bytes, so a non-empty list of TAG_End would loop without reading.
                return Err(String::from("nbt"));
            }
            let mut items = Vec::with_capacity((len as usize).min(MAX_PREALLOCATED_ITEMS));
            for _ in 0..len {
                items.push(read_payload(r, elem_type, depth + 1)?);
            }
            NbtTag::List(items)
        }
        10 => {
            let mut map = Vec::new();
            loop {
                let child = r.read_u8()?;
                if child == 0 {
                    break;
                }
                let name = read_nbt_string(r)?;
                let val = read_payload(r, child, depth + 1)?;
                map.push((name, val));
            }
            NbtTag::Compound(map)
        }
        11 => NbtTag::IntArray(read_array(r, |r| r.read_i32())?),
        12 => NbtTag::LongArray(read_array(r, |r| r.read_i64())?),
        _ => return Err(String::from("nbt")),
    })
}

fn read_array<T>(
    r: &mut PacketReader<'_>,
    read_one: impl Fn(&mut PacketReader<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let len = r.read_i32()?;
    if len < 0 {
        return Err(String::from("nbt"));
    }
    let mut arr = Vec::with_capacity((len as usize).min(MAX_PREALLOCATED_ITEMS));
    for _ in 0..len {
        arr.push(read_one(r)?);
    }
    Ok(arr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_nbt_list_of_end_rejected() {
        let payload = [9u8, 0, 0x00, 0x00, 0x00, 0x10];
        assert!(read_nbt(&mut PacketReader::new(&payload), true).is_err());
        let huge = [9u8, 0, 0x7F, 0xFF, 0xFF, 0xFF];
        assert!(read_nbt(&mut PacketReader::new(&huge), true).is_err());
    }

    use proptest::prelude::*;

    proptest! {
        // Biased toward compound and list headers so the bytes reach nested payloads, not just tag type errors
        #[test]
        fn prop_nbt_never_panics(
            head in prop::sample::select(&[9u8, 10][..]),
            bytes in prop::collection::vec(prop_oneof![0u8..=12, any::<u8>()], 0..256),
            nameless in any::<bool>(),
        ) {
            let mut input = vec![head];
            input.extend_from_slice(&bytes);
            let _ = read_nbt(&mut PacketReader::new(&input), nameless);
            let _ = read_nbt(&mut PacketReader::new(&bytes), nameless);
        }
    }
}

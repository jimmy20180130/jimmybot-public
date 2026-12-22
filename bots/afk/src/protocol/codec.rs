use alloc::string::String;
use alloc::vec::Vec;

type Result<T> = core::result::Result<T, String>;

/// 2 MiB: far above any vanilla string field, so only a malformed or hostile length hits it
pub const MAX_STRING_BYTES: i32 = 2_097_152;

pub struct PacketReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> PacketReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }
    pub fn remaining_slice(&self) -> &'a [u8] {
        &self.data[self.pos.min(self.data.len())..]
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        if self.remaining() < n {
            return Err(String::from("eof"));
        }
        self.pos += n;
        Ok(())
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N]> {
        if self.remaining() < N {
            return Err(String::from("eof"));
        }
        let mut arr = [0u8; N];
        arr.copy_from_slice(&self.data[self.pos..self.pos + N]);
        self.pos += N;
        Ok(arr)
    }

    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    pub fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_u8()? as i8)
    }
    pub fn read_bool(&mut self) -> Result<bool> {
        Ok(self.read_u8()? != 0)
    }
    pub fn read_i16(&mut self) -> Result<i16> {
        Ok(i16::from_be_bytes(self.take::<2>()?))
    }
    pub fn read_u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take::<2>()?))
    }
    pub fn read_i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.take::<4>()?))
    }
    pub fn read_i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.take::<8>()?))
    }
    pub fn read_u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.take::<8>()?))
    }
    pub fn read_f32(&mut self) -> Result<f32> {
        Ok(f32::from_be_bytes(self.take::<4>()?))
    }
    pub fn read_f64(&mut self) -> Result<f64> {
        Ok(f64::from_be_bytes(self.take::<8>()?))
    }

    pub fn read_varint(&mut self) -> Result<i32> {
        let mut value = 0i32;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            value |= ((byte & 0x7F) as i32) << shift;
            if (byte & 0x80) == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift >= 35 {
                return Err(String::from("vi"));
            }
        }
    }

    pub fn read_varlong(&mut self) -> Result<i64> {
        let mut value = 0i64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            value |= ((byte & 0x7F) as i64) << shift;
            if (byte & 0x80) == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift >= 70 {
                return Err(String::from("vl"));
            }
        }
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<Vec<u8>> {
        if len > self.remaining() {
            return Err(String::from("eof"));
        }
        let out = self.data[self.pos..self.pos + len].to_vec();
        self.pos += len;
        Ok(out)
    }

    pub fn read_byte_array(&mut self) -> Result<Vec<u8>> {
        let len = self.read_varint()?;
        if len < 0 {
            return Err(String::from("len"));
        }
        self.read_bytes(len as usize)
    }

    pub fn read_string(&mut self) -> Result<String> {
        let len = self.read_varint()?;
        if !(0..=MAX_STRING_BYTES).contains(&len) {
            return Err(String::from("str"));
        }
        let bytes = self.read_bytes(len as usize)?;
        String::from_utf8(bytes).map_err(|_| String::from("utf8"))
    }

    pub fn read_uuid(&mut self) -> Result<[u8; 16]> {
        self.take::<16>()
    }

    pub fn read_block_pos(&mut self) -> Result<(i32, i32, i32)> {
        let val = self.read_i64()?;
        Ok((
            (val >> 38) as i32,
            ((val << 52) >> 52) as i32,
            ((val << 26) >> 38) as i32,
        ))
    }

    pub fn read_lp_vec3(&mut self) -> Result<(f64, f64, f64)> {
        let lowest = self.read_u8()?;
        if lowest == 0 {
            return Ok((0.0, 0.0, 0.0));
        }
        let middle = self.read_u8()?;
        let highest = self.read_i32()? as u32 as u64;
        let packed = (highest << 16) | ((middle as u64) << 8) | (lowest as u64);
        let mut scale = (lowest & 0x03) as u64;
        if (lowest & 0x04) != 0 {
            scale |= ((self.read_varint()? as u32) as u64) << 2;
        }
        let unpack =
            |bits: u64| -> f64 { (((bits & 32767) as f64) * 2.0 / 32766.0 - 1.0).clamp(-1.0, 1.0) };
        let sf = scale as f64;
        Ok((
            unpack(packed >> 3) * sf,
            unpack(packed >> 18) * sf,
            unpack(packed >> 33) * sf,
        ))
    }
}

#[derive(Default, Clone)]
pub struct PacketWriter {
    pub buf: Vec<u8>,
}

impl PacketWriter {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }
    pub fn with_id(packet_id: i32) -> Self {
        let mut w = Self::new();
        w.write_varint(packet_id);
        w
    }
    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    pub fn write_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }
    pub fn write_i16(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }
    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }
    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }
    pub fn write_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }
    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }
    pub fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn write_varint(&mut self, v: i32) {
        let mut val = v as u32;
        loop {
            if (val & !0x7F) == 0 {
                self.buf.push(val as u8);
                return;
            }
            self.buf.push(((val & 0x7F) | 0x80) as u8);
            val >>= 7;
        }
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }
    pub fn write_byte_array(&mut self, bytes: &[u8]) {
        self.write_varint(bytes.len() as i32);
        self.buf.extend_from_slice(bytes);
    }
    pub fn write_string(&mut self, s: &str) {
        self.write_varint(s.len() as i32);
        self.buf.extend_from_slice(s.as_bytes());
    }
    pub fn write_uuid(&mut self, uuid: [u8; 16]) {
        self.buf.extend_from_slice(&uuid);
    }
    pub fn write_block_pos(&mut self, x: i32, y: i32, z: i32) {
        let val = (((x as i64) & 0x3FF_FFFF) << 38)
            | (((z as i64) & 0x3FF_FFFF) << 12)
            | ((y as i64) & 0xFFF);
        self.write_i64(val);
    }
    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

pub fn encode_varint(v: i32) -> Vec<u8> {
    let mut w = PacketWriter::new();
    w.write_varint(v);
    w.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_varint_roundtrip() {
        for v in [
            0,
            1,
            127,
            128,
            255,
            25565,
            2097151,
            i32::MAX,
            -1,
            -2147483648,
        ] {
            let mut w = PacketWriter::new();
            w.write_varint(v);
            let bytes = w.into_bytes();
            assert_eq!(PacketReader::new(&bytes).read_varint().unwrap(), v);
        }
    }

    #[test]
    fn test_block_pos_roundtrip() {
        for (x, y, z) in [(0, 0, 0), (1234, -64, -5678), (-30000000, 319, 30000000)] {
            let mut w = PacketWriter::new();
            w.write_block_pos(x, y, z);
            let bytes = w.into_bytes();
            assert_eq!(
                PacketReader::new(&bytes).read_block_pos().unwrap(),
                (x, y, z)
            );
        }
    }

    #[test]
    fn test_string_at_the_cap_is_read() {
        let s = "a".repeat(MAX_STRING_BYTES as usize);
        let mut w = PacketWriter::new();
        w.write_string(&s);
        let bytes = w.into_bytes();
        assert_eq!(
            PacketReader::new(&bytes).read_string().map(|r| r.len()),
            Ok(s.len())
        );
    }

    use proptest::prelude::*;

    /// The writer the bot lacks (it only reads VarLongs): 7 bits per byte, low group first
    fn encode_varlong(v: i64) -> Vec<u8> {
        let mut v = v as u64;
        let mut out = Vec::new();
        while v > 0x7F {
            out.push((v as u8 & 0x7F) | 0x80);
            v >>= 7;
        }
        out.push(v as u8);
        out
    }

    proptest! {
        #[test]
        fn prop_varints_round_trip(v in any::<i32>(), l in any::<i64>()) {
            let bytes = encode_varint(v);
            prop_assert!(bytes.len() <= 5);
            let mut r = PacketReader::new(&bytes);
            prop_assert_eq!(r.read_varint(), Ok(v));
            prop_assert_eq!(r.remaining(), 0);

            let bytes = encode_varlong(l);
            let mut r = PacketReader::new(&bytes);
            prop_assert_eq!(r.read_varlong(), Ok(l));
            prop_assert_eq!(r.remaining(), 0);
        }

        #[test]
        fn prop_strings_round_trip(s in ".{0,200}") {
            let mut w = PacketWriter::new();
            w.write_string(&s);
            let bytes = w.into_bytes();
            let mut r = PacketReader::new(&bytes);
            prop_assert_eq!(r.read_string(), Ok(s));
            prop_assert_eq!(r.remaining(), 0);
        }

        #[test]
        fn prop_string_length_outside_the_cap_is_rejected(
            len in prop_oneof![MAX_STRING_BYTES + 1..=i32::MAX, i32::MIN..0],
            tail in prop::collection::vec(any::<u8>(), 0..16),
        ) {
            let mut bytes = encode_varint(len);
            bytes.extend_from_slice(&tail);
            // The cap's own error, not "eof": a missing cap would also fail on these short inputs
            prop_assert_eq!(PacketReader::new(&bytes).read_string(), Err(String::from("str")));
        }

        #[test]
        fn prop_reader_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..32)) {
            let _ = PacketReader::new(&bytes).read_varint();
            let _ = PacketReader::new(&bytes).read_varlong();
            let _ = PacketReader::new(&bytes).read_string();
            let _ = PacketReader::new(&bytes).read_byte_array();
            let _ = PacketReader::new(&bytes).read_lp_vec3();
        }
    }
}

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const DEFAULT_MAX_DECOMPRESS: usize = 16 * 1024 * 1024;

pub fn zlib_decompress(input: &[u8]) -> Result<Vec<u8>, String> {
    zlib_decompress_capped(input, DEFAULT_MAX_DECOMPRESS)
}

pub fn zlib_decompress_capped(input: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if input.len() < 6 {
        return Err(String::from("zlib short"));
    }
    let cmf = input[0];
    let flg = input[1];
    if (cmf & 0x0F) != 8 || (((cmf as u16) << 8) | (flg as u16)) % 31 != 0 {
        return Err(String::from("zlib hdr"));
    }
    let start = if (flg & 0x20) != 0 { 6 } else { 2 };
    if start >= input.len() {
        return Err(String::from("zlib trunc"));
    }
    inflate(&input[start..], max_out)
}

pub fn zlib_compress_stored(data: &[u8]) -> Vec<u8> {
    let blocks = ((data.len() + 65534) / 65535).max(1);
    let mut out = Vec::with_capacity(2 + data.len() + blocks * 5 + 4);
    out.push(0x78);
    out.push(0x01);
    if data.is_empty() {
        out.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    } else {
        let mut off = 0usize;
        while off < data.len() {
            let len = (data.len() - off).min(65535);
            out.push(if off + len >= data.len() { 0x01 } else { 0x00 });
            let l16 = len as u16;
            out.extend_from_slice(&l16.to_le_bytes());
            out.extend_from_slice(&(!l16).to_le_bytes());
            out.extend_from_slice(&data[off..off + len]);
            off += len;
        }
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD;
        b = (b + a) % MOD;
    }
    (b << 16) | a
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            bits: 0,
        }
    }
    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        while self.bits < n {
            if self.pos >= self.data.len() {
                return Err(String::from("eof"));
            }
            self.buf |= (self.data[self.pos] as u64) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
        let v = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.bits -= n;
        Ok(v)
    }
    fn align_byte(&mut self) {
        let d = self.bits & 7;
        self.buf >>= d;
        self.bits -= d;
    }
    fn read_u16(&mut self) -> Result<u16, String> {
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
    max_bits: u32,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        let mut max_bits = 0u32;
        for &l in lengths {
            if l > 15 {
                return Err(String::from("huff"));
            }
            if l > 0 {
                counts[l as usize] += 1;
                if (l as u32) > max_bits {
                    max_bits = l as u32;
                }
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for b in 1..16 {
            offsets[b] = total;
            total += counts[b];
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize] as usize;
                offsets[l as usize] += 1;
                symbols[idx] = sym as u16;
            }
        }
        Ok(Self {
            counts,
            symbols,
            max_bits,
        })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, String> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=self.max_bits as usize {
            code |= br.read_bits(1)? as i32;
            let cnt = self.counts[len] as i32;
            if code - cnt < first {
                let sym_idx = index + (code - first);
                if sym_idx < 0 {
                    return Err(String::from("huff"));
                }
                return self
                    .symbols
                    .get(sym_idx as usize)
                    .copied()
                    .ok_or_else(|| String::from("huff"));
            }
            index += cnt;
            first = (first + cnt) << 1;
            code <<= 1;
        }
        Err(String::from("huff"))
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn inflate(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let mut br = BitReader::new(data);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16()?;
                let nlen = br.read_u16()?;
                if len != !nlen {
                    return Err(String::from("stored"));
                }
                if len as usize > max_out.saturating_sub(out.len()) {
                    return Err(String::from("zlib cap"));
                }
                for _ in 0..len {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 => {
                let mut ll = [0u8; 288];
                ll[0..144].fill(8);
                ll[144..256].fill(9);
                ll[256..280].fill(7);
                ll[280..288].fill(8);
                let dl = [5u8; 32];
                decode_huff(
                    &mut br,
                    &HuffTable::build(&ll)?,
                    &HuffTable::build(&dl)?,
                    &mut out,
                    max_out,
                )?;
            }
            2 => {
                let hlit = br.read_bits(5)? as usize + 257;
                let hdist = br.read_bits(5)? as usize + 1;
                let hclen = br.read_bits(4)? as usize + 4;
                let mut cl = [0u8; 19];
                for i in 0..hclen {
                    cl[CL_ORDER[i]] = br.read_bits(3)? as u8;
                }
                let ct = HuffTable::build(&cl)?;
                let total = hlit + hdist;
                let mut lens = Vec::with_capacity(total);
                while lens.len() < total {
                    let sym = ct.decode(&mut br)?;
                    match sym {
                        0..=15 => lens.push(sym as u8),
                        16 => {
                            let prev = *lens.last().ok_or_else(|| String::from("rle"))?;
                            let rep = br.read_bits(2)? as usize + 3;
                            if lens.len() + rep > total {
                                return Err(String::from("rle"));
                            }
                            lens.resize(lens.len() + rep, prev);
                        }
                        17 => {
                            let rep = br.read_bits(3)? as usize + 3;
                            if lens.len() + rep > total {
                                return Err(String::from("rle"));
                            }
                            lens.resize(lens.len() + rep, 0);
                        }
                        18 => {
                            let rep = br.read_bits(7)? as usize + 11;
                            if lens.len() + rep > total {
                                return Err(String::from("rle"));
                            }
                            lens.resize(lens.len() + rep, 0);
                        }
                        _ => return Err(String::from("cl")),
                    }
                }
                decode_huff(
                    &mut br,
                    &HuffTable::build(&lens[..hlit])?,
                    &HuffTable::build(&lens[hlit..total])?,
                    &mut out,
                    max_out,
                )?;
            }
            _ => return Err(String::from("btype")),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

fn decode_huff(
    br: &mut BitReader<'_>,
    lt: &HuffTable,
    dt: &HuffTable,
    out: &mut Vec<u8>,
    max_out: usize,
) -> Result<(), String> {
    loop {
        let sym = lt.decode(br)?;
        if sym < 256 {
            if out.len() >= max_out {
                return Err(String::from("zlib cap"));
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let lidx = (sym - 257) as usize;
            if lidx >= 29 {
                return Err(String::from("len"));
            }
            let length = LEN_BASE[lidx] as usize + br.read_bits(LEN_EXTRA[lidx] as u32)? as usize;
            let dsym = dt.decode(br)? as usize;
            if dsym >= 30 {
                return Err(String::from("dist"));
            }
            let dist = DIST_BASE[dsym] as usize + br.read_bits(DIST_EXTRA[dsym] as u32)? as usize;
            if dist == 0 || dist > out.len() {
                return Err(String::from("dist"));
            }
            if length > max_out.saturating_sub(out.len()) {
                return Err(String::from("zlib cap"));
            }
            out.reserve(length);
            for _ in 0..length {
                let b = out[out.len() - dist];
                out.push(b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_zlib_roundtrip() {
        let src = b"Hello Minecraft 1.20 to 26.3 pure zero-crate zlib!".repeat(20);
        let z = zlib_compress_stored(&src);
        let dec = zlib_decompress(&z).unwrap();
        assert_eq!(dec, src);
        assert!(zlib_decompress_capped(&z, 64).is_err());
    }

    proptest! {
        // Lengths past 65535 split into several stored blocks; the bytes themselves do not matter
        #[test]
        fn prop_zlib_stored_round_trips_up_to_the_cap(len in 0usize..140_000, seed in any::<u8>(), slack in -2i64..=2) {
            let data: Vec<u8> = (0..len).map(|i| (i as u8) ^ seed).collect();
            let z = zlib_compress_stored(&data);
            prop_assert_eq!(zlib_decompress(&z), Ok(data));
            let cap = (len as i64 + slack).max(0) as usize;
            prop_assert_eq!(zlib_decompress_capped(&z, cap).is_ok(), len <= cap);
        }

        #[test]
        fn prop_zlib_never_panics(body in prop::collection::vec(any::<u8>(), 0..256)) {
            let mut z = vec![0x78, 0x9C];
            z.extend_from_slice(&body);
            let _ = zlib_decompress_capped(&z, 1 << 16);
        }
    }
}

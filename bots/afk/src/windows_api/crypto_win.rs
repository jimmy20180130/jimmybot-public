use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::ptr;

type NtStatus = i32;
type BCryptAlgHandle = *mut c_void;
type BCryptKeyHandle = *mut c_void;

const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
const BCRYPT_PAD_PKCS1: u32 = 0x0000_0002;
const BCRYPT_RSAPUBLIC_MAGIC: u32 = 0x3141_5352;

#[repr(C)]
struct BCryptRsaKeyBlob {
    magic: u32,
    bit_length: u32,
    cb_public_exp: u32,
    cb_modulus: u32,
    cb_prime1: u32,
    cb_prime2: u32,
}

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(h: BCryptAlgHandle, buf: *mut u8, len: u32, flags: u32) -> NtStatus;
    fn BCryptOpenAlgorithmProvider(
        ph: *mut BCryptAlgHandle,
        alg: *const u16,
        imp: *const u16,
        flags: u32,
    ) -> NtStatus;
    fn BCryptCloseAlgorithmProvider(h: BCryptAlgHandle, flags: u32) -> NtStatus;
    fn BCryptImportKeyPair(
        h: BCryptAlgHandle,
        imp: BCryptKeyHandle,
        ty: *const u16,
        pk: *mut BCryptKeyHandle,
        inp: *const u8,
        ilen: u32,
        flags: u32,
    ) -> NtStatus;
    fn BCryptDestroyKey(h: BCryptKeyHandle) -> NtStatus;
    fn BCryptEncrypt(
        h: BCryptKeyHandle,
        inp: *const u8,
        ilen: u32,
        pad: *const c_void,
        iv: *mut u8,
        ivl: u32,
        out: *mut u8,
        olen: u32,
        res: *mut u32,
        flags: u32,
    ) -> NtStatus;
}

fn fill_random(buf: &mut [u8]) -> bool {
    let status = unsafe {
        BCryptGenRandom(
            ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    status >= 0
}

/// The AES key of the session: a failed draw would leave it all zero, so it is an error instead
pub fn generate_shared_secret() -> Result<[u8; 16], String> {
    let mut key = [0u8; 16];
    if fill_random(&mut key) {
        Ok(key)
    } else {
        Err(String::from("無法產生加密金鑰"))
    }
}

/// Reconnect jitter only: a failed draw leaves 0, which just drops the jitter
pub fn random_u8() -> u8 {
    let mut b = [0u8; 1];
    fill_random(&mut b);
    b[0]
}

pub fn rsa_encrypt_der(spki_der: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    let (modulus, exponent) = parse_rsa_spki_der(spki_der)?;
    let header = BCryptRsaKeyBlob {
        magic: BCRYPT_RSAPUBLIC_MAGIC,
        bit_length: (modulus.len() * 8) as u32,
        cb_public_exp: exponent.len() as u32,
        cb_modulus: modulus.len() as u32,
        cb_prime1: 0,
        cb_prime2: 0,
    };
    let hdr = unsafe {
        core::slice::from_raw_parts(
            (&header as *const BCryptRsaKeyBlob) as *const u8,
            core::mem::size_of::<BCryptRsaKeyBlob>(),
        )
    };
    let mut blob = Vec::with_capacity(hdr.len() + exponent.len() + modulus.len());
    blob.extend_from_slice(hdr);
    blob.extend_from_slice(exponent);
    blob.extend_from_slice(modulus);

    let alg_w: [u16; 4] = [b'R' as u16, b'S' as u16, b'A' as u16, 0];
    let blob_w: [u16; 14] = [
        b'R' as u16,
        b'S' as u16,
        b'A' as u16,
        b'P' as u16,
        b'U' as u16,
        b'B' as u16,
        b'L' as u16,
        b'I' as u16,
        b'C' as u16,
        b'B' as u16,
        b'L' as u16,
        b'O' as u16,
        b'B' as u16,
        0,
    ];

    let mut h_alg: BCryptAlgHandle = ptr::null_mut();
    if unsafe { BCryptOpenAlgorithmProvider(&mut h_alg, alg_w.as_ptr(), ptr::null(), 0) } < 0 {
        return Err(String::from("BCrypt alg"));
    }
    let mut h_key: BCryptKeyHandle = ptr::null_mut();
    if unsafe {
        BCryptImportKeyPair(
            h_alg,
            ptr::null_mut(),
            blob_w.as_ptr(),
            &mut h_key,
            blob.as_ptr(),
            blob.len() as u32,
            0,
        )
    } < 0
    {
        unsafe { BCryptCloseAlgorithmProvider(h_alg, 0) };
        return Err(String::from("BCrypt import"));
    }

    let mut out_len = 0u32;
    let st1 = unsafe {
        BCryptEncrypt(
            h_key,
            data.as_ptr(),
            data.len() as u32,
            ptr::null(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            0,
            &mut out_len,
            BCRYPT_PAD_PKCS1,
        )
    };
    let mut out = vec![0u8; out_len as usize];
    let st2 = if st1 >= 0 {
        unsafe {
            BCryptEncrypt(
                h_key,
                data.as_ptr(),
                data.len() as u32,
                ptr::null(),
                ptr::null_mut(),
                0,
                out.as_mut_ptr(),
                out.len() as u32,
                &mut out_len,
                BCRYPT_PAD_PKCS1,
            )
        }
    } else {
        st1
    };
    unsafe {
        BCryptDestroyKey(h_key);
        BCryptCloseAlgorithmProvider(h_alg, 0);
    }
    if st2 < 0 {
        return Err(String::from("BCrypt enc"));
    }
    out.truncate(out_len as usize);
    Ok(out)
}

fn parse_rsa_spki_der(der: &[u8]) -> Result<(&[u8], &[u8]), String> {
    let (t, body, _) = der_tlv(der)?;
    if t != 0x30 {
        return Err(String::from("der"));
    }
    let (t, _, rest) = der_tlv(body)?;
    if t != 0x30 {
        return Err(String::from("der"));
    }
    let (t, bs, _) = der_tlv(rest)?;
    if t != 0x03 || bs.is_empty() || bs[0] != 0x00 {
        return Err(String::from("der"));
    }
    let (t, pk, _) = der_tlv(&bs[1..])?;
    if t != 0x30 {
        return Err(String::from("der"));
    }
    let (mt, mut m, rest2) = der_tlv(pk)?;
    let (et, mut e, _) = der_tlv(rest2)?;
    if mt != 0x02 || et != 0x02 {
        return Err(String::from("der"));
    }
    while m.len() > 1 && m[0] == 0 {
        m = &m[1..];
    }
    while e.len() > 1 && e[0] == 0 {
        e = &e[1..];
    }
    Ok((m, e))
}

fn der_tlv(buf: &[u8]) -> Result<(u8, &[u8], &[u8]), String> {
    if buf.len() < 2 {
        return Err(String::from("der"));
    }
    let tag = buf[0];
    let (len, hdr) = if (buf[1] & 0x80) == 0 {
        (buf[1] as usize, 2usize)
    } else {
        let n = (buf[1] & 0x7F) as usize;
        if n == 0 || n > 4 || buf.len() < 2 + n {
            return Err(String::from("der"));
        }
        let mut l = 0usize;
        for i in 0..n {
            l = (l << 8) | (buf[2 + i] as usize);
        }
        (l, 2 + n)
    };
    if buf.len() < hdr + len {
        return Err(String::from("der"));
    }
    Ok((tag, &buf[hdr..hdr + len], &buf[hdr + len..]))
}

pub fn sha1_digest(chunks: &[&[u8]]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let mut buf = Vec::new();
    for c in chunks {
        buf.extend_from_slice(c);
    }
    let bit_len = (buf.len() as u64) * 8;
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&bit_len.to_be_bytes());

    for block in buf.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w[i]);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for i in 0..5 {
        out[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

pub fn minecraft_server_hash(server_id: &str, shared_secret: &[u8], public_key: &[u8]) -> String {
    let mut hash = sha1_digest(&[server_id.as_bytes(), shared_secret, public_key]);
    let negative = (hash[0] & 0x80) != 0;
    if negative {
        let mut carry = true;
        for b in hash.iter_mut().rev() {
            let (res, c) = (!*b).overflowing_add(u8::from(carry));
            *b = res;
            carry = c;
        }
    }
    let mut hex = String::with_capacity(41);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in &hash {
        hex.push(HEX[(b >> 4) as usize] as char);
        hex.push(HEX[(b & 0xF) as usize] as char);
    }
    let trimmed = hex.trim_start_matches('0');
    let trimmed = if trimmed.is_empty() { "0" } else { trimmed };
    if negative {
        let mut out = String::with_capacity(trimmed.len() + 1);
        out.push('-');
        out.push_str(trimmed);
        out
    } else {
        String::from(trimmed)
    }
}

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];
const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ (((x >> 7) & 1) * 0x1b)
}

#[derive(Clone)]
pub struct Aes128Cfb8 {
    rk: [[u8; 16]; 11],
    iv: [u8; 16],
}

impl Aes128Cfb8 {
    pub fn new(key: &[u8; 16]) -> Self {
        let mut rk = [[0u8; 16]; 11];
        rk[0] = *key;
        for r in 0..10 {
            let p = rk[r];
            let mut n = [0u8; 16];
            n[0] = p[0] ^ SBOX[p[13] as usize] ^ RCON[r];
            n[1] = p[1] ^ SBOX[p[14] as usize];
            n[2] = p[2] ^ SBOX[p[15] as usize];
            n[3] = p[3] ^ SBOX[p[12] as usize];
            for i in 4..16 {
                n[i] = p[i] ^ n[i - 4];
            }
            rk[r + 1] = n;
        }
        Self { rk, iv: *key }
    }

    fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        for r in 1..=10 {
            for b in &mut s {
                *b = SBOX[*b as usize];
            }
            let t = s[1];
            s[1] = s[5];
            s[5] = s[9];
            s[9] = s[13];
            s[13] = t;
            s.swap(2, 10);
            s.swap(6, 14);
            let t = s[15];
            s[15] = s[11];
            s[11] = s[7];
            s[7] = s[3];
            s[3] = t;
            if r < 10 {
                for c in 0..4 {
                    let i = c * 4;
                    let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                    let t = a0 ^ a1 ^ a2 ^ a3;
                    s[i] ^= t ^ xtime(a0 ^ a1);
                    s[i + 1] ^= t ^ xtime(a1 ^ a2);
                    s[i + 2] ^= t ^ xtime(a2 ^ a3);
                    s[i + 3] ^= t ^ xtime(a3 ^ a0);
                }
            }
            for i in 0..16 {
                s[i] ^= self.rk[r][i];
            }
        }
        s
    }

    pub fn encrypt(&mut self, data: &mut [u8]) {
        for b in data.iter_mut() {
            let ct = *b ^ self.encrypt_block(&self.iv)[0];
            *b = ct;
            self.iv.copy_within(1..16, 0);
            self.iv[15] = ct;
        }
    }

    pub fn decrypt(&mut self, data: &mut [u8]) {
        for b in data.iter_mut() {
            let ct = *b;
            *b = ct ^ self.encrypt_block(&self.iv)[0];
            self.iv.copy_within(1..16, 0);
            self.iv[15] = ct;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fips_197_aes128_vector() {
        let key = [
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d,
            0x0e, 0x0f,
        ];
        let pt = [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ];
        let expected = [
            0x69, 0xc4, 0xe0, 0xd8, 0x6a, 0x7b, 0x04, 0x30, 0xd8, 0xcd, 0xb7, 0x80, 0x70, 0xb4,
            0xc5, 0x5a,
        ];
        assert_eq!(Aes128Cfb8::new(&key).encrypt_block(&pt), expected);
    }

    #[test]
    fn test_aes_cfb8_streaming() {
        let key = [42u8; 16];
        let mut enc = Aes128Cfb8::new(&key);
        let mut dec = Aes128Cfb8::new(&key);
        let mut p1 = b"Packet 1 ".to_vec();
        let mut p2 = b"Packet 2 CFB8!".to_vec();
        let orig = [p1.as_slice(), p2.as_slice()].concat();
        enc.encrypt(&mut p1);
        enc.encrypt(&mut p2);
        let mut both = [p1.as_slice(), p2.as_slice()].concat();
        dec.decrypt(&mut both);
        assert_eq!(both, orig);
    }

    #[test]
    fn test_minecraft_sha1_official_vectors() {
        assert_eq!(
            minecraft_server_hash("Notch", &[], &[]),
            "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"
        );
        assert_eq!(
            minecraft_server_hash("jeb_", &[], &[]),
            "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"
        );
        assert_eq!(
            minecraft_server_hash("simon", &[], &[]),
            "88e16a1019277b15d58faf0541e11910eb756f6"
        );
    }

    #[test]
    fn test_bcrypt_rsa_spki_encrypt_and_rng() {
        let secret = generate_shared_secret().unwrap();
        assert_ne!(secret, [0u8; 16]);
        const TEST_SPKI_1024: &[u8] = &[
            0x30, 0x81, 0x9f, 0x30, 0x0d, 0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01,
            0x01, 0x01, 0x05, 0x00, 0x03, 0x81, 0x8d, 0x00, 0x30, 0x81, 0x89, 0x02, 0x81, 0x81,
            0x00, 0xc7, 0x97, 0x0c, 0xee, 0xc9, 0x67, 0x64, 0x3c, 0x71, 0x5c, 0x63, 0xa8, 0x7d,
            0x6a, 0x1e, 0x7e, 0x9c, 0x84, 0x78, 0x2d, 0x8f, 0x47, 0x08, 0x5e, 0x74, 0x52, 0x2b,
            0x71, 0x0a, 0x3d, 0x16, 0x2e, 0x91, 0x6e, 0x1a, 0x7f, 0x39, 0x2c, 0x90, 0x53, 0x72,
            0x0c, 0x4b, 0x3a, 0x6f, 0x13, 0x7e, 0x92, 0x65, 0x01, 0x98, 0x43, 0x6e, 0x27, 0x3d,
            0x4c, 0x1f, 0x80, 0x7a, 0x62, 0x5d, 0x11, 0x29, 0x3b, 0x84, 0x7c, 0x66, 0x12, 0x0e,
            0x95, 0x21, 0x6b, 0x7d, 0x8f, 0x44, 0x33, 0x22, 0x11, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
            0xff, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x13, 0x57, 0x9b, 0xdf, 0x24,
            0x68, 0xac, 0xe0, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff,
            0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef, 0xfe, 0xdc, 0xba, 0x98, 0x76, 0x54,
            0x32, 0x10, 0x01, 0x02, 0x03, 0x01, 0x00, 0x01,
        ];
        let ct1 = rsa_encrypt_der(TEST_SPKI_1024, &secret).unwrap();
        let ct2 = rsa_encrypt_der(TEST_SPKI_1024, &secret).unwrap();
        assert_eq!(ct1.len(), 128);
        assert_ne!(ct1, ct2);
    }
}

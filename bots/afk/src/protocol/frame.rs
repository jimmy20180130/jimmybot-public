use crate::literals::s;
use alloc::string::String;
use alloc::vec::Vec;

use super::codec::{encode_varint, PacketReader};
use crate::windows_api::crypto_win::Aes128Cfb8;
use crate::windows_api::win32::{ReadStatus, TcpStream};
use crate::windows_api::zlib::{zlib_compress_stored, zlib_decompress_capped};

/// 16 MiB for a frame and for a decompressed body: above anything vanilla sends, so only a broken or hostile
/// length hits it
const MAX_PACKET_SIZE: i32 = 16_777_216;
const LOGIN_READ_TIMEOUT_MS: u32 = 20_000;

pub struct PacketConn {
    stream: TcpStream,
    enc: Option<Aes128Cfb8>,
    dec: Option<Aes128Cfb8>,
    compression_threshold: Option<usize>,
    read_buf: Vec<u8>,
}

impl PacketConn {
    pub fn new(stream: TcpStream) -> Self {
        Self {
            stream,
            enc: None,
            dec: None,
            compression_threshold: None,
            read_buf: Vec::with_capacity(65536),
        }
    }

    pub fn enable_encryption(&mut self, shared_secret: &[u8; 16]) {
        self.enc = Some(Aes128Cfb8::new(shared_secret));
        self.dec = Some(Aes128Cfb8::new(shared_secret));
        if !self.read_buf.is_empty() {
            if let Some(dec) = &mut self.dec {
                dec.decrypt(&mut self.read_buf);
            }
        }
    }

    pub fn set_compression(&mut self, threshold: i32) {
        self.compression_threshold = if threshold >= 0 {
            Some(threshold as usize)
        } else {
            None
        };
    }

    pub fn send_raw(&mut self, payload: &[u8]) -> Result<(), String> {
        let mut to_send = encode_frame(payload, self.compression_threshold);
        if let Some(enc) = &mut self.enc {
            enc.encrypt(&mut to_send);
        }
        self.stream.write_all(&to_send)
    }

    /// Waits for the next packet during login, when silence means the server gave up on us
    pub fn recv_packet_blocking(&mut self) -> Result<(i32, Vec<u8>), String> {
        loop {
            if let Some(pkt) = self.try_decode_buffered()? {
                return Ok(pkt);
            }
            if !self.fill_read_buf(LOGIN_READ_TIMEOUT_MS)? {
                return Err(String::from(s!("登入逾時: 伺服器 20 秒沒有回應")));
            }
        }
    }

    /// Returns None when no whole packet arrived within `timeout_ms`, so the caller can run its tick
    pub fn recv_packet_timeout(
        &mut self,
        timeout_ms: u32,
    ) -> Result<Option<(i32, Vec<u8>)>, String> {
        if let Some(pkt) = self.try_decode_buffered()? {
            return Ok(Some(pkt));
        }
        if !self.fill_read_buf(timeout_ms)? {
            return Ok(None);
        }
        self.try_decode_buffered()
    }

    /// Appends one decrypted socket read to `read_buf`; false when the read timed out
    fn fill_read_buf(&mut self, timeout_ms: u32) -> Result<bool, String> {
        let mut tmp = [0u8; 16384];
        match self.stream.read_timeout(&mut tmp, timeout_ms)? {
            ReadStatus::Data(n) => {
                let s = &mut tmp[..n];
                if let Some(dec) = &mut self.dec {
                    dec.decrypt(s);
                }
                self.read_buf.extend_from_slice(s);
                Ok(true)
            }
            ReadStatus::Timeout => Ok(false),
            ReadStatus::Eof => Err(String::from(s!("伺服器關閉了連線 (EOF)"))),
        }
    }

    fn try_decode_buffered(&mut self) -> Result<Option<(i32, Vec<u8>)>, String> {
        let Some(frame) = take_frame(&mut self.read_buf)? else {
            return Ok(None);
        };
        Ok(Some(decode_frame_body(
            frame,
            self.compression_threshold.is_some(),
        )?))
    }
}

/// Length-prefixed frame; with compression on, bodies at or over the threshold go through zlib
fn encode_frame(payload: &[u8], compression_threshold: Option<usize>) -> Vec<u8> {
    let Some(threshold) = compression_threshold else {
        let mut out = encode_varint(payload.len() as i32);
        out.extend_from_slice(payload);
        return out;
    };
    if payload.len() >= threshold {
        let compressed = zlib_compress_stored(payload);
        let dl = encode_varint(payload.len() as i32);
        let mut out = encode_varint((dl.len() + compressed.len()) as i32);
        out.extend_from_slice(&dl);
        out.extend_from_slice(&compressed);
        out
    } else {
        let mut out = encode_varint((1 + payload.len()) as i32);
        out.push(0);
        out.extend_from_slice(payload);
        out
    }
}

/// Removes and returns the first whole frame in `buf`; None while it is still arriving
fn take_frame(buf: &mut Vec<u8>) -> Result<Option<Vec<u8>>, String> {
    let mut length = 0i32;
    let mut shift = 0u32;
    for (i, &b) in buf.iter().enumerate() {
        length |= ((b & 0x7F) as i32) << shift;
        let hdr = i + 1;
        if (b & 0x80) == 0 {
            if !(0..=MAX_PACKET_SIZE).contains(&length) {
                return Err(String::from("frame len"));
            }
            let total = hdr + length as usize;
            if buf.len() < total {
                return Ok(None);
            }
            let frame = buf[hdr..total].to_vec();
            buf.drain(..total);
            return Ok(Some(frame));
        }
        shift += 7;
        if shift >= 35 {
            return Err(String::from("frame vi"));
        }
    }
    Ok(None)
}

fn decode_frame_body(frame: Vec<u8>, compressed: bool) -> Result<(i32, Vec<u8>), String> {
    let raw = if compressed {
        let mut r = PacketReader::new(&frame);
        let data_len = r.read_varint()?;
        if data_len == 0 {
            r.remaining_slice().to_vec()
        } else if data_len > 0 && data_len <= MAX_PACKET_SIZE {
            zlib_decompress_capped(r.remaining_slice(), data_len as usize)?
        } else {
            return Err(String::from("bad zlen"));
        }
    } else {
        frame
    };
    let mut r = PacketReader::new(&raw);
    let packet_id = r.read_varint()?;
    Ok((packet_id, r.remaining_slice().to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_frame_rejects_oversized_compressed_payload() {
        let mut frame = encode_varint(MAX_PACKET_SIZE + 1);
        frame.extend_from_slice(&zlib_compress_stored(b"\x00hello"));
        assert!(decode_frame_body(frame, true).is_err());

        let mut bomb = encode_varint(4);
        bomb.extend_from_slice(&zlib_compress_stored(&[0u8; 256]));
        assert!(decode_frame_body(bomb, true).is_err());
    }

    use proptest::prelude::*;

    proptest! {
        #[test]
        fn prop_frame_round_trips_at_any_threshold(
            packet_id in 0i32..=0x1FF,
            body in prop::collection::vec(any::<u8>(), 0..600),
            threshold_offset in prop::option::of(-3isize..=3),
            split in any::<prop::sample::Index>(),
        ) {
            let mut payload = encode_varint(packet_id);
            payload.extend_from_slice(&body);
            // Only the comparison with the length matters, so thresholds sit next to it to hit the boundary
            let threshold = threshold_offset.map(|d| payload.len().saturating_add_signed(d));
            let bytes = encode_frame(&payload, threshold);

            // A frame cut short waits for more bytes instead of failing or yielding a packet
            let mut partial = bytes[..split.index(bytes.len())].to_vec();
            prop_assert_eq!(take_frame(&mut partial), Ok(None));

            let mut buf = bytes;
            buf.extend_from_slice(b"next");
            let frame = take_frame(&mut buf).unwrap().unwrap();
            prop_assert_eq!(buf, b"next".to_vec());
            // Vanilla rejects a compressed body under its threshold and a declared size that is not the real one,
            // checks the bot's lenient decoder skips
            if let Some(threshold) = threshold {
                let declared = PacketReader::new(&frame).read_varint().unwrap() as usize;
                let expected = if payload.len() >= threshold { payload.len() } else { 0 };
                prop_assert_eq!(declared, expected);
            }
            prop_assert_eq!(decode_frame_body(frame, threshold.is_some()), Ok((packet_id, body)));
        }

        #[test]
        fn prop_frame_over_the_cap_is_rejected(len in MAX_PACKET_SIZE + 1..=i32::MAX, tail in prop::collection::vec(any::<u8>(), 0..8)) {
            let mut buf = encode_varint(len);
            buf.extend_from_slice(&tail);
            prop_assert_eq!(take_frame(&mut buf), Err(String::from("frame len")));

            // The cap's own error: without it the short tail would still fail inside zlib
            let mut body = encode_varint(len);
            body.extend_from_slice(&tail);
            prop_assert_eq!(decode_frame_body(body, true), Err(String::from("bad zlen")));
        }

        #[test]
        fn prop_frame_decoding_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..64), compressed in any::<bool>()) {
            let mut buf = bytes.clone();
            let _ = take_frame(&mut buf);
            let _ = decode_frame_body(bytes, compressed);
        }
    }
}

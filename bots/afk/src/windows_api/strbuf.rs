//! Ultra-tiny zero-`core::fmt` string builder & number parser/formatter.
//! Avoids pulling Rust's ~60 KB `core::fmt::float` / `core::num::dec2flt` dragonbox tables!

use alloc::string::String;

#[derive(Default)]
pub struct StrBuf {
    pub s: String,
}

impl StrBuf {
    pub fn new() -> Self {
        Self { s: String::new() }
    }

    pub fn with_cap(cap: usize) -> Self {
        Self {
            s: String::with_capacity(cap),
        }
    }

    #[inline]
    pub fn push_str(&mut self, v: &str) -> &mut Self {
        self.s.push_str(v);
        self
    }

    #[inline]
    pub fn push_ch(&mut self, c: char) -> &mut Self {
        self.s.push(c);
        self
    }

    pub fn push_u64(&mut self, mut v: u64) -> &mut Self {
        if v == 0 {
            self.s.push('0');
            return self;
        }
        let mut tmp = [0u8; 20];
        let mut i = 0usize;
        while v > 0 {
            tmp[i] = b'0' + (v % 10) as u8;
            v /= 10;
            i += 1;
        }
        while i > 0 {
            i -= 1;
            self.s.push(tmp[i] as char);
        }
        self
    }

    pub fn push_i64(&mut self, v: i64) -> &mut Self {
        if v < 0 {
            self.s.push('-');
            self.push_u64(v.unsigned_abs());
        } else {
            self.push_u64(v as u64);
        }
        self
    }

    pub fn push_u32_pad(&mut self, v: u32, width: usize) -> &mut Self {
        let mut b = StrBuf::new();
        b.push_u64(v as u64);
        for _ in b.s.len()..width {
            self.s.push('0');
        }
        self.s.push_str(&b.s);
        self
    }

    pub fn push_hex_u16(&mut self, v: u16) -> &mut Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for shift in (0..4).rev() {
            self.s
                .push(HEX[((v >> (shift * 4)) & 0xF) as usize] as char);
        }
        self
    }

    pub fn push_bool(&mut self, b: bool) -> &mut Self {
        self.s.push_str(if b { "true" } else { "false" });
        self
    }

    /// Format f64 with `decimals` fractional digits (0, 1, or 2) without pulling `core::fmt::float`.
    pub fn push_f64(&mut self, mut v: f64, decimals: u32) -> &mut Self {
        if v < 0.0 {
            self.s.push('-');
            v = -v;
        }
        let scale = match decimals {
            0 => 1.0,
            1 => 10.0,
            _ => 100.0,
        };
        let scaled = (v * scale + 0.5) as u64;
        let div = scale as u64;
        self.push_u64(scaled / div);
        if decimals > 0 {
            self.s.push('.');
            self.push_u32_pad((scaled % div) as u32, decimals as usize);
        }
        self
    }

    pub fn into_string(self) -> String {
        self.s
    }
}

/// Tiny decimal integer parser (avoids `core::num` error formatting).
pub fn parse_i64(s: &str) -> Option<i64> {
    let b = s.trim().as_bytes();
    if b.is_empty() {
        return None;
    }
    let (neg, start) = if b[0] == b'-' {
        (true, 1)
    } else if b[0] == b'+' {
        (false, 1)
    } else {
        (false, 0)
    };
    if start >= b.len() {
        return None;
    }
    let mut acc = 0u64;
    for &c in &b[start..] {
        if !c.is_ascii_digit() {
            return None;
        }
        acc = acc.checked_mul(10)?.checked_add((c - b'0') as u64)?;
    }
    if neg {
        if acc > (i64::MAX as u64) + 1 {
            return None;
        }
        Some(0u64.wrapping_sub(acc) as i64)
    } else {
        if acc > i64::MAX as u64 {
            return None;
        }
        Some(acc as i64)
    }
}

pub fn parse_u64(s: &str) -> Option<u64> {
    let b = s.trim().as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut acc = 0u64;
    for &c in b {
        if !c.is_ascii_digit() {
            return None;
        }
        acc = acc.checked_mul(10)?.checked_add((c - b'0') as u64)?;
    }
    Some(acc)
}

pub fn parse_hex_u16(s: &str) -> Option<u16> {
    let mut v = 0u16;
    for b in s.bytes() {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as u16,
            b'a'..=b'f' => (b - b'a' + 10) as u16,
            b'A'..=b'F' => (b - b'A' + 10) as u16,
            _ => return None,
        };
        v = (v << 4) | d;
    }
    Some(v)
}

/// Tiny JSON float parser (avoids Rust's 25 KB Eisel-Lemire / dec2flt tables!).
pub fn parse_f64(s: &str) -> Option<f64> {
    let b = s.trim().as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = if b[i] == b'-' {
        i += 1;
        true
    } else {
        if b[i] == b'+' {
            i += 1;
        }
        false
    };
    let mut val = 0.0f64;
    let mut any = false;
    while i < b.len() && b[i].is_ascii_digit() {
        val = val * 10.0 + (b[i] - b'0') as f64;
        i += 1;
        any = true;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let mut frac = 0.1f64;
        while i < b.len() && b[i].is_ascii_digit() {
            val += (b[i] - b'0') as f64 * frac;
            frac *= 0.1;
            i += 1;
            any = true;
        }
    }
    if !any {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let eneg = if i < b.len() && b[i] == b'-' {
            i += 1;
            true
        } else {
            if i < b.len() && b[i] == b'+' {
                i += 1;
            }
            false
        };
        let mut exp = 0i32;
        while i < b.len() && b[i].is_ascii_digit() {
            exp = exp.saturating_mul(10).saturating_add((b[i] - b'0') as i32);
            i += 1;
        }
        let exp = exp.min(308);
        let mut pow = 1.0f64;
        for _ in 0..exp {
            pow *= 10.0;
        }
        if eneg {
            val /= pow;
        } else {
            val *= pow;
        }
    }
    Some(if neg { -val } else { val })
}

/// Tiny `no_std` floating-point math helpers (zero `libm` / CRT dependency!).
#[inline]
pub fn floor_f64(x: f64) -> f64 {
    let i = x as i64 as f64;
    if x < i {
        i - 1.0
    } else {
        i
    }
}

#[inline]
pub fn ceil_f64(x: f64) -> f64 {
    let i = x as i64 as f64;
    if x > i {
        i + 1.0
    } else {
        i
    }
}

#[inline]
pub fn sqrt_f64(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let r: f64;
        core::arch::asm!("sqrtsd {0}, {1}", out(xmm_reg) r, in(xmm_reg) x, options(pure, nomem, nostack));
        r
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let mut g = x * 0.5 + 0.5;
        for _ in 0..20 {
            g = 0.5 * (g + x / g);
        }
        g
    }
}

#[inline]
pub fn sqrt_f32(x: f32) -> f32 {
    sqrt_f64(x as f64) as f32
}

/// `sin(x)` without `libm`. The first dropped Taylor term, (pi/2)^13 / 13!, bounds the error by 6e-8:
/// enough for the f32 sin table in physics
pub fn sin_f64(mut x: f64) -> f64 {
    const PI: f64 = core::f64::consts::PI;
    const TWO_PI: f64 = core::f64::consts::TAU;
    x -= floor_f64((x + PI) / TWO_PI) * TWO_PI;
    // Map to [-pi/2, pi/2]
    let half_pi = PI * 0.5;
    if x > half_pi {
        x = PI - x;
    } else if x < -half_pi {
        x = -PI - x;
    }
    let x2 = x * x;
    x * (1.0
        - x2 * (1.0 / 6.0
            - x2 * (1.0 / 120.0
                - x2 * (1.0 / 5040.0 - x2 * (1.0 / 362_880.0 - x2 / 39_916_800.0)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_parse_i64_bounds() {
        assert_eq!(parse_i64("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_i64("9223372036854775807"), Some(i64::MAX));
        assert_eq!(parse_i64("9223372036854775808"), None);
        assert_eq!(parse_i64("-9223372036854775809"), None);
    }

    proptest! {
        #[test]
        fn prop_parse_ints_match_std(s in "[ +-]{0,2}[0-9]{0,21} ?|\\PC{0,8}", n in any::<i64>()) {
            prop_assert_eq!(parse_i64(&s), s.trim().parse::<i64>().ok());
            prop_assert_eq!(parse_i64(&n.to_string()), Some(n));
            // parse_u64 takes no sign at all, std takes a leading '+'
            let std_u = s.trim().parse::<u64>().ok().filter(|_| !s.trim().starts_with('+'));
            prop_assert_eq!(parse_u64(&s), std_u);
        }

        #[test]
        fn prop_sin_within_doc_bound(x in -1000.0f64..1000.0) {
            prop_assert!((sin_f64(x) - x.sin()).abs() < 6e-8);
        }
    }
}

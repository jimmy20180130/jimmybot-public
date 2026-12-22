use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ops::{Add, AddAssign, Mul, MulAssign, Sub, SubAssign};
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::windows_api::strbuf::{floor_f64, sin_f64, sqrt_f64};
use crate::windows_api::win32::Mutex;

pub const EPSILON: f64 = 1.0e-7;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    #[inline]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
    #[inline]
    pub fn length_squared(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z
    }
    #[inline]
    pub fn length(self) -> f64 {
        sqrt_f64(self.length_squared())
    }
    #[inline]
    pub fn horizontal_distance_squared(self) -> f64 {
        self.x * self.x + self.z * self.z
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let len = self.length();
        if len < 1.0e-4 {
            Self::ZERO
        } else {
            Self::new(self.x / len, self.y / len, self.z / len)
        }
    }

    #[inline]
    pub fn multiply(self, x: f64, y: f64, z: f64) -> Self {
        Self::new(self.x * x, self.y * y, self.z * z)
    }
}

impl Add for Vec3 {
    type Output = Self;
    #[inline]
    fn add(self, r: Self) -> Self {
        Self::new(self.x + r.x, self.y + r.y, self.z + r.z)
    }
}
impl AddAssign for Vec3 {
    #[inline]
    fn add_assign(&mut self, r: Self) {
        self.x += r.x;
        self.y += r.y;
        self.z += r.z;
    }
}
impl Sub for Vec3 {
    type Output = Self;
    #[inline]
    fn sub(self, r: Self) -> Self {
        Self::new(self.x - r.x, self.y - r.y, self.z - r.z)
    }
}
impl SubAssign for Vec3 {
    #[inline]
    fn sub_assign(&mut self, r: Self) {
        self.x -= r.x;
        self.y -= r.y;
        self.z -= r.z;
    }
}
impl Mul<f64> for Vec3 {
    type Output = Self;
    #[inline]
    fn mul(self, r: f64) -> Self {
        Self::new(self.x * r, self.y * r, self.z * r)
    }
}
impl MulAssign<f64> for Vec3 {
    #[inline]
    fn mul_assign(&mut self, r: f64) {
        self.x *= r;
        self.y *= r;
        self.z *= r;
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
    #[inline]
    pub fn from_vec3_floor(v: Vec3) -> Self {
        Self {
            x: floor_f64(v.x) as i32,
            y: floor_f64(v.y) as i32,
            z: floor_f64(v.z) as i32,
        }
    }
    #[inline]
    pub fn up(self, n: i32) -> Self {
        Self::new(self.x, self.y + n, self.z)
    }
    #[inline]
    pub fn down(self, n: i32) -> Self {
        Self::new(self.x, self.y - n, self.z)
    }
    #[inline]
    pub fn offset(self, dx: i32, dy: i32, dz: i32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min_x: f64,
    pub min_y: f64,
    pub min_z: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub max_z: f64,
}

impl Aabb {
    #[inline]
    pub const fn new(
        min_x: f64,
        min_y: f64,
        min_z: f64,
        max_x: f64,
        max_y: f64,
        max_z: f64,
    ) -> Self {
        Self {
            min_x,
            min_y,
            min_z,
            max_x,
            max_y,
            max_z,
        }
    }
    #[inline]
    pub fn from_player(pos: Vec3, width: f64, height: f64) -> Self {
        let hw = width * 0.5;
        Self {
            min_x: pos.x - hw,
            min_y: pos.y,
            min_z: pos.z - hw,
            max_x: pos.x + hw,
            max_y: pos.y + height,
            max_z: pos.z + hw,
        }
    }
    #[inline]
    pub fn move_by(self, d: Vec3) -> Self {
        Self {
            min_x: self.min_x + d.x,
            min_y: self.min_y + d.y,
            min_z: self.min_z + d.z,
            max_x: self.max_x + d.x,
            max_y: self.max_y + d.y,
            max_z: self.max_z + d.z,
        }
    }
    #[inline]
    pub fn deflate_all(self, a: f64) -> Self {
        Self {
            min_x: self.min_x + a,
            min_y: self.min_y + a,
            min_z: self.min_z + a,
            max_x: self.max_x - a,
            max_y: self.max_y - a,
            max_z: self.max_z - a,
        }
    }
    #[inline]
    pub fn expand_towards(self, d: Vec3) -> Self {
        let mut out = self;
        if d.x < 0.0 {
            out.min_x += d.x;
        } else if d.x > 0.0 {
            out.max_x += d.x;
        }
        if d.y < 0.0 {
            out.min_y += d.y;
        } else if d.y > 0.0 {
            out.max_y += d.y;
        }
        if d.z < 0.0 {
            out.min_z += d.z;
        } else if d.z > 0.0 {
            out.max_z += d.z;
        }
        out
    }
    #[inline]
    pub fn intersects(&self, o: &Aabb) -> bool {
        self.min_x < o.max_x
            && self.max_x > o.min_x
            && self.min_y < o.max_y
            && self.max_y > o.min_y
            && self.min_z < o.max_z
            && self.max_z > o.min_z
    }
}

pub mod mth {
    use super::*;

    static SIN_PTR: AtomicPtr<f32> = AtomicPtr::new(core::ptr::null_mut());
    static SIN_LOCK: Mutex<()> = Mutex::new(());

    fn sin_table() -> &'static [f32] {
        let p = SIN_PTR.load(Ordering::Acquire);
        if !p.is_null() {
            return unsafe { core::slice::from_raw_parts(p, 65536) };
        }
        let _g = SIN_LOCK.lock();
        let p = SIN_PTR.load(Ordering::Acquire);
        if !p.is_null() {
            return unsafe { core::slice::from_raw_parts(p, 65536) };
        }
        let mut v = Vec::with_capacity(65536);
        for i in 0..65536usize {
            v.push(sin_f64((i as f64) * core::f64::consts::TAU / 65536.0) as f32);
        }
        let leaked = Box::leak(v.into_boxed_slice());
        SIN_PTR.store(leaked.as_mut_ptr(), Ordering::Release);
        leaked
    }

    #[inline]
    pub fn sin(rad: f32) -> f32 {
        sin_table()[((rad * 10430.378_f32) as i32 & 65535) as usize]
    }

    #[inline]
    pub fn cos(rad: f32) -> f32 {
        sin_table()[((rad * 10430.378_f32 + 16384.0_f32) as i32 & 65535) as usize]
    }

    #[inline]
    pub fn equal(a: f64, b: f64) -> bool {
        (b - a).abs() < 1.0e-5
    }
}

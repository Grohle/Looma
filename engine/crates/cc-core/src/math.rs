//! Small vector maths in `f32`. Lengths are millimetres unless a name says otherwise.

use std::ops::{Add, AddAssign, Div, Mul, MulAssign, Neg, Sub, SubAssign};

/// A point or direction on the pattern table (x to the right, y up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

/// A point or direction in the fitting room (x to the avatar's left, y up, z towards the viewer).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

pub const fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec2 {
    pub const ZERO: Vec2 = v2(0.0, 0.0);

    pub fn dot(self, o: Vec2) -> f32 {
        self.x * o.x + self.y * o.y
    }

    /// The z component of the 3D cross product: positive when `o` is counter-clockwise from `self`.
    pub fn cross(self, o: Vec2) -> f32 {
        self.x * o.y - self.y * o.x
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    pub fn distance(self, o: Vec2) -> f32 {
        (self - o).length()
    }

    /// Unit vector, or zero when the vector is too short to have a direction.
    pub fn normalized(self) -> Vec2 {
        let l = self.length();
        if l > 1e-12 {
            self / l
        } else {
            Vec2::ZERO
        }
    }

    /// Rotated a quarter turn counter-clockwise.
    pub fn perp(self) -> Vec2 {
        v2(-self.y, self.x)
    }

    pub fn lerp(self, o: Vec2, t: f32) -> Vec2 {
        self + (o - self) * t
    }

    /// Rotated counter-clockwise by `radians`.
    pub fn rotated(self, radians: f32) -> Vec2 {
        let (s, c) = radians.sin_cos();
        v2(self.x * c - self.y * s, self.x * s + self.y * c)
    }

    pub fn min(self, o: Vec2) -> Vec2 {
        v2(self.x.min(o.x), self.y.min(o.y))
    }

    pub fn max(self, o: Vec2) -> Vec2 {
        v2(self.x.max(o.x), self.y.max(o.y))
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

impl Vec3 {
    pub const ZERO: Vec3 = v3(0.0, 0.0, 0.0);
    pub const X: Vec3 = v3(1.0, 0.0, 0.0);
    pub const Y: Vec3 = v3(0.0, 1.0, 0.0);
    pub const Z: Vec3 = v3(0.0, 0.0, 1.0);

    pub fn dot(self, o: Vec3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Vec3) -> Vec3 {
        v3(self.y * o.z - self.z * o.y, self.z * o.x - self.x * o.z, self.x * o.y - self.y * o.x)
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn length_sq(self) -> f32 {
        self.dot(self)
    }

    pub fn distance(self, o: Vec3) -> f32 {
        (self - o).length()
    }

    /// Unit vector, or zero when the vector is too short to have a direction.
    pub fn normalized(self) -> Vec3 {
        let l = self.length();
        if l > 1e-12 {
            self / l
        } else {
            Vec3::ZERO
        }
    }

    pub fn lerp(self, o: Vec3, t: f32) -> Vec3 {
        self + (o - self) * t
    }

    pub fn min(self, o: Vec3) -> Vec3 {
        v3(self.x.min(o.x), self.y.min(o.y), self.z.min(o.z))
    }

    pub fn max(self, o: Vec3) -> Vec3 {
        v3(self.x.max(o.x), self.y.max(o.y), self.z.max(o.z))
    }

    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    /// Component-wise product.
    pub fn scale(self, o: Vec3) -> Vec3 {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }
}

macro_rules! vec_ops {
    ($t:ident, $($f:ident),+) => {
        impl Add for $t {
            type Output = $t;
            fn add(self, o: $t) -> $t { $t { $($f: self.$f + o.$f),+ } }
        }
        impl Sub for $t {
            type Output = $t;
            fn sub(self, o: $t) -> $t { $t { $($f: self.$f - o.$f),+ } }
        }
        impl Mul<f32> for $t {
            type Output = $t;
            fn mul(self, s: f32) -> $t { $t { $($f: self.$f * s),+ } }
        }
        impl Div<f32> for $t {
            type Output = $t;
            fn div(self, s: f32) -> $t { $t { $($f: self.$f / s),+ } }
        }
        impl Neg for $t {
            type Output = $t;
            fn neg(self) -> $t { $t { $($f: -self.$f),+ } }
        }
        impl AddAssign for $t {
            fn add_assign(&mut self, o: $t) { $(self.$f += o.$f;)+ }
        }
        impl SubAssign for $t {
            fn sub_assign(&mut self, o: $t) { $(self.$f -= o.$f;)+ }
        }
        impl MulAssign<f32> for $t {
            fn mul_assign(&mut self, s: f32) { $(self.$f *= s;)+ }
        }
    };
}

vec_ops!(Vec2, x, y);
vec_ops!(Vec3, x, y, z);

/// A rotation followed by a translation: where a flat pattern sits in the fitting room.
///
/// The rotation is kept as three orthonormal axes (the images of x, y and z) so that applying it
/// costs no trigonometry and reading it back is exact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Default for Frame {
    fn default() -> Self {
        Frame::IDENTITY
    }
}

impl Frame {
    pub const IDENTITY: Frame = Frame { origin: Vec3::ZERO, x: Vec3::X, y: Vec3::Y, z: Vec3::Z };

    /// Rotation given as yaw (about y), then pitch (about x), then roll (about z), in degrees,
    /// applied in that order to a point: `R = Ry(yaw) * Rx(pitch) * Rz(roll)`.
    pub fn from_euler_deg(origin: Vec3, yaw: f32, pitch: f32, roll: f32) -> Frame {
        let (sy, cy) = yaw.to_radians().sin_cos();
        let (sp, cp) = pitch.to_radians().sin_cos();
        let (sr, cr) = roll.to_radians().sin_cos();
        // Columns of Ry * Rx * Rz.
        let x = v3(cy * cr + sy * sp * sr, cp * sr, -sy * cr + cy * sp * sr);
        let y = v3(-cy * sr + sy * sp * cr, cp * cr, sy * sr + cy * sp * cr);
        let z = v3(sy * cp, -sp, cy * cp);
        Frame { origin, x, y, z }
    }

    /// The yaw, pitch and roll, in degrees, that `from_euler_deg` turns back into these axes.
    pub fn euler_deg(&self) -> (f32, f32, f32) {
        let pitch = (-self.z.y).clamp(-1.0, 1.0).asin();
        let (yaw, roll) = if pitch.cos().abs() > 1e-4 {
            (self.z.x.atan2(self.z.z), self.x.y.atan2(self.y.y))
        } else {
            // Looking straight up or down, yaw and roll turn about the same axis: put it all in yaw.
            ((-self.x.z).atan2(self.x.x), 0.0)
        };
        (yaw.to_degrees(), pitch.to_degrees(), roll.to_degrees())
    }

    /// The point `p`, given in this frame's coordinates, in room coordinates.
    pub fn apply(&self, p: Vec3) -> Vec3 {
        self.origin + self.x * p.x + self.y * p.y + self.z * p.z
    }

    /// The direction `d`, given in this frame's coordinates, in room coordinates.
    pub fn rotate(&self, d: Vec3) -> Vec3 {
        self.x * d.x + self.y * d.y + self.z * d.z
    }
}

/// Clamp to `[lo, hi]`; `NaN` becomes `lo`.
pub fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v > lo {
        if v < hi {
            v
        } else {
            hi
        }
    } else {
        lo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_sign_is_counter_clockwise() {
        assert!(v2(1.0, 0.0).cross(v2(0.0, 1.0)) > 0.0);
        assert_eq!(v2(1.0, 0.0).perp(), v2(0.0, 1.0));
    }

    #[test]
    fn frame_axes_stay_orthonormal() {
        let f = Frame::from_euler_deg(v3(1.0, 2.0, 3.0), 37.0, -12.0, 81.0);
        for (a, b) in [(f.x, f.y), (f.y, f.z), (f.z, f.x)] {
            assert!(a.dot(b).abs() < 1e-5);
        }
        for a in [f.x, f.y, f.z] {
            assert!((a.length() - 1.0).abs() < 1e-5);
        }
        assert!((f.x.cross(f.y) - f.z).length() < 1e-5);
    }

    #[test]
    fn yaw_turns_x_towards_minus_z() {
        // A quarter turn about y sends +x to -z and +z to +x.
        let f = Frame::from_euler_deg(Vec3::ZERO, 90.0, 0.0, 0.0);
        assert!((f.apply(Vec3::X) - v3(0.0, 0.0, -1.0)).length() < 1e-6);
        assert!((f.apply(Vec3::Z) - v3(1.0, 0.0, 0.0)).length() < 1e-6);
    }

    #[test]
    fn euler_angles_round_trip() {
        for (yaw, pitch, roll) in [
            (0.0, 0.0, 0.0),
            (90.0, -38.0, 0.0),
            (-90.0, -38.0, 0.0),
            (180.0, 10.0, -25.0),
            (33.0, 60.0, 140.0),
            (20.0, -90.0, 0.0),
        ] {
            let f = Frame::from_euler_deg(Vec3::ZERO, yaw, pitch, roll);
            let (y, p, r) = f.euler_deg();
            let g = Frame::from_euler_deg(Vec3::ZERO, y, p, r);
            for (a, b) in [(f.x, g.x), (f.y, g.y), (f.z, g.z)] {
                assert!((a - b).length() < 1e-4, "{yaw} {pitch} {roll} came back as {y} {p} {r}");
            }
        }
    }

    #[test]
    fn clamp_handles_nan() {
        assert_eq!(clamp(f32::NAN, 1.0, 2.0), 1.0);
        assert_eq!(clamp(5.0, 1.0, 2.0), 2.0);
    }
}

//! Minimal, dependency-light 3D math used by the engine and the editor.
//!
//! Matrices are column-major, matching WGSL's `mat4x4<f32>` memory layout, so a
//! `[[f32; 4]; 4]` can be uploaded straight into a uniform buffer.

use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};

pub type Mat4 = [[f32; 4]; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0, 1.0);
    pub const X: Self = Self::new(1.0, 0.0, 0.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn splat(v: f32) -> Self {
        Self::new(v, v, v)
    }

    pub fn from_array(a: [f32; 3]) -> Self {
        Self::new(a[0], a[1], a[2])
    }

    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalize(self) -> Self {
        let len = self.length();
        if len > 1e-8 { self / len } else { Self::ZERO }
    }

    pub fn lerp(self, o: Self, t: f32) -> Self {
        self * (1.0 - t) + o * t
    }

    pub fn distance(self, o: Self) -> f32 {
        (self - o).length()
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, o: Self) {
        *self = *self + o;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl SubAssign for Vec3 {
    fn sub_assign(&mut self, o: Self) {
        *self = *self - o;
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

impl Div<f32> for Vec3 {
    type Output = Self;
    fn div(self, s: f32) -> Self {
        Self::new(self.x / s, self.y / s, self.z / s)
    }
}

impl From<[f32; 3]> for Vec3 {
    fn from(a: [f32; 3]) -> Self {
        Self::from_array(a)
    }
}

impl From<Vec3> for [f32; 3] {
    fn from(v: Vec3) -> Self {
        v.to_array()
    }
}

pub fn mat_identity() -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// `a * b` for column-major matrices (apply `b` first, then `a`).
pub fn mat_mul(a: Mat4, b: Mat4) -> Mat4 {
    let mut out = [[0.0f32; 4]; 4];
    for (c, out_col) in out.iter_mut().enumerate() {
        for r in 0..4 {
            out_col[r] =
                a[0][r] * b[c][0] + a[1][r] * b[c][1] + a[2][r] * b[c][2] + a[3][r] * b[c][3];
        }
    }
    out
}

pub fn mat_translation(t: Vec3) -> Mat4 {
    let mut m = mat_identity();
    m[3] = [t.x, t.y, t.z, 1.0];
    m
}

pub fn mat_scale(s: Vec3) -> Mat4 {
    let mut m = mat_identity();
    m[0][0] = s.x;
    m[1][1] = s.y;
    m[2][2] = s.z;
    m
}

pub fn mat_rotation_x(rad: f32) -> Mat4 {
    let (s, c) = rad.sin_cos();
    let mut m = mat_identity();
    m[1][1] = c;
    m[1][2] = s;
    m[2][1] = -s;
    m[2][2] = c;
    m
}

pub fn mat_rotation_y(rad: f32) -> Mat4 {
    let (s, c) = rad.sin_cos();
    let mut m = mat_identity();
    m[0][0] = c;
    m[0][2] = -s;
    m[2][0] = s;
    m[2][2] = c;
    m
}

pub fn mat_rotation_z(rad: f32) -> Mat4 {
    let (s, c) = rad.sin_cos();
    let mut m = mat_identity();
    m[0][0] = c;
    m[0][1] = s;
    m[1][0] = -s;
    m[1][1] = c;
    m
}

/// T * Rz * Ry * Rx * S — the usual TRS composition.
pub fn mat_trs(t: Vec3, rot_deg: Vec3, s: Vec3) -> Mat4 {
    let r = mat_mul(
        mat_mul(
            mat_rotation_z(rot_deg.z.to_radians()),
            mat_rotation_y(rot_deg.y.to_radians()),
        ),
        mat_rotation_x(rot_deg.x.to_radians()),
    );
    mat_mul(mat_mul(mat_translation(t), r), mat_scale(s))
}

/// Quaternion rotation `(x, y, z, w)`, Hamilton convention.
///
/// Euler angles elsewhere in the engine are **degrees** with the composition
/// `Rz * Ry * Rx` (see [`mat_trs`]); [`Quat::from_euler_deg`] and
/// [`Quat::to_euler_deg`] use exactly that convention so rotations can be
/// blended with slerp instead of naive Euler lerps (no long-way-around spins,
/// no gimbal artefacts in between).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quat {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    pub fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// Rotation of `rad` radians around a (assumed normalized) axis.
    pub fn from_axis_angle(axis: Vec3, rad: f32) -> Self {
        let (s, c) = (rad * 0.5).sin_cos();
        Self {
            x: axis.x * s,
            y: axis.y * s,
            z: axis.z * s,
            w: c,
        }
    }

    /// Euler angles in degrees, composed as `Rz * Ry * Rx` (matches
    /// [`mat_trs`]): the X rotation is applied first.
    pub fn from_euler_deg(euler_deg: Vec3) -> Self {
        let qx = Self::from_axis_angle(Vec3::X, euler_deg.x.to_radians());
        let qy = Self::from_axis_angle(Vec3::Y, euler_deg.y.to_radians());
        let qz = Self::from_axis_angle(Vec3::Z, euler_deg.z.to_radians());
        qz * qy * qx
    }

    /// Euler angles in degrees for the `Rz * Ry * Rx` composition.
    pub fn to_euler_deg(self) -> Vec3 {
        let q = self.normalized();
        // Row-major rotation matrix elements we need for ZYX extraction.
        let r20 = 2.0 * (q.x * q.z - q.y * q.w);
        let r21 = 2.0 * (q.y * q.z + q.x * q.w);
        let r22 = 1.0 - 2.0 * (q.x * q.x + q.y * q.y);
        let r10 = 2.0 * (q.x * q.y + q.z * q.w);
        let r00 = 1.0 - 2.0 * (q.y * q.y + q.z * q.z);
        let r11 = 1.0 - 2.0 * (q.x * q.x + q.z * q.z);
        let r12 = 2.0 * (q.y * q.z - q.x * q.w);
        let pitch = (-r20).clamp(-1.0, 1.0).asin();
        let (roll, yaw) = if r20.abs() > 0.999 {
            // Gimbal lock: fold yaw into roll.
            ((-r12).atan2(r11), 0.0)
        } else {
            (r21.atan2(r22), r10.atan2(r00))
        };
        Vec3::new(roll.to_degrees(), pitch.to_degrees(), yaw.to_degrees())
    }

    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len > 1e-8 {
            Self {
                x: self.x / len,
                y: self.y / len,
                z: self.z / len,
                w: self.w / len,
            }
        } else {
            Self::IDENTITY
        }
    }

    /// The same rotation with the opposite sign (double cover).
    pub fn negated(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: -self.w,
        }
    }

    /// Conjugate (negated vector part); for unit quaternions this is the
    /// inverse rotation.
    pub fn conjugate(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }

    /// Inverse rotation (conjugate of the normalized quaternion).
    pub fn inverse(self) -> Self {
        self.normalized().conjugate()
    }

    /// Rotation matrix (column-major, matching [`Mat4`] layout).
    pub fn to_mat4(self) -> Mat4 {
        let q = self.normalized();
        let (x, y, z, w) = (q.x, q.y, q.z, q.w);
        let r00 = 1.0 - 2.0 * (y * y + z * z);
        let r01 = 2.0 * (x * y - z * w);
        let r02 = 2.0 * (x * z + y * w);
        let r10 = 2.0 * (x * y + z * w);
        let r11 = 1.0 - 2.0 * (x * x + z * z);
        let r12 = 2.0 * (y * z - x * w);
        let r20 = 2.0 * (x * z - y * w);
        let r21 = 2.0 * (y * z + x * w);
        let r22 = 1.0 - 2.0 * (x * x + y * y);
        [
            [r00, r10, r20, 0.0],
            [r01, r11, r21, 0.0],
            [r02, r12, r22, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ]
    }

    /// Spherical interpolation along the shortest arc between two rotations.
    pub fn slerp(a: Self, b: Self, t: f32) -> Self {
        let a = a.normalized();
        let mut b = b.normalized();
        let mut d = a.dot(b);
        if d < 0.0 {
            b = b.negated();
            d = -d;
        }
        if d > 0.9995 {
            // Very close: normalized lerp is indistinguishable and stable.
            Self {
                x: a.x + (b.x - a.x) * t,
                y: a.y + (b.y - a.y) * t,
                z: a.z + (b.z - a.z) * t,
                w: a.w + (b.w - a.w) * t,
            }
            .normalized()
        } else {
            let theta = d.clamp(-1.0, 1.0).acos();
            let sin = theta.sin();
            let wa = ((1.0 - t) * theta).sin() / sin;
            let wb = (t * theta).sin() / sin;
            Self {
                x: a.x * wa + b.x * wb,
                y: a.y * wa + b.y * wb,
                z: a.z * wa + b.z * wb,
                w: a.w * wa + b.w * wb,
            }
        }
    }
}

/// Hamilton product: `a * b` applies `b` first, then `a`.
impl Mul for Quat {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
}

/// Right-handed orthographic projection with a `0..1` depth range (wgpu).
pub fn mat_ortho(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> Mat4 {
    let mut m = mat_identity();
    m[0][0] = 2.0 / (r - l);
    m[1][1] = 2.0 / (t - b);
    m[2][2] = 1.0 / (near - far);
    m[3][0] = (r + l) / (l - r);
    m[3][1] = (t + b) / (b - t);
    m[3][2] = near / (near - far);
    m
}

/// Right-handed perspective projection with a `0..1` depth range (wgpu).
pub fn mat_perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_rad * 0.5).tan();
    let mut m = [[0.0f32; 4]; 4];
    m[0][0] = f / aspect.max(1e-6);
    m[1][1] = f;
    m[2][2] = far / (near - far);
    m[2][3] = -1.0;
    m[3][2] = (near * far) / (near - far);
    m
}

pub fn mat_look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let f = (target - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    [
        [s.x, u.x, -f.x, 0.0],
        [s.y, u.y, -f.y, 0.0],
        [s.z, u.z, -f.z, 0.0],
        [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
    ]
}

/// Transform a point (w = 1) and return the resulting homogeneous vector.
pub fn mat_transform_point(m: Mat4, p: Vec3) -> [f32; 4] {
    [
        m[0][0] * p.x + m[1][0] * p.y + m[2][0] * p.z + m[3][0],
        m[0][1] * p.x + m[1][1] * p.y + m[2][1] * p.z + m[3][1],
        m[0][2] * p.x + m[1][2] * p.y + m[2][2] * p.z + m[3][2],
        m[0][3] * p.x + m[1][3] * p.y + m[2][3] * p.z + m[3][3],
    ]
}

/// Transform a direction (w = 0): ignores translation, keeps scale/rotation.
pub fn mat_transform_dir(m: Mat4, v: Vec3) -> Vec3 {
    Vec3::new(
        m[0][0] * v.x + m[1][0] * v.y + m[2][0] * v.z,
        m[0][1] * v.x + m[1][1] * v.y + m[2][1] * v.z,
        m[0][2] * v.x + m[1][2] * v.y + m[2][2] * v.z,
    )
}

pub fn mat_inverse(m: Mat4) -> Mat4 {
    // General 4x4 inverse (Cramer / cofactor expansion).
    let mut inv = [[0.0f32; 4]; 4];
    let m00 = m[0][0];
    let m01 = m[0][1];
    let m02 = m[0][2];
    let m03 = m[0][3];
    let m10 = m[1][0];
    let m11 = m[1][1];
    let m12 = m[1][2];
    let m13 = m[1][3];
    let m20 = m[2][0];
    let m21 = m[2][1];
    let m22 = m[2][2];
    let m23 = m[2][3];
    let m30 = m[3][0];
    let m31 = m[3][1];
    let m32 = m[3][2];
    let m33 = m[3][3];

    let s0 = m00 * m11 - m10 * m01;
    let s1 = m00 * m12 - m10 * m02;
    let s2 = m00 * m13 - m10 * m03;
    let s3 = m01 * m12 - m11 * m02;
    let s4 = m01 * m13 - m11 * m03;
    let s5 = m02 * m13 - m12 * m03;
    let c5 = m22 * m33 - m32 * m23;
    let c4 = m21 * m33 - m31 * m23;
    let c3 = m21 * m32 - m31 * m22;
    let c2 = m20 * m33 - m30 * m23;
    let c1 = m20 * m32 - m30 * m22;
    let c0 = m20 * m31 - m30 * m21;

    let det = s0 * c5 - s1 * c4 + s2 * c3 + s3 * c2 - s4 * c1 + s5 * c0;
    if det.abs() < 1e-12 {
        return mat_identity();
    }
    let d = 1.0 / det;

    inv[0][0] = (m11 * c5 - m12 * c4 + m13 * c3) * d;
    inv[0][1] = (-m01 * c5 + m02 * c4 - m03 * c3) * d;
    inv[0][2] = (m31 * s5 - m32 * s4 + m33 * s3) * d;
    inv[0][3] = (-m21 * s5 + m22 * s4 - m23 * s3) * d;

    inv[1][0] = (-m10 * c5 + m12 * c2 - m13 * c1) * d;
    inv[1][1] = (m00 * c5 - m02 * c2 + m03 * c1) * d;
    inv[1][2] = (-m30 * s5 + m32 * s2 - m33 * s1) * d;
    inv[1][3] = (m20 * s5 - m22 * s2 + m23 * s1) * d;

    inv[2][0] = (m10 * c4 - m11 * c2 + m13 * c0) * d;
    inv[2][1] = (-m00 * c4 + m01 * c2 - m03 * c0) * d;
    inv[2][2] = (m30 * s4 - m31 * s2 + m33 * s0) * d;
    inv[2][3] = (-m20 * s4 + m21 * s2 - m23 * s0) * d;

    inv[3][0] = (-m10 * c3 + m11 * c1 - m12 * c0) * d;
    inv[3][1] = (m00 * c3 - m01 * c1 + m02 * c0) * d;
    inv[3][2] = (-m30 * s3 + m31 * s1 - m32 * s0) * d;
    inv[3][3] = (m20 * s3 - m21 * s1 + m22 * s0) * d;

    inv
}

/// A point projected to normalized device coordinates plus its view-space depth.
#[derive(Clone, Copy, Debug)]
pub struct Projected {
    /// `0..1` horizontal screen fraction (left to right).
    pub x: f32,
    /// `0..1` vertical screen fraction (top to bottom).
    pub y: f32,
    /// View-space distance from the camera (positive in front).
    pub depth: f32,
}

/// Extract 6 frustum planes from a column-major view-projection matrix.
///
/// Each plane is `(nx, ny, nz, d)` with the convention that a point `p` is
/// inside the frustum when `dot(n, p) + d >= 0`. The planes are normalized.
/// Order: left, right, bottom, top, near, far.
pub fn frustum_planes(view_proj: Mat4) -> [[f32; 4]; 6] {
    // Rows of the matrix (column-major storage: m[col][row]).
    let row = |r: usize| -> [f32; 4] {
        [
            view_proj[0][r],
            view_proj[1][r],
            view_proj[2][r],
            view_proj[3][r],
        ]
    };
    let r0 = row(0);
    let r1 = row(1);
    let r2 = row(2);
    let r3 = row(3);

    let raw: [[f32; 4]; 6] = [
        // left   = r3 + r0
        [r3[0] + r0[0], r3[1] + r0[1], r3[2] + r0[2], r3[3] + r0[3]],
        // right  = r3 - r0
        [r3[0] - r0[0], r3[1] - r0[1], r3[2] - r0[2], r3[3] - r0[3]],
        // bottom = r3 + r1
        [r3[0] + r1[0], r3[1] + r1[1], r3[2] + r1[2], r3[3] + r1[3]],
        // top    = r3 - r1
        [r3[0] - r1[0], r3[1] - r1[1], r3[2] - r1[2], r3[3] - r1[3]],
        // near   = r3 + r2
        [r3[0] + r2[0], r3[1] + r2[1], r3[2] + r2[2], r3[3] + r2[3]],
        // far    = r3 - r2
        [r3[0] - r2[0], r3[1] - r2[1], r3[2] - r2[2], r3[3] - r2[3]],
    ];

    let mut out = [[0.0f32; 4]; 6];
    for (i, p) in raw.iter().enumerate() {
        let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        if len > 1e-8 {
            out[i] = [p[0] / len, p[1] / len, p[2] / len, p[3] / len];
        } else {
            out[i] = *p;
        }
    }
    out
}

/// Project a world point with `view_proj`. Returns `None` when behind the camera.
pub fn project(view_proj: Mat4, p: Vec3) -> Option<Projected> {
    let clip = mat_transform_point(view_proj, p);
    if clip[3] <= 1e-5 {
        return None;
    }
    Some(Projected {
        x: (clip[0] / clip[3]) * 0.5 + 0.5,
        y: 0.5 - (clip[1] / clip[3]) * 0.5,
        depth: clip[3],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn trs_places_point() {
        let m = mat_trs(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, Vec3::splat(2.0));
        let p = mat_transform_point(m, Vec3::new(1.0, 0.0, 0.0));
        assert!(approx(p[0], 3.0) && approx(p[1], 2.0) && approx(p[2], 3.0));
    }

    #[test]
    fn transform_dir_ignores_translation() {
        let m = mat_trs(
            Vec3::new(10.0, -3.0, 7.0),
            Vec3::ZERO,
            Vec3::new(2.0, 2.0, 2.0),
        );
        let d = mat_transform_dir(m, Vec3::X);
        assert!(approx(d.x, 2.0) && approx(d.y, 0.0) && approx(d.z, 0.0));
    }

    #[test]
    fn inverse_roundtrip() {
        let m = mat_trs(
            Vec3::new(1.5, -2.0, 4.0),
            Vec3::new(20.0, 45.0, -10.0),
            Vec3::new(2.0, 0.5, 3.0),
        );
        let inv = mat_inverse(m);
        let id = mat_mul(m, inv);
        for (c, col) in id.iter().enumerate() {
            for (r, v) in col.iter().enumerate() {
                let expected = if c == r { 1.0 } else { 0.0 };
                assert!(approx(*v, expected), "m[{c}][{r}] = {v}");
            }
        }
    }

    #[test]
    fn perspective_projects_center() {
        let proj = mat_perspective(60f32.to_radians(), 1.6, 0.1, 100.0);
        let view = mat_look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let p = project(mat_mul(proj, view), Vec3::ZERO).unwrap();
        assert!(approx(p.x, 0.5) && approx(p.y, 0.5));
        assert!(p.depth > 0.0);
    }

    #[test]
    fn frustum_planes_keep_origin_and_cull_behind() {
        let proj = mat_perspective(60f32.to_radians(), 1.6, 0.1, 100.0);
        let view = mat_look_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Vec3::Y);
        let planes = frustum_planes(mat_mul(proj, view));
        // Origin is inside the frustum.
        for pl in &planes {
            let d = pl[0] * 0.0 + pl[1] * 0.0 + pl[2] * 0.0 + pl[3];
            assert!(d >= 0.0, "origin outside plane {pl:?}");
        }
        // A point far behind the camera is outside the frustum: it must fail
        // at least one plane (i.e. NOT be inside all six).
        let behind = Vec3::new(0.0, 0.0, 10.0);
        let inside_all = planes
            .iter()
            .all(|pl| pl[0] * behind.x + pl[1] * behind.y + pl[2] * behind.z + pl[3] >= 0.0);
        assert!(!inside_all, "behind-camera point should be culled");
    }

    fn assert_mat_close(a: &Mat4, b: &Mat4) {
        for c in 0..4 {
            for r in 0..4 {
                assert!(
                    approx(a[c][r], b[c][r]),
                    "m[{c}][{r}]: {} vs {}",
                    a[c][r],
                    b[c][r]
                );
            }
        }
    }

    #[test]
    fn quat_from_euler_matches_mat_trs() {
        for e in [
            Vec3::ZERO,
            Vec3::new(30.0, 45.0, 60.0),
            Vec3::new(-20.0, 80.0, 10.0),
            Vec3::new(170.0, -30.0, 45.0),
            Vec3::new(10.0, -89.0, -170.0),
        ] {
            let from_trs = mat_trs(Vec3::ZERO, e, Vec3::ONE);
            let from_quat = Quat::from_euler_deg(e).to_mat4();
            assert_mat_close(&from_quat, &from_trs);
        }
    }

    #[test]
    fn quat_euler_roundtrip_preserves_rotation() {
        for e in [
            Vec3::new(30.0, 45.0, 60.0),
            Vec3::new(-20.0, 80.0, 10.0),
            Vec3::new(170.0, -30.0, 45.0),
            Vec3::new(25.0, 90.0, 40.0), // gimbal lock on Y
            Vec3::new(25.0, -90.0, 40.0),
        ] {
            let q = Quat::from_euler_deg(e);
            let back = q.to_euler_deg();
            let q2 = Quat::from_euler_deg(back);
            assert_mat_close(&q2.to_mat4(), &q.to_mat4());
        }
    }

    #[test]
    fn slerp_takes_shortest_path() {
        // 350° -> 10° about Z: the short way passes through 0°, not 180°.
        let a = Quat::from_euler_deg(Vec3::new(0.0, 0.0, 350.0));
        let b = Quat::from_euler_deg(Vec3::new(0.0, 0.0, 10.0));
        let mid = Quat::slerp(a, b, 0.5);
        let e = mid.to_euler_deg();
        assert!(
            e.z.abs() < 1.0 || (e.z - 360.0).abs() < 1.0,
            "mid z = {}",
            e.z
        );
        // Endpoints are preserved.
        assert!((Quat::slerp(a, b, 0.0).dot(a)).abs() > 0.9999);
        assert!((Quat::slerp(a, b, 1.0).dot(b)).abs() > 0.9999);
    }
}

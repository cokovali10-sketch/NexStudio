//! Procedural materials: noise and texture generation.
//!
//! Generates CPU-side procedural textures (value noise, fBM, voronoi, gradient)
//! that can be baked into material maps. All functions are deterministic and
//! dependency-free.

/// Fast 2D integer hash in `0..1`.
fn hash2(n: Vec2) -> f32 {
    let x = n.x as i32 as u32;
    let y = n.y as i32 as u32;
    let mut h = x.wrapping_mul(0x27d4_eb2d) ^ y.wrapping_mul(0x1656_67b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h as f32) / (u32::MAX as f32)
}

/// Value noise at 2D point.
pub fn value_noise_2d(p: Vec2) -> f32 {
    let i = p.floor();
    let f0 = p - i;
    // Smoothstep per component.
    let fx = f0.x * f0.x * (3.0 - 2.0 * f0.x);
    let fy = f0.y * f0.y * (3.0 - 2.0 * f0.y);
    let f = Vec2::new(fx, fy);
    let a = hash2(i);
    let b = hash2(i + Vec2::new(1.0, 0.0));
    let c = hash2(i + Vec2::new(0.0, 1.0));
    let d = hash2(i + Vec2::new(1.0, 1.0));
    a + (b - a) * f.x + (c - a) * f.y + (a - b - c + d) * f.x * f.y
}

/// Fractal Brownian Motion over value noise.
pub fn fbm_2d(p: Vec2, octaves: u32) -> f32 {
    let mut v = 0.0;
    let mut amp = 0.5;
    let mut max = 0.0;
    let mut pp = p;
    for _ in 0..octaves {
        v += value_noise_2d(pp) * amp;
        max += amp;
        pp *= 2.0;
        amp *= 0.5;
    }
    if max <= 0.0 {
        return 0.0;
    }
    v / max
}

/// Voronoi (Worley) distance at 2D point: distance to nearest feature point.
pub fn voronoi_2d(p: Vec2) -> f32 {
    let i = p.floor();
    let mut md = 1e9f32;
    for y in -1..=1i32 {
        for x in -1..=1i32 {
            let g = i + Vec2::new(x as f32, y as f32);
            let h = hash2(g);
            let offset = Vec2::new(h, (h * 57.0).fract());
            let feature = g + offset;
            let d = (feature - p).length();
            if d < md {
                md = d;
            }
        }
    }
    md.clamp(0.0, 1.0)
}

/// A 2D vector with small helpers used by the procedural generator.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }
    pub fn floor(self) -> Self {
        Self {
            x: self.x.floor(),
            y: self.y.floor(),
        }
    }
    pub fn fract(self) -> Self {
        Self {
            x: self.x.fract(),
            y: self.y.fract(),
        }
    }
    pub fn normalize_or_zero(self) -> Self {
        let l = (self.x * self.x + self.y * self.y).sqrt();
        if l <= 1e-6 {
            Self::ZERO
        } else {
            Self {
                x: self.x / l,
                y: self.y / l,
            }
        }
    }
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

impl std::ops::Add for Vec2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self {
            x: self.x + o.x,
            y: self.y + o.y,
        }
    }
}
impl std::ops::Sub for Vec2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self {
            x: self.x - o.x,
            y: self.y - o.y,
        }
    }
}
impl std::ops::Mul<f32> for Vec2 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
        }
    }
}
impl std::ops::MulAssign<f32> for Vec2 {
    fn mul_assign(&mut self, s: f32) {
        self.x *= s;
        self.y *= s;
    }
}
impl std::ops::Mul<Vec2> for Vec2 {
    type Output = Self;
    fn mul(self, o: Self) -> Self {
        Self {
            x: self.x * o.x,
            y: self.y * o.y,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcTextureKind {
    Noise,
    Fbm,
    Voronoi,
    Gradient,
}

/// Generate a grayscale procedural texture (values in 0..1).
pub fn generate_texture(kind: ProcTextureKind, width: u32, height: u32, scale: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let p = Vec2::new(x as f32, y as f32) * scale;
            let v = match kind {
                ProcTextureKind::Noise => value_noise_2d(p),
                ProcTextureKind::Fbm => fbm_2d(p, 4),
                ProcTextureKind::Voronoi => voronoi_2d(p),
                ProcTextureKind::Gradient => {
                    let n = p.normalize_or_zero();
                    (n.x + 1.0) * 0.5
                }
            };
            out.push(v.clamp(0.0, 1.0));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_deterministic_and_in_range() {
        let p = Vec2::new(1.3, 2.7);
        let a = value_noise_2d(p);
        let b = value_noise_2d(p);
        assert_eq!(a, b);
        assert!((0.0..=1.0).contains(&a));
    }

    #[test]
    fn fbm_is_deterministic_and_in_range() {
        let p = Vec2::new(0.4, 0.9);
        assert_eq!(fbm_2d(p, 4), fbm_2d(p, 4));
        assert!((0.0..=1.0).contains(&fbm_2d(p, 4)));
    }

    #[test]
    fn voronoi_is_deterministic_and_in_range() {
        let p = Vec2::new(2.1, -1.3);
        assert_eq!(voronoi_2d(p), voronoi_2d(p));
        assert!((0.0..=1.0).contains(&voronoi_2d(p)));
    }

    #[test]
    fn gradient_matches_direction() {
        // 2x1 texture, scale 1: right column is at (1, 0) -> gradient near 1.
        let v = generate_texture(ProcTextureKind::Gradient, 2, 1, 1.0);
        assert!(v[1] > 0.9);
        assert!((v[0] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn texture_dimensions() {
        let tex = generate_texture(ProcTextureKind::Noise, 4, 3, 0.5);
        assert_eq!(tex.len(), 12);
        for v in &tex {
            assert!(*v >= 0.0 && *v <= 1.0);
        }
    }
}

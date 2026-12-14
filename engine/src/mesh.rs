//! Procedural primitive meshes.
//!
//! Ships analytic primitives (cube, sphere, plane, ground grid) so the
//! editor has something real to manipulate before the glTF importer lands.

use crate::math::Vec3;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub uv: [f32; 2],
}

impl Vertex {
    pub const fn new(position: [f32; 3], normal: [f32; 3], color: [f32; 3]) -> Self {
        Self {
            position,
            normal,
            color,
            uv: [0.0, 0.0],
        }
    }

    pub const fn with_uv(
        position: [f32; 3],
        normal: [f32; 3],
        color: [f32; 3],
        uv: [f32; 2],
    ) -> Self {
        Self {
            position,
            normal,
            color,
            uv,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn vertex_count(&self) -> u32 {
        self.vertices.len() as u32
    }

    pub fn index_count(&self) -> u32 {
        self.indices.len() as u32
    }
}

/// Axis-aligned box centered on the origin.
pub fn cube(half_extent: f32, color: [f32; 3]) -> MeshData {
    let h = half_extent;
    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);

    // (normal, tangent u, tangent v) per face, counter-clockwise when viewed from outside.
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ];

    for (normal, u, v) in faces {
        let n = Vec3::from_array(normal);
        let uu = Vec3::from_array(u);
        let vv = Vec3::from_array(v);
        let center = n * h;
        let base = vertices.len() as u32;
        // UV corners: (0,0), (1,0), (1,1), (0,1).
        let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for (su, sv) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = center + uu * (su * h) + vv * (sv * h);
            let idx = vertices.len() as u32 - base;
            vertices.push(Vertex::with_uv(
                p.to_array(),
                normal,
                color,
                uvs[idx as usize],
            ));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    MeshData { vertices, indices }
}

/// UV sphere. `segments` is the longitude count, `rings` the latitude count.
pub fn sphere(radius: f32, segments: u32, rings: u32, color: [f32; 3]) -> MeshData {
    let segments = segments.max(3);
    let rings = rings.max(2);
    let mut vertices = Vec::with_capacity(((segments + 1) * (rings + 1)) as usize);
    let mut indices = Vec::with_capacity((segments * rings * 6) as usize);

    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let theta = v * std::f32::consts::PI;
        let (sin_t, cos_t) = theta.sin_cos();
        for seg in 0..=segments {
            let u = seg as f32 / segments as f32;
            let phi = u * std::f32::consts::TAU;
            let (sin_p, cos_p) = phi.sin_cos();
            let n = Vec3::new(sin_t * cos_p, cos_t, sin_t * sin_p);
            vertices.push(Vertex::with_uv(
                (n * radius).to_array(),
                n.to_array(),
                color,
                [u, v],
            ));
        }
    }

    let stride = segments + 1;
    for ring in 0..rings {
        for seg in 0..segments {
            let a = ring * stride + seg;
            let b = a + stride;
            // Outward (counter-clockwise from outside) winding. Skip the
            // degenerate half-quad at each pole, where two ring vertices
            // collapse onto the pole point.
            if ring > 0 {
                indices.extend_from_slice(&[a, a + 1, b]);
            }
            if ring + 1 < rings {
                indices.extend_from_slice(&[a + 1, b + 1, b]);
            }
        }
    }

    MeshData { vertices, indices }
}

/// Flat plane in the XZ ground plane, centered on the origin.
pub fn plane(size: f32, color: [f32; 3]) -> MeshData {
    let h = size * 0.5;
    let n = [0.0, 1.0, 0.0];
    let vertices = vec![
        Vertex::with_uv([-h, 0.0, -h], n, color, [0.0, 0.0]),
        Vertex::with_uv([h, 0.0, -h], n, color, [1.0, 0.0]),
        Vertex::with_uv([h, 0.0, h], n, color, [1.0, 1.0]),
        Vertex::with_uv([-h, 0.0, h], n, color, [0.0, 1.0]),
    ];
    MeshData {
        vertices,
        indices: vec![0, 2, 1, 0, 3, 2],
    }
}

/// Line-list vertices for a ground grid, returned as raw `[x, y, z, r, g, b]` pairs.
/// A cylinder along the Y axis (radius, height, segments): smooth side
/// with wrapped UV seam, plus normal-shaded caps. Wheels are cylinders
/// rotated 90° around Z/X as needed.
pub fn cylinder(radius: f32, height: f32, segments: u32, color: [f32; 3]) -> MeshData {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let seg = segments.max(3);
    let half = height * 0.5;
    // Side (duplicated seam column for the UV wrap).
    for i in 0..=seg {
        let u = i as f32 / seg as f32;
        let a = u * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        let n = [c, 0.0, s];
        vertices.push(Vertex::with_uv(
            [c * radius, -half, s * radius],
            n,
            color,
            [u, 0.0],
        ));
        vertices.push(Vertex::with_uv(
            [c * radius, half, s * radius],
            n,
            color,
            [u, 1.0],
        ));
    }
    for i in 0..seg {
        let a = i * 2;
        // Outward winding (matches the sphere/cone convention).
        indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    // Caps: center fan with flat ±Y normals.
    for cap in 0..2 {
        let up = cap == 1;
        let y = if up { half } else { -half };
        let n = [0.0, if up { 1.0 } else { -1.0 }, 0.0];
        let center = vertices.len() as u32;
        vertices.push(Vertex::with_uv([0.0, y, 0.0], n, color, [0.5, 0.5]));
        let ring_start = vertices.len() as u32;
        for i in 0..=seg {
            let u = i as f32 / seg as f32;
            let a = u * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            vertices.push(Vertex::with_uv(
                [c * radius, y, s * radius],
                n,
                color,
                [c * 0.5 + 0.5, s * 0.5 + 0.5],
            ));
        }
        for i in 0..seg {
            let a = ring_start + i;
            if up {
                indices.extend_from_slice(&[center, a, a + 1]);
            } else {
                indices.extend_from_slice(&[center, a + 1, a]);
            }
        }
    }
    MeshData { vertices, indices }
}

/// A cone (radius, height, segments).
pub fn cone(radius: f32, height: f32, segments: u32, color: [f32; 3]) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let seg = segments.max(3);
    let half = height * 0.5;
    vertices.push(Vertex::with_uv(
        [0.0, half, 0.0],
        [0.0, 1.0, 0.0],
        color,
        [0.5, 1.0],
    ));
    for i in 0..=seg {
        let u = i as f32 / seg as f32;
        let a = u * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        vertices.push(Vertex::with_uv(
            [radius * c, -half, radius * s],
            [c, 0.3, s],
            color,
            [u, 0.0],
        ));
    }
    for i in 0..seg {
        indices.extend_from_slice(&[0, i + 1, i + 2]);
    }
    MeshData { vertices, indices }
}

/// A torus (major radius, minor radius, segments, sides).
pub fn torus(major: f32, minor: f32, seg: u32, sides: u32, color: [f32; 3]) -> MeshData {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let (seg, sides) = (seg.max(3), sides.max(3));
    for i in 0..=seg {
        let u = i as f32 / seg as f32;
        let a = u * std::f32::consts::TAU;
        let (sa, ca) = a.sin_cos();
        for j in 0..=sides {
            let v = j as f32 / sides as f32;
            let b = v * std::f32::consts::TAU;
            let (sb, cb) = b.sin_cos();
            let r = major + minor * cb;
            vertices.push(Vertex::with_uv(
                [r * ca, minor * sb, r * sa],
                [cb * ca, sb, cb * sa],
                color,
                [u, v],
            ));
        }
    }
    let row = sides + 1;
    for i in 0..seg {
        for j in 0..sides {
            let a = i * row + j;
            let b = a + row;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    MeshData { vertices, indices }
}

/// A procedural terrain heightmap (size, resolution, height, seed).
pub fn terrain(size: f32, res: u32, height: f32, seed: u32, color: [f32; 3]) -> MeshData {
    let res = res.max(2);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let half = size * 0.5;
    let mut rng = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    let mut noise = Vec::with_capacity((res as usize + 1) * (res as usize + 1));
    for _ in 0..(res as usize + 1) * (res as usize + 1) {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        noise.push((rng as f32 / u32::MAX as f32) * height);
    }
    for z in 0..=res {
        for x in 0..=res {
            let fx = x as f32 / res as f32;
            let fz = z as f32 / res as f32;
            let y = noise[z as usize * (res as usize + 1) + x as usize];
            vertices.push(Vertex::with_uv(
                [-half + fx * size, y, -half + fz * size],
                [0.0, 1.0, 0.0],
                color,
                [fx, fz],
            ));
        }
    }
    let row = res + 1;
    for z in 0..res {
        for x in 0..res {
            let a = z * row + x;
            let b = a + row;
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    MeshData { vertices, indices }
}

pub fn grid_lines(half_extent: i32, step: f32) -> Vec<[f32; 6]> {
    let mut out = Vec::new();
    let extent = half_extent.max(1);
    let span = extent as f32 * step;
    let axis_color = [0.32, 0.34, 0.40];
    let major_color = [0.48, 0.50, 0.58];
    let x_axis_color = [0.75, 0.28, 0.30];
    let z_axis_color = [0.28, 0.45, 0.80];

    for i in -extent..=extent {
        let p = i as f32 * step;
        let color = if i == 0 {
            z_axis_color
        } else if i % 10 == 0 {
            major_color
        } else {
            axis_color
        };
        out.push([-span, 0.0, p, color[0], color[1], color[2]]);
        out.push([span, 0.0, p, color[0], color[1], color[2]]);

        let color = if i == 0 {
            x_axis_color
        } else if i % 10 == 0 {
            major_color
        } else {
            axis_color
        };
        out.push([p, 0.0, -span, color[0], color[1], color[2]]);
        out.push([p, 0.0, span, color[0], color[1], color[2]]);
    }
    out
}

/// Capsule along Y (`height` is the total tip-to-tip length): a cylinder
/// wall between two hemisphere caps, smooth normals and a wrapped UV seam.
/// Useful for characters, limbs and rounded props.
pub fn capsule(radius: f32, height: f32, segments: u32, rings: u32, color: [f32; 3]) -> MeshData {
    let segments = segments.max(3);
    let rings = rings.max(2);
    let half = height.abs() * 0.5;
    let cyl = (half - radius).max(0.0);
    let mut vertices = Vec::with_capacity(((segments + 1) * (rings + 1)) as usize);
    let mut indices = Vec::with_capacity((segments * rings * 6) as usize);

    for ring in 0..=rings {
        let v = ring as f32 / rings as f32;
        let theta = v * std::f32::consts::PI;
        let (sin_t, cos_t) = theta.sin_cos();
        // Shift each hemisphere by half the cylindrical wall's length; the
        // equator ring sits at +cyl and the next band spans the wall.
        let y_shift = if cos_t >= 0.0 { cyl } else { -cyl };
        for seg in 0..=segments {
            let u = seg as f32 / segments as f32;
            let phi = u * std::f32::consts::TAU;
            let (sin_p, cos_p) = phi.sin_cos();
            let n = Vec3::new(sin_t * cos_p, cos_t, sin_t * sin_p);
            let pos = Vec3::new(n.x * radius, n.y * radius + y_shift, n.z * radius);
            vertices.push(Vertex::with_uv(pos.to_array(), n.to_array(), color, [u, v]));
        }
    }

    let stride = segments + 1;
    for ring in 0..rings {
        for seg in 0..segments {
            let a = ring * stride + seg;
            let b = a + stride;
            if ring > 0 {
                indices.extend_from_slice(&[a, a + 1, b]);
            }
            if ring + 1 < rings {
                indices.extend_from_slice(&[a + 1, b + 1, b]);
            }
        }
    }

    MeshData { vertices, indices }
}

/// Build a unique edge list from triangle indices (for wireframe rendering).
///
/// Each undirected edge `{a, b}` appears once, as the pair `(a, b)`.
pub fn edge_indices(indices: &[u32]) -> Vec<u32> {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(indices.len() * 2);
    for tri in indices.as_chunks::<3>().0 {
        let (a, b, c) = (tri[0], tri[1], tri[2]);
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            if seen.insert(key) {
                out.push(u);
                out.push(v);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_has_24_vertices_and_36_indices() {
        let m = cube(0.5, [1.0, 1.0, 1.0]);
        assert_eq!(m.vertex_count(), 24);
        assert_eq!(m.index_count(), 36);
        assert!(m.indices.iter().all(|i| *i < m.vertex_count()));
    }

    #[test]
    fn sphere_indices_in_range() {
        let m = sphere(1.0, 16, 8, [1.0, 1.0, 1.0]);
        assert_eq!(m.vertex_count(), 17 * 9);
        // No degenerate pole triangles: two per quad minus the poles.
        assert_eq!(m.index_count(), 16 * 7 * 6);
        assert!(m.indices.iter().all(|i| *i < m.vertex_count()));
        // Every vertex must lie on the sphere.
        for v in &m.vertices {
            let len = Vec3::from_array(v.position).length();
            assert!((len - 1.0).abs() < 1e-4, "len = {len}");
        }
    }

    #[test]
    fn sphere_faces_wind_outward() {
        let m = sphere(1.0, 24, 16, [1.0; 3]);
        for tri in m.indices.as_chunks::<3>().0 {
            let a = Vec3::from_array(m.vertices[tri[0] as usize].position);
            let b = Vec3::from_array(m.vertices[tri[1] as usize].position);
            let c = Vec3::from_array(m.vertices[tri[2] as usize].position);
            let n = (b - a).cross(c - a);
            assert!(n.length() > 1e-6, "degenerate sphere triangle");
            let centroid = (a + b + c) / 3.0;
            assert!(n.dot(centroid) > 0.0, "triangle wound inward: {tri:?}");
        }
    }

    #[test]
    fn grid_lines_are_pairs() {
        let lines = grid_lines(2, 1.0);
        assert_eq!(lines.len() % 2, 0);
        assert_eq!(lines.len(), 5 * 4);
    }

    #[test]
    fn grid_emphasizes_major_unit_lines() {
        let lines = grid_lines(20, 1.0);
        let major = [0.48, 0.50, 0.58];
        let majors = lines.iter().filter(|l| [l[3], l[4], l[5]] == major).count();
        // Four major positions each way (-20, -10, 10, 20), two line ends each.
        assert_eq!(majors, 4 * 2 * 2);
        // The axes stay tinted, not major-colored.
        let axes = lines
            .iter()
            .filter(|l| l[3] == 0.75 || l[3] == 0.28)
            .count();
        assert_eq!(axes, 4);
    }

    #[test]
    fn capsule_spans_height_and_keeps_radius() {
        let m = capsule(0.5, 2.0, 16, 8, [1.0; 3]);
        assert_eq!(m.vertex_count(), 17 * 9);
        let r = 0.5;
        for v in &m.vertices {
            let p = Vec3::from_array(v.position);
            let radial = (p.x * p.x + p.z * p.z).sqrt();
            assert!(radial <= r + 1e-4, "radial {radial}");
            assert!(p.y.abs() <= 1.0 + 1e-4, "height y {}", p.y);
            // Points on the caps sit on spheres centered at ±(half - r).
            if radial < r - 1e-3 {
                let center_y = if p.y > 0.0 { 0.5 } else { -0.5 };
                let d = Vec3::new(p.x, p.y - center_y, p.z).length();
                assert!((d - r).abs() < 1e-3, "cap sphere distance {d}");
            }
        }
        // Zero-height capsule degenerates to a sphere's bounds.
        let ball = capsule(1.0, 0.0, 12, 6, [1.0; 3]);
        assert!(
            ball.vertices
                .iter()
                .all(|v| v.position[1].abs() <= 1.0 + 1e-4)
        );
    }

    #[test]
    fn cone_and_torus_and_terrain_build() {
        assert!(!cone(0.5, 1.0, 16, [1.0; 3]).vertices.is_empty());
        assert!(!torus(1.0, 0.3, 16, 8, [1.0; 3]).vertices.is_empty());
        assert!(!terrain(10.0, 8, 2.0, 42, [1.0; 3]).vertices.is_empty());
    }

    #[test]
    fn edge_indices_dedupes_shared_edges() {
        // Two triangles sharing an edge: (0,1,2) and (1,2,3).
        let indices = [0, 1, 2, 1, 2, 3];
        let edges = edge_indices(&indices);
        // 5 unique edges: 0-1, 1-2, 2-0, 2-3, 3-1.
        assert_eq!(edges.len(), 10);
        // Each edge appears exactly once.
        let mut pairs: Vec<(u32, u32)> = edges
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if c[0] < c[1] {
                    (c[0], c[1])
                } else {
                    (c[1], c[0])
                }
            })
            .collect();
        pairs.sort();
        pairs.dedup();
        assert_eq!(pairs.len(), 5);
    }
}

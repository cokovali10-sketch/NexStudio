//! Procedural primitive meshes.
//!
//! Phase 1 ships analytic primitives (cube, sphere, plane, ground grid) so the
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

#[derive(Clone, Debug, Default)]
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
            let idx = vertices.len() as u32 - base as u32;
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
            indices.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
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
pub fn grid_lines(half_extent: i32, step: f32) -> Vec<[f32; 6]> {
    let mut out = Vec::new();
    let extent = half_extent.max(1);
    let span = extent as f32 * step;
    let axis_color = [0.32, 0.34, 0.40];
    let x_axis_color = [0.75, 0.28, 0.30];
    let z_axis_color = [0.28, 0.45, 0.80];

    for i in -extent..=extent {
        let p = i as f32 * step;
        let color = if i == 0 { z_axis_color } else { axis_color };
        out.push([-span, 0.0, p, color[0], color[1], color[2]]);
        out.push([span, 0.0, p, color[0], color[1], color[2]]);

        let color = if i == 0 { x_axis_color } else { axis_color };
        out.push([p, 0.0, -span, color[0], color[1], color[2]]);
        out.push([p, 0.0, span, color[0], color[1], color[2]]);
    }
    out
}

/// Build a unique edge list from triangle indices (for wireframe rendering).
///
/// Each undirected edge `{a, b}` appears once, as the pair `(a, b)`.
pub fn edge_indices(indices: &[u32]) -> Vec<u32> {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(indices.len() * 2);
    for tri in indices.chunks_exact(3) {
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
        assert_eq!(m.index_count(), 16 * 8 * 6);
        assert!(m.indices.iter().all(|i| *i < m.vertex_count()));
        // Every vertex must lie on the sphere.
        for v in &m.vertices {
            let len = Vec3::from_array(v.position).length();
            assert!((len - 1.0).abs() < 1e-4, "len = {len}");
        }
    }

    #[test]
    fn grid_lines_are_pairs() {
        let lines = grid_lines(2, 1.0);
        assert_eq!(lines.len() % 2, 0);
        assert_eq!(lines.len(), 5 * 4);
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
            .chunks_exact(2)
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

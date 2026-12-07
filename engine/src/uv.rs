//! UV generation: smart projection + island packing.
//!
//! `smart_project` is a Blender-style "Smart UV Project": triangles are grouped
//! by their dominant normal axis (6 groups = ±X/±Y/±Z), each group is projected
//! onto its plane, then all islands are packed into the 0..1 tile with a margin.
//! Vertices are split per triangle so islands never share UVs (seam-safe).

use crate::math::Vec3;
use crate::mesh::{MeshData, Vertex};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
}

/// Dominant axis + sign of a normal.
fn dominant_axis(n: Vec3) -> (Axis, f32) {
    let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
    if ax >= ay && ax >= az {
        (Axis::X, if n.x < 0.0 { -1.0 } else { 1.0 })
    } else if ay >= az {
        (Axis::Y, if n.y < 0.0 { -1.0 } else { 1.0 })
    } else {
        (Axis::Z, if n.z < 0.0 { -1.0 } else { 1.0 })
    }
}

/// Group index 0..6 for a (axis, sign) pair.
fn group_index(axis: Axis, sign: f32) -> usize {
    axis.index() * 2 + if sign < 0.0 { 1 } else { 0 }
}

/// Project a 3D point onto the plane perpendicular to `axis`.
fn project(p: [f32; 3], axis: Axis, sign: f32) -> [f32; 2] {
    match axis {
        Axis::X => [p[2] * sign, p[1]],
        Axis::Y => [p[0], p[2] * sign],
        Axis::Z => [p[0] * sign, p[1]],
    }
}

/// Smart UV project a triangle mesh into the 0..1 tile.
///
/// Returns a new `MeshData` with split vertices (3 per triangle) and computed
/// UVs. `margin` (0..0.25) is the padding kept around each packed island.
pub fn smart_project(data: &MeshData, margin: f32) -> MeshData {
    let margin = margin.clamp(0.0, 0.25);
    let tris: Vec<[u32; 3]> = data
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect();

    let mut tri_group = Vec::with_capacity(tris.len());
    let mut tri_uv2: Vec<[[f32; 2]; 3]> = Vec::with_capacity(tris.len());
    let mut gmin = [[f32::INFINITY; 2]; 6];
    let mut gmax = [[f32::NEG_INFINITY; 2]; 6];
    let mut group_used = [false; 6];

    for tri in &tris {
        let a = Vec3::from_array(data.vertices[tri[0] as usize].position);
        let b = Vec3::from_array(data.vertices[tri[1] as usize].position);
        let c = Vec3::from_array(data.vertices[tri[2] as usize].position);
        let n = (b - a).cross(c - a).normalize();
        let (axis, sign) = dominant_axis(n);
        let gi = group_index(axis, sign);
        group_used[gi] = true;

        let p0 = project(data.vertices[tri[0] as usize].position, axis, sign);
        let p1 = project(data.vertices[tri[1] as usize].position, axis, sign);
        let p2 = project(data.vertices[tri[2] as usize].position, axis, sign);
        tri_group.push(gi);
        tri_uv2.push([p0, p1, p2]);
        for p in [p0, p1, p2] {
            gmin[gi][0] = gmin[gi][0].min(p[0]);
            gmin[gi][1] = gmin[gi][1].min(p[1]);
            gmax[gi][0] = gmax[gi][0].max(p[0]);
            gmax[gi][1] = gmax[gi][1].max(p[1]);
        }
    }

    // Grid-pack the used groups into the 0..1 tile.
    let used: Vec<usize> = (0..6).filter(|&g| group_used[g]).collect();
    let g = used.len().max(1);
    let cols = (g as f32).sqrt().ceil() as usize;
    let rows = g.div_ceil(cols);
    let cell_w = 1.0 / cols as f32;
    let cell_h = 1.0 / rows as f32;

    let mut scale = [[1.0f32; 2]; 6];
    let mut off = [[0.0f32; 2]; 6];
    for (slot, &gi) in used.iter().enumerate() {
        let r = slot / cols;
        let c = slot % cols;
        let cell_min_x = c as f32 * cell_w;
        let cell_min_y = r as f32 * cell_h;
        let bw = (gmax[gi][0] - gmin[gi][0]).max(1e-6);
        let bh = (gmax[gi][1] - gmin[gi][1]).max(1e-6);
        let avail_w = (cell_w - 2.0 * margin).max(1e-6);
        let avail_h = (cell_h - 2.0 * margin).max(1e-6);
        let s = (avail_w / bw).min(avail_h / bh);
        scale[gi] = [s, s];
        off[gi] = [
            cell_min_x + margin - gmin[gi][0] * s,
            cell_min_y + margin - gmin[gi][1] * s,
        ];
    }

    let mut out = MeshData::default();
    out.vertices.reserve(tris.len() * 3);
    out.indices.reserve(tris.len() * 3);
    for (ti, tri) in tris.iter().enumerate() {
        let gi = tri_group[ti];
        for k in 0..3 {
            let src = &data.vertices[tri[k] as usize];
            let uv = tri_uv2[ti][k];
            let u = uv[0] * scale[gi][0] + off[gi][0];
            let v = uv[1] * scale[gi][1] + off[gi][1];
            out.vertices
                .push(Vertex::with_uv(src.position, src.normal, src.color, [u, v]));
        }
        let base = (ti * 3) as u32;
        out.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh;

    #[test]
    fn cube_uvs_in_unit_tile() {
        let data = mesh::cube(0.5, [1.0; 3]);
        let out = smart_project(&data, 0.02);
        // Vertices are split per triangle (seam-safe): 3 per triangle.
        assert_eq!(out.vertex_count(), data.index_count());
        assert_eq!(out.index_count(), data.index_count());
        for v in &out.vertices {
            assert!(
                v.uv[0] >= -1e-4 && v.uv[0] <= 1.0 + 1e-4,
                "u out of range: {}",
                v.uv[0]
            );
            assert!(
                v.uv[1] >= -1e-4 && v.uv[1] <= 1.0 + 1e-4,
                "v out of range: {}",
                v.uv[1]
            );
        }
    }

    #[test]
    fn cube_has_six_islands() {
        // A cube's 6 axis-aligned faces map to 6 distinct groups.
        let data = mesh::cube(0.5, [1.0; 3]);
        let out = smart_project(&data, 0.02);
        let mut groups: Vec<usize> = Vec::new();
        for tri in out.indices.as_chunks::<3>().0 {
            let a = Vec3::from_array(out.vertices[tri[0] as usize].position);
            let b = Vec3::from_array(out.vertices[tri[1] as usize].position);
            let c = Vec3::from_array(out.vertices[tri[2] as usize].position);
            let n = (b - a).cross(c - a).normalize();
            let (axis, sign) = dominant_axis(n);
            let gi = group_index(axis, sign);
            if !groups.contains(&gi) {
                groups.push(gi);
            }
        }
        assert_eq!(
            groups.len(),
            6,
            "expected 6 UV islands, got {}",
            groups.len()
        );
    }

    #[test]
    fn sphere_uvs_in_unit_tile() {
        let data = mesh::sphere(0.5, 24, 16, [1.0; 3]);
        let out = smart_project(&data, 0.02);
        for v in &out.vertices {
            assert!(v.uv[0] >= -1e-4 && v.uv[0] <= 1.0 + 1e-4);
            assert!(v.uv[1] >= -1e-4 && v.uv[1] <= 1.0 + 1e-4);
        }
    }
}

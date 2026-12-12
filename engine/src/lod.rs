//! Automatic level-of-detail generation by vertex clustering.
//!
//! Imported meshes used to have a single detail level, so a far-away 1M
//! triangle asset cost the same as one in front of the camera. Vertices are
//! snapped to a cubic grid (cell size derived from the model bounds), each
//! occupied cell becomes one averaged vertex, and collapsed or duplicate
//! triangles are dropped. The result keeps the silhouette coarse but cheap,
//! which is exactly what a distance LOD wants.

use crate::mesh::{MeshData, Vertex};

/// Minimum triangle count worth generating LODs for; small props gain
/// nothing and would only add draw-state churn.
const MIN_TRIANGLES_FOR_LOD: usize = 400;
/// A level is kept only if it removes at least this share of vertices.
const MIN_REDUCTION: f32 = 0.2;
/// Grid resolutions for the generated levels (cells across the largest axis).
const LEVEL_GRIDS: [u32; 2] = [32, 12];

struct Accum {
    position: [f64; 3],
    normal: [f64; 3],
    color: [f64; 3],
    uv: [f64; 2],
    count: f64,
}

/// Collapse `data` onto a `grid`-cell cubic grid. Deterministic: cells are
/// numbered in first-seen vertex order and output triangles keep input order.
pub fn decimate(data: &MeshData, grid: u32) -> MeshData {
    if data.vertices.is_empty() || grid == 0 {
        return data.clone();
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in &data.vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    let extent = (0..3)
        .map(|i| (max[i] - min[i]).max(0.0))
        .fold(0.0f32, f32::max);
    if extent <= 1e-9 {
        return data.clone();
    }
    let cell = extent / grid as f32;

    let mut cells: std::collections::HashMap<(i32, i32, i32), usize> =
        std::collections::HashMap::new();
    let mut order: Vec<(i32, i32, i32)> = Vec::new();
    let mut accum: Vec<Accum> = Vec::new();
    let mut remap: Vec<u32> = Vec::with_capacity(data.vertices.len());
    let last = grid as i32 - 1;
    for v in &data.vertices {
        let cell_of = |axis: usize| {
            (((v.position[axis] - min[axis]) / cell + 1e-4).floor() as i32).clamp(0, last)
        };
        let key = (cell_of(0), cell_of(1), cell_of(2));
        let idx = *cells.entry(key).or_insert_with(|| {
            order.push(key);
            accum.push(Accum {
                position: [0.0; 3],
                normal: [0.0; 3],
                color: [0.0; 3],
                uv: [0.0; 2],
                count: 0.0,
            });
            accum.len() - 1
        });
        let a = &mut accum[idx];
        for i in 0..3 {
            a.position[i] += v.position[i] as f64;
            a.normal[i] += v.normal[i] as f64;
            a.color[i] += v.color[i] as f64;
        }
        a.uv[0] += v.uv[0] as f64;
        a.uv[1] += v.uv[1] as f64;
        a.count += 1.0;
        remap.push(idx as u32);
    }

    let vertices: Vec<Vertex> = accum
        .iter()
        .map(|a| {
            let inv = 1.0 / a.count;
            let position = [
                (a.position[0] * inv) as f32,
                (a.position[1] * inv) as f32,
                (a.position[2] * inv) as f32,
            ];
            let mut normal = [
                (a.normal[0] * inv) as f32,
                (a.normal[1] * inv) as f32,
                (a.normal[2] * inv) as f32,
            ];
            let len =
                (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
            if len > 1e-6 {
                for n in &mut normal {
                    *n /= len;
                }
            } else {
                normal = [0.0, 1.0, 0.0];
            }
            Vertex::with_uv(
                position,
                normal,
                [
                    (a.color[0] * inv) as f32,
                    (a.color[1] * inv) as f32,
                    (a.color[2] * inv) as f32,
                ],
                [(a.uv[0] * inv) as f32, (a.uv[1] * inv) as f32],
            )
        })
        .collect();

    // Rebuild the triangle list, dropping triangles that collapsed to a line
    // or point and de-duplicating the ones several source triangles share.
    let mut indices: Vec<u32> = Vec::with_capacity(data.indices.len());
    let mut seen: std::collections::HashSet<(u32, u32, u32)> = std::collections::HashSet::new();
    for tri in data.indices.as_chunks::<3>().0 {
        let a = remap[tri[0] as usize];
        let b = remap[tri[1] as usize];
        let c = remap[tri[2] as usize];
        if a == b || b == c || a == c {
            continue;
        }
        let mut sorted = [a, b, c];
        sorted.sort_unstable();
        if seen.insert((sorted[0], sorted[1], sorted[2])) {
            indices.extend_from_slice(&[a, b, c]);
        }
    }

    MeshData { vertices, indices }
}

/// Distance thresholds expressed as multiples of the object's bounding
/// radius, so large models keep detail until they are actually small on
/// screen (a 100-unit building should not drop to LOD 2 at 41 units).
pub const LOD1_RADIUS_MULTIPLE: f32 = 30.0;
pub const LOD2_RADIUS_MULTIPLE: f32 = 80.0;

/// Pick the LOD level for an object of bounding `radius` seen at `distance`.
/// For a radius-0.5 primitive this reproduces the original 15/40 thresholds.
pub fn select(distance: f32, radius: f32) -> u32 {
    let radius = radius.max(1e-3);
    let near = LOD1_RADIUS_MULTIPLE * radius;
    let far = LOD2_RADIUS_MULTIPLE * radius;
    if distance < near {
        0
    } else if distance < far {
        1
    } else {
        2
    }
}

/// Build the LOD chain used by the renderer: `[full, medium, low]`, skipping
/// levels that do not actually reduce the mesh and tiny props entirely.
pub fn lod_chain(data: &MeshData) -> Vec<MeshData> {
    let full = data.clone();
    if data.indices.len() / 3 < MIN_TRIANGLES_FOR_LOD {
        return vec![full];
    }
    let mut levels = vec![full];
    for grid in LEVEL_GRIDS {
        let prev = levels.last().expect("chain starts with the full mesh");
        let next = decimate(data, grid);
        let prev_verts = prev.vertices.len().max(1) as f32;
        let kept = 1.0 - next.vertices.len() as f32 / prev_verts;
        if next.indices.len() >= 3 && kept >= MIN_REDUCTION {
            levels.push(next);
        }
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh;

    #[test]
    fn selection_scales_with_object_size() {
        // A unit-ish primitive keeps the historical 15/40 thresholds.
        assert_eq!(select(14.9, 0.5), 0);
        assert_eq!(select(15.0, 0.5), 1);
        assert_eq!(select(39.9, 0.5), 1);
        assert_eq!(select(40.0, 0.5), 2);
        // A 10x larger object keeps full detail 10x further away.
        assert_eq!(select(149.0, 5.0), 0);
        assert_eq!(select(399.0, 5.0), 1);
        assert_eq!(select(400.0, 5.0), 2);
        // Degenerate radius never divides by zero.
        assert_eq!(select(0.0, 0.0), 0);
        assert!(select(1.0, 0.0) <= 2);
    }

    #[test]
    fn decimation_shrinks_and_stays_valid() {
        let data = mesh::sphere(0.5, 48, 32, [1.0; 3]);
        let lod = decimate(&data, 12);
        assert!(lod.vertices.len() < data.vertices.len() / 2);
        assert!(lod.indices.len() < data.indices.len());
        assert!(!lod.indices.is_empty());
        assert!(lod.indices.iter().all(|i| *i < lod.vertices.len() as u32));
        for tri in lod.indices.as_chunks::<3>().0 {
            assert!(tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2]);
        }
        for v in &lod.vertices {
            assert!(v.position[0].abs() <= 0.5 + 1e-4);
            assert!(v.position[1].abs() <= 0.5 + 1e-4);
            assert!(v.position[2].abs() <= 0.5 + 1e-4);
        }
    }

    #[test]
    fn chain_is_monotonic_and_skips_small_meshes() {
        let cube = mesh::cube(0.5, [1.0; 3]);
        assert_eq!(lod_chain(&cube).len(), 1);

        let sphere = mesh::sphere(0.5, 48, 32, [1.0; 3]);
        let chain = lod_chain(&sphere);
        assert!(chain.len() >= 2, "chain = {}", chain.len());
        assert_eq!(chain[0].vertices.len(), sphere.vertices.len());
        for pair in chain.windows(2) {
            assert!(pair[1].vertices.len() < pair[0].vertices.len());
            assert!(pair[1].indices.len() < pair[0].indices.len());
        }
    }

    #[test]
    fn collapse_removes_duplicate_triangles() {
        // A 1-cell grid merges everything into one vertex: no triangles left.
        let cube = mesh::cube(0.5, [1.0; 3]);
        let lod = decimate(&cube, 1);
        assert_eq!(lod.vertices.len(), 1);
        assert!(lod.indices.is_empty());

        // Two cells keep faces but drop duplicates from coincident quads.
        let lod = decimate(&cube, 2);
        let mut sorted: Vec<[u32; 3]> = lod
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let mut s = [t[0], t[1], t[2]];
                s.sort_unstable();
                s
            })
            .collect();
        let before = sorted.len();
        sorted.dedup();
        assert_eq!(before, sorted.len());
    }
}

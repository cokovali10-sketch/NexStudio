//! Sculpt brushes over an `EditableMesh`.
//!
//! Brushes operate on vertices within `radius` of `center`, weighted by a smooth
//! falloff. Draw/Crease displace along the vertex normal, Grab translates toward
//! a delta, Smooth relaxes toward the neighbour average. This is the geometry
//! core the editor's sculpt mode drives.

use std::collections::HashMap;

use crate::editable::EditableMesh;
use crate::math::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    /// Raise the surface along its normal.
    Draw,
    /// Pull/push the surface (negative strength carves).
    Crease,
    /// Drag vertices within the brush by a fixed delta.
    Grab,
    /// Relax the surface toward the neighbour average.
    Smooth,
}

impl Brush {
    pub fn label(&self) -> &'static str {
        match self {
            Brush::Draw => "Draw",
            Brush::Crease => "Crease",
            Brush::Grab => "Grab",
            Brush::Smooth => "Smooth",
        }
    }
}

/// Smoothstep falloff: 1 at the centre, 0 at `radius`.
fn falloff(dist: f32, radius: f32) -> f32 {
    if radius <= 0.0 {
        return 0.0;
    }
    let t = (dist / radius).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// Per-vertex averaged normals.
fn vertex_normals(mesh: &EditableMesh) -> Vec<Vec3> {
    let mut normals = vec![Vec3::ZERO; mesh.vertices.len()];
    for f in &mesh.faces {
        let a = Vec3::from_array(mesh.vertices[f.v[0] as usize].position);
        let b = Vec3::from_array(mesh.vertices[f.v[1] as usize].position);
        let c = Vec3::from_array(mesh.vertices[f.v[2] as usize].position);
        let n = (b - a).cross(c - a);
        for &vi in &f.v {
            normals[vi as usize] += n;
        }
    }
    for n in &mut normals {
        *n = n.normalize();
    }
    normals
}

/// Vertex adjacency (neighbour sets) for smoothing.
fn adjacency(mesh: &EditableMesh) -> Vec<Vec<u32>> {
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); mesh.vertices.len()];
    let mut seen: HashMap<(u32, u32), ()> = HashMap::new();
    for f in &mesh.faces {
        for (a, b) in [(f.v[0], f.v[1]), (f.v[1], f.v[2]), (f.v[2], f.v[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            if seen.insert(key, ()).is_none() {
                adj[a as usize].push(b);
                adj[b as usize].push(a);
            }
        }
    }
    adj
}

/// Apply a sculpt brush. Returns the number of vertices affected.
pub fn sculpt(
    mesh: &mut EditableMesh,
    brush: Brush,
    center: Vec3,
    radius: f32,
    strength: f32,
    grab_delta: Vec3,
) -> usize {
    let normals = vertex_normals(mesh);
    let adj = if matches!(brush, Brush::Smooth) {
        adjacency(mesh)
    } else {
        Vec::new()
    };

    let mut affected = 0;
    // Snapshot positions so Smooth reads the pre-brush surface.
    let snapshot: Vec<Vec3> = mesh
        .vertices
        .iter()
        .map(|v| Vec3::from_array(v.position))
        .collect();

    for (i, v) in mesh.vertices.iter_mut().enumerate() {
        let p = snapshot[i];
        let w = falloff(p.distance(center), radius);
        if w <= 0.0 {
            continue;
        }
        affected += 1;
        match brush {
            Brush::Draw | Brush::Crease => {
                let dir = if matches!(brush, Brush::Crease) {
                    -1.0
                } else {
                    1.0
                };
                let p = p + normals[i] * (strength * dir * w);
                v.position = p.to_array();
            }
            Brush::Grab => {
                let p = p + grab_delta * w;
                v.position = p.to_array();
            }
            Brush::Smooth => {
                let neighbours = &adj[i];
                if neighbours.is_empty() {
                    continue;
                }
                let mut avg = Vec3::ZERO;
                for &n in neighbours {
                    avg += snapshot[n as usize];
                }
                avg = avg / neighbours.len() as f32;
                let p = p.lerp(avg, (strength * w).clamp(0.0, 1.0));
                v.position = p.to_array();
            }
        }
    }
    affected
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editable::EditableMesh;

    fn plane() -> EditableMesh {
        EditableMesh::from_mesh_data(&crate::mesh::plane(1.0, [1.0; 3]))
    }

    #[test]
    fn draw_moves_vertices_near_center() {
        let mut m = plane();
        let before = m.vertices[0].position;
        let n = sculpt(&mut m, Brush::Draw, Vec3::ZERO, 10.0, 0.5, Vec3::ZERO);
        assert!(n > 0);
        assert_ne!(m.vertices[0].position, before);
    }

    #[test]
    fn crease_moves_opposite_to_draw() {
        let mut draw = plane();
        let mut crease = plane();
        sculpt(&mut draw, Brush::Draw, Vec3::ZERO, 10.0, 0.5, Vec3::ZERO);
        sculpt(
            &mut crease,
            Brush::Crease,
            Vec3::ZERO,
            10.0,
            0.5,
            Vec3::ZERO,
        );
        let d = Vec3::from_array(draw.vertices[0].position);
        let c = Vec3::from_array(crease.vertices[0].position);
        // Draw and crease displace in opposite normal directions.
        assert!((d - c).length() > 1e-3);
    }

    #[test]
    fn grab_translates_by_delta() {
        let mut m = plane();
        let before = Vec3::from_array(m.vertices[0].position);
        sculpt(
            &mut m,
            Brush::Grab,
            Vec3::ZERO,
            10.0,
            1.0,
            Vec3::new(1.0, 0.0, 0.0),
        );
        let p = Vec3::from_array(m.vertices[0].position);
        assert!(p.x > before.x + 0.5, "grab should move +x by ~1.0");
    }

    #[test]
    fn radius_limits_effect() {
        let mut m = plane();
        // Far-away centre affects nothing.
        let n = sculpt(
            &mut m,
            Brush::Draw,
            Vec3::new(100.0, 100.0, 100.0),
            1.0,
            1.0,
            Vec3::ZERO,
        );
        assert_eq!(n, 0);
    }

    #[test]
    fn smooth_changes_positions() {
        let mut m = m2();
        // Vertex 0 is the pole, which no face references (pole triangles are
        // skipped); pick an interior equator vertex instead.
        let vi = 6 * 17 + 8;
        let before = m.vertices[vi].position;
        sculpt(&mut m, Brush::Smooth, Vec3::ZERO, 10.0, 0.9, Vec3::ZERO);
        assert_ne!(m.vertices[vi].position, before);
    }

    fn m2() -> EditableMesh {
        EditableMesh::from_mesh_data(&crate::mesh::sphere(0.5, 16, 12, [1.0; 3]))
    }
}

//! Retopo: surface snapping and quad topology helpers.
//!
//! Provides snapping a 3D point onto the nearest triangle of a reference mesh
//! (surface shrinkwrap) and basic quad topology construction. The editor's
//! retopo panel drives this to redraw low-poly topology over a high-poly sculpt.

use crate::math::Vec3;
use crate::mesh::{MeshData, Vertex};

/// A single quad (4 vertex indices, CCW).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quad {
    pub v: [u32; 4],
}

/// Retopo topology being drawn over a reference mesh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Retopo {
    pub vertices: Vec<Vec3>,
    pub quads: Vec<Quad>,
}

impl Retopo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_vertex(&mut self, p: Vec3) -> u32 {
        let id = self.vertices.len() as u32;
        self.vertices.push(p);
        id
    }

    pub fn add_quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.quads.push(Quad { v: [a, b, c, d] });
    }

    /// Convert to a MeshData (triangulated quads) with smooth vertex normals.
    ///
    /// Normals are area-weighted averages of the incident triangles; isolated
    /// vertices fall back to +Y.
    pub fn to_mesh_data(&self) -> MeshData {
        let mut normals = vec![Vec3::ZERO; self.vertices.len()];
        let mut indices: Vec<u32> = Vec::with_capacity(self.quads.len() * 6);
        for q in &self.quads {
            // Triangulate CCW quad (a,b,c,d) -> (a,b,c),(a,c,d).
            indices.extend_from_slice(&[q.v[0], q.v[1], q.v[2], q.v[0], q.v[2], q.v[3]]);
            for tri in [[q.v[0], q.v[1], q.v[2]], [q.v[0], q.v[2], q.v[3]]] {
                let a = self.vertices[tri[0] as usize];
                let b = self.vertices[tri[1] as usize];
                let c = self.vertices[tri[2] as usize];
                let n = (b - a).cross(c - a);
                for &vi in &tri {
                    normals[vi as usize] += n;
                }
            }
        }
        let mut verts: Vec<Vertex> = Vec::with_capacity(self.vertices.len());
        for (p, n) in self.vertices.iter().zip(&normals) {
            let n = n.normalize();
            let normal = if n.length() > 0.5 {
                n.to_array()
            } else {
                [0.0, 1.0, 0.0]
            };
            verts.push(Vertex::new(p.to_array(), normal, [1.0; 3]));
        }
        MeshData {
            vertices: verts,
            indices,
        }
    }
}

/// Closest point on a triangle to P (returns point and squared distance).
pub fn closest_point_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, f32) {
    // Check if projection falls inside the triangle (barycentric).
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, p.distance(a));
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, p.distance(b));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let closest = a + ab * v;
        return (closest, p.distance(closest));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, p.distance(c));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let closest = a + ac * w;
        return (closest, p.distance(closest));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 {
        let cb = c - b;
        let w = (d3 * d6 - d5 * d4) / ((d3 - d5) * d6 - (d5 - d3) * d4 + 1e-12);
        let closest = b + cb * w;
        return (closest, p.distance(closest));
    }
    // Inside: project onto plane.
    let normal = ab.cross(ac).normalize();
    let dist = ap.dot(normal);
    let closest = p - normal * dist;
    (closest, p.distance(closest))
}

/// Snap a point onto the nearest triangle surface of `mesh`.
pub fn snap_to_surface(mesh: &MeshData, point: Vec3) -> Option<Vec3> {
    let mut best_dist = f32::INFINITY;
    let mut best_cp: Option<Vec3> = None;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let a = Vec3::from_array(mesh.vertices[tri[0] as usize].position);
        let b = Vec3::from_array(mesh.vertices[tri[1] as usize].position);
        let c = Vec3::from_array(mesh.vertices[tri[2] as usize].position);
        let (cp, dist) = closest_point_triangle(point, a, b, c);
        if dist < best_dist {
            best_dist = dist;
            best_cp = Some(cp);
        }
    }
    best_cp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_to_triangle_plane() {
        let mesh = MeshData {
            vertices: vec![
                Vertex::new([0.0, 0.0, 0.0], [0.0; 3], [1.0; 3]),
                Vertex::new([2.0, 0.0, 0.0], [0.0; 3], [1.0; 3]),
                Vertex::new([0.0, 2.0, 0.0], [0.0; 3], [1.0; 3]),
            ],
            indices: vec![0, 1, 2],
        };
        // Point above the triangle center snaps to its projection on z=0 plane.
        let snapped = snap_to_surface(&mesh, Vec3::new(0.5, 0.5, 5.0)).unwrap();
        assert!((snapped.z - 0.0).abs() < 1e-4);
        assert!((snapped.x - 0.5).abs() < 1e-4);
        assert!((snapped.y - 0.5).abs() < 1e-4);
    }

    #[test]
    fn snap_picks_nearest_triangle() {
        let mesh = MeshData {
            vertices: vec![
                // Triangle A near origin.
                Vertex::new([0.0, 0.0, 0.0], [0.0; 3], [1.0; 3]),
                Vertex::new([1.0, 0.0, 0.0], [0.0; 3], [1.0; 3]),
                Vertex::new([0.0, 1.0, 0.0], [0.0; 3], [1.0; 3]),
                // Triangle B far away at x=100.
                Vertex::new([100.0, 0.0, 0.0], [0.0; 3], [1.0; 3]),
                Vertex::new([101.0, 0.0, 0.0], [0.0; 3], [1.0; 3]),
                Vertex::new([100.0, 1.0, 0.0], [0.0; 3], [1.0; 3]),
            ],
            indices: vec![0, 1, 2, 3, 4, 5],
        };
        let snapped = snap_to_surface(&mesh, Vec3::new(0.2, 0.2, 1.0)).unwrap();
        assert!((snapped.x - 0.2).abs() < 1e-4);
        assert!((snapped.y - 0.2).abs() < 1e-4);
        assert!((snapped.z - 0.0).abs() < 1e-4);
    }

    #[test]
    fn retopo_quad_triangulates() {
        let mut r = Retopo::new();
        let a = r.add_vertex(Vec3::new(0.0, 0.0, 0.0));
        let b = r.add_vertex(Vec3::new(1.0, 0.0, 0.0));
        let c = r.add_vertex(Vec3::new(1.0, 1.0, 0.0));
        let d = r.add_vertex(Vec3::new(0.0, 1.0, 0.0));
        r.add_quad(a, b, c, d);
        assert_eq!(r.quads.len(), 1);
        let data = r.to_mesh_data();
        assert_eq!(data.index_count(), 6);
    }

    #[test]
    fn retopo_normals_follow_quad_orientation() {
        // Quad in the XZ plane wound so its normal is -Y.
        let mut r = Retopo::new();
        let a = r.add_vertex(Vec3::new(0.0, 0.0, 0.0));
        let b = r.add_vertex(Vec3::new(1.0, 0.0, 0.0));
        let c = r.add_vertex(Vec3::new(1.0, 0.0, 1.0));
        let d = r.add_vertex(Vec3::new(0.0, 0.0, 1.0));
        r.add_quad(a, b, c, d);
        r.add_vertex(Vec3::new(5.0, 5.0, 5.0)); // isolated: falls back to +Y
        let data = r.to_mesh_data();
        for v in &data.vertices[..4] {
            assert!(
                (v.normal[1] + 1.0).abs() < 1e-4,
                "XZ quad normal should be -Y, got {:?}",
                v.normal
            );
        }
        assert_eq!(data.vertices[4].normal, [0.0, 1.0, 0.0]);

        // Quad in the XY plane wound CCW seen from +Z.
        let mut r = Retopo::new();
        let a = r.add_vertex(Vec3::new(0.0, 0.0, 0.0));
        let b = r.add_vertex(Vec3::new(1.0, 0.0, 0.0));
        let c = r.add_vertex(Vec3::new(1.0, 1.0, 0.0));
        let d = r.add_vertex(Vec3::new(0.0, 1.0, 0.0));
        r.add_quad(a, b, c, d);
        let data = r.to_mesh_data();
        for v in &data.vertices {
            assert!(
                (v.normal[2] - 1.0).abs() < 1e-4,
                "XY quad normal should be +Z, got {:?}",
                v.normal
            );
        }
    }

    #[test]
    fn empty_mesh_returns_none() {
        let mesh = MeshData {
            vertices: vec![],
            indices: vec![],
        };
        assert!(snap_to_surface(&mesh, Vec3::ZERO).is_none());
    }
}

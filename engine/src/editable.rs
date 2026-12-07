//! Editable mesh for Phase 2 modeling operations.
//!
//! A minimal half-edge-ish structure: vertices + triangle faces. The operations
//! (extrude, inset, bevel) are implemented on a cube's face set, which is enough
//! for the editor's "edit primitive" mode. A full half-edge structure lands
//! when arbitrary mesh editing arrives.

use crate::math::Vec3;
use crate::mesh::{MeshData, Vertex};
use std::collections::BTreeSet;

/// A triangle face as three vertex indices (CCW when viewed from outside).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Face {
    pub v: [u32; 3],
}

/// An editable mesh: shared vertices + triangle faces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditableMesh {
    pub vertices: Vec<Vertex>,
    pub faces: Vec<Face>,
}

impl EditableMesh {
    pub fn from_mesh_data(data: &MeshData) -> Self {
        Self {
            vertices: data.vertices.clone(),
            faces: data
                .indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|c| Face {
                    v: [c[0], c[1], c[2]],
                })
                .collect(),
        }
    }

    pub fn to_mesh_data(&self) -> MeshData {
        let mut indices = Vec::with_capacity(self.faces.len() * 3);
        for f in &self.faces {
            indices.extend_from_slice(&f.v);
        }
        MeshData {
            vertices: self.vertices.clone(),
            indices,
        }
    }

    /// Replace this mesh's UVs with a Smart UV Project unwrap.
    ///
    /// Splits vertices per triangle (seam-safe) and packs islands into 0..1.
    pub fn smart_uv_project(&mut self, margin: f32) {
        let unwrapped = crate::uv::smart_project(&self.to_mesh_data(), margin);
        *self = EditableMesh::from_mesh_data(&unwrapped);
    }

    /// Build a unit cube centered on the origin (half-extent 0.5).
    pub fn cube() -> Self {
        Self::from_mesh_data(&crate::mesh::cube(0.5, [1.0, 1.0, 1.0]))
    }

    /// Compute the face normal (normalized).
    pub fn face_normal(&self, face: &Face) -> Vec3 {
        let a = Vec3::from_array(self.vertices[face.v[0] as usize].position);
        let b = Vec3::from_array(self.vertices[face.v[1] as usize].position);
        let c = Vec3::from_array(self.vertices[face.v[2] as usize].position);
        (b - a).cross(c - a).normalize()
    }

    /// Compute the centroid of a face.
    pub fn face_center(&self, face: &Face) -> Vec3 {
        let a = Vec3::from_array(self.vertices[face.v[0] as usize].position);
        let b = Vec3::from_array(self.vertices[face.v[1] as usize].position);
        let c = Vec3::from_array(self.vertices[face.v[2] as usize].position);
        (a + b + c) / 3.0
    }

    /// Delete the given face indices and drop vertices that become unused.
    pub fn delete_faces(&mut self, faces: &BTreeSet<usize>) {
        let mut kept = Vec::with_capacity(self.faces.len());
        for (i, face) in self.faces.iter().enumerate() {
            if !faces.contains(&i) {
                kept.push(*face);
            }
        }
        self.faces = kept;
        self.compact_vertices();
    }

    /// Delete every face that uses one of the given vertices, then compact.
    pub fn delete_vertices(&mut self, vertices: &BTreeSet<u32>) {
        self.faces
            .retain(|face| !face.v.iter().any(|v| vertices.contains(v)));
        self.compact_vertices();
    }

    /// Remove unreferenced vertices and remap face indices to the new storage.
    pub fn compact_vertices(&mut self) {
        let mut used = vec![false; self.vertices.len()];
        for face in &self.faces {
            for &v in &face.v {
                if let Some(slot) = used.get_mut(v as usize) {
                    *slot = true;
                }
            }
        }
        let mut remap = vec![u32::MAX; self.vertices.len()];
        let mut vertices = Vec::with_capacity(used.iter().filter(|u| **u).count());
        for (i, keep) in used.iter().enumerate() {
            if *keep {
                remap[i] = vertices.len() as u32;
                vertices.push(self.vertices[i]);
            }
        }
        for face in &mut self.faces {
            for v in &mut face.v {
                *v = remap[*v as usize];
            }
        }
        self.vertices = vertices;
    }

    /// Recompute smooth vertex normals from the current face set.
    ///
    /// Called after vertex-level edits (gizmo transforms) so lighting follows
    /// the new geometry instead of the stale normals copied from the source.
    pub fn recompute_normals(&mut self) {
        for v in &mut self.vertices {
            v.normal = [0.0; 3];
        }
        for face in &self.faces {
            let n = self.face_normal(face);
            for &vi in &face.v {
                if let Some(v) = self.vertices.get_mut(vi as usize) {
                    v.normal[0] += n.x;
                    v.normal[1] += n.y;
                    v.normal[2] += n.z;
                }
            }
        }
        for v in &mut self.vertices {
            let [x, y, z] = v.normal;
            let len = (x * x + y * y + z * z).sqrt();
            v.normal = if len > 1e-8 {
                [x / len, y / len, z / len]
            } else {
                [0.0, 1.0, 0.0]
            };
        }
    }

    /// Extrude a face along its normal by `distance`.
    ///
    /// Creates 4 new vertices (offset copy of the face) and 5 new faces:
    /// the moved face + 4 side walls. The original face is removed.
    pub fn extrude_face(&mut self, face_index: usize, distance: f32) {
        let Some(face) = self.faces.get(face_index).cloned() else {
            return;
        };
        let normal = self.face_normal(&face);
        let offset = normal * distance;

        // Duplicate the 3 vertices, offset along the normal.
        let base = self.vertices.len() as u32;
        for &vi in &face.v {
            let mut v = self.vertices[vi as usize];
            let p = Vec3::from_array(v.position) + offset;
            v.position = p.to_array();
            self.vertices.push(v);
        }
        let moved = Face {
            v: [base, base + 1, base + 2],
        };

        // Side walls: connect original edge to moved edge.
        let (a, b, c) = (face.v[0], face.v[1], face.v[2]);
        let (ma, mb, mc) = (base, base + 1, base + 2);
        let walls = [
            Face { v: [a, b, mb] },
            Face { v: [a, mb, ma] },
            Face { v: [b, c, mc] },
            Face { v: [b, mc, mb] },
            Face { v: [c, a, ma] },
            Face { v: [c, ma, mc] },
        ];

        self.faces[face_index] = moved;
        self.faces.extend_from_slice(&walls);
    }

    /// Inset a face: shrink it towards its center by `factor` (0..1).
    ///
    /// The original face is replaced by a smaller copy; 4 ring faces fill the gap.
    pub fn inset_face(&mut self, face_index: usize, factor: f32) {
        let Some(face) = self.faces.get(face_index).cloned() else {
            return;
        };
        let factor = factor.clamp(0.0, 0.99);
        let center = self.face_center(&face);

        // Create 3 new vertices moved towards the center.
        let base = self.vertices.len() as u32;
        for &vi in &face.v {
            let mut v = self.vertices[vi as usize];
            let p = Vec3::from_array(v.position);
            let new_p = p.lerp(center, factor);
            v.position = new_p.to_array();
            self.vertices.push(v);
        }
        let inner = Face {
            v: [base, base + 1, base + 2],
        };

        // Ring faces connect original to inner.
        let (a, b, c) = (face.v[0], face.v[1], face.v[2]);
        let (ia, ib, ic) = (base, base + 1, base + 2);
        let ring = [
            Face { v: [a, b, ib] },
            Face { v: [a, ib, ia] },
            Face { v: [b, c, ic] },
            Face { v: [b, ic, ib] },
            Face { v: [c, a, ia] },
            Face { v: [c, ia, ic] },
        ];

        self.faces[face_index] = inner;
        self.faces.extend_from_slice(&ring);
    }

    /// Bevel a face: cut its corners by `width`, creating a chamfered face.
    ///
    /// Bevel a face: chamfer its edges by insetting AND raising the inner face
    /// along the normal, producing an angled (beveled) edge profile.
    ///
    /// Replaces the face with a smaller copy lifted by `width` along the normal;
    /// 6 ring triangles connect the original edges to the raised inner face.
    pub fn bevel_face(&mut self, face_index: usize, width: f32) {
        let Some(face) = self.faces.get(face_index).cloned() else {
            return;
        };
        let width = width.clamp(0.0, 0.49);
        let center = self.face_center(&face);
        let normal = self.face_normal(&face);

        let base = self.vertices.len() as u32;
        let edge_len = {
            let a = Vec3::from_array(self.vertices[face.v[0] as usize].position);
            let b = Vec3::from_array(self.vertices[face.v[1] as usize].position);
            a.distance(b).max(1e-4)
        };
        let t = (width / edge_len).clamp(0.0, 0.49);
        for &vi in &face.v {
            let mut v = self.vertices[vi as usize];
            let p = Vec3::from_array(v.position);
            // Inset towards center, then lift along the normal to chamfer.
            let new_p = p.lerp(center, t) + normal * width;
            v.position = new_p.to_array();
            self.vertices.push(v);
        }
        let inner = Face {
            v: [base, base + 1, base + 2],
        };

        let (a, b, c) = (face.v[0], face.v[1], face.v[2]);
        let (ia, ib, ic) = (base, base + 1, base + 2);
        let ring = [
            Face { v: [a, b, ib] },
            Face { v: [a, ib, ia] },
            Face { v: [b, c, ic] },
            Face { v: [b, ic, ib] },
            Face { v: [c, a, ia] },
            Face { v: [c, ia, ic] },
        ];

        self.faces[face_index] = inner;
        self.faces.extend_from_slice(&ring);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_has_12_faces() {
        let m = EditableMesh::cube();
        assert_eq!(m.faces.len(), 12);
        assert_eq!(m.vertices.len(), 24);
    }

    #[test]
    fn extrude_adds_five_faces() {
        let mut m = EditableMesh::cube();
        let before = m.faces.len();
        m.extrude_face(0, 0.5);
        // -1 original + 1 moved + 6 walls = +6
        assert_eq!(m.faces.len(), before + 6);
        // 3 new vertices.
        assert_eq!(m.vertices.len(), 27);
    }

    #[test]
    fn inset_replaces_face_with_ring() {
        let mut m = EditableMesh::cube();
        let before = m.faces.len();
        m.inset_face(0, 0.3);
        // -1 original + 1 inner + 6 ring = +6
        assert_eq!(m.faces.len(), before + 6);
        assert_eq!(m.vertices.len(), 27);
    }

    #[test]
    fn bevel_replaces_face_with_ring() {
        let mut m = EditableMesh::cube();
        let before = m.faces.len();
        m.bevel_face(0, 0.05);
        assert_eq!(m.faces.len(), before + 6);
    }

    #[test]
    fn bevel_lifts_inner_face_unlike_inset() {
        // Bevel raises the inner face along the normal; inset keeps it flat.
        let mut inset = EditableMesh::cube();
        let mut bevel = EditableMesh::cube();
        inset.inset_face(0, 0.2);
        bevel.bevel_face(0, 0.05);
        // The inner (last) face's center differs between inset and bevel.
        let inset_center = inset.face_center(&inset.faces[0]);
        let bevel_center = bevel.face_center(&bevel.faces[0]);
        assert!(
            inset_center.distance(bevel_center) > 1e-3,
            "bevel should lift the inner face"
        );
    }

    #[test]
    fn face_normal_is_unit() {
        let m = EditableMesh::cube();
        let n = m.face_normal(&m.faces[0]);
        assert!((n.length() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn to_mesh_data_roundtrips() {
        let m = EditableMesh::cube();
        let data = m.to_mesh_data();
        assert_eq!(data.vertex_count(), 24);
        assert_eq!(data.index_count(), 36);
    }

    #[test]
    fn delete_faces_removes_and_compacts() {
        let mut m = EditableMesh::cube();
        // Each cube face is 2 triangles; delete both triangles of one side.
        m.delete_faces(&BTreeSet::from([0, 1]));
        assert_eq!(m.faces.len(), 10);
        // Four vertices of the removed side are no longer referenced.
        assert_eq!(m.vertices.len(), 20);
    }

    #[test]
    fn delete_vertices_drops_incident_faces() {
        let mut m = EditableMesh::cube();
        let before = m.faces.len();
        let doomed = m.faces[0].v[0];
        let incident = m.faces.iter().filter(|f| f.v.contains(&doomed)).count();
        assert!(incident > 0);
        m.delete_vertices(&BTreeSet::from([doomed]));
        assert_eq!(m.faces.len(), before - incident);
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
    }

    #[test]
    fn recompute_normals_is_unit_and_face_aligned() {
        let mut m = EditableMesh::cube();
        for v in &mut m.vertices {
            v.normal = [0.0; 3];
        }
        m.recompute_normals();
        for v in &m.vertices {
            let [x, y, z] = v.normal;
            let len = (x * x + y * y + z * z).sqrt();
            assert!((len - 1.0).abs() < 1e-4, "normal not unit: {:?}", v.normal);
        }
        // Cube vertices are split per face, so every vertex normal must match
        // its face normal exactly.
        for face in &m.faces {
            let n = m.face_normal(face);
            for vi in face.v {
                let vn = Vec3::from_array(m.vertices[vi as usize].normal);
                assert!(vn.dot(n) > 0.99, "vertex normal {vn:?} vs face {n:?}");
            }
        }
    }

    #[test]
    fn compact_vertices_keeps_face_indices_valid() {
        let mut m = EditableMesh::cube();
        m.delete_faces(&BTreeSet::from([0, 1, 2, 3]));
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
    }
}

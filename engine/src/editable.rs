//! Editable mesh (vertices + triangle faces) used by modeling operations.
//!
//! A minimal half-edge-ish structure: vertices + triangle faces. The operations
//! (extrude, inset, bevel) are implemented on a cube's face set, which is enough
//! for the editor's "edit primitive" mode. A full half-edge structure lands
//! when arbitrary mesh editing arrives.

use crate::math::Vec3;
use crate::mesh::{MeshData, Vertex};
use std::collections::{BTreeMap, BTreeSet};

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
            // Unnormalized cross product: magnitude = 2 * face area, so larger
            // faces weight the vertex normal more (area-weighted normals).
            let a = Vec3::from_array(self.vertices[face.v[0] as usize].position);
            let b = Vec3::from_array(self.vertices[face.v[1] as usize].position);
            let c = Vec3::from_array(self.vertices[face.v[2] as usize].position);
            let n = (b - a).cross(c - a);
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

    /// Merge every vertex in `set` into their shared centroid.
    ///
    /// Faces that collapse to a line or point are dropped. Returns the number
    /// of vertices removed (set size minus one), or 0 when nothing merged.
    pub fn merge_vertices(&mut self, set: &BTreeSet<u32>) -> usize {
        if set.len() < 2 {
            return 0;
        }
        let mut centroid = Vec3::ZERO;
        let mut count = 0.0;
        for &vi in set {
            if let Some(v) = self.vertices.get(vi as usize) {
                centroid += Vec3::from_array(v.position);
                count += 1.0;
            }
        }
        if count < 2.0 {
            return 0;
        }
        let centroid = centroid / count;
        let survivor = *set.iter().next().expect("non-empty");
        let mut remap: Vec<u32> = (0..self.vertices.len() as u32).collect();
        for &vi in set {
            if let Some(slot) = remap.get_mut(vi as usize) {
                *slot = survivor;
            }
        }
        if let Some(v) = self.vertices.get_mut(survivor as usize) {
            v.position = centroid.to_array();
        }
        self.remap_and_clean(&remap);
        set.len() - 1
    }

    /// Weld coincident vertices (within `eps`) and drop degenerate faces.
    ///
    /// Primitive cubes ship with split per-face vertices; welding first gives
    /// a shared-topology mesh suitable for subdivision surfaces.
    /// Returns the number of vertices removed.
    pub fn weld_by_position(&mut self, eps: f32) -> usize {
        let mut remap = vec![0u32; self.vertices.len()];
        let mut kept: Vec<Vertex> = Vec::new();
        for (i, v) in self.vertices.iter().enumerate() {
            let p = Vec3::from_array(v.position);
            let existing = kept
                .iter()
                .position(|k| Vec3::from_array(k.position).distance(p) <= eps);
            match existing {
                Some(j) => remap[i] = j as u32,
                None => {
                    remap[i] = kept.len() as u32;
                    kept.push(*v);
                }
            }
        }
        let removed = self.vertices.len() - kept.len();
        self.vertices = kept;
        self.remap_and_clean(&remap);
        removed
    }

    /// Drop faces whose vertices are not all distinct after a remap.
    fn remap_and_clean(&mut self, remap: &[u32]) {
        let mut faces = Vec::with_capacity(self.faces.len());
        for face in &self.faces {
            let v = [
                remap[face.v[0] as usize],
                remap[face.v[1] as usize],
                remap[face.v[2] as usize],
            ];
            if v[0] != v[1] && v[1] != v[2] && v[0] != v[2] {
                faces.push(Face { v });
            }
        }
        self.faces = faces;
        self.compact_vertices();
    }

    /// Split every selected triangle into four by inserting edge midpoints.
    ///
    /// Midpoints are cached per undirected edge so adjacent selected faces
    /// share them instead of cracking. Returns the number of faces added.
    pub fn subdivide_faces(&mut self, faces: &BTreeSet<usize>) -> usize {
        if faces.is_empty() {
            return 0;
        }
        let before = self.faces.len();
        let mut midpoints: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        let mut new_faces: Vec<Face> = Vec::with_capacity(self.faces.len() + faces.len() * 3);
        for (fi, face) in self.faces.iter().enumerate() {
            if !faces.contains(&fi) {
                new_faces.push(*face);
                continue;
            }
            let mut mid = |a: u32, b: u32, verts: &mut Vec<Vertex>| -> u32 {
                let key = if a < b { (a, b) } else { (b, a) };
                *midpoints.entry(key).or_insert_with(|| {
                    let pa = Vec3::from_array(verts[a as usize].position);
                    let pb = Vec3::from_array(verts[b as usize].position);
                    let mut v = verts[a as usize];
                    v.position = ((pa + pb) * 0.5).to_array();
                    verts.push(v);
                    (verts.len() - 1) as u32
                })
            };
            let [a, b, c] = face.v;
            let ab = mid(a, b, &mut self.vertices);
            let bc = mid(b, c, &mut self.vertices);
            let ca = mid(c, a, &mut self.vertices);
            new_faces.extend_from_slice(&[
                Face { v: [a, ab, ca] },
                Face { v: [ab, b, bc] },
                Face { v: [ca, bc, c] },
                Face { v: [ab, bc, ca] },
            ]);
        }
        self.faces = new_faces;
        self.faces.len() - before
    }

    /// Catmull–Clark subdivision surface, triangulated after each step.
    ///
    /// Vertices are welded first so primitives with split vertices share
    /// topology; otherwise every face would smooth independently.
    pub fn catmull_clark(&mut self, iterations: usize) {
        if iterations == 0 {
            return;
        }
        self.weld_by_position(1e-5);
        for _ in 0..iterations {
            self.catmull_clark_once();
        }
        self.recompute_normals();
    }

    fn catmull_clark_once(&mut self) {
        let vcount = self.vertices.len();
        let fcount = self.faces.len();
        if vcount == 0 || fcount == 0 {
            return;
        }
        let pos = |i: u32, verts: &[Vertex]| Vec3::from_array(verts[i as usize].position);
        let face_points: Vec<Vec3> = self.faces.iter().map(|f| self.face_center(f)).collect();

        // Edge topology: endpoints' midpoint and adjacent faces.
        let mut edges: BTreeMap<(u32, u32), (Vec3, Vec<usize>)> = BTreeMap::new();
        for (fi, face) in self.faces.iter().enumerate() {
            for i in 0..3 {
                let a = face.v[i];
                let b = face.v[(i + 1) % 3];
                let key = if a < b { (a, b) } else { (b, a) };
                let mid = (pos(a, &self.vertices) + pos(b, &self.vertices)) * 0.5;
                edges.entry(key).or_insert((mid, Vec::new())).1.push(fi);
            }
        }

        let mut edge_index: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        let mut edge_points: Vec<Vec3> = Vec::with_capacity(edges.len());
        let mut edge_mids: Vec<Vec3> = Vec::with_capacity(edges.len());
        let mut boundary: BTreeSet<(u32, u32)> = BTreeSet::new();
        for (key, (mid, adj)) in &edges {
            let p = if adj.len() == 2 {
                (*mid * 2.0 + face_points[adj[0]] + face_points[adj[1]]) / 4.0
            } else {
                boundary.insert(*key);
                *mid
            };
            edge_index.insert(*key, edge_points.len());
            edge_mids.push(*mid);
            edge_points.push(p);
        }

        let mut incident_faces: Vec<Vec<usize>> = vec![Vec::new(); vcount];
        let mut incident_edges: Vec<Vec<usize>> = vec![Vec::new(); vcount];
        let mut boundary_mids: Vec<Vec<Vec3>> = vec![Vec::new(); vcount];
        for (fi, face) in self.faces.iter().enumerate() {
            for &vi in &face.v {
                incident_faces[vi as usize].push(fi);
            }
        }
        for (key, ei) in &edge_index {
            incident_edges[key.0 as usize].push(*ei);
            incident_edges[key.1 as usize].push(*ei);
            if boundary.contains(key) {
                boundary_mids[key.0 as usize].push(edge_mids[*ei]);
                boundary_mids[key.1 as usize].push(edge_mids[*ei]);
            }
        }

        let mut new_positions: Vec<Vec3> = Vec::with_capacity(vcount + edge_points.len() + fcount);
        for vi in 0..vcount {
            let p = pos(vi as u32, &self.vertices);
            let edges_v = &incident_edges[vi];
            let faces_v = &incident_faces[vi];
            if !boundary_mids[vi].is_empty() {
                // Boundary rule: keep the vertex mostly in place.
                let mut sum = Vec3::ZERO;
                for m in &boundary_mids[vi] {
                    sum += *m;
                }
                let b = boundary_mids[vi].len() as f32;
                new_positions.push((p * 6.0 + sum * 2.0) / (6.0 + 2.0 * b));
                continue;
            }
            let n = edges_v.len() as f32;
            if n == 0.0 {
                new_positions.push(p);
                continue;
            }
            let face_avg = if faces_v.is_empty() {
                p
            } else {
                let mut sum = Vec3::ZERO;
                for &fi in faces_v {
                    sum += face_points[fi];
                }
                sum / faces_v.len() as f32
            };
            let edge_avg = {
                let mut sum = Vec3::ZERO;
                for &ei in edges_v {
                    sum += edge_mids[ei];
                }
                sum / n
            };
            new_positions.push((face_avg + edge_avg * 2.0 + p * (n - 3.0)) / n);
        }
        new_positions.extend(edge_points.iter().copied());
        new_positions.extend(face_points.iter().copied());

        let mut new_faces: Vec<Face> = Vec::with_capacity(fcount * 6);
        for (fi, face) in self.faces.iter().enumerate() {
            let f = (vcount + edge_points.len() + fi) as u32;
            for i in 0..3 {
                let a = face.v[i];
                let b = face.v[(i + 1) % 3];
                let prev = face.v[(i + 2) % 3];
                let key = |x: u32, y: u32| if x < y { (x, y) } else { (y, x) };
                let e_ab = edge_index[&key(a, b)] as u32;
                let e_prev = edge_index[&key(a, prev)] as u32;
                // Quad (a, e_ab, f, e_prev), split into two triangles.
                new_faces.push(Face { v: [a, e_ab, f] });
                new_faces.push(Face { v: [a, f, e_prev] });
            }
        }

        self.vertices = new_positions
            .into_iter()
            .map(|p| Vertex::new(p.to_array(), [0.0, 1.0, 0.0], [1.0; 3]))
            .collect();
        self.faces = new_faces;
    }

    /// Slice every face with a plane, keeping both halves (knife/bisect).
    ///
    /// Triangles that cross the plane are split along the intersection line and
    /// new vertices are cached per edge so neighbouring faces stay connected.
    /// Returns the number of vertices created.
    pub fn cut_plane(&mut self, origin: Vec3, normal: Vec3) -> usize {
        self.cut_plane_filtered(origin, normal, None)
    }

    /// Like [`cut_plane`](Self::cut_plane) but only splits faces in `filter`.
    ///
    /// Indices in `filter` refer to the face list at call time. Unselected
    /// faces are copied through unchanged, which makes this the "loop cut"
    /// primitive: select a strip of faces and slice only that strip.
    pub fn cut_plane_filtered(
        &mut self,
        origin: Vec3,
        normal: Vec3,
        filter: Option<&BTreeSet<usize>>,
    ) -> usize {
        let normal = normal.normalize();
        if normal.length() < 1e-6 {
            return 0;
        }
        let eps = 1e-5;
        let signed = |p: Vec3| (p - origin).dot(normal);
        let mut edge_points: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        let mut created = 0;
        let mut result: Vec<Face> = Vec::with_capacity(self.faces.len() * 2);
        let faces = std::mem::take(&mut self.faces);
        for (fi, face) in faces.into_iter().enumerate() {
            if let Some(filter) = filter
                && !filter.contains(&fi)
            {
                result.push(face);
                continue;
            }
            let d = [
                signed(Vec3::from_array(self.vertices[face.v[0] as usize].position)),
                signed(Vec3::from_array(self.vertices[face.v[1] as usize].position)),
                signed(Vec3::from_array(self.vertices[face.v[2] as usize].position)),
            ];
            let all_pos = d.iter().all(|x| *x > eps);
            let all_neg = d.iter().all(|x| *x < -eps);
            if all_pos || all_neg {
                result.push(face);
                continue;
            }
            let mut pos_poly: Vec<u32> = Vec::new();
            let mut neg_poly: Vec<u32> = Vec::new();
            for i in 0..3 {
                let j = (i + 1) % 3;
                let (vi, vj) = (face.v[i], face.v[j]);
                let (di, dj) = (d[i], d[j]);
                if di > eps {
                    pos_poly.push(vi);
                } else if di < -eps {
                    neg_poly.push(vi);
                } else {
                    pos_poly.push(vi);
                    neg_poly.push(vi);
                }
                let crosses = (di > eps && dj < -eps) || (di < -eps && dj > eps);
                if crosses {
                    let key = if vi < vj { (vi, vj) } else { (vj, vi) };
                    let idx = *edge_points.entry(key).or_insert_with(|| {
                        let t = di / (di - dj);
                        let pa = Vec3::from_array(self.vertices[vi as usize].position);
                        let pb = Vec3::from_array(self.vertices[vj as usize].position);
                        let mut v = self.vertices[vi as usize];
                        v.position = pa.lerp(pb, t).to_array();
                        self.vertices.push(v);
                        created += 1;
                        (self.vertices.len() - 1) as u32
                    });
                    pos_poly.push(idx);
                    neg_poly.push(idx);
                }
            }
            for poly in [pos_poly, neg_poly] {
                if poly.len() < 3 {
                    continue;
                }
                for k in 1..poly.len() - 1 {
                    let (a, b, c) = (poly[0], poly[k], poly[k + 1]);
                    if a != b && b != c && a != c {
                        result.push(Face { v: [a, b, c] });
                    }
                }
            }
        }
        self.faces = result;
        self.recompute_normals();
        created
    }

    /// Bridge two disjoint triangles: remove both and stitch their vertices
    /// with a ring of six side triangles (a tube segment).
    ///
    /// The second face is cyclically aligned (and optionally reversed) to
    /// minimise vertex distance, so gaps twist as little as possible.
    pub fn bridge_faces(&mut self, a: usize, b: usize) -> bool {
        if a == b || a >= self.faces.len() || b >= self.faces.len() {
            return false;
        }
        let fa = self.faces[a];
        let fb = self.faces[b];
        if fa.v.iter().any(|v| fb.v.contains(v)) {
            return false;
        }
        let pa: [Vec3; 3] =
            std::array::from_fn(|i| Vec3::from_array(self.vertices[fa.v[i] as usize].position));
        let pb: [Vec3; 3] =
            std::array::from_fn(|i| Vec3::from_array(self.vertices[fb.v[i] as usize].position));

        let mut best = (f32::INFINITY, 0usize, false);
        for reversed in [false, true] {
            for offset in 0..3 {
                let mut cost = 0.0;
                for (i, &pa_i) in pa.iter().enumerate() {
                    let j = if reversed {
                        (offset + 2 - i) % 3
                    } else {
                        (offset + i) % 3
                    };
                    cost += pa_i.distance(pb[j]).powi(2);
                }
                if cost < best.0 {
                    best = (cost, offset, reversed);
                }
            }
        }
        let (_, offset, reversed) = best;
        let mapped: [u32; 3] = std::array::from_fn(|i| {
            let j = if reversed {
                (offset + 2 - i) % 3
            } else {
                (offset + i) % 3
            };
            fb.v[j]
        });

        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        self.faces.remove(hi);
        self.faces.remove(lo);
        for i in 0..3 {
            let next = (i + 1) % 3;
            let (a0, a1) = (fa.v[i], fa.v[next]);
            let (b0, b1) = (mapped[i], mapped[next]);
            self.faces.push(Face { v: [a0, a1, b1] });
            self.faces.push(Face { v: [a0, b1, b0] });
        }
        self.recompute_normals();
        true
    }

    /// Fill every boundary loop (hole) with a triangle fan.
    ///
    /// Boundary edges are collected in the orientation of their adjacent face;
    /// the loop is then reversed so the new cap faces outward. Returns the
    /// number of holes filled.
    pub fn fill_holes(&mut self) -> usize {
        let mut edge_use: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        for face in &self.faces {
            for i in 0..3 {
                let a = face.v[i];
                let b = face.v[(i + 1) % 3];
                let key = if a < b { (a, b) } else { (b, a) };
                *edge_use.entry(key).or_insert(0) += 1;
            }
        }
        // Directed boundary edges, oriented as traversed by their face.
        let mut next: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for face in &self.faces {
            for i in 0..3 {
                let a = face.v[i];
                let b = face.v[(i + 1) % 3];
                let key = if a < b { (a, b) } else { (b, a) };
                if edge_use.get(&key).copied().unwrap_or(0) == 1 {
                    next.entry(a).or_default().push(b);
                }
            }
        }
        let mut visited: BTreeSet<(u32, u32)> = BTreeSet::new();
        let mut filled = 0;
        let starts: Vec<(u32, u32)> = next
            .iter()
            .flat_map(|(a, bs)| bs.iter().map(move |b| (*a, *b)))
            .collect();
        for start in starts {
            if visited.contains(&start) {
                continue;
            }
            let mut loop_v = vec![start.0, start.1];
            visited.insert(start);
            let mut cur = start;
            let limit = self.faces.len() * 3 + 3;
            while loop_v.len() <= limit {
                let current = cur.1;
                let Some(candidates) = next.get(&current) else {
                    break;
                };
                let Some(&nb) = candidates
                    .iter()
                    .find(|n| !visited.contains(&(current, **n)))
                else {
                    break;
                };
                visited.insert((current, nb));
                if nb == start.0 {
                    break;
                }
                loop_v.push(nb);
                cur = (current, nb);
            }
            if loop_v.len() >= 3 {
                // Boundary runs clockwise around the hole; reverse for a cap
                // whose winding matches the surrounding surface.
                loop_v.reverse();
                for k in 1..loop_v.len() - 1 {
                    self.faces.push(Face {
                        v: [loop_v[0], loop_v[k], loop_v[k + 1]],
                    });
                }
                filled += 1;
            }
        }
        if filled > 0 {
            self.recompute_normals();
        }
        filled
    }

    /// Dissolve interior edges: merge the two adjacent triangles into a quad
    /// and re-triangulate it along the other diagonal, removing the edge.
    ///
    /// Only edges shared by exactly two consistently oriented faces are
    /// dissolved. Returns how many edges were removed.
    pub fn dissolve_edges(&mut self, edges: &BTreeSet<(u32, u32)>) -> usize {
        let mut dissolved = 0;
        for &(a, b) in edges {
            let mut hits: Vec<usize> = Vec::new();
            for (i, f) in self.faces.iter().enumerate() {
                if f.v.contains(&a) && f.v.contains(&b) {
                    hits.push(i);
                }
            }
            if hits.len() != 2 {
                continue;
            }
            let (i, j) = (hits[0], hits[1]);
            if i == j {
                continue;
            }
            let f1 = self.faces[i];
            let f2 = self.faces[j];
            let directed =
                |f: &Face, x: u32, y: u32| (0..3).any(|k| f.v[k] == x && f.v[(k + 1) % 3] == y);
            // Orient consistently: f1 traverses p -> q, f2 must traverse q -> p.
            let (p, q) = if directed(&f1, a, b) {
                (a, b)
            } else if directed(&f1, b, a) {
                (b, a)
            } else {
                continue;
            };
            if !directed(&f2, q, p) {
                continue;
            }
            let third = |f: &Face, x: u32, y: u32| {
                f.v.iter()
                    .copied()
                    .find(|v| *v != x && *v != y)
                    .unwrap_or(x)
            };
            let c = third(&f1, p, q);
            let d = third(&f2, p, q);
            if c == d || c == p || c == q || d == p || d == q {
                continue;
            }
            let (hi, lo) = if i > j { (i, j) } else { (j, i) };
            self.faces.remove(hi);
            self.faces.remove(lo);
            self.faces.push(Face { v: [c, p, d] });
            self.faces.push(Face { v: [c, d, q] });
            dissolved += 1;
        }
        if dissolved > 0 {
            self.recompute_normals();
        }
        dissolved
    }

    /// Make the mesh symmetric across the given local axis through the origin.
    ///
    /// The mesh is sliced at the mirror plane, the negative half is removed and
    /// the positive half is mirrored back with reversed winding. Vertices that
    /// lie on the plane are shared, so the result stays watertight. Returns the
    /// number of mirrored vertices created.
    pub fn symmetrize(&mut self, axis: usize) -> usize {
        let axis = axis.min(2);
        if self.vertices.is_empty() || self.faces.is_empty() {
            return 0;
        }
        self.weld_by_position(1e-5);
        let eps = 1e-5;
        let mut normal = Vec3::ZERO;
        match axis {
            0 => normal.x = 1.0,
            1 => normal.y = 1.0,
            _ => normal.z = 1.0,
        }
        // Split crossing triangles so each one lies on a single side.
        self.cut_plane(Vec3::ZERO, normal);

        // Keep only faces on the positive/on-plane side.
        let faces = std::mem::take(&mut self.faces);
        let coord = |p: [f32; 3]| p[axis];
        let kept: Vec<Face> = faces
            .into_iter()
            .filter(|f| {
                f.v.iter()
                    .all(|vi| coord(self.vertices[*vi as usize].position) >= -eps)
            })
            .collect();
        self.faces = kept;
        self.compact_vertices();

        let mut mirror_of: BTreeMap<u32, u32> = BTreeMap::new();
        let mut mirrored: Vec<Face> = Vec::new();
        let mut added = 0;
        for face in &self.faces {
            let mut v = [0u32; 3];
            for i in 0..3 {
                let vi = face.v[i];
                v[i] = *mirror_of.entry(vi).or_insert_with(|| {
                    let pos = self.vertices[vi as usize].position;
                    if coord(pos).abs() <= eps {
                        vi
                    } else {
                        let mut vertex = self.vertices[vi as usize];
                        vertex.position[axis] = -vertex.position[axis];
                        self.vertices.push(vertex);
                        added += 1;
                        (self.vertices.len() - 1) as u32
                    }
                });
            }
            if v[0] != v[1] && v[1] != v[2] && v[0] != v[2] {
                mirrored.push(Face {
                    v: [v[0], v[2], v[1]],
                });
            }
        }
        self.faces.extend(mirrored);
        self.recompute_normals();
        added
    }

    /// Revolve the selected profile faces around `axis` through `pivot`.
    ///
    /// The profile is copied `steps` times by increments of `angle / steps`,
    /// and consecutive rings are stitched with triangle quads along the
    /// profile's boundary edges. A full `2π` sweep reuses the original ring at
    /// the seam, so the revolved surface stays closed. Returns the number of
    /// faces added.
    pub fn spin(
        &mut self,
        faces: &BTreeSet<usize>,
        axis: usize,
        pivot: Vec3,
        angle: f32,
        steps: u32,
    ) -> usize {
        let axis = axis.min(2);
        let steps = steps.max(1);
        if faces.is_empty() || angle.abs() < 1e-5 || self.faces.is_empty() {
            return 0;
        }

        // Profile vertices plus the boundary edges of the selected patch
        // (edges used exactly once inside the selection).
        let mut profile: BTreeSet<u32> = BTreeSet::new();
        let mut edge_count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        let mut edge_dir: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
        for &fi in faces {
            let Some(face) = self.faces.get(fi) else {
                continue;
            };
            for &vi in &face.v {
                profile.insert(vi);
            }
            for i in 0..3 {
                let a = face.v[i];
                let b = face.v[(i + 1) % 3];
                let key = if a < b { (a, b) } else { (b, a) };
                *edge_count.entry(key).or_insert(0) += 1;
                edge_dir.entry(key).or_insert((a, b));
            }
        }
        if profile.is_empty() {
            return 0;
        }
        let boundary: Vec<(u32, u32)> = edge_dir
            .iter()
            .filter(|(key, _)| edge_count.get(*key) == Some(&1))
            .map(|(_, dir)| *dir)
            .collect();

        let full_turn = (angle.abs() - std::f32::consts::TAU).abs() < 1e-4;
        let step_angle = angle / steps as f32;
        let start: BTreeMap<u32, u32> = profile.iter().map(|v| (*v, *v)).collect();
        let mut prev = start;
        let mut added = 0;

        for step in 1..=steps {
            let closes = full_turn && step == steps;
            let cur: BTreeMap<u32, u32> = if closes {
                profile.iter().map(|v| (*v, *v)).collect()
            } else {
                let turn = step_angle * step as f32;
                let mut map = BTreeMap::new();
                for &vi in &profile {
                    let src = self.vertices[vi as usize];
                    let mut nv = src;
                    nv.position =
                        rotate_around(Vec3::from_array(src.position), pivot, axis, turn).to_array();
                    nv.normal = rotate_around(Vec3::from_array(src.normal), Vec3::ZERO, axis, turn)
                        .to_array();
                    let id = self.vertices.len() as u32;
                    self.vertices.push(nv);
                    map.insert(vi, id);
                }
                // Rotated copies of the profile faces.
                let originals: Vec<Face> = faces
                    .iter()
                    .filter_map(|fi| self.faces.get(*fi).cloned())
                    .collect();
                for face in originals {
                    self.faces.push(Face {
                        v: [map[&face.v[0]], map[&face.v[1]], map[&face.v[2]]],
                    });
                    added += 1;
                }
                map
            };

            // Stitch the previous ring to the current one along the boundary.
            for &(a, b) in &boundary {
                let (pa, pb) = (prev[&a], prev[&b]);
                let (ca, cb) = (cur[&a], cur[&b]);
                if pa != ca && pb != cb {
                    self.faces.push(Face { v: [pa, pb, cb] });
                    self.faces.push(Face { v: [pa, cb, ca] });
                    added += 2;
                }
            }
            prev = cur;
        }

        self.recompute_normals();
        added
    }
}

/// Rotate `p` around `axis` through `pivot` by `angle` radians.
fn rotate_around(p: Vec3, pivot: Vec3, axis: usize, angle: f32) -> Vec3 {
    let d = p - pivot;
    let (s, c) = angle.sin_cos();
    let r = match axis {
        0 => Vec3::new(d.x, d.y * c - d.z * s, d.y * s + d.z * c),
        1 => Vec3::new(d.x * c + d.z * s, d.y, -d.x * s + d.z * c),
        _ => Vec3::new(d.x * c - d.y * s, d.x * s + d.y * c, d.z),
    };
    r + pivot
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

    #[test]
    fn weld_by_position_merges_split_cube_vertices() {
        let mut m = EditableMesh::cube();
        let removed = m.weld_by_position(1e-5);
        assert_eq!(removed, 16);
        assert_eq!(m.vertices.len(), 8);
        assert_eq!(m.faces.len(), 12);
        assert!(
            m.faces
                .iter()
                .all(|f| f.v[0] != f.v[1] && f.v[1] != f.v[2] && f.v[0] != f.v[2])
        );
    }

    #[test]
    fn merge_vertices_collapses_to_centroid() {
        let mut m = EditableMesh::cube();
        m.weld_by_position(1e-5);
        let before_v = m.vertices.len();
        let before_f = m.faces.len();
        let a = m.vertices[0].position;
        let b = m.vertices[1].position;
        let expected = [
            (a[0] + b[0]) * 0.5,
            (a[1] + b[1]) * 0.5,
            (a[2] + b[2]) * 0.5,
        ];
        let removed = m.merge_vertices(&BTreeSet::from([0, 1]));
        assert_eq!(removed, 1);
        assert_eq!(m.vertices.len(), before_v - 1);
        assert!(m.faces.len() <= before_f);
        assert!(
            m.vertices
                .iter()
                .any(|v| Vec3::from_array(v.position).distance(Vec3::from_array(expected)) < 1e-5),
            "merged vertex should sit at the centroid"
        );
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
    }

    #[test]
    fn subdivide_faces_splits_into_four() {
        let mut m = EditableMesh::cube();
        let before_faces = m.faces.len();
        let before_verts = m.vertices.len();
        let added = m.subdivide_faces(&BTreeSet::from([0]));
        assert_eq!(added, 3);
        assert_eq!(m.faces.len(), before_faces + 3);
        assert_eq!(m.vertices.len(), before_verts + 3);
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
    }

    #[test]
    fn catmull_clark_smooths_welded_cube() {
        let mut m = EditableMesh::cube();
        m.catmull_clark(1);
        // Closed cube after welding: V=8, E=18, F=12.
        assert_eq!(m.vertices.len(), 8 + 18 + 12);
        assert_eq!(m.faces.len(), 12 * 6);
        for v in &m.vertices {
            let p = Vec3::from_array(v.position);
            assert!(p.length() > 0.1 && p.length() < 1.0, "bad vertex {p:?}");
            for c in [p.x, p.y, p.z] {
                assert!(c.abs() <= 0.5 + 1e-4, "subdivision should not inflate");
            }
        }
    }

    #[test]
    fn cut_plane_bisects_cube_without_straddling_faces() {
        let mut m = EditableMesh::cube();
        m.weld_by_position(1e-5);
        let before_faces = m.faces.len();
        let created = m.cut_plane(Vec3::ZERO, Vec3::Y);
        assert!(created > 0, "cutting through the middle must add vertices");
        assert!(m.faces.len() > before_faces);
        assert!(
            m.vertices.iter().any(|v| v.position[1].abs() < 1e-4),
            "cut should create on-plane vertices"
        );
        for face in &m.faces {
            let d: Vec<f32> = face
                .v
                .iter()
                .map(|vi| m.vertices[*vi as usize].position[1])
                .collect();
            let has_pos = d.iter().any(|x| *x > 1e-4);
            let has_neg = d.iter().any(|x| *x < -1e-4);
            assert!(!(has_pos && has_neg), "face still straddles the cut plane");
        }
    }

    #[test]
    fn bridge_faces_stitches_disjoint_triangles() {
        let mut m = EditableMesh::cube();
        m.weld_by_position(1e-5);
        let a = 0usize;
        let b = m
            .faces
            .iter()
            .enumerate()
            .skip(1)
            .find(|(_, f)| f.v.iter().all(|v| !m.faces[a].v.contains(v)))
            .map(|(i, _)| i)
            .expect("cube has disjoint opposite faces");
        let before = m.faces.len();
        assert!(m.bridge_faces(a, b));
        assert_eq!(m.faces.len(), before + 4);
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
        assert!(m.faces.iter().all(|f| f.v[0] != f.v[1] && f.v[1] != f.v[2]));
    }

    #[test]
    fn fill_holes_caps_deleted_triangle() {
        let mut m = EditableMesh::cube();
        m.weld_by_position(1e-5);
        m.delete_faces(&BTreeSet::from([0]));
        assert_eq!(m.faces.len(), 11);
        let filled = m.fill_holes();
        assert_eq!(filled, 1);
        assert_eq!(m.faces.len(), 12);
        let cap = m.faces.last().copied().expect("cap face");
        let n = m.face_normal(&cap);
        let c = m.face_center(&cap);
        assert!(n.dot(c) > 0.0, "cap normal should point out of the cube");
    }

    #[test]
    fn dissolve_edge_removes_shared_diagonal() {
        let mut m = EditableMesh::cube();
        m.weld_by_position(1e-5);
        let (a, b) = (m.faces[0].v[0], m.faces[0].v[1]);
        let before_faces = m.faces.len();
        let dissolved = m.dissolve_edges(&BTreeSet::from([(a, b)]));
        assert_eq!(dissolved, 1);
        assert_eq!(m.faces.len(), before_faces);
        assert!(
            !m.faces.iter().any(|f| f.v.contains(&a) && f.v.contains(&b)),
            "dissolved edge must disappear from every face"
        );
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
    }

    #[test]
    fn filtered_cut_splits_fewer_faces_than_full_cut() {
        let mut full = EditableMesh::cube();
        full.weld_by_position(1e-5);
        let mut filtered = full.clone();
        let full_created = full.cut_plane(Vec3::ZERO, Vec3::Y);
        let filter = BTreeSet::from([0usize]);
        let filtered_created = filtered.cut_plane_filtered(Vec3::ZERO, Vec3::Y, Some(&filter));
        assert!(filtered_created > 0);
        assert!(filtered_created <= full_created);
        assert!(filtered.faces.len() < full.faces.len());
        let data = filtered.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
    }

    #[test]
    fn symmetrize_produces_mirrored_vertices() {
        let mut m = EditableMesh::cube();
        let added = m.symmetrize(0);
        assert!(added > 0, "half the cube should be mirrored back");
        for v in &m.vertices {
            let target = [-v.position[0], v.position[1], v.position[2]];
            assert!(
                m.vertices.iter().any(|w| {
                    let d = Vec3::from_array(w.position) - Vec3::from_array(target);
                    d.length() < 1e-4
                }),
                "missing mirror of {:?}",
                v.position
            );
        }
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
        for face in &m.faces {
            let n = m.face_normal(face);
            assert!(n.length() > 0.9, "degenerate mirrored face");
        }
    }

    #[test]
    fn spin_full_turn_closes_seam_and_adds_geometry() {
        let mut m = EditableMesh::from_mesh_data(&crate::mesh::plane(1.0, [1.0; 3]));
        let profile: BTreeSet<usize> = (0..m.faces.len()).collect();
        let before_faces = m.faces.len();
        let before_verts = m.vertices.len();
        let steps = 4u32;
        let added = m.spin(&profile, 1, Vec3::ZERO, std::f32::consts::TAU, steps);
        assert!(added > 0, "spin should add geometry");
        assert!(m.faces.len() > before_faces);
        // A full turn shares the seam: only `steps - 1` intermediate rings are new.
        assert_eq!(
            m.vertices.len(),
            before_verts + before_verts * (steps as usize - 1)
        );
        let data = m.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len())
        );
        for face in &m.faces {
            assert!(m.face_normal(face).length() > 0.5, "degenerate spun face");
        }
    }

    #[test]
    fn spin_partial_arc_keeps_open_ends() {
        let mut m = EditableMesh::from_mesh_data(&crate::mesh::plane(1.0, [1.0; 3]));
        let profile: BTreeSet<usize> = (0..m.faces.len()).collect();
        let before_verts = m.vertices.len();
        let steps = 3u32;
        let added = m.spin(&profile, 1, Vec3::ZERO, std::f32::consts::FRAC_PI_2, steps);
        assert!(added > 0);
        // Partial arc makes a new ring for every step.
        assert_eq!(
            m.vertices.len(),
            before_verts + before_verts * steps as usize
        );
    }
}

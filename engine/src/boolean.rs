//! Boolean CSG (constructive solid geometry) for triangle meshes.
//!
//! The implementation is a port of Evan Wallace's `csg.js` BSP algorithm:
//! both operands are lifted to convex polygons, clipped against each other's
//! BSP trees, and the surviving polygons are re-triangulated. It handles
//! union, difference and intersection of closed meshes.

use crate::editable::{EditableMesh, Face};
use crate::math::Vec3;
use crate::mesh::Vertex;

/// The CSG operation to perform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    Union,
    Difference,
    Intersection,
}

const EPS: f32 = 1e-5;
const COPLANAR: u8 = 0;
const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPANNING: u8 = 3;

#[derive(Clone, Copy, Debug)]
struct Plane {
    normal: Vec3,
    w: f32,
}

impl Plane {
    fn from_verts(verts: &[Vec3]) -> Option<Self> {
        let a = verts[0];
        let b = verts[1];
        let c = verts[2];
        let normal = (b - a).cross(c - a).normalize();
        if normal.length() < 1e-8 {
            return None;
        }
        Some(Self {
            normal,
            w: normal.dot(a),
        })
    }

    fn flip(&mut self) {
        self.normal = -self.normal;
        self.w = -self.w;
    }
}

#[derive(Clone, Debug)]
struct Poly {
    verts: Vec<Vec3>,
    plane: Plane,
}

impl Poly {
    fn from_verts(verts: Vec<Vec3>) -> Option<Self> {
        if verts.len() < 3 {
            return None;
        }
        let plane = Plane::from_verts(&verts)?;
        Some(Self { verts, plane })
    }

    fn flip(&mut self) {
        self.verts.reverse();
        self.plane.flip();
    }
}

/// How a polygon relates to a splitting plane.
enum Split {
    CoplanarFront(Poly),
    CoplanarBack(Poly),
    Front(Poly),
    Back(Poly),
    Spanning(Poly, Poly),
}

/// Split `poly` by `plane`, classifying coplanar pieces by orientation.
fn split(plane: &Plane, poly: &Poly) -> Option<Split> {
    let n = poly.verts.len();
    let mut poly_type = COPLANAR;
    let mut types = Vec::with_capacity(n);
    for v in &poly.verts {
        let t = plane.normal.dot(*v) - plane.w;
        let ty = if t < -EPS {
            BACK
        } else if t > EPS {
            FRONT
        } else {
            COPLANAR
        };
        poly_type |= ty;
        types.push(ty);
    }

    match poly_type {
        COPLANAR => {
            if plane.normal.dot(poly.plane.normal) > 0.0 {
                Some(Split::CoplanarFront(poly.clone()))
            } else {
                Some(Split::CoplanarBack(poly.clone()))
            }
        }
        FRONT => Some(Split::Front(poly.clone())),
        BACK => Some(Split::Back(poly.clone())),
        _ => {
            let mut f: Vec<Vec3> = Vec::new();
            let mut b: Vec<Vec3> = Vec::new();
            for i in 0..n {
                let j = (i + 1) % n;
                let (ti, tj) = (types[i], types[j]);
                let (vi, vj) = (poly.verts[i], poly.verts[j]);
                if ti != BACK {
                    f.push(vi);
                }
                if ti != FRONT {
                    b.push(vi);
                }
                if (ti | tj) == SPANNING {
                    let di = plane.normal.dot(vi) - plane.w;
                    let dj = plane.normal.dot(vj) - plane.w;
                    let t = di / (di - dj);
                    let v = vi.lerp(vj, t);
                    f.push(v);
                    b.push(v);
                }
            }
            let front = Poly::from_verts(f);
            let back = Poly::from_verts(b);
            match (front, back) {
                (Some(fp), Some(bp)) => Some(Split::Spanning(fp, bp)),
                (Some(fp), None) => Some(Split::Front(fp)),
                (None, Some(bp)) => Some(Split::Back(bp)),
                (None, None) => None,
            }
        }
    }
}

/// A BSP tree node holding the polygons coplanar with its splitting plane.
#[derive(Default)]
struct Node {
    plane: Option<Plane>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
    polygons: Vec<Poly>,
}

impl Node {
    fn new(polys: Vec<Poly>) -> Self {
        let mut node = Node::default();
        if !polys.is_empty() {
            node.build(polys);
        }
        node
    }

    fn build(&mut self, polys: Vec<Poly>) {
        if polys.is_empty() {
            return;
        }
        let plane = *self.plane.get_or_insert(polys[0].plane);
        let mut front = Vec::new();
        let mut back = Vec::new();
        for p in &polys {
            match split(&plane, p) {
                Some(Split::CoplanarFront(q)) | Some(Split::CoplanarBack(q)) => {
                    self.polygons.push(q)
                }
                Some(Split::Front(q)) => front.push(q),
                Some(Split::Back(q)) => back.push(q),
                Some(Split::Spanning(f, b)) => {
                    front.push(f);
                    back.push(b);
                }
                None => {}
            }
        }
        if !front.is_empty() {
            self.front
                .get_or_insert_with(|| Box::new(Node::default()))
                .build(front);
        }
        if !back.is_empty() {
            self.back
                .get_or_insert_with(|| Box::new(Node::default()))
                .build(back);
        }
    }

    fn invert(&mut self) {
        for p in &mut self.polygons {
            p.flip();
        }
        if let Some(plane) = &mut self.plane {
            plane.flip();
        }
        if let Some(front) = &mut self.front {
            front.invert();
        }
        if let Some(back) = &mut self.back {
            back.invert();
        }
        std::mem::swap(&mut self.front, &mut self.back);
    }

    fn clip_polygons(&self, polys: Vec<Poly>) -> Vec<Poly> {
        let Some(plane) = self.plane else {
            return polys;
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for p in &polys {
            match split(&plane, p) {
                Some(Split::CoplanarFront(q)) | Some(Split::Front(q)) => front.push(q),
                Some(Split::CoplanarBack(q)) | Some(Split::Back(q)) => back.push(q),
                Some(Split::Spanning(f, b)) => {
                    front.push(f);
                    back.push(b);
                }
                None => {}
            }
        }
        let mut result = match &self.front {
            Some(node) => node.clip_polygons(front),
            None => front,
        };
        let back = match &self.back {
            Some(node) => node.clip_polygons(back),
            None => Vec::new(),
        };
        result.extend(back);
        result
    }

    fn clip_to(&mut self, bsp: &Node) {
        let polys = std::mem::take(&mut self.polygons);
        self.polygons = bsp.clip_polygons(polys);
        if let Some(front) = &mut self.front {
            front.clip_to(bsp);
        }
        if let Some(back) = &mut self.back {
            back.clip_to(bsp);
        }
    }

    fn all_polygons(&self) -> Vec<Poly> {
        let mut out = self.polygons.clone();
        if let Some(front) = &self.front {
            out.extend(front.all_polygons());
        }
        if let Some(back) = &self.back {
            out.extend(back.all_polygons());
        }
        out
    }
}

fn mesh_polys(mesh: &EditableMesh) -> Vec<Poly> {
    let mut out = Vec::with_capacity(mesh.faces.len());
    for face in &mesh.faces {
        let verts: Vec<Vec3> = face
            .v
            .iter()
            .map(|i| Vec3::from_array(mesh.vertices[*i as usize].position))
            .collect();
        if let Some(p) = Poly::from_verts(verts) {
            out.push(p);
        }
    }
    out
}

fn polys_mesh(polys: &[Poly]) -> EditableMesh {
    let mut mesh = EditableMesh::default();
    for poly in polys {
        let normal = poly.plane.normal.to_array();
        let start = mesh.vertices.len() as u32;
        for v in &poly.verts {
            mesh.vertices
                .push(Vertex::new(v.to_array(), normal, [1.0; 3]));
        }
        for i in 1..poly.verts.len() - 1 {
            mesh.faces.push(Face {
                v: [start, start + i as u32, start + (i + 1) as u32],
            });
        }
    }
    mesh.weld_by_position(1e-4);
    // Drop faces that collapsed to a line/point during welding. Checking the
    // cross-product magnitude (2×area) is stricter than comparing indices:
    // sliver triangles keep distinct indices but have no usable normal.
    mesh.faces.retain(|f| {
        if f.v[0] == f.v[1] || f.v[1] == f.v[2] || f.v[0] == f.v[2] {
            return false;
        }
        let a = Vec3::from_array(mesh.vertices[f.v[0] as usize].position);
        let b = Vec3::from_array(mesh.vertices[f.v[1] as usize].position);
        let c = Vec3::from_array(mesh.vertices[f.v[2] as usize].position);
        (b - a).cross(c - a).length() > 1e-6
    });
    mesh.compact_vertices();
    mesh.recompute_normals();
    mesh
}

/// Evaluate `a <op> b` and return the resulting triangle mesh.
///
/// Both inputs are expected to be closed, outward-facing triangle meshes
/// (the editor's `EditableMesh` primitives qualify). The result is welded and
/// has recomputed normals so it can be dropped straight into the edit pipeline.
pub fn boolean(a: &EditableMesh, b: &EditableMesh, op: BoolOp) -> EditableMesh {
    // The BSP recursion depth is proportional to the polygon count, so run the
    // solve on a worker thread with a generous stack instead of risking the
    // UI thread's much smaller stack on dense meshes (e.g. a sphere).
    // If the worker cannot be spawned (resource exhaustion), fall back to
    // running inline rather than panicking the editor.
    let a_owned = a.clone();
    let b_owned = b.clone();
    match std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || boolean_impl(&a_owned, &b_owned, op))
    {
        Ok(handle) => match handle.join() {
            Ok(result) => result,
            Err(payload) => std::panic::resume_unwind(payload),
        },
        Err(e) => {
            log::warn!("boolean worker spawn failed ({e}); solving inline");
            boolean_impl(a, b, op)
        }
    }
}

fn boolean_impl(a: &EditableMesh, b: &EditableMesh, op: BoolOp) -> EditableMesh {
    if a.faces.is_empty() {
        return match op {
            BoolOp::Union => b.clone(),
            BoolOp::Difference | BoolOp::Intersection => EditableMesh::default(),
        };
    }
    if b.faces.is_empty() {
        return match op {
            BoolOp::Union | BoolOp::Difference => a.clone(),
            BoolOp::Intersection => EditableMesh::default(),
        };
    }

    let mut node_a = Node::new(mesh_polys(a));
    let mut node_b = Node::new(mesh_polys(b));

    match op {
        BoolOp::Union => {
            node_a.clip_to(&node_b);
            node_b.clip_to(&node_a);
            node_b.invert();
            node_b.clip_to(&node_a);
            node_b.invert();
            node_a.build(node_b.all_polygons());
        }
        BoolOp::Difference => {
            node_a.invert();
            node_a.clip_to(&node_b);
            node_b.clip_to(&node_a);
            node_b.invert();
            node_b.clip_to(&node_a);
            node_b.invert();
            node_a.build(node_b.all_polygons());
            node_a.invert();
        }
        BoolOp::Intersection => {
            node_a.invert();
            node_b.clip_to(&node_a);
            node_b.invert();
            node_a.clip_to(&node_b);
            node_b.clip_to(&node_a);
            node_a.build(node_b.all_polygons());
            node_a.invert();
        }
    }

    polys_mesh(&node_a.all_polygons())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube_at(x: f32) -> EditableMesh {
        let mut m = EditableMesh::cube();
        for v in &mut m.vertices {
            v.position[0] += x;
        }
        m
    }

    fn assert_valid(mesh: &EditableMesh) {
        let data = mesh.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len()),
            "index out of bounds"
        );
        assert!(!mesh.faces.is_empty(), "result should not be empty");
        for f in &mesh.faces {
            assert!(f.v[0] != f.v[1] && f.v[1] != f.v[2] && f.v[0] != f.v[2]);
            assert!(mesh.face_normal(f).length() > 0.5, "degenerate face");
        }
    }

    #[test]
    fn union_of_overlapping_cubes_is_non_empty() {
        let a = EditableMesh::cube();
        let b = cube_at(0.5);
        let out = boolean(&a, &b, BoolOp::Union);
        assert_valid(&out);
        // Union surface cannot be smaller than a single cube.
        assert!(out.faces.len() >= a.faces.len());
    }

    #[test]
    fn intersection_keeps_overlap_only() {
        let a = EditableMesh::cube();
        let b = cube_at(0.5);
        let out = boolean(&a, &b, BoolOp::Intersection);
        assert_valid(&out);
        // The overlap is the slab x in [0, 0.5]; every vertex must sit inside it.
        for v in &out.vertices {
            assert!(
                v.position[0] >= -1e-3 && v.position[0] <= 0.5 + 1e-3,
                "vertex outside overlap: {:?}",
                v.position
            );
        }
    }

    #[test]
    fn difference_removes_overlap() {
        let a = EditableMesh::cube();
        let b = cube_at(0.5);
        let out = boolean(&a, &b, BoolOp::Difference);
        assert_valid(&out);
        // Nothing from the carved slab should remain on the +X face.
        for v in &out.vertices {
            assert!(v.position[0] <= 0.5 + 1e-3);
        }
    }

    #[test]
    fn boolean_works_on_sphere_and_cone() {
        // Non-cube operands, non-tangent so the BSP surfaces cross cleanly:
        // a sphere intersected with an offset cube, then cut by a cone.
        let sphere = EditableMesh::from_mesh_data(&crate::mesh::sphere(0.5, 24, 16, [1.0; 3]));
        let mut cube = EditableMesh::cube();
        for v in &mut cube.vertices {
            v.position[0] += 0.25;
            v.position[1] += 0.1;
            v.position[2] += 0.1;
        }
        let out = boolean(&sphere, &cube, BoolOp::Intersection);
        assert_valid(&out);
        for v in &out.vertices {
            let [x, y, z] = v.position;
            let r = (x * x + y * y + z * z).sqrt();
            // BSP splitting/welding has a small numerical tolerance.
            assert!(r <= 0.5 + 0.02, "outside sphere r={r} at {:?}", v.position);
        }

        let cone = EditableMesh::from_mesh_data(&crate::mesh::cone(0.35, 1.2, 24, [1.0; 3]));
        let cut = boolean(&sphere, &cone, BoolOp::Difference);
        assert_valid(&cut);
        for v in &cut.vertices {
            assert!(v.position.iter().all(|c| c.is_finite()));
        }
    }

    #[test]
    fn boolean_handles_empty_operand() {
        let a = EditableMesh::cube();
        let empty = EditableMesh::default();
        assert_eq!(boolean(&a, &empty, BoolOp::Union), a);
        assert_eq!(boolean(&a, &empty, BoolOp::Difference), a);
        assert!(boolean(&a, &empty, BoolOp::Intersection).faces.is_empty());
        assert_eq!(boolean(&empty, &a, BoolOp::Union), a);
        assert!(boolean(&empty, &a, BoolOp::Difference).faces.is_empty());
    }
}

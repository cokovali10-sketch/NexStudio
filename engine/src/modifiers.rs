//! Non-destructive modifier stack (Blender-style).
//!
//! A `Modifier` is a pure transform over an `EditableMesh`. `apply_stack` folds
//! an ordered list of modifiers into a new mesh, leaving the source untouched so
//! the stack can be edited, reordered or removed at any time.
//!
//! Implemented modifiers: Subdivide (midpoint 1→4), Mirror (axis), Array (linear),
//! Solidify (shell + rim), bevel, weighted normals and the CSG boolean bridge.

use std::collections::HashMap;

use crate::editable::{EditableMesh, Face};
use crate::math::Vec3;
use crate::mesh::Vertex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis {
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

/// A single modifier in the stack.
#[derive(Clone, Debug, PartialEq)]
pub enum Modifier {
    /// Midpoint subdivision, `levels` times (each level turns 1 tri into 4).
    Subdivide { levels: u32 },
    /// Mirror geometry across an axis (duplicates + flips winding).
    Mirror { axis: Axis },
    /// Repeat the mesh `count` times, each copy offset by `offset`.
    Array { count: u32, offset: Vec3 },
    /// Give the surface thickness: inner shell + rim on boundary edges.
    Solidify { thickness: f32 },
    /// Chamfer every edge: faces shrink toward their centroids, edge strips
    /// (subdivided into `segments` rows) connect them, and corner fans cap
    /// the original vertices.
    Bevel { width: f32, segments: u32 },
    /// Recompute vertex normals area-weighted (larger faces pull harder).
    WeightedNormals,
    /// Collapse vertices onto a `grid`-cell cubic lattice (game LOD/export).
    Decimate { grid: u32 },
}

impl Modifier {
    pub fn label(&self) -> &'static str {
        match self {
            Modifier::Subdivide { .. } => "Subdivide",
            Modifier::Mirror { .. } => "Mirror",
            Modifier::Array { .. } => "Array",
            Modifier::Solidify { .. } => "Solidify",
            Modifier::Bevel { .. } => "Bevel",
            Modifier::WeightedNormals => "Weighted Normals",
            Modifier::Decimate { .. } => "Decimate",
        }
    }
}

/// Fold an ordered modifier stack into a new mesh.
pub fn apply_stack(source: &EditableMesh, stack: &[Modifier]) -> EditableMesh {
    let mut mesh = source.clone();
    for m in stack {
        mesh = apply(&mesh, m);
    }
    mesh
}

fn apply(mesh: &EditableMesh, m: &Modifier) -> EditableMesh {
    match m {
        Modifier::Subdivide { levels } => subdivide(mesh, *levels),
        Modifier::Mirror { axis } => mirror(mesh, *axis),
        Modifier::Array { count, offset } => array(mesh, *count, *offset),
        Modifier::Solidify { thickness } => solidify(mesh, *thickness),
        Modifier::Bevel { width, segments } => bevel(mesh, *width, *segments),
        Modifier::WeightedNormals => weighted_normals(mesh),
        Modifier::Decimate { grid } => {
            let data = crate::lod::decimate(&mesh.to_mesh_data(), *grid);
            EditableMesh::from_mesh_data(&data)
        }
    }
}

fn subdivide(mesh: &EditableMesh, levels: u32) -> EditableMesh {
    let mut current = mesh.clone();
    for _ in 0..levels.max(1) {
        let mut verts = current.vertices.clone();
        let mut faces: Vec<Face> = Vec::with_capacity(current.faces.len() * 4);
        let mut cache: HashMap<(u32, u32), u32> = HashMap::new();
        let mut mid = |a: u32, b: u32, verts: &mut Vec<Vertex>| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&id) = cache.get(&key) {
                return id;
            }
            let va = verts[a as usize];
            let vb = verts[b as usize];
            let mut v = va;
            v.position = [
                (va.position[0] + vb.position[0]) * 0.5,
                (va.position[1] + vb.position[1]) * 0.5,
                (va.position[2] + vb.position[2]) * 0.5,
            ];
            v.normal = [
                va.normal[0] + vb.normal[0],
                va.normal[1] + vb.normal[1],
                va.normal[2] + vb.normal[2],
            ];
            v.uv = [(va.uv[0] + vb.uv[0]) * 0.5, (va.uv[1] + vb.uv[1]) * 0.5];
            let id = verts.len() as u32;
            verts.push(v);
            cache.insert(key, id);
            id
        };
        for f in &current.faces {
            let (a, b, c) = (f.v[0], f.v[1], f.v[2]);
            let ab = mid(a, b, &mut verts);
            let bc = mid(b, c, &mut verts);
            let ca = mid(c, a, &mut verts);
            faces.push(Face { v: [a, ab, ca] });
            faces.push(Face { v: [ab, b, bc] });
            faces.push(Face { v: [ca, bc, c] });
            faces.push(Face { v: [ab, bc, ca] });
        }
        current = EditableMesh {
            vertices: verts,
            faces,
        };
    }
    current
}

fn mirror(mesh: &EditableMesh, axis: Axis) -> EditableMesh {
    let ai = axis.index();
    let base = mesh.vertices.len() as u32;
    let mut verts = mesh.vertices.clone();
    for v in &mesh.vertices {
        let mut m = *v;
        m.position[ai] = -m.position[ai];
        m.normal[ai] = -m.normal[ai];
        verts.push(m);
    }
    let mut faces = mesh.faces.clone();
    for f in &mesh.faces {
        // Flip winding so the mirrored copy faces outward.
        faces.push(Face {
            v: [base + f.v[0], base + f.v[2], base + f.v[1]],
        });
    }
    EditableMesh {
        vertices: verts,
        faces,
    }
}

fn array(mesh: &EditableMesh, count: u32, offset: Vec3) -> EditableMesh {
    let count = count.max(1);
    let mut verts = mesh.vertices.clone();
    let mut faces = mesh.faces.clone();
    for i in 1..count {
        let off = offset * (i as f32);
        let vbase = verts.len() as u32;
        for v in &mesh.vertices {
            let mut c = *v;
            c.position = [
                c.position[0] + off.x,
                c.position[1] + off.y,
                c.position[2] + off.z,
            ];
            verts.push(c);
        }
        for f in &mesh.faces {
            faces.push(Face {
                v: [vbase + f.v[0], vbase + f.v[1], vbase + f.v[2]],
            });
        }
    }
    EditableMesh {
        vertices: verts,
        faces,
    }
}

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

fn solidify(mesh: &EditableMesh, thickness: f32) -> EditableMesh {
    let normals = vertex_normals(mesh);
    let base = mesh.vertices.len() as u32;
    let mut verts = mesh.vertices.clone();
    for (i, v) in mesh.vertices.iter().enumerate() {
        let mut inner = *v;
        let p = Vec3::from_array(v.position) - normals[i] * thickness;
        inner.position = p.to_array();
        inner.normal = (-normals[i]).to_array();
        verts.push(inner);
    }

    let mut faces = mesh.faces.clone();
    // Inner shell (flipped winding).
    for f in &mesh.faces {
        faces.push(Face {
            v: [base + f.v[0], base + f.v[2], base + f.v[1]],
        });
    }

    // Boundary edges (used by exactly one face) get a rim quad.
    let mut edge_count: HashMap<(u32, u32), u32> = HashMap::new();
    for f in &mesh.faces {
        for (a, b) in [(f.v[0], f.v[1]), (f.v[1], f.v[2]), (f.v[2], f.v[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            *edge_count.entry(key).or_insert(0) += 1;
        }
    }
    for f in &mesh.faces {
        for (a, b) in [(f.v[0], f.v[1]), (f.v[1], f.v[2]), (f.v[2], f.v[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            if edge_count.get(&key) == Some(&1) {
                let (ia, ib) = (base + a, base + b);
                faces.push(Face { v: [a, b, ib] });
                faces.push(Face { v: [a, ib, ia] });
            }
        }
    }

    EditableMesh {
        vertices: verts,
        faces,
    }
}

fn weighted_normals(mesh: &EditableMesh) -> EditableMesh {
    let mut out = mesh.clone();
    out.recompute_normals();
    out
}

/// Chamfer all edges (see [`Modifier::Bevel`]).
fn bevel(mesh: &EditableMesh, width: f32, segments: u32) -> EditableMesh {
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return mesh.clone();
    }
    let width = width.max(1e-4);
    let segments = segments.clamp(1, 8) as usize;

    let mut out = mesh.clone();
    let mut faces: Vec<Face> = Vec::new();

    // Inset vertex per (face, corner): homothetic shrink toward the centroid.
    let mut inset_id: HashMap<(usize, u32), u32> = HashMap::new();
    let mut inset_pos: HashMap<(usize, u32), Vec3> = HashMap::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        let center = mesh.face_center(face);
        let mut ids = [0u32; 3];
        for (k, &vi) in face.v.iter().enumerate() {
            let src = mesh.vertices[vi as usize];
            let p = Vec3::from_array(src.position);
            let d = (p - center).length();
            let t = if d > 1e-6 {
                (width / d).clamp(0.02, 0.45)
            } else {
                0.0
            };
            let np = p.lerp(center, t);
            let mut nv = src;
            nv.position = np.to_array();
            ids[k] = out.vertices.len() as u32;
            out.vertices.push(nv);
            inset_id.insert((fi, vi), ids[k]);
            inset_pos.insert((fi, vi), np);
        }
        faces.push(Face { v: ids });
    }

    // Edge -> incident faces (directed as they appear in each face).
    let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        for i in 0..3 {
            let a = face.v[i];
            let b = face.v[(i + 1) % 3];
            let key = if a < b { (a, b) } else { (b, a) };
            edge_faces.entry(key).or_default().push(fi);
        }
    }

    // Strips between the inset lines of adjacent faces (or the original edge
    // for open boundaries), subdivided into `segments` rows.
    let strip_row =
        |out: &mut EditableMesh, p_lo: Vec3, p_hi: Vec3, template: Vertex| -> (u32, u32) {
            let lo = out.vertices.len() as u32;
            let mut v = template;
            v.position = p_lo.to_array();
            out.vertices.push(v);
            let hi = out.vertices.len() as u32;
            let mut v = template;
            v.position = p_hi.to_array();
            out.vertices.push(v);
            (lo, hi)
        };
    let pos_of =
        |mesh: &EditableMesh, vi: u32| Vec3::from_array(mesh.vertices[vi as usize].position);

    for (&(lo, hi), adj) in &edge_faces {
        // Consecutive incident-face pairs (exactly one pair when manifold).
        // Each pair: (line A face, line B face or None for the original edge).
        let mut pairs: Vec<(usize, Option<usize>)> = Vec::new();
        if adj.len() == 1 {
            pairs.push((adj[0], None));
        } else {
            for w in adj.windows(2) {
                pairs.push((w[0], Some(w[1])));
            }
        }
        let template = mesh.vertices[lo as usize];
        for (fa, fb) in pairs {
            let (a_lo, a_hi) = (inset_pos[&(fa, lo)], inset_pos[&(fa, hi)]);
            let (b_lo, b_hi) = match fb {
                Some(f2) => (inset_pos[&(f2, lo)], inset_pos[&(f2, hi)]),
                None => (pos_of(mesh, lo), pos_of(mesh, hi)),
            };
            let mut prev: Option<(u32, u32)> = None;
            for row in 0..=segments {
                let row_pair = if row == 0 {
                    (inset_id[&(fa, lo)], inset_id[&(fa, hi)])
                } else if row == segments {
                    match fb {
                        Some(f2) => (inset_id[&(f2, lo)], inset_id[&(f2, hi)]),
                        None => (lo, hi),
                    }
                } else {
                    let t = row as f32 / segments as f32;
                    strip_row(&mut out, a_lo.lerp(b_lo, t), a_hi.lerp(b_hi, t), template)
                };
                if let Some((plo, phi)) = prev {
                    let (nlo, nhi) = row_pair;
                    faces.push(Face { v: [plo, phi, nhi] });
                    faces.push(Face { v: [plo, nhi, nlo] });
                }
                prev = Some(row_pair);
            }
        }
    }

    // Corner fans: cap each interior vertex with a fan from the original
    // vertex over its ring of inset points, sorted angularly around the
    // vertex normal.
    let boundary_vertex = |vi: u32, edge_faces: &HashMap<(u32, u32), Vec<usize>>| {
        edge_faces
            .iter()
            .filter(|((a, b), _)| *a == vi || *b == vi)
            .any(|(_, adj)| adj.len() == 1)
    };
    for vi in 0..mesh.vertices.len() as u32 {
        if boundary_vertex(vi, &edge_faces) {
            continue;
        }
        let mut ring: Vec<(f32, u32)> = Vec::new(); // (angle, inset vertex id)
        let mut normal = Vec3::ZERO;
        let mut centroid = Vec3::ZERO;
        let mut points: Vec<Vec3> = Vec::new();
        for (fi, face) in mesh.faces.iter().enumerate() {
            if face.v.contains(&vi) {
                normal += mesh.face_normal(face);
                points.push(inset_pos[&(fi, vi)]);
            }
        }
        if points.len() < 2 {
            continue;
        }
        normal = normal.normalize();
        if normal.length() < 0.5 {
            continue;
        }
        for p in &points {
            centroid += *p;
        }
        centroid = centroid / points.len() as f32;
        let seed = if normal.x.abs() < 0.9 {
            Vec3::X
        } else {
            Vec3::Y
        };
        let t1 = normal.cross(seed).normalize();
        let t2 = normal.cross(t1).normalize();
        for (fi, face) in mesh.faces.iter().enumerate() {
            if face.v.contains(&vi) {
                let p = inset_pos[&(fi, vi)];
                let d = p - centroid;
                let angle = d.dot(t2).atan2(d.dot(t1));
                ring.push((angle, inset_id[&(fi, vi)]));
            }
        }
        ring.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        for i in 0..ring.len() {
            let a = ring[i].1;
            let b = ring[(i + 1) % ring.len()].1;
            if a != b {
                faces.push(Face { v: [vi, a, b] });
            }
        }
    }

    out.faces = faces;
    out.recompute_normals();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editable::EditableMesh;

    #[test]
    fn subdivide_quadruples_faces() {
        let cube = EditableMesh::cube();
        let out = apply_stack(&cube, &[Modifier::Subdivide { levels: 1 }]);
        assert_eq!(out.faces.len(), cube.faces.len() * 4);
    }

    #[test]
    fn subdivide_two_levels() {
        let cube = EditableMesh::cube();
        let out = apply_stack(&cube, &[Modifier::Subdivide { levels: 2 }]);
        assert_eq!(out.faces.len(), cube.faces.len() * 16);
    }

    #[test]
    fn mirror_doubles_geometry() {
        let cube = EditableMesh::cube();
        let out = apply_stack(&cube, &[Modifier::Mirror { axis: Axis::X }]);
        assert_eq!(out.vertices.len(), cube.vertices.len() * 2);
        assert_eq!(out.faces.len(), cube.faces.len() * 2);
    }

    #[test]
    fn array_repeats_with_offset() {
        let cube = EditableMesh::cube();
        let out = apply_stack(
            &cube,
            &[Modifier::Array {
                count: 3,
                offset: Vec3::new(2.0, 0.0, 0.0),
            }],
        );
        assert_eq!(out.faces.len(), cube.faces.len() * 3);
    }

    #[test]
    fn solidify_adds_inner_shell_and_rim() {
        let plane = EditableMesh::from_mesh_data(&crate::mesh::plane(1.0, [1.0; 3]));
        let out = apply_stack(&plane, &[Modifier::Solidify { thickness: 0.1 }]);
        // Inner shell doubles the faces; boundary rim adds more.
        assert!(out.faces.len() > plane.faces.len() * 2);
    }

    #[test]
    fn stack_is_ordered_and_non_destructive() {
        let cube = EditableMesh::cube();
        let original = cube.clone();
        let out = apply_stack(
            &cube,
            &[
                Modifier::Subdivide { levels: 1 },
                Modifier::Array {
                    count: 2,
                    offset: Vec3::new(1.0, 0.0, 0.0),
                },
            ],
        );
        // Source untouched.
        assert_eq!(cube, original);
        // 12 faces * 4 (subdiv) * 2 (array) = 96.
        assert_eq!(out.faces.len(), 96);
    }

    #[test]
    fn bevel_welded_cube_is_watertight() {
        let mut cube = EditableMesh::cube();
        cube.weld_by_position(1e-5);
        let out = apply_stack(
            &cube,
            &[Modifier::Bevel {
                width: 0.08,
                segments: 1,
            }],
        );
        assert!(out.faces.len() > cube.faces.len(), "bevel adds geometry");
        // Every undirected edge shared by exactly two faces (closed solid).
        let mut counts: HashMap<(u32, u32), usize> = HashMap::new();
        for f in &out.faces {
            for i in 0..3 {
                let a = f.v[i];
                let b = f.v[(i + 1) % 3];
                assert!(a != b);
                let key = if a < b { (a, b) } else { (b, a) };
                *counts.entry(key).or_insert(0) += 1;
            }
            assert!(out.face_normal(f).length() > 0.5, "degenerate bevel face");
        }
        assert!(
            counts.values().all(|&c| c == 2),
            "bevel of a closed cube must stay watertight"
        );
        // Bounds unchanged: corner tips keep the original vertices.
        for axis in 0..3 {
            let min = out
                .vertices
                .iter()
                .map(|v| v.position[axis])
                .fold(f32::INFINITY, f32::min);
            let max = out
                .vertices
                .iter()
                .map(|v| v.position[axis])
                .fold(f32::NEG_INFINITY, f32::max);
            assert!(
                (max - min - 1.0).abs() < 1e-4,
                "axis {axis} span {min}..{max}"
            );
        }
    }

    #[test]
    fn bevel_segments_subdivide_strips() {
        let mut cube = EditableMesh::cube();
        cube.weld_by_position(1e-5);
        let one = apply_stack(
            &cube,
            &[Modifier::Bevel {
                width: 0.08,
                segments: 1,
            }],
        );
        let three = apply_stack(
            &cube,
            &[Modifier::Bevel {
                width: 0.08,
                segments: 3,
            }],
        );
        assert!(three.faces.len() > one.faces.len());
    }

    #[test]
    fn bevel_open_mesh_stays_valid() {
        // Open plane: boundary strips rim the inset faces; indices valid.
        let plane = EditableMesh::from_mesh_data(&crate::mesh::plane(1.0, [1.0; 3]));
        let out = apply_stack(
            &plane,
            &[Modifier::Bevel {
                width: 0.06,
                segments: 2,
            }],
        );
        assert!(out.faces.len() > plane.faces.len());
        let data = out.to_mesh_data();
        assert!(
            data.indices
                .iter()
                .all(|i| (*i as usize) < data.vertices.len()),
            "index out of bounds"
        );
        for f in &out.faces {
            assert!(f.v[0] != f.v[1] && f.v[1] != f.v[2] && f.v[0] != f.v[2]);
            assert!(out.face_normal(f).length() > 0.5, "degenerate bevel face");
        }
    }

    #[test]
    fn decimate_modifier_reduces_vertices() {
        let cube = EditableMesh::from_mesh_data(&crate::mesh::cube(0.5, [1.0; 3]));
        let out = apply_stack(&cube, &[Modifier::Decimate { grid: 4 }]);
        assert!(out.vertices.len() < cube.vertices.len());
        assert!(!out.faces.is_empty(), "decimation keeps real triangles");
        assert!(
            out.faces
                .iter()
                .all(|f| f.v.iter().all(|i| (*i as usize) < out.vertices.len()))
        );
        // A very coarse grid collapses toward a single cell and drops faces.
        let coarse = apply_stack(&cube, &[Modifier::Decimate { grid: 1 }]);
        assert!(coarse.vertices.len() <= 1);
        assert!(coarse.faces.is_empty());
    }

    #[test]
    fn weighted_normals_favour_large_faces() {
        // Vertex 0 is shared by a big XY triangle (normal +Z, area 2) and a
        // small one (normal -Y, area 0.5). Area weighting must tilt the
        // normal strongly toward +Z, unlike a unit-normal average.
        let v = |p: [f32; 3]| crate::mesh::Vertex::new(p, [0.0; 3], [1.0; 3]);
        let mesh = EditableMesh {
            vertices: vec![
                v([0.0, 0.0, 0.0]),
                v([2.0, 0.0, 0.0]),
                v([0.0, 2.0, 0.0]),
                v([1.0, 0.0, 0.0]),
                v([0.0, 0.0, 1.0]),
            ],
            faces: vec![Face { v: [0, 1, 2] }, Face { v: [0, 3, 4] }],
        };
        let out = apply_stack(&mesh, &[Modifier::WeightedNormals]);
        let n = out.vertices[0].normal;
        assert!(n[2] > 0.9, "normal should favour the large face, got {n:?}");
    }
}

//! Non-destructive modifier stack (Blender-style).
//!
//! A `Modifier` is a pure transform over an `EditableMesh`. `apply_stack` folds
//! an ordered list of modifiers into a new mesh, leaving the source untouched so
//! the stack can be edited, reordered or removed at any time.
//!
//! Implemented modifiers: Subdivide (midpoint 1→4), Mirror (axis), Array (linear),
//! Solidify (shell + rim). Boolean/Bevel are Phase 2 stretch goals.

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
}

impl Modifier {
    pub fn label(&self) -> &'static str {
        match self {
            Modifier::Subdivide { .. } => "Subdivide",
            Modifier::Mirror { .. } => "Mirror",
            Modifier::Array { .. } => "Array",
            Modifier::Solidify { .. } => "Solidify",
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
}

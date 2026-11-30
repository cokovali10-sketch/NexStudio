//! glTF 2.0 import (`.gltf` / `.glb`).
//!
//! Flattens the default scene into a single indexed mesh, baking node
//! transforms and material base colours into per-vertex data.

use std::path::Path;

use anyhow::{Context, Result, anyhow};

use crate::math::{Mat4, mat_mul};
use crate::mesh::{MeshData, Vertex};

/// Load a glTF/GLB file into engine mesh data.
pub fn load(path: &Path) -> Result<MeshData> {
    let (document, buffers, _images) =
        gltf::import(path).with_context(|| format!("failed to read {}", path.display()))?;

    let mut out = MeshData::default();
    let identity = crate::math::mat_identity();

    match document
        .default_scene()
        .or_else(|| document.scenes().next())
    {
        Some(scene) => {
            for node in scene.nodes() {
                visit_node(&node, identity, &buffers, &mut out);
            }
        }
        None => {
            for mesh in document.meshes() {
                append_mesh(&mesh, identity, &buffers, &mut out);
            }
        }
    }

    if out.vertices.is_empty() {
        return Err(anyhow!("glTF file contains no geometry"));
    }
    Ok(out)
}

/// Cheap metadata probe without building mesh buffers twice.
pub fn summary(path: &Path) -> Result<String> {
    let (document, _, _) =
        gltf::import(path).with_context(|| format!("failed to read {}", path.display()))?;
    let meshes = document.meshes().count();
    let materials = document.materials().count();
    let nodes = document.nodes().count();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "mesh".to_string());
    Ok(format!(
        "{name}: {nodes} nodes, {meshes} meshes, {materials} materials"
    ))
}

fn visit_node(
    node: &gltf::Node<'_>,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    out: &mut MeshData,
) {
    let world = mat_mul(parent, node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        append_mesh(&mesh, world, buffers, out);
    }
    for child in node.children() {
        visit_node(&child, world, buffers, out);
    }
}

fn append_mesh(
    mesh: &gltf::Mesh<'_>,
    world: Mat4,
    buffers: &[gltf::buffer::Data],
    out: &mut MeshData,
) {
    for primitive in mesh.primitives() {
        let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));

        let Some(positions) = reader.read_positions() else {
            continue;
        };
        let positions: Vec<[f32; 3]> = positions.collect();
        if positions.is_empty() {
            continue;
        }
        let normals: Vec<[f32; 3]> = reader
            .read_normals()
            .map(|n| n.collect())
            .unwrap_or_default();
        let uvs: Vec<[f32; 2]> = reader
            .read_tex_coords(0)
            .map(|uv| uv.into_f32().collect())
            .unwrap_or_default();
        let indices: Vec<u32> = reader
            .read_indices()
            .map(|i| i.into_u32().collect())
            .unwrap_or_else(|| (0..positions.len() as u32).collect());

        let color = primitive
            .material()
            .pbr_metallic_roughness()
            .base_color_factor();
        let color = [color[0], color[1], color[2]];

        let base = out.vertices.len() as u32;
        for (i, p) in positions.iter().enumerate() {
            let world_pos = transform_point(world, *p);
            let normal = normals
                .get(i)
                .map(|n| transform_direction(world, *n))
                .unwrap_or([0.0, 1.0, 0.0]);
            let uv = uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            out.vertices
                .push(Vertex::with_uv(world_pos, normal, color, uv));
        }
        out.indices.extend(indices.iter().map(|i| base + *i));
    }
}

fn transform_point(m: Mat4, p: [f32; 3]) -> [f32; 3] {
    let v = crate::math::mat_transform_point(m, crate::math::Vec3::from_array(p));
    if v[3].abs() > 1e-8 {
        [v[0] / v[3], v[1] / v[3], v[2] / v[3]]
    } else {
        [v[0], v[1], v[2]]
    }
}

fn transform_direction(m: Mat4, d: [f32; 3]) -> [f32; 3] {
    let x = m[0][0] * d[0] + m[1][0] * d[1] + m[2][0] * d[2];
    let y = m[0][1] * d[0] + m[1][1] * d[1] + m[2][1] * d[2];
    let z = m[0][2] * d[0] + m[1][2] * d[1] + m[2][2] * d[2];
    let len = (x * x + y * y + z * z).sqrt();
    if len > 1e-8 {
        [x / len, y / len, z / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Axis-aligned bounds of mesh data, useful for framing imported assets.
pub fn bounds(data: &MeshData) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in &data.vertices {
        for i in 0..3 {
            min[i] = min[i].min(v.position[i]);
            max[i] = max[i].max(v.position[i]);
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_is_an_error() {
        let err = load(Path::new("definitely-not-a-model.gltf"));
        assert!(err.is_err());
    }

    #[test]
    fn bounds_of_unit_triangle() {
        let data = MeshData {
            vertices: vec![
                Vertex::new([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0; 3]),
                Vertex::new([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], [1.0; 3]),
            ],
            indices: vec![0, 1, 1],
        };
        let (min, max) = bounds(&data);
        assert_eq!(min, [0.0, 0.0, 0.0]);
        assert_eq!(max, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn loads_embedded_cube_gltf() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/test_cube.gltf");
        let data = load(&path).expect("test cube imports");
        assert_eq!(data.vertex_count(), 24);
        assert_eq!(data.index_count(), 36);
        assert!(data.indices.iter().all(|i| *i < data.vertex_count()));
        // Material base colour is baked into vertex colours.
        assert!((data.vertices[0].color[0] - 0.85).abs() < 1e-3);
        let (min, max) = bounds(&data);
        assert!((min[1] + 0.5).abs() < 1e-5 && (max[1] - 0.5).abs() < 1e-5);
    }
}

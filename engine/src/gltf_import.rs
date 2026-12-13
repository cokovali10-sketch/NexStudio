//! glTF 2.0 import (`.gltf` / `.glb`).
//!
//! Flattens the default scene into a single indexed mesh, baking node
//! transforms and material base colours into per-vertex data.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow};

use crate::math::{Mat4, mat_mul};
use crate::mesh::{MeshData, Vertex};

/// Progress snapshot reported by [`load_with_progress`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportProgress {
    /// `"reading"` while the file/buffers load, `"building"` while the
    /// flattened mesh is assembled primitive by primitive.
    pub phase: &'static str,
    pub done: usize,
    pub total: usize,
}

struct ImportState<'a> {
    done: usize,
    total: usize,
    cancel: &'a AtomicBool,
    progress: &'a (dyn Fn(ImportProgress) + Send + Sync),
}

impl ImportState<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn report(&self) {
        (self.progress)(ImportProgress {
            phase: "building",
            done: self.done,
            total: self.total,
        });
    }
}

/// Load a glTF/GLB file into engine mesh data.
pub fn load(path: &Path) -> Result<MeshData> {
    load_with_progress(path, &AtomicBool::new(false), &|_| {})
}

/// Like [`load`], but reports progress and honours cancellation between
/// primitives (the file read itself is one `gltf::import` call). Suitable
/// for running on a worker thread behind an editor job list.
pub fn load_with_progress(
    path: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(ImportProgress) + Send + Sync),
) -> Result<MeshData> {
    progress(ImportProgress {
        phase: "reading",
        done: 0,
        total: 1,
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("import cancelled"));
    }
    let (document, buffers, _images) =
        gltf::import(path).with_context(|| format!("failed to read {}", path.display()))?;
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("import cancelled"));
    }

    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next());
    // Count only the primitives that will actually be visited, so the progress
    // bar reaches 100% even when the file contains meshes outside the scene.
    let total = match &scene {
        Some(scene) => scene_primitive_count(scene),
        None => document.meshes().map(|m| m.primitives().count()).sum(),
    };
    let mut state = ImportState {
        done: 0,
        total,
        cancel,
        progress,
    };
    state.report();

    let mut out = MeshData::default();
    let identity = crate::math::mat_identity();
    let completed = match scene {
        Some(scene) => {
            let mut ok = true;
            for node in scene.nodes() {
                ok = visit_node(&node, identity, &buffers, &mut out, &mut state);
                if !ok {
                    break;
                }
            }
            ok
        }
        None => {
            let mut ok = true;
            for mesh in document.meshes() {
                ok = append_mesh(&mesh, identity, &buffers, &mut out, &mut state);
                if !ok {
                    break;
                }
            }
            ok
        }
    };
    if !completed || state.cancelled() {
        return Err(anyhow!("import cancelled"));
    }
    state.report();

    if out.vertices.is_empty() {
        return Err(anyhow!("glTF file contains no geometry"));
    }
    Ok(out)
}

/// Result of a background import: the flattened mesh plus its precomputed LOD
/// chain (full detail first). Decimating on the worker thread keeps a large
/// model from stalling the editor when the result is applied.
pub struct ImportedMesh {
    pub data: MeshData,
    pub levels: Vec<MeshData>,
}

/// Like [`load_with_progress`], but also builds the distance-LOD chain off the
/// calling thread.
pub fn load_chain_with_progress(
    path: &Path,
    cancel: &AtomicBool,
    progress: &(dyn Fn(ImportProgress) + Send + Sync),
) -> Result<ImportedMesh> {
    let data = load_with_progress(path, cancel, progress)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("import cancelled"));
    }
    progress(ImportProgress {
        phase: "decimating",
        done: 0,
        total: 2,
    });
    let levels = crate::lod::lod_chain(&data);
    progress(ImportProgress {
        phase: "decimating",
        done: 2,
        total: 2,
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(anyhow!("import cancelled"));
    }
    Ok(ImportedMesh { data, levels })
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

fn scene_primitive_count(scene: &gltf::Scene<'_>) -> usize {
    scene.nodes().map(|node| node_primitive_count(&node)).sum()
}

fn node_primitive_count(node: &gltf::Node<'_>) -> usize {
    let own = node
        .mesh()
        .map(|mesh| mesh.primitives().count())
        .unwrap_or(0);
    own + node
        .children()
        .map(|child| node_primitive_count(&child))
        .sum::<usize>()
}

fn visit_node(
    node: &gltf::Node<'_>,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    out: &mut MeshData,
    state: &mut ImportState<'_>,
) -> bool {
    if state.cancelled() {
        return false;
    }
    let world = mat_mul(parent, node.transform().matrix());
    if let Some(mesh) = node.mesh()
        && !append_mesh(&mesh, world, buffers, out, state)
    {
        return false;
    }
    for child in node.children() {
        if !visit_node(&child, world, buffers, out, state) {
            return false;
        }
    }
    true
}

fn append_mesh(
    mesh: &gltf::Mesh<'_>,
    world: Mat4,
    buffers: &[gltf::buffer::Data],
    out: &mut MeshData,
    state: &mut ImportState<'_>,
) -> bool {
    for primitive in mesh.primitives() {
        if state.cancelled() {
            return false;
        }
        state.done += 1;
        state.report();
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
    true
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
    fn load_chain_includes_the_full_mesh() {
        use std::sync::atomic::AtomicBool;
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/test_cube.gltf");
        let imported = load_chain_with_progress(&path, &AtomicBool::new(false), &|_| {})
            .expect("chain load imports");
        assert_eq!(imported.data.vertex_count(), 24);
        assert_eq!(imported.levels[0].vertex_count(), 24);
    }

    #[test]
    fn load_with_progress_reports_and_cancels() {
        use std::sync::{Arc, Mutex};
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/test_cube.gltf");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let data = load_with_progress(&path, &AtomicBool::new(false), &move |p| {
            seen2.lock().unwrap().push(p)
        })
        .expect("progress load imports");
        assert_eq!(data.vertex_count(), 24);
        let seen = seen.lock().unwrap();
        assert!(seen.iter().any(|p| p.phase == "reading"));
        assert!(
            seen.iter()
                .any(|p| p.phase == "building" && p.total > 0 && p.done == p.total)
        );

        let err = load_with_progress(&path, &AtomicBool::new(true), &|_| {})
            .expect_err("preset cancel must fail");
        assert!(err.to_string().contains("cancelled"), "{err}");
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

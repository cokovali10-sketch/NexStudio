//! Asset cooking: bake a project's glTF assets into compact `.nexmesh`
//! binaries (full mesh + LOD chain per asset) and rewrite the project to
//! reference them. `nex-build` (and the editor's cooked-game build) drive
//! [`cook_project`]; `nex-player` reads cooked meshes back with
//! [`read_mesh`]. Missing/unreadable assets are reported, never fatal —
//! the cooked project keeps their original paths.

use crate::gltf_import;
use crate::mesh::MeshData;
use crate::scene::{GameplayRole, Scene};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub const MESH_MAGIC: &[u8; 8] = b"NEXMESH1";
/// File name of the cooked project inside the output directory.
pub const COOKED_PROJECT_NAME: &str = "game.nexproj";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CookReport {
    pub entities: usize,
    pub assets_total: usize,
    pub assets_cooked: usize,
    pub lod_levels: usize,
    pub missing_assets: Vec<String>,
    pub warnings: Vec<String>,
}

fn push_u32(out: &mut Vec<u8>, v: u32) {
    out.extend(v.to_le_bytes());
}

fn take_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, String> {
    let end = *cursor + 4;
    let slice = bytes.get(*cursor..end).ok_or("truncated .nexmesh file")?;
    *cursor = end;
    Ok(u32::from_le_bytes(slice.try_into().unwrap()))
}

/// Serialize LOD levels ([full, medium, low, …]) into .nexmesh bytes.
pub fn mesh_to_bytes(levels: &[MeshData]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(MESH_MAGIC);
    push_u32(&mut out, levels.len() as u32);
    for level in levels {
        push_u32(&mut out, level.vertices.len() as u32);
        push_u32(&mut out, level.indices.len() as u32);
        out.extend(bytemuck::cast_slice(&level.vertices));
        out.extend(bytemuck::cast_slice(&level.indices));
    }
    out
}

pub fn mesh_from_bytes(bytes: &[u8]) -> Result<Vec<MeshData>, String> {
    if bytes.len() < 12 || &bytes[0..8] != MESH_MAGIC {
        return Err("not a .nexmesh file".to_string());
    }
    let mut cursor = 8usize;
    let count = take_u32(bytes, &mut cursor)? as usize;
    let mut levels = Vec::with_capacity(count);
    for _ in 0..count {
        let vcount = take_u32(bytes, &mut cursor)? as usize;
        let icount = take_u32(bytes, &mut cursor)? as usize;
        let vbytes = vcount * std::mem::size_of::<crate::mesh::Vertex>();
        let verts_raw = bytes
            .get(cursor..cursor + vbytes)
            .ok_or("truncated .nexmesh vertices")?;
        cursor += vbytes;
        let vertices: Vec<crate::mesh::Vertex> = bytemuck::cast_slice(verts_raw).to_vec();
        let ibytes = icount * 4;
        let idx_raw = bytes
            .get(cursor..cursor + ibytes)
            .ok_or("truncated .nexmesh indices")?;
        cursor += ibytes;
        let indices: Vec<u32> = bytemuck::cast_slice(idx_raw).to_vec();
        levels.push(MeshData { vertices, indices });
    }
    Ok(levels)
}

pub fn write_mesh(path: &Path, levels: &[MeshData]) -> Result<(), String> {
    std::fs::write(path, mesh_to_bytes(levels))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn read_mesh(path: &Path) -> Result<Vec<MeshData>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    mesh_from_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn resolve_asset(base: &Path, rel: &str) -> PathBuf {
    let rel_path = Path::new(rel);
    if rel_path.is_absolute() {
        return rel_path.to_path_buf();
    }
    let joined = base.join(rel_path);
    if joined.exists() {
        joined
    } else {
        rel_path.to_path_buf()
    }
}

/// Cook `project_path` into `out_dir`: writes `assets/*.nexmesh` plus a
/// rewritten `game.nexproj` there and returns a report.
pub fn cook_project(project_path: &Path, out_dir: &Path) -> Result<CookReport, String> {
    let json = std::fs::read_to_string(project_path)
        .map_err(|e| format!("cannot read {}: {e}", project_path.display()))?;
    let mut scene = Scene::load_json(&json)?;
    let base = project_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let mut report = CookReport {
        entities: scene.entities.len(),
        assets_total: scene.assets.len(),
        ..Default::default()
    };
    if scene.entities.is_empty() {
        report.warnings.push("project has no entities".to_string());
    }
    if !scene
        .entities
        .iter()
        .any(|e| e.gameplay == GameplayRole::PlayerStart)
        && scene
            .entities
            .iter()
            .any(|e| e.gameplay == GameplayRole::Pickup)
    {
        report
            .warnings
            .push("no Player Start marker: the player spawns at the default point".to_string());
    }

    std::fs::create_dir_all(out_dir.join("assets"))
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    for (i, asset) in scene.assets.iter_mut().enumerate() {
        let src = resolve_asset(&base, &asset.path);
        if !src.exists() {
            report.missing_assets.push(asset.path.clone());
            continue;
        }
        match gltf_import::load_chain_with_progress(&src, &AtomicBool::new(false), &|_| {}) {
            Ok(imported) => {
                let stem = src
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "mesh".to_string());
                let rel = format!("assets/{i:03}-{stem}.nexmesh");
                write_mesh(&out_dir.join(&rel), &imported.levels)?;
                report.lod_levels += imported.levels.len();
                report.assets_cooked += 1;
                asset.path = rel;
            }
            Err(e) => report.missing_assets.push(format!("{} ({e})", asset.path)),
        }
    }

    let cooked_json = scene.save_json();
    std::fs::write(out_dir.join(COOKED_PROJECT_NAME), cooked_json)
        .map_err(|e| format!("cannot write cooked project: {e}"))?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::{cube, sphere};

    #[test]
    fn mesh_bytes_roundtrip_preserves_levels() {
        let levels = vec![sphere(0.5, 8, 6, [1.0; 3]), cube(0.5, [0.5; 3])];
        let bytes = mesh_to_bytes(&levels);
        assert!(bytes.starts_with(MESH_MAGIC));
        let back = mesh_from_bytes(&bytes).unwrap();
        assert_eq!(back, levels);
        assert!(mesh_from_bytes(b"junk").is_err());
        assert!(mesh_from_bytes(&bytes[..20]).is_err());
    }

    #[test]
    fn cook_project_rewrites_asset_paths_and_reports() {
        let root = std::env::temp_dir().join(format!("nex-cook-test-{}", std::process::id()));
        let proj_dir = root.join("proj");
        let assets_dir = proj_dir.join("assets");
        std::fs::create_dir_all(&assets_dir).unwrap();
        std::fs::copy(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/test_cube.gltf"),
            assets_dir.join("test_cube.gltf"),
        )
        .unwrap();

        let mut scene = Scene::demo();
        let idx = scene.add_asset("Cube", "assets/test_cube.gltf");
        let mut e = crate::scene::Entity::from_asset("Imported", idx, crate::math::Vec3::ZERO);
        e.gameplay = GameplayRole::Pickup;
        scene.add(e);
        let project_path = proj_dir.join("game.nexproj");
        std::fs::write(&project_path, scene.save_json()).unwrap();

        let out_dir = root.join("out");
        let report = cook_project(&project_path, &out_dir).unwrap();
        assert_eq!(report.assets_total, 1);
        assert_eq!(report.assets_cooked, 1);
        assert!(report.lod_levels >= 1);
        assert!(report.missing_assets.is_empty());
        assert!(
            report.warnings.iter().any(|w| w.contains("Player Start")),
            "missing spawn marker warned: {:?}",
            report.warnings
        );

        let cooked_path = out_dir.join(COOKED_PROJECT_NAME);
        let cooked = Scene::load_json(&std::fs::read_to_string(&cooked_path).unwrap()).unwrap();
        assert_eq!(cooked.assets.len(), 1);
        assert!(
            cooked.assets[0].path.ends_with(".nexmesh"),
            "{}",
            cooked.assets[0].path
        );
        let levels = read_mesh(&out_dir.join(&cooked.assets[0].path)).unwrap();
        assert!(!levels.is_empty());
        assert!(!levels[0].vertices.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}

//! Project lifecycle, file I/O, import/export and command dispatch.
//!
//! These are `App` methods split out of `main.rs` to keep the editor shell
//! small. Child modules can access the crate-root `App` private fields.

use super::*;
use crate::gizmo;
use nex_engine::math::Vec3;
use nex_engine::{Entity, GameplayRole, MeshSource, Primitive, Scene, World};

impl App {
    pub(crate) fn undo(&mut self) {
        // A pending pre-edit snapshot is stale after an undo.
        self.pending_snapshot = None;
        if let Some(prev) = self.undo.pop() {
            let current = std::mem::replace(&mut self.scene, prev);
            self.redo.push(current);
            self.invalidate_edit_meshes();
            self.dirty = true;
            self.log(Level::Info, "Undo");
        }
    }

    pub(crate) fn redo(&mut self) {
        self.pending_snapshot = None;
        if let Some(next) = self.redo.pop() {
            let current = std::mem::replace(&mut self.scene, next);
            self.undo.push(current);
            self.invalidate_edit_meshes();
            self.dirty = true;
            self.log(Level::Info, "Redo");
        }
    }

    /// Drop cached GPU meshes for edited entities so the next draw re-uploads.
    pub(crate) fn invalidate_edit_meshes(&mut self) {
        self.edit_revision = self.edit_revision.wrapping_add(1);
        if let Some(r) = self.renderer.as_mut() {
            for i in 0..self.scene.entities.len() {
                r.invalidate_asset(u32::MAX - i as u32);
            }
        }
    }

    pub(crate) fn save_as(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Nex Project", &["nexproj"])
            .set_file_name("project.nexproj")
            .set_title("Save project as")
            .save_file()
        {
            self.project_path = path.clone();
            self.save_project();
        }
    }

    pub(crate) fn save_project(&mut self) {
        let json = self.scene.save_json();
        if let Err(e) = crate::crashsafe::write_atomic(&self.project_path, json.as_bytes()) {
            self.log(Level::Error, format!("Save failed: {e}"));
            return;
        }
        self.dirty = false;
        self.last_autosave = std::time::Instant::now();
        // A successful save supersedes any autosave.
        let _ = std::fs::remove_file(self.autosave_path());
        self.autosave_available = false;
        self.log(
            Level::Info,
            format!("Saved {}", self.project_path.display()),
        );
    }

    /// Path of the autosave sidecar for the current project.
    pub(crate) fn autosave_path(&self) -> std::path::PathBuf {
        std::path::PathBuf::from(format!("{}.autosave", self.project_path.display()))
    }

    /// Periodically persist a dirty scene next to the project file so a
    /// crash/hang never loses more than the autosave interval of work.
    pub(crate) fn maybe_autosave(&mut self) {
        const INTERVAL: std::time::Duration = std::time::Duration::from_secs(120);
        if !self.dirty || self.last_autosave.elapsed() < INTERVAL {
            return;
        }
        // Serialize + write on a worker thread: pretty-printing the whole
        // scene on the UI thread would hitch the editor every interval.
        let scene = self.scene.clone();
        let path = self.autosave_path();
        std::thread::spawn(move || {
            let json = scene.save_json();
            if let Err(e) = crate::crashsafe::write_atomic(&path, json.as_bytes()) {
                log::error!("autosave write failed: {e}");
            }
        });
        self.last_autosave = std::time::Instant::now();
        self.autosave_available = true;
        self.log(Level::Info, "Autosaved project");
    }

    /// Restore the scene from the autosave sidecar (marked dirty: it has
    /// not been explicitly saved yet).
    pub(crate) fn recover_autosave(&mut self) {
        let path = self.autosave_path();
        match std::fs::read_to_string(&path) {
            Ok(json) => match Scene::load_json(&json) {
                Ok(scene) => {
                    self.scene = scene;
                    self.dirty = true;
                    self.pending_snapshot = None;
                    self.undo.clear();
                    self.redo.clear();
                    self.anim_clip = nex_engine::AnimationClip::new("New Clip");
                    self.anim_state = nex_engine::AnimationState::default();
                    self.invalidate_edit_meshes();
                    self.log(
                        Level::Info,
                        format!("Recovered autosave {}", path.display()),
                    );
                }
                Err(e) => self.log(Level::Error, format!("Invalid autosave file: {e}")),
            },
            Err(e) => self.log(Level::Error, format!("Recover autosave failed: {e}")),
        }
    }

    pub(crate) fn open_project(&mut self) {
        match std::fs::read_to_string(&self.project_path) {
            Ok(json) => match Scene::load_json(&json) {
                Ok(scene) => {
                    self.scene = scene;
                    self.apply_audio_settings();
                    self.dirty = false;
                    self.pending_snapshot = None;
                    self.undo.clear();
                    self.redo.clear();
                    self.anim_clip = nex_engine::AnimationClip::new("New Clip");
                    self.anim_state = nex_engine::AnimationState::default();
                    self.log(
                        Level::Info,
                        format!("Opened {}", self.project_path.display()),
                    );
                }
                Err(e) => self.log(Level::Error, format!("Invalid project file: {e}")),
            },
            Err(e) => self.log(Level::Error, format!("Open failed: {e}")),
        }
    }

    pub(crate) fn new_project_template(&mut self, kind: &str) {
        self.scene = Scene {
            name: format!("Untitled ({kind})"),
            entities: Vec::new(),
            assets: Vec::new(),
            world: World::default(),
            selected: None,
            edit_meshes: std::collections::HashMap::new(),
            animations: Vec::new(),
            prefabs: Vec::new(),
        };
        match kind {
            "Basic" => {
                self.scene.add(Entity::new(
                    "Cube",
                    Primitive::Cube,
                    Vec3::new(0.0, 0.5, 0.0),
                ));
                self.scene.add(Entity::new(
                    "Plane",
                    Primitive::Plane,
                    Vec3::new(0.0, -0.5, 0.0),
                ));
                self.scene.selected = Some(0);
            }
            "Terrain" => {
                self.scene
                    .add(Entity::new("Terrain", Primitive::Terrain, Vec3::ZERO));
                self.scene.selected = Some(0);
            }
            _ => {}
        }
        self.dirty = true;
        self.pending_snapshot = None;
        self.undo.clear();
        self.redo.clear();
        self.anim_clip = nex_engine::AnimationClip::new("New Clip");
        self.anim_state = nex_engine::AnimationState::default();
        self.log(Level::Info, format!("New {kind} project"));
    }

    pub(crate) fn new_project(&mut self) {
        self.scene = Scene {
            name: "Untitled".to_string(),
            entities: Vec::new(),
            assets: Vec::new(),
            world: World::default(),
            selected: None,
            edit_meshes: std::collections::HashMap::new(),
            animations: Vec::new(),
            prefabs: Vec::new(),
        };
        self.scene
            .add(Entity::new("Cube", Primitive::Cube, Vec3::ZERO));
        self.scene.selected = Some(0);
        self.dirty = true;
        self.pending_snapshot = None;
        self.undo.clear();
        self.redo.clear();
        self.anim_clip = nex_engine::AnimationClip::new("New Clip");
        self.anim_state = nex_engine::AnimationState::default();
        self.log(Level::Info, "New project");
    }

    pub(crate) fn create_sample_script(&mut self) {
        let path = PathBuf::from(SCRIPT_FILE);
        if let Some(dir) = path.parent()
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            self.log(Level::Error, format!("Cannot create scripts/: {e}"));
            return;
        }
        let sample = "// Nex Studio gameplay script (hot-reloaded)\n\
fn on_start() {\n    print(\"Nex Studio: script loaded\");\n}\n\
fn on_update(dt: f64) {\n    // Called every frame by the runtime while the script is playing.\n}\n";
        match std::fs::write(&path, sample) {
            Ok(()) => {
                self.watcher.set_path(&path);
                self.log(Level::Info, format!("Created {}", path.display()));
                self.poll_script(true);
            }
            Err(e) => self.log(Level::Error, format!("Cannot write script: {e}")),
        }
    }

    /// Start a background glTF import (see `import_jobs`).
    pub(crate) fn import_gltf(&mut self, path: PathBuf) {
        self.start_import_gltf(path);
    }

    /// Blocking import used by deterministic smoke runs (`--asset`), where a
    /// screenshot may be taken on the very first frame.
    pub(crate) fn import_gltf_sync(&mut self, path: PathBuf) {
        let display = path.display().to_string();
        match nex_engine::gltf_import::load(&path) {
            Ok(data) => self.apply_imported_mesh(path, data, 0.0),
            Err(e) => self.log(Level::Error, format!("Import failed for {display}: {e}")),
        }
    }

    /// Register an imported mesh in the scene and frame it, building the LOD
    /// chain on the calling thread (used by the deterministic smoke path).
    pub(crate) fn apply_imported_mesh(
        &mut self,
        path: PathBuf,
        data: nex_engine::mesh::MeshData,
        elapsed_secs: f64,
    ) {
        let levels = nex_engine::lod::lod_chain(&data);
        self.apply_imported_levels(path, data, levels, elapsed_secs);
    }

    /// Register an imported mesh with a precomputed LOD chain. Background
    /// workers decimate off-thread; this part only registers, uploads and
    /// frames the result on the main thread.
    pub(crate) fn apply_imported_levels(
        &mut self,
        path: PathBuf,
        data: nex_engine::mesh::MeshData,
        levels: Vec<nex_engine::mesh::MeshData>,
        elapsed_secs: f64,
    ) {
        // Background imports land between UI frames, so they bypass the normal
        // interactive snapshot path: capture an undo point and mark the
        // project dirty here.
        if self.pending_snapshot.is_none() {
            self.pending_snapshot = Some(self.scene.clone());
        }
        self.dirty = true;

        let display = path.display().to_string();
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "mesh".to_string());
        let (min, max) = nex_engine::gltf_import::bounds(&data);
        let size = [
            (max[0] - min[0]).abs(),
            (max[1] - min[1]).abs(),
            (max[2] - min[2]).abs(),
        ];
        let asset = self.scene.add_asset(name.clone(), display.clone());
        let mut lod_levels = 1;
        if let Some(renderer) = self.renderer.as_mut() {
            lod_levels = renderer.preload_asset_levels(asset, &levels);
        }
        let entity = Entity::from_asset(name.clone(), asset, Vec3::new(0.0, -min[1], 0.0));
        let idx = self.scene.add(entity);
        self.scene.selected = Some(idx);
        self.camera.focus(
            Vec3::new(
                (min[0] + max[0]) * 0.5,
                (min[1] + max[1]) * 0.5,
                (min[2] + max[2]) * 0.5,
            ),
            size.iter().fold(0.0f32, |a, b| a.max(*b)) * 0.5,
        );
        let timing = if elapsed_secs > 0.0 {
            format!(" in {elapsed_secs:.2}s")
        } else {
            String::new()
        };
        let lod_info = if lod_levels > 1 {
            format!(" · {lod_levels} LODs")
        } else {
            String::new()
        };
        self.log(
            Level::Info,
            format!(
                "Imported {name}{timing}: {} vertices, {} triangles ({} × {} × {}){lod_info}",
                data.vertex_count(),
                data.index_count() / 3,
                size[0],
                size[1],
                size[2]
            ),
        );
    }

    pub(crate) fn poll_script(&mut self, force: bool) {
        if !force && self.script_poll < 0.5 {
            return;
        }
        self.script_poll = 0.0;
        if let Some(report) = self.watcher.poll() {
            let level = if report.ok { Level::Info } else { Level::Error };
            let header = if report.ok {
                "script lint: ok"
            } else {
                "script lint: errors"
            };
            self.log(level, format!("{header}\n{}", report.output));
            self.ai_context = report.output;
        }
    }

    pub(crate) fn focus_selected(&mut self) {
        if let Some(entity) = self.scene.selected_entity() {
            let radius = entity
                .transform
                .scale
                .to_array()
                .iter()
                .fold(0.0f32, |a, b| a.max(b.abs()));
            self.camera
                .focus(entity.transform.position, radius.max(0.5));
        }
    }

    /// Frame the whole scene: center the camera on the AABB of all entities.
    pub(crate) fn frame_all(&mut self) {
        if self.scene.entities.is_empty() {
            self.camera.focus(Vec3::ZERO, 1.0);
            return;
        }
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for e in &self.scene.entities {
            let p = e.transform.position;
            let r = e.transform.scale.length() * 0.5;
            min = Vec3::new(min.x.min(p.x - r), min.y.min(p.y - r), min.z.min(p.z - r));
            max = Vec3::new(max.x.max(p.x + r), max.y.max(p.y + r), max.z.max(p.z + r));
        }
        let center = (min + max) * 0.5;
        let radius = (max - min).length() * 0.5;
        self.camera.focus(center, radius.max(0.5));
    }

    pub(crate) fn load_map_texture(&mut self, kind: &str) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "bmp"])
            .set_title(format!("Load {kind} map"))
            .pick_file()
        {
            match image::open(&path) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    if let Some(r) = self.renderer.as_mut() {
                        match kind {
                            "ORM" => r.set_orm_texture(&rgba.into_raw(), w, h),
                            "emissive" => r.set_emissive_texture(&rgba.into_raw(), w, h),
                            _ => {}
                        }
                        self.log(Level::Info, format!("Loaded {kind} map {w}x{h}"));
                    }
                }
                Err(e) => self.log(Level::Error, format!("{kind} map load failed: {e}")),
            }
        }
    }

    pub(crate) fn load_normal_texture(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "bmp"])
            .set_title("Load normal map")
            .pick_file()
        {
            match image::open(&path) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    if let Some(r) = self.renderer.as_mut() {
                        r.set_normal_texture(&rgba.into_raw(), w, h);
                        self.log(Level::Info, format!("Loaded normal map {}x{}", w, h));
                    }
                }
                Err(e) => self.log(Level::Error, format!("Normal map load failed: {e}")),
            }
        }
    }

    pub(crate) fn load_texture(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "bmp"])
            .set_title("Load base-color texture")
            .pick_file()
        {
            match image::open(&path) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    if let Some(r) = self.renderer.as_mut() {
                        r.set_texture(&rgba.into_raw(), w, h);
                        self.log(Level::Info, format!("Loaded texture {}x{}", w, h));
                    }
                }
                Err(e) => self.log(Level::Error, format!("Texture load failed: {e}")),
            }
        }
    }

    /// Package the current project as a standalone game: copy the
    /// `nex-player` binary, the saved project and every referenced asset
    /// (keeping their relative paths) into `dist/<scene-name>/` with a
    /// README. The player exe is looked up next to the editor exe first,
    /// then under `target/release|debug`.
    /// Cook (bake glTF assets to .nexmesh + rewritten project) into
    /// `dist-cooked/<scene>/` and copy the player binary in: same result as
    /// `nex-build`, without leaving the editor.
    pub(crate) fn build_cooked_game(&mut self) {
        self.save_project();
        let exe_name = player_exe_name();
        let Some(player_exe) = find_player_binary() else {
            self.log(
                Level::Error,
                format!(
                    "Standalone player not found ({exe_name}). Build it first: \
cargo build -p nex-player --release"
                ),
            );
            return;
        };
        let project_dir = self
            .project_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let out_dir = project_dir
            .join("dist-cooked")
            .join(slugify(&self.scene.name));
        match nex_engine::cook_project(&self.project_path, &out_dir) {
            Ok(report) => {
                let dest = out_dir.join(exe_name);
                if let Err(e) = std::fs::copy(&player_exe, &dest) {
                    self.log(
                        Level::Error,
                        format!("Cook done but player copy failed: {e}"),
                    );
                    return;
                }
                for m in &report.missing_assets {
                    self.log(Level::Warn, format!("Asset not cooked: {m}"));
                }
                for w in &report.warnings {
                    self.log(Level::Warn, w.clone());
                }
                self.log(
                    Level::Info,
                    format!(
                        "Cooked game built: {} (assets {}/{}, {} LOD levels) — run nex-player game.nexproj there",
                        out_dir.display(),
                        report.assets_cooked,
                        report.assets_total,
                        report.lod_levels
                    ),
                );
            }
            Err(e) => self.log(Level::Error, format!("Cook failed: {e}")),
        }
    }

    pub(crate) fn build_standalone_player(&mut self) {
        self.save_project();
        let exe_name = player_exe_name();
        let Some(player_exe) = find_player_binary() else {
            self.log(
                Level::Error,
                format!(
                    "Standalone player not found ({exe_name}). Build it first: \
cargo build -p nex-player --release"
                ),
            );
            return;
        };

        let project_dir = self
            .project_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut asset_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
        for asset in &self.scene.assets {
            let rel = PathBuf::from(&asset.path);
            let src = if rel.is_absolute() {
                rel.clone()
            } else {
                let joined = project_dir.join(&rel);
                if joined.exists() { joined } else { rel.clone() }
            };
            asset_pairs.push((src, rel));
        }
        let out_dir = project_dir.join("dist").join(slugify(&self.scene.name));
        match build_player_package(&player_exe, &self.project_path, &asset_pairs, &out_dir) {
            Ok(dir) => self.log(
                Level::Info,
                format!("Standalone player built: {}", dir.display()),
            ),
            Err(e) => self.log(Level::Error, format!("Player build failed: {e}")),
        }
    }

    pub(crate) fn export_gltf(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("glTF", &["gltf"])
            .set_file_name("scene.gltf")
            .set_title("Export glTF")
            .save_file()
        {
            match nex_engine::gltf_export::export_scene(&self.scene) {
                Ok(json) => match std::fs::write(&path, json) {
                    Ok(()) => self.log(Level::Info, format!("Exported {}", path.display())),
                    Err(e) => self.log(Level::Error, format!("Export failed: {e}")),
                },
                Err(e) => self.log(Level::Error, format!("Export failed: {e}")),
            }
        }
    }

    pub(crate) fn execute_command(&mut self, id: &str) {
        match id {
            "new" => self.new_project(),
            "open" => self.open_project(),
            "save" => self.save_project(),
            "export_gltf" => self.export_gltf(),
            "build_player" => self.build_standalone_player(),
            "build_cooked" => self.build_cooked_game(),
            "load_texture" => self.load_texture(),
            "load_normal_texture" => self.load_normal_texture(),
            "import_nex" => self.import_nex_scene(),
            "play" => self.toggle_play(),
            "undo" => self.undo(),
            "redo" => self.redo(),
            "paint" => self.apply_paint(),
            "delete" => {
                if self.scene.selected.is_some() {
                    self.scene.remove_selected();
                    self.invalidate_edit_meshes();
                }
            }
            "duplicate" => {
                self.scene.duplicate_selected();
            }
            "focus" => self.focus_selected(),
            "frame_all" => self.frame_all(),
            "gizmo_translate" => self.gizmo_mode = gizmo::GizmoMode::Translate,
            "gizmo_rotate" => self.gizmo_mode = gizmo::GizmoMode::Rotate,
            "gizmo_scale" => self.gizmo_mode = gizmo::GizmoMode::Scale,
            "wireframe" => {
                self.wireframe = !self.wireframe;
                if let Some(r) = self.renderer.as_mut() {
                    r.set_wireframe(self.wireframe);
                }
            }
            "panel_hierarchy" => self.show_hierarchy = !self.show_hierarchy,
            "panel_inspector" => self.show_inspector = !self.show_inspector,
            "panel_assets" => self.show_assets = !self.show_assets,
            "panel_console" => self.show_console = !self.show_console,
            "panel_profiler" => self.show_profiler = !self.show_profiler,
            "add_player_start" => self.add_player_start(),
            "add_pickup" => self.add_pickup(),
            "add_trigger" => self.add_trigger(),
            "add_hazard" => self.add_hazard(),
            "add_enemy" => self.add_enemy(),
            "add_vehicle_start" => self.add_vehicle_start(),
            "add_vehicle_prefab" => self.add_vehicle_prefab(),
            "add_garage_prefab" => self.add_garage_prefab(),
            "add_mover" => self.add_mover(),
            "create_prefab" => self.create_prefab_from_selection(),
            "play_scene" => {
                if self.game_mode {
                    self.exit_game_mode();
                } else {
                    self.enter_scene_play();
                }
            }
            "toggle_game_mode" => self.toggle_game_mode(),
            "toggle_vsync" => {
                if let Some(r) = self.renderer.as_mut() {
                    let on = !r.vsync();
                    r.set_vsync(on);
                    let msg = format!("VSync {}", if on { "on" } else { "off" });
                    self.log(Level::Info, msg);
                }
            }
            "toggle_fxaa" => {
                if let Some(r) = self.renderer.as_mut() {
                    r.fxaa = !r.fxaa;
                    let msg = format!("FXAA {}", if r.fxaa { "on" } else { "off" });
                    self.log(Level::Info, msg);
                }
            }
            "panel_particles" => self.show_particles = !self.show_particles,
            "panel_physics" => self.show_physics = !self.show_physics,
            "panel_timeline" => self.show_timeline = !self.show_timeline,
            "panel_materials" => self.show_materials = !self.show_materials,
            "panel_uv" => self.show_uv = !self.show_uv,
            "add_cube" => {
                self.scene.add(Entity::new(
                    "Cube",
                    nex_engine::scene::Primitive::Cube,
                    Vec3::ZERO,
                ));
            }
            "add_sphere" => {
                self.scene.add(Entity::new(
                    "Sphere",
                    nex_engine::scene::Primitive::Sphere,
                    Vec3::ZERO,
                ));
            }
            "add_plane" => {
                self.scene.add(Entity::new(
                    "Plane",
                    nex_engine::scene::Primitive::Plane,
                    Vec3::ZERO,
                ));
            }
            "add_skinned" => {
                self.skinned_demo = Some(nex_engine::SkinnedMesh::demo_cube());
                self.show_skinned = true;
            }
            "add_skinned_auto" => self.add_skinned_auto(),
            _ => {}
        }
    }

    pub(crate) fn import_nex_scene(&mut self) {
        let project = PathBuf::from("scripts");
        let report = nex_scripting::run_script(&project);
        if !report.ok {
            self.log(Level::Error, format!("NEX run failed:\n{}", report.output));
            return;
        }
        let entities = nex_scripting::parse_scene_output(&report.output);
        if entities.is_empty() {
            self.log(Level::Warn, "No NEXSCENE lines in script output");
            return;
        }
        let mut added = 0;
        for e in entities {
            let primitive = match e.kind.as_str() {
                "sphere" => nex_engine::scene::Primitive::Sphere,
                "plane" => nex_engine::scene::Primitive::Plane,
                _ => nex_engine::scene::Primitive::Cube,
            };
            let mut entity = nex_engine::scene::Entity::new(
                e.name.clone(),
                primitive,
                nex_engine::math::Vec3::new(e.x, e.y, e.z),
            );
            entity.name = e.name;
            self.scene.entities.push(entity);
            added += 1;
        }
        self.scene.selected = Some(self.scene.entities.len() - added);
        self.log(
            Level::Info,
            format!("Imported {added} entities from NEX scene"),
        );
        self.ai_context = report.output;
    }

    pub(crate) fn toggle_play(&mut self) {
        let project = PathBuf::from("scripts");
        let script = PathBuf::from(SCRIPT_FILE);
        if !script.exists() {
            self.log(
                Level::Warn,
                "No script to run — create scripts/src/main.nex first",
            );
            return;
        }
        if self.playing {
            self.playing = false;
            self.log(Level::Info, "Play mode stopped");
        } else {
            self.playing = true;
            self.log(Level::Info, "Play mode: running NEX project (scripts)");
            let report = nex_scripting::run_script(&project);
            let level = if report.ok { Level::Info } else { Level::Error };
            self.log(level, format!("nex run\n{}", report.output));
            self.ai_context = report.output;
        }
    }

    /// Build the base `MeshData` for an entity (primitive or asset).
    pub(crate) fn entity_base_mesh(&self, index: usize) -> Option<nex_engine::mesh::MeshData> {
        match self.scene.entities.get(index)?.mesh {
            MeshSource::Primitive(p) => Some(match p {
                Primitive::Cube => nex_engine::mesh::cube(0.5, [1.0; 3]),
                Primitive::Sphere => nex_engine::mesh::sphere(0.5, 48, 32, [1.0; 3]),
                Primitive::Plane => nex_engine::mesh::plane(1.0, [1.0; 3]),
                Primitive::Cone => nex_engine::mesh::cone(0.5, 1.0, 32, [1.0; 3]),
                Primitive::Torus => nex_engine::mesh::torus(0.7, 0.2, 32, 12, [1.0; 3]),
                Primitive::Terrain => nex_engine::mesh::terrain(4.0, 16, 0.8, 7, [1.0; 3]),
                Primitive::Cylinder => nex_engine::mesh::cylinder(0.5, 1.0, 32, [1.0; 3]),
                Primitive::Capsule => nex_engine::mesh::capsule(0.5, 1.5, 32, 16, [1.0; 3]),
            }),
            MeshSource::Asset(ai) => {
                let asset = self.scene.assets.get(ai as usize)?;
                nex_engine::gltf_import::load(std::path::Path::new(&asset.path)).ok()
            }
        }
    }

    /// Apply the active sculpt brush to the selected entity at its origin.
    pub(crate) fn apply_sculpt_brush(&mut self) {
        let Some(index) = self.scene.selected else {
            self.log(Level::Warn, "Sculpt: no selection");
            return;
        };
        let center = self.scene.entities[index].transform.position;
        if !self.scene.edit_meshes.contains_key(&index) {
            let Some(base) = self.entity_base_mesh(index) else {
                self.log(Level::Error, "Sculpt: cannot build base mesh");
                return;
            };
            let em = nex_engine::EditableMesh::from_mesh_data(&base);
            self.scene.edit_meshes.insert(index, em);
        }
        let brush = self.sculpt_brush;
        let radius = self.sculpt_radius;
        let strength = self.sculpt_strength;
        let affected = if let Some(em) = self.scene.edit_meshes.get_mut(&index) {
            nex_engine::sculpt(
                em,
                brush,
                center,
                radius,
                strength,
                Vec3::new(strength, 0.0, 0.0),
            )
        } else {
            0
        };
        if affected > 0 {
            if let Some(r) = self.renderer.as_mut() {
                r.invalidate_asset(u32::MAX - index as u32);
            }
            self.dirty = true;
        }
        self.log(
            Level::Info,
            format!("Sculpt {}: {affected} vertices", brush.label()),
        );
    }

    /// Capture the current edit mesh (vs base) as a new shape key.
    pub(crate) fn add_shape_key_from_current(&mut self) {
        let Some(index) = self.scene.selected else {
            self.log(Level::Warn, "Shape key: no selection");
            return;
        };
        let Some(base) = self.entity_base_mesh(index) else {
            self.log(Level::Error, "Shape key: cannot build base mesh");
            return;
        };
        let current = self
            .scene
            .edit_meshes
            .get(&index)
            .cloned()
            .unwrap_or_else(|| nex_engine::EditableMesh::from_mesh_data(&base));
        if current.vertices.len() != base.vertices.len() {
            self.log(
                Level::Error,
                "Shape key: vertex count differs from base — apply modifiers first",
            );
            return;
        }
        let mut set = std::mem::take(&mut self.shapekeys);
        let name = format!("Key {}", set.keys.len() + 1);
        let kidx = set.add_key(name, &current);
        for (i, v) in current.vertices.iter().enumerate() {
            let bp = Vec3::from_array(base.vertices[i].position);
            let cp = Vec3::from_array(v.position);
            set.set_delta(kidx, i, cp - bp);
        }
        self.shapekeys = set;
        self.log(Level::Info, "Shape key added from current mesh");
    }

    /// Blend all shape keys onto the base mesh and store the result.
    pub(crate) fn apply_shape_keys(&mut self) {
        let Some(index) = self.scene.selected else {
            self.log(Level::Warn, "Shape keys: no selection");
            return;
        };
        if self.shapekeys.keys.is_empty() {
            self.log(Level::Warn, "Shape keys: empty");
            return;
        }
        let Some(base) = self.entity_base_mesh(index) else {
            self.log(Level::Error, "Shape keys: cannot build base mesh");
            return;
        };
        let base = nex_engine::EditableMesh::from_mesh_data(&base);
        let blended = self.shapekeys.blend(&base);
        self.scene.edit_meshes.insert(index, blended);
        if let Some(r) = self.renderer.as_mut() {
            r.invalidate_asset(u32::MAX - index as u32);
        }
        self.dirty = true;
        self.log(Level::Info, "Shape keys blended onto mesh");
    }

    /// Build a 2-bone skeleton over the selected mesh and auto-weight it.
    pub(crate) fn add_skinned_auto(&mut self) {
        let base = match self.scene.selected.and_then(|i| self.entity_base_mesh(i)) {
            Some(b) => b,
            None => nex_engine::mesh::cube(0.5, [1.0; 3]),
        };
        // Height bounds for a lower/upper 2-bone rig.
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for v in &base.vertices {
            lo = lo.min(v.position[1]);
            hi = hi.max(v.position[1]);
        }
        let mid = (lo + hi) * 0.5;
        let skeleton = nex_engine::Skeleton {
            bones: vec![
                nex_engine::Bone {
                    name: "lower".into(),
                    parent: None,
                    local: nex_engine::rig::Transform {
                        position: Vec3::new(0.0, lo, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: [
                        [1.0, 0.0, 0.0, 0.0],
                        [0.0, 1.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0, 0.0],
                        [0.0, 0.0, 0.0, 1.0],
                    ],
                },
                nex_engine::Bone {
                    name: "upper".into(),
                    parent: Some(0),
                    local: nex_engine::rig::Transform {
                        position: Vec3::new(0.0, mid - lo, 0.0),
                        ..Default::default()
                    },
                    inverse_bind: [
                        [1.0, 0.0, 0.0, 0.0],
                        [0.0, 1.0, 0.0, 0.0],
                        [0.0, 0.0, 1.0, 0.0],
                        [0.0, -mid, 0.0, 1.0],
                    ],
                },
            ],
        };
        let skin = nex_engine::auto_weights(&base, &skeleton);
        self.skinned_demo = Some((nex_engine::SkinnedMesh { mesh: base, skin }, skeleton));
        self.show_skinned = true;
        self.log(Level::Info, "Auto-weighted skinned preview (2 bones)");
    }

    /// Apply the current modifier stack to the selected entity's mesh.
    pub(crate) fn apply_modifier_stack(&mut self) {
        let Some(index) = self.scene.selected else {
            self.log(Level::Warn, "Modifier stack: no selection");
            return;
        };
        if self.modifiers.is_empty() {
            self.log(Level::Warn, "Modifier stack is empty");
            return;
        }
        let base = match self.scene.entities[index].mesh {
            MeshSource::Primitive(p) => match p {
                Primitive::Cube => nex_engine::mesh::cube(0.5, [1.0; 3]),
                Primitive::Sphere => nex_engine::mesh::sphere(0.5, 48, 32, [1.0; 3]),
                Primitive::Plane => nex_engine::mesh::plane(1.0, [1.0; 3]),
                Primitive::Cone => nex_engine::mesh::cone(0.5, 1.0, 32, [1.0; 3]),
                Primitive::Torus => nex_engine::mesh::torus(0.7, 0.2, 32, 12, [1.0; 3]),
                Primitive::Terrain => nex_engine::mesh::terrain(4.0, 16, 0.8, 7, [1.0; 3]),
                Primitive::Cylinder => nex_engine::mesh::cylinder(0.5, 1.0, 32, [1.0; 3]),
                Primitive::Capsule => nex_engine::mesh::capsule(0.5, 1.5, 32, 16, [1.0; 3]),
            },
            MeshSource::Asset(ai) => match self.scene.assets.get(ai as usize) {
                Some(asset) => {
                    match nex_engine::gltf_import::load(std::path::Path::new(&asset.path)) {
                        Ok(d) => d,
                        Err(e) => {
                            self.log(Level::Error, format!("Modifier apply: load failed: {e}"));
                            return;
                        }
                    }
                }
                None => {
                    self.log(Level::Error, "Modifier apply: missing asset");
                    return;
                }
            },
        };
        let editable = nex_engine::EditableMesh::from_mesh_data(&base);
        let result = nex_engine::apply_stack(&editable, &self.modifiers);
        self.scene.edit_meshes.insert(index, result);
        if let Some(r) = self.renderer.as_mut() {
            r.invalidate_asset(u32::MAX - index as u32);
        }
        self.dirty = true;
        self.log(
            Level::Info,
            format!(
                "Applied {} modifier(s) to {}",
                self.modifiers.len(),
                self.scene.entities[index].name
            ),
        );
    }

    /// Apply a boolean CSG operation between the selected entity and
    /// `boolean_target`, storing the result as the selection's edit mesh.
    pub(crate) fn apply_boolean(&mut self, op: nex_engine::BoolOp) {
        let Some(index) = self.scene.selected else {
            self.log(Level::Warn, "Boolean: select the destination entity first");
            return;
        };
        let Some(target) = self.boolean_target else {
            self.log(Level::Warn, "Boolean: choose a second entity");
            return;
        };
        if target == index || target >= self.scene.entities.len() {
            self.log(
                Level::Warn,
                "Boolean: the second entity must differ from the selection",
            );
            return;
        }
        let Some(other_base) = self.entity_base_mesh(target) else {
            self.log(Level::Error, "Boolean: cannot build the second mesh");
            return;
        };
        // Bring the operand into the destination's local space.
        let dest_world = self.scene.world_transform(index).matrix();
        let other_world = self.scene.world_transform(target).matrix();
        let to_local =
            nex_engine::math::mat_mul(nex_engine::math::mat_inverse(dest_world), other_world);
        let mut other = nex_engine::EditableMesh::from_mesh_data(&other_base);
        for v in &mut other.vertices {
            let p = nex_engine::math::mat_transform_point(
                to_local,
                nex_engine::math::Vec3::from_array(v.position),
            );
            v.position = [p[0], p[1], p[2]];
        }
        if !self.scene.edit_meshes.contains_key(&index) {
            let Some(base) = self.entity_base_mesh(index) else {
                self.log(Level::Error, "Boolean: cannot build the destination mesh");
                return;
            };
            self.scene
                .edit_meshes
                .insert(index, nex_engine::EditableMesh::from_mesh_data(&base));
        }
        let current = self.scene.edit_meshes[&index].clone();
        let result = nex_engine::boolean(&current, &other, op);
        let (faces, verts) = (result.faces.len(), result.vertices.len());
        self.scene.edit_meshes.insert(index, result);
        // Hide the consumed operand; keeping it around leaves indices stable.
        if let Some(entity) = self.scene.entities.get_mut(target) {
            entity.visible = false;
        }
        self.invalidate_edit_mesh(index);
        self.dirty = true;
        self.mesh_selection.clear();
        self.log(
            Level::Info,
            format!("Boolean {op:?}: {verts} verts, {faces} tris"),
        );
    }

    /// Paint the active brush onto the selected entity's vertex colors.
    pub(crate) fn apply_paint(&mut self) {
        let Some(index) = self.scene.selected else {
            self.log(Level::Warn, "Paint: no selection");
            return;
        };
        let base = match self
            .scene
            .edit_meshes
            .get(&index)
            .map(|em| em.to_mesh_data())
            .or_else(|| self.entity_base_mesh(index))
        {
            Some(b) => b,
            None => {
                self.log(Level::Error, "Paint: cannot build base mesh");
                return;
            }
        };
        let mut paintable = self
            .paint_meshes
            .remove(&index)
            .unwrap_or_else(|| nex_engine::PaintableMesh::from_mesh(base.clone()));
        if paintable.mesh.vertex_count() != base.vertex_count() {
            paintable = nex_engine::PaintableMesh::from_mesh(base.clone());
        }
        let center = self.scene.entities[index].transform.position;
        let affected = nex_engine::paint(
            &mut paintable,
            self.paint_mode,
            center,
            self.paint_radius,
            self.paint_strength,
            self.paint_color,
        );
        // Bake the composite into the entity's editable mesh: the renderer
        // draws edit meshes with vertex colors, and undo snapshots (Scene)
        // restore the previous paint state.
        let colored = paintable.colored_mesh();
        self.scene
            .edit_meshes
            .insert(index, nex_engine::EditableMesh::from_mesh_data(&colored));
        self.paint_meshes.insert(index, paintable);
        if affected > 0 {
            if let Some(r) = self.renderer.as_mut() {
                r.invalidate_asset(u32::MAX - index as u32);
            }
            self.dirty = true;
        }
        self.log(
            Level::Info,
            format!("Paint {}: {affected} vertices", self.paint_mode.label()),
        );
    }

    /// Drop a gameplay marker/pickup at the 3D cursor and select it, so a
    /// scene becomes playable without hand-editing project JSON.
    pub(crate) fn add_gameplay_entity(&mut self, role: GameplayRole) {
        let (name, primitive, mut position, color, emission, collides) = match role {
            GameplayRole::PlayerStart => (
                "Player Start",
                Primitive::Cone,
                self.pivot_cursor,
                [0.25, 0.95, 0.55],
                [0.05, 0.35, 0.15],
                false,
            ),
            GameplayRole::Pickup => (
                "Pickup",
                Primitive::Sphere,
                self.pivot_cursor + Vec3::new(0.0, 1.0, 0.0),
                [0.25, 0.75, 0.95],
                [0.0, 0.55, 1.2],
                false,
            ),
            GameplayRole::Trigger => (
                "Trigger",
                Primitive::Cube,
                self.pivot_cursor + Vec3::new(0.0, 1.0, 0.0),
                [0.90, 0.60, 0.20],
                [0.8, 0.4, 0.05],
                false,
            ),
            GameplayRole::Hazard => (
                "Hazard",
                Primitive::Cone,
                self.pivot_cursor + Vec3::new(0.0, 1.0, 0.0),
                [0.95, 0.30, 0.25],
                [1.2, 0.1, 0.05],
                false,
            ),
            GameplayRole::Enemy => (
                "Enemy",
                Primitive::Cone,
                self.pivot_cursor + Vec3::new(0.0, 1.0, 0.0),
                [0.85, 0.25, 0.30],
                [0.9, 0.05, 0.05],
                false,
            ),
            GameplayRole::VehicleStart => (
                "Vehicle Start",
                Primitive::Cylinder,
                self.pivot_cursor,
                [0.35, 0.55, 0.95],
                [0.05, 0.15, 0.5],
                false,
            ),
            GameplayRole::None => (
                "Entity",
                Primitive::Cube,
                self.pivot_cursor,
                [0.62, 0.66, 0.74],
                [0.0, 0.0, 0.0],
                true,
            ),
        };
        if role == GameplayRole::PlayerStart {
            // Keep the marker from tipping the player over: feet at the
            // cursor, no extra offset.
            position = self.pivot_cursor;
        }
        let mut entity = Entity::new(name, primitive, position);
        entity.gameplay = role;
        entity.collides = collides;
        entity.color = color;
        entity.emission = emission;
        entity.transform.scale = if role == GameplayRole::Trigger {
            Vec3::splat(2.0)
        } else {
            Vec3::splat(0.5)
        };
        let index = self.scene.add(entity);
        self.scene.selected = Some(index);
        self.log(Level::Info, format!("Added {}", role.label()));
    }

    pub(crate) fn add_player_start(&mut self) {
        self.add_gameplay_entity(GameplayRole::PlayerStart);
    }

    pub(crate) fn add_pickup(&mut self) {
        self.add_gameplay_entity(GameplayRole::Pickup);
    }

    pub(crate) fn add_trigger(&mut self) {
        self.add_gameplay_entity(GameplayRole::Trigger);
    }

    pub(crate) fn add_hazard(&mut self) {
        self.add_gameplay_entity(GameplayRole::Hazard);
    }

    /// Enemy with chase presets (tune in the Inspector).
    pub(crate) fn add_enemy(&mut self) {
        self.add_gameplay_entity(GameplayRole::Enemy);
        if let Some(e) = self.scene.selected_entity_mut() {
            e.enemy_speed = 2.5;
            e.enemy_range = 10.0;
            e.enemy_stop = 1.2;
            e.transform.scale = Vec3::new(0.8, 1.2, 0.8);
        }
        self.dirty = true;
    }

    /// Vehicle spawn marker (flat pad look; yaw = entity rotation Y).
    pub(crate) fn add_vehicle_start(&mut self) {
        self.add_gameplay_entity(GameplayRole::VehicleStart);
        if let Some(e) = self.scene.selected_entity_mut() {
            e.transform.scale = Vec3::new(2.0, 0.3, 2.0);
        }
        self.dirty = true;
    }

    /// Register a prefab template (deduped name) and stamp it at the cursor.
    fn stamp_prefab(&mut self, mut prefab: nex_engine::Prefab, what: &str) {
        let base = prefab.name.clone();
        let mut n = 2;
        while self.scene.prefabs.iter().any(|p| p.name == prefab.name) {
            prefab.name = format!("{base} {n}");
            n += 1;
        }
        self.scene.prefabs.push(prefab);
        let idx = self.scene.prefabs.len() - 1;
        self.instantiate_prefab(idx);
        self.log(Level::Info, format!("Added {what} prefab at the 3D cursor"));
    }

    /// Ready-made vehicle template: body, cabin, cylinder wheels, lights.
    /// Drive it with the engine `VehicleController` from game code/scripts.
    pub(crate) fn add_vehicle_prefab(&mut self) {
        let mut root = Entity::new("Vehicle", Primitive::Cube, Vec3::ZERO);
        root.transform.scale = Vec3::new(1.8, 0.6, 3.6);
        root.color = [0.75, 0.30, 0.25];
        root.emission = [0.05, 0.02, 0.02];
        let mut entities = vec![root];
        let mut cabin = Entity::new("Cabin", Primitive::Cube, Vec3::new(0.0, 0.55, -0.2));
        cabin.transform.scale = Vec3::new(1.5, 0.5, 1.6);
        cabin.color = [0.20, 0.25, 0.35];
        cabin.parent = Some(0);
        entities.push(cabin);
        for (sx, sz) in [(-0.95, -1.25), (0.95, -1.25), (-0.95, 1.25), (0.95, 1.25)] {
            let mut wheel = Entity::new("Wheel", Primitive::Cylinder, Vec3::new(sx, -0.35, sz));
            wheel.transform.scale = Vec3::new(0.7, 0.25, 0.7);
            wheel.transform.rotation.z = 90.0;
            wheel.color = [0.08, 0.08, 0.08];
            wheel.parent = Some(0);
            entities.push(wheel);
        }
        for sx in [-0.6, 0.6] {
            let mut light = Entity::new("Headlight", Primitive::Sphere, Vec3::new(sx, 0.05, -1.85));
            light.transform.scale = Vec3::splat(0.18);
            light.color = [1.0, 0.95, 0.8];
            light.emission = [2.0, 1.8, 1.2];
            light.parent = Some(0);
            entities.push(light);
        }
        self.stamp_prefab(
            nex_engine::Prefab {
                name: "Vehicle".to_string(),
                entities,
            },
            "Vehicle",
        );
    }

    /// Garage pad template: flat pad + trigger volume that prints on entry
    /// (retarget the script/action in the Inspector for upgrades etc.).
    pub(crate) fn add_garage_prefab(&mut self) {
        let mut pad = Entity::new("Garage Pad", Primitive::Cylinder, Vec3::ZERO);
        pad.transform.scale = Vec3::new(3.0, 0.2, 3.0);
        pad.color = [0.35, 0.35, 0.40];
        pad.emission = [0.02, 0.05, 0.02];
        let mut trigger = Entity::new("Garage Trigger", Primitive::Cube, Vec3::new(0.0, 1.0, 0.0));
        trigger.transform.scale = Vec3::new(2.6, 2.0, 2.6);
        trigger.gameplay = GameplayRole::Trigger;
        trigger.collides = false;
        trigger.script = Some("on_enter:\n  print \"garage\"".to_string());
        trigger.parent = Some(0);
        self.stamp_prefab(
            nex_engine::Prefab {
                name: "Garage Pad".to_string(),
                entities: vec![pad, trigger],
            },
            "Garage Pad",
        );
    }

    /// A ready-made oscillating platform (edit offset/period in Inspector).
    pub(crate) fn add_mover(&mut self) {
        let mut platform = Entity::new(
            "Moving Platform",
            Primitive::Cube,
            self.pivot_cursor + Vec3::new(0.0, 1.0, 0.0),
        );
        platform.transform.scale = Vec3::new(2.0, 0.5, 2.0);
        platform.color = [0.45, 0.55, 0.70];
        platform.emission = [0.0, 0.05, 0.10];
        platform.mover_offset = Vec3::new(3.0, 0.0, 0.0);
        platform.mover_period = 4.0;
        let index = self.scene.add(platform);
        self.scene.selected = Some(index);
        self.dirty = true;
        self.log(Level::Info, "Added Moving Platform");
    }

    /// Save the selected entity's subtree as a reusable prefab template.
    pub(crate) fn create_prefab_from_selection(&mut self) {
        let Some(root) = self.scene.selected else {
            self.log(Level::Warn, "Prefab: select an entity first");
            return;
        };
        match self.scene.create_prefab_from_subtree(root) {
            Some(i) => {
                self.dirty = true;
                self.log(
                    Level::Info,
                    format!(
                        "Prefab '{}' created ({} entities)",
                        self.scene.prefabs[i].name,
                        self.scene.prefabs[i].entities.len()
                    ),
                );
            }
            None => self.log(Level::Warn, "Prefab: selection no longer exists"),
        }
    }

    /// Instantiate a prefab with its root at the 3D cursor and select it.
    pub(crate) fn instantiate_prefab(&mut self, prefab: usize) {
        let Some(name) = self.scene.prefabs.get(prefab).map(|p| p.name.clone()) else {
            self.log(Level::Warn, "Prefab: no such prefab");
            return;
        };
        let created = self.scene.instantiate_prefab(prefab, self.pivot_cursor);
        if created.is_empty() {
            self.log(Level::Warn, format!("Prefab '{name}' is empty"));
            return;
        }
        self.scene.selected = Some(created[0]);
        self.dirty = true;
        self.log(
            Level::Info,
            format!("Instantiated prefab '{name}' ({} entities)", created.len()),
        );
    }

    pub(crate) fn delete_prefab(&mut self, prefab: usize) {
        if self.scene.delete_prefab(prefab) {
            self.dirty = true;
            self.log(Level::Info, "Prefab deleted");
        }
    }
}

/// Platform file name of the standalone player binary.
pub(crate) fn player_exe_name() -> &'static str {
    if cfg!(windows) {
        "nex-player.exe"
    } else {
        "nex-player"
    }
}

/// Locate a built `nex-player`: next to the editor exe, then
/// `target/release|debug` relative to the working directory.
pub(crate) fn find_player_binary() -> Option<PathBuf> {
    let exe_name = player_exe_name();
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join(exe_name));
    }
    for profile in ["release", "debug"] {
        candidates.push(PathBuf::from("target").join(profile).join(exe_name));
    }
    candidates.into_iter().find(|p| p.exists())
}

/// Filesystem-safe folder name for a scene name ("My Game!" -> "my-game").
pub(crate) fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = true;
    for c in name.chars() {
        if c.is_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            slug.push('-');
            last_dash = true;
        }
    }
    let slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        "nex-game".to_string()
    } else {
        slug
    }
}

/// Copy player binary + project + referenced assets ((source, relative
/// destination) pairs) into `out_dir` and write a README. Returns the
/// package directory. Missing assets are reported in the README, not fatal.
pub(crate) fn build_player_package(
    player_exe: &std::path::Path,
    project_path: &std::path::Path,
    assets: &[(PathBuf, PathBuf)],
    out_dir: &std::path::Path,
) -> Result<PathBuf, String> {
    if !player_exe.exists() {
        return Err(format!("player binary not found: {}", player_exe.display()));
    }
    if !project_path.exists() {
        return Err(format!(
            "project file not found: {}",
            project_path.display()
        ));
    }
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;

    let exe_name = player_exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "nex-player".to_string());
    std::fs::copy(player_exe, out_dir.join(&exe_name))
        .map_err(|e| format!("cannot copy player binary: {e}"))?;
    std::fs::copy(project_path, out_dir.join("game.nexproj"))
        .map_err(|e| format!("cannot copy project file: {e}"))?;

    let mut copied = 0usize;
    let mut missing: Vec<String> = Vec::new();
    for (src, rel) in assets {
        if src.exists() {
            let dest = out_dir.join(rel);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
            std::fs::copy(src, &dest).map_err(|e| format!("cannot copy {}: {e}", src.display()))?;
            copied += 1;
        } else {
            missing.push(rel.display().to_string());
        }
    }

    let missing_note = if missing.is_empty() {
        String::new()
    } else {
        format!(
            "\nWARNING: {} referenced asset(s) were missing at build time and are not in this package:\n{}\n",
            missing.len(),
            missing
                .iter()
                .map(|m| format!("  - {m}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    };
    let readme = format!(
        "Nex Studio standalone game\n\
         ==========================\n\n\
         Run:\n\
         \x20 ./{exe_name} game.nexproj\n\n\
         Controls: WASD/arrows move · Shift sprint · Space jump · mouse look ·\n\
         P pause · R restart · Esc quit.\n\n\
         Contents: player binary, game.nexproj and {copied} copied asset file(s).\n\
         {missing_note}"
    );
    std::fs::write(out_dir.join("README.txt"), readme)
        .map_err(|e| format!("cannot write README: {e}"))?;
    Ok(out_dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gameplay_markers_make_a_scene_playable() {
        let mut app = App::new();
        app.scene = Scene::demo();
        app.pivot_cursor = Vec3::new(3.0, 0.0, 1.0);
        app.add_player_start();
        assert_eq!(
            app.scene.selected_entity().unwrap().gameplay,
            GameplayRole::PlayerStart
        );
        assert!(!app.scene.selected_entity().unwrap().collides);
        app.add_pickup();
        let level = nex_engine::GameLevel::from_scene(&app.scene);
        assert_eq!(level.spawn_feet, Vec3::new(3.0, 0.0, 1.0));
        assert_eq!(level.collectibles.len(), 1);
        // The spawn marker is hidden in the played copy.
        let start = level
            .scene
            .entities
            .iter()
            .find(|e| e.gameplay == GameplayRole::PlayerStart)
            .unwrap();
        assert!(!start.visible);
    }

    #[test]
    fn player_package_copies_binary_project_and_assets() {
        assert_eq!(slugify("My Cool Game!"), "my-cool-game");
        assert_eq!(slugify("  "), "nex-game");

        let root =
            std::env::temp_dir().join(format!("nex-player-package-test-{}", std::process::id()));
        let src_dir = root.join("src");
        std::fs::create_dir_all(src_dir.join("assets")).unwrap();
        let exe = src_dir.join("nex-player.exe");
        std::fs::write(&exe, b"fake-player").unwrap();
        let project = src_dir.join("project.nexproj");
        std::fs::write(&project, b"{}").unwrap();
        let asset_src = src_dir.join("assets").join("crate.glb");
        std::fs::write(&asset_src, b"glb").unwrap();
        let missing_src = src_dir.join("assets").join("gone.glb");

        let assets = vec![
            (asset_src, PathBuf::from("assets/crate.glb")),
            (missing_src, PathBuf::from("assets/gone.glb")),
        ];
        let out = build_player_package(&exe, &project, &assets, &root.join("dist/game")).unwrap();

        assert_eq!(
            std::fs::read(out.join("nex-player.exe")).unwrap(),
            b"fake-player"
        );
        assert!(out.join("game.nexproj").exists());
        assert!(out.join("assets/crate.glb").exists());
        let readme = std::fs::read_to_string(out.join("README.txt")).unwrap();
        assert!(readme.contains("nex-player.exe game.nexproj"));
        assert!(
            readme.contains("assets/gone.glb"),
            "missing asset reported: {readme}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prefab_create_and_instantiate_at_cursor() {
        let mut app = App::new();
        app.scene = Scene::demo();
        let parent = app.scene.add(Entity::new(
            "Rig",
            Primitive::Cube,
            Vec3::new(1.0, 0.0, 0.0),
        ));
        let child = app.scene.add(Entity::new(
            "Lamp",
            Primitive::Sphere,
            Vec3::new(0.0, 2.0, 0.0),
        ));
        app.scene.entities[child].parent = Some(parent);
        app.scene.selected = Some(parent);
        app.create_prefab_from_selection();
        assert_eq!(app.scene.prefabs.len(), 1);
        assert_eq!(app.scene.prefabs[0].entities.len(), 2);
        assert!(app.dirty);

        app.pivot_cursor = Vec3::new(7.0, 0.0, 3.0);
        let before = app.scene.entities.len();
        app.instantiate_prefab(0);
        assert_eq!(app.scene.entities.len(), before + 2);
        let root = app.scene.selected.unwrap();
        assert_eq!(
            app.scene.entities[root].transform.position,
            Vec3::new(7.0, 0.0, 3.0)
        );
        assert_eq!(app.scene.entities[root + 1].parent, Some(root));
    }

    #[test]
    fn vehicle_and_garage_prefabs_stamp_templates() {
        let mut app = App::new();
        app.scene = Scene::demo();
        app.pivot_cursor = Vec3::new(4.0, 0.0, 2.0);
        let before = app.scene.entities.len();
        app.add_vehicle_prefab();
        assert_eq!(app.scene.entities.len(), before + 8);
        let root = app.scene.selected.unwrap();
        assert_eq!(app.scene.entities[root].name, "Vehicle");
        assert_eq!(
            app.scene.entities[root].transform.position,
            Vec3::new(4.0, 0.0, 2.0)
        );
        assert_eq!(app.scene.prefabs.last().unwrap().entities.len(), 8);

        let before = app.scene.entities.len();
        app.add_garage_prefab();
        assert_eq!(app.scene.entities.len(), before + 2);
        let pad = app.scene.selected.unwrap();
        let trigger = &app.scene.entities[pad + 1];
        assert_eq!(trigger.gameplay, GameplayRole::Trigger);
        assert_eq!(trigger.parent, Some(pad));
    }

    #[test]
    fn paint_bakes_into_edit_mesh_for_rendering() {
        let mut app = App::new();
        app.scene = Scene::demo();
        app.scene.selected = Some(1);
        app.paint_radius = 10.0;
        app.paint_strength = 1.0;
        app.paint_color = [1.0, 0.0, 0.0, 1.0];
        app.apply_paint();
        let em = app
            .scene
            .edit_meshes
            .get(&1)
            .expect("paint bakes edit mesh");
        let v = em.vertices[0];
        assert!(v.color[0] > 0.9 && v.color[1] < 0.1, "painted red: {v:?}");
        assert!(app.paint_meshes.contains_key(&1));
        let layers = app.paint_meshes[&1].layers.len();
        assert_eq!(app.paint_meshes.get_mut(&1).unwrap().add_layer(), layers);
    }

    #[test]
    fn imported_mesh_marks_dirty_and_captures_undo() {
        let mut app = App::new();
        app.dirty = false;
        app.undo.clear();
        app.pending_snapshot = None;

        let before = app.scene.entities.len();
        let data = nex_engine::mesh::cube(0.5, [1.0; 3]);
        app.apply_imported_mesh(PathBuf::from("cube.glb"), data, 0.0);

        assert!(app.dirty, "an import is a scene change");
        assert!(app.pending_snapshot.is_some(), "pre-import state captured");
        assert_eq!(app.scene.entities.len(), before + 1);

        // The render loop commits the pending snapshot on the next frame.
        app.commit_pending_snapshot();
        assert_eq!(app.undo.len(), 1);
        assert!(app.pending_snapshot.is_none());
    }
}

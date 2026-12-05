//! Nex Studio editor — Phase 1.
//!
//! Layout: menu bar, hierarchy (left), inspector (right), asset browser and
//! console (bottom), 3D viewport (center) with a transform gizmo.

mod blueprint_panel;
mod gizmo;
mod material_graph;
mod material_presets;
mod palette;
mod profiler;
mod rig_panel;
mod style;
mod timeline;
mod toasts;
mod uv_editor;
mod world_panels;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use egui::{Color32, Context, FontId, Pos2, Rect, RichText, Sense, Stroke};
use egui_wgpu::Renderer as EguiRenderer;
use egui_winit::State as EguiState;
use nex_engine::math::Vec3;
use nex_engine::{Camera, Entity, MeshSource, Primitive, Renderer, Scene, ViewportRect, World};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

const PROJECT_FILE: &str = "project.nexproj";
const SCRIPT_FILE: &str = "scripts/src/main.nex";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Info,
    Warn,
    Error,
}

struct ConsoleLine {
    level: Level,
    text: String,
}

struct App {
    window: Option<Arc<Window>>,
    egui_ctx: Context,
    egui_state: Option<EguiState>,
    egui_renderer: Option<EguiRenderer>,
    renderer: Option<Renderer>,

    scene: Scene,
    camera: Camera,
    gizmo_mode: gizmo::GizmoMode,
    drag: Option<gizmo::DragState>,

    show_hierarchy: bool,
    show_inspector: bool,
    show_assets: bool,
    show_console: bool,
    show_ai: bool,
    show_world: bool,
    wireframe: bool,
    show_materials: bool,
    show_uv: bool,
    show_timeline: bool,
    show_statemachine: bool,
    show_blueprint: bool,
    blueprint: nex_engine::Blueprint,
    sm: nex_engine::StateMachine,
    show_profiler: bool,
    profiler: profiler::ProfilerHistory,
    particles: nex_engine::ParticleSystem,
    physics: nex_engine::PhysicsWorld,
    show_particles: bool,
    show_physics: bool,
    skinned_demo: Option<(nex_engine::SkinnedMesh, nex_engine::Skeleton)>,
    show_skinned: bool,
    palette: palette::Palette,
    toasts: toasts::Toasts,
    anim_clip: nex_engine::AnimationClip,
    anim_clipboard: Option<nex_engine::Transform>,
    anim_state: nex_engine::AnimationState,
    material_graph: material_graph::MaterialGraph,

    console: Vec<ConsoleLine>,
    project_path: PathBuf,
    dirty: bool,

    watcher: nex_scripting::ScriptWatcher,
    nex_version: Option<String>,
    script_poll: f32,

    fps_samples: VecDeque<f32>,
    last_frame: Instant,

    undo: Vec<Scene>,
    redo: Vec<Scene>,
    pending_snapshot: Option<Scene>,
    hierarchy_filter: String,
    ai_context: String,
    smoke_frames: Option<u32>,
    smoke_asset: Option<PathBuf>,
    smoke_instances: Option<u32>,
    screenshot_path: Option<PathBuf>,
    snap_size: f32,
    debug_view: u32,
    console_filter: u32,
    grid_step: i32,
    tex_wrap: bool,
    frames: u32,
    playing: bool,
}

impl App {
    fn new() -> Self {
        let mut app = Self {
            window: None,
            egui_ctx: Context::default(),
            egui_state: None,
            egui_renderer: None,
            renderer: None,
            scene: Scene::demo(),
            camera: Camera::default(),
            gizmo_mode: gizmo::GizmoMode::Translate,
            drag: None,
            show_hierarchy: true,
            show_inspector: true,
            show_assets: true,
            show_console: true,
            show_ai: false,
            show_world: true,
            wireframe: false,
            show_materials: false,
            show_uv: false,
            show_timeline: false,
            show_statemachine: false,
            show_blueprint: false,
            blueprint: nex_engine::Blueprint::new(),
            sm: nex_engine::StateMachine::new(),
            show_profiler: false,
            profiler: profiler::ProfilerHistory::default(),
            particles: nex_engine::ParticleSystem::new(nex_engine::Emitter::default()),
            physics: nex_engine::PhysicsWorld::new(),
            show_particles: false,
            show_physics: false,
            skinned_demo: None,
            show_skinned: false,
            palette: palette::Palette::default(),
            toasts: toasts::Toasts::default(),
            anim_clip: nex_engine::AnimationClip::new("New Clip"),
            anim_clipboard: None,
            anim_state: nex_engine::AnimationState::default(),
            material_graph: material_graph::MaterialGraph::default(),
            console: Vec::new(),
            project_path: PathBuf::from(PROJECT_FILE),
            dirty: false,
            watcher: nex_scripting::ScriptWatcher::new(SCRIPT_FILE),
            nex_version: None,
            script_poll: 0.0,
            fps_samples: VecDeque::with_capacity(90),
            last_frame: Instant::now(),
            undo: Vec::new(),
            redo: Vec::new(),
            pending_snapshot: None,
            hierarchy_filter: String::new(),
            ai_context: String::new(),
            smoke_frames: arg_value("--smoke").and_then(|v| v.parse().ok()),
            smoke_asset: arg_value("--asset").map(PathBuf::from),
            smoke_instances: arg_value("--instances").and_then(|v| v.parse().ok()),
            screenshot_path: arg_value("--screenshot").map(PathBuf::from),
            snap_size: 0.25,
            debug_view: 0,
            console_filter: 0,
            grid_step: 20,
            tex_wrap: true,
            frames: 0,
            playing: false,
        };
        style::apply(&app.egui_ctx);
        app.log(Level::Info, "Nex Studio 0.1.0 — Phase 1 (editor shell)");
        app.nex_version = nex_scripting::nex_version();
        match &app.nex_version {
            Some(v) => app.log(Level::Info, format!("NEX toolchain: {v}")),
            None => app.log(
                Level::Warn,
                "NEX toolchain not found — scripting and linting disabled",
            ),
        }
        app.log(
            Level::Info,
            "RMB orbit · MMB pan · wheel zoom · W/E/R gizmo · Del delete · F focus · Ctrl+S save",
        );
        app
    }

    fn log(&mut self, level: Level, text: impl Into<String>) {
        let text = text.into();
        eprintln!("[nex-studio] {text}");
        self.console.push(ConsoleLine {
            level,
            text: text.clone(),
        });
        if self.console.len() > 500 {
            self.console.drain(0..100);
        }
        // Mirror important messages as toasts.
        match level {
            Level::Error => self.toasts.error(text),
            Level::Warn => self.toasts.warn(text),
            Level::Info => {}
        }
    }

    fn undo(&mut self) {
        if let Some(prev) = self.undo.pop() {
            let current = std::mem::replace(&mut self.scene, prev);
            self.redo.push(current);
            self.invalidate_edit_meshes();
            self.dirty = true;
            self.log(Level::Info, "Undo");
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            let current = std::mem::replace(&mut self.scene, next);
            self.undo.push(current);
            self.invalidate_edit_meshes();
            self.dirty = true;
            self.log(Level::Info, "Redo");
        }
    }

    /// Drop cached GPU meshes for edited entities so the next draw re-uploads.
    fn invalidate_edit_meshes(&mut self) {
        if let Some(r) = self.renderer.as_mut() {
            for i in 0..self.scene.entities.len() {
                r.invalidate_asset(u32::MAX - i as u32);
            }
        }
    }

    fn save_as(&mut self) {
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

    fn save_project(&mut self) {
        let json = self.scene.save_json();
        match std::fs::write(&self.project_path, json) {
            Ok(()) => {
                self.dirty = false;
                self.log(
                    Level::Info,
                    format!("Saved {}", self.project_path.display()),
                );
            }
            Err(e) => self.log(Level::Error, format!("Save failed: {e}")),
        }
    }

    fn open_project(&mut self) {
        match std::fs::read_to_string(&self.project_path) {
            Ok(json) => match Scene::load_json(&json) {
                Ok(scene) => {
                    self.scene = scene;
                    self.dirty = false;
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

    fn new_project_template(&mut self, kind: &str) {
        self.scene = Scene {
            name: format!("Untitled ({kind})"),
            entities: Vec::new(),
            assets: Vec::new(),
            world: World::default(),
            selected: None,
            edit_meshes: std::collections::HashMap::new(),
            animations: Vec::new(),
        };
        match kind {
            "Basic" => {
                self.scene.add(nex_engine::Entity::new("Cube", Primitive::Cube, Vec3::new(0.0, 0.5, 0.0)));
                self.scene.add(nex_engine::Entity::new("Plane", Primitive::Plane, Vec3::new(0.0, -0.5, 0.0)));
                self.scene.selected = Some(0);
            }
            "Terrain" => {
                self.scene.add(nex_engine::Entity::new("Terrain", Primitive::Terrain, Vec3::ZERO));
                self.scene.selected = Some(0);
            }
            _ => {}
        }
        self.dirty = true;
        self.undo.clear();
        self.redo.clear();
        self.anim_clip = nex_engine::AnimationClip::new("New Clip");
        self.anim_state = nex_engine::AnimationState::default();
        self.log(Level::Info, format!("New {kind} project"));
    }

    fn new_project(&mut self) {
        self.scene = Scene {
            name: "Untitled".to_string(),
            entities: Vec::new(),
            assets: Vec::new(),
            world: World::default(),
            selected: None,
            edit_meshes: std::collections::HashMap::new(),
            animations: Vec::new(),
        };
        self.scene
            .add(nex_engine::Entity::new("Cube", Primitive::Cube, Vec3::ZERO));
        self.scene.selected = Some(0);
        self.dirty = true;
        self.undo.clear();
        self.redo.clear();
        self.anim_clip = nex_engine::AnimationClip::new("New Clip");
        self.anim_state = nex_engine::AnimationState::default();
        self.log(Level::Info, "New project");
    }

    fn create_sample_script(&mut self) {
        let path = PathBuf::from(SCRIPT_FILE);
        if let Some(dir) = path.parent() {
            if let Err(e) = std::fs::create_dir_all(dir) {
                self.log(Level::Error, format!("Cannot create scripts/: {e}"));
                return;
            }
        }
        let sample = "// Nex Studio gameplay script (hot-reloaded)\n\
fn on_start() {\n    print(\"Nex Studio: script loaded\");\n}\n\
fn on_update(dt: f64) {\n    // Called every frame once scripting lands in Phase 4.\n}\n";
        match std::fs::write(&path, sample) {
            Ok(()) => {
                self.watcher.set_path(&path);
                self.log(Level::Info, format!("Created {}", path.display()));
                self.poll_script(true);
            }
            Err(e) => self.log(Level::Error, format!("Cannot write script: {e}")),
        }
    }

    fn import_gltf(&mut self, path: PathBuf) {
        let display = path.display().to_string();
        match nex_engine::gltf_import::load(&path) {
            Ok(data) => {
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
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.preload_asset(asset, &data);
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
                self.log(
                    Level::Info,
                    format!(
                        "Imported {name}: {} vertices, {} triangles ({} × {} × {})",
                        data.vertex_count(),
                        data.index_count() / 3,
                        size[0],
                        size[1],
                        size[2]
                    ),
                );
            }
            Err(e) => self.log(Level::Error, format!("Import failed for {display}: {e}")),
        }
    }

    fn poll_script(&mut self, force: bool) {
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

    fn focus_selected(&mut self) {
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
    fn frame_all(&mut self) {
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

    fn load_map_texture(&mut self, kind: &str) {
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

    fn load_normal_texture(&mut self) {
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

    fn load_texture(&mut self) {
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

    fn export_gltf(&mut self) {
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

    fn execute_command(&mut self, id: &str) {
        match id {
            "new" => self.new_project(),
            "open" => self.open_project(),
            "save" => self.save_project(),
            "export_gltf" => self.export_gltf(),
            "load_texture" => self.load_texture(),
            "load_normal_texture" => self.load_normal_texture(),
            "import_nex" => self.import_nex_scene(),
            "play" => self.toggle_play(),
            "undo" => self.undo(),
            "redo" => self.redo(),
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
            "panel_particles" => self.show_particles = !self.show_particles,
            "panel_physics" => self.show_physics = !self.show_physics,
            "panel_timeline" => self.show_timeline = !self.show_timeline,
            "panel_materials" => self.show_materials = !self.show_materials,
            "panel_uv" => self.show_uv = !self.show_uv,
            "add_cube" => {
                self.scene.add(nex_engine::Entity::new(
                    "Cube",
                    nex_engine::scene::Primitive::Cube,
                    Vec3::ZERO,
                ));
            }
            "add_sphere" => {
                self.scene.add(nex_engine::Entity::new(
                    "Sphere",
                    nex_engine::scene::Primitive::Sphere,
                    Vec3::ZERO,
                ));
            }
            "add_plane" => {
                self.scene.add(nex_engine::Entity::new(
                    "Plane",
                    nex_engine::scene::Primitive::Plane,
                    Vec3::ZERO,
                ));
            }
            "add_skinned" => {
                self.skinned_demo = Some(nex_engine::SkinnedMesh::demo_cube());
                self.show_skinned = true;
            }
            _ => {}
        }
    }

    fn import_nex_scene(&mut self) {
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

    fn toggle_play(&mut self) {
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

    fn pick_entity(&mut self, viewport: ViewportRect, screen: Rect, pointer: Pos2) {
        let aspect = viewport.aspect();
        let mut best: Option<(usize, f32)> = None;
        for (i, entity) in self.scene.entities.iter().enumerate() {
            if !entity.visible {
                continue;
            }
            let Some(p) = self.camera.project(entity.transform.position, aspect) else {
                continue;
            };
            let pos = Pos2::new(
                screen.min.x + p.x * screen.width(),
                screen.min.y + p.y * screen.height(),
            );
            let dist = (pos - pointer).length();
            if dist <= 28.0 && best.map(|(_, d)| p.depth < d).unwrap_or(true) {
                best = Some((i, p.depth));
            }
        }
        if let Some((i, _)) = best {
            self.scene.selected = Some(i);
        }
    }

    fn ui_menu(&mut self, ctx: &Context, ui: &mut egui::Ui) {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("New Project").clicked() {
                    self.new_project();
                    ui.close_menu();
                }
                if ui.button("Open project.nexproj").clicked() {
                    self.open_project();
                    ui.close_menu();
                }
                if ui.button("Save  (Ctrl+S)").clicked() {
                    self.save_project();
                    ui.close_menu();
                }
                ui.separator();
                let play_label = if self.playing {
                    "■ Stop  (Ctrl+P)"
                } else {
                    "▶ Play  (Ctrl+P)"
                };
                if ui.button(play_label).clicked() {
                    self.toggle_play();
                    ui.close_menu();
                }
                if ui.button("Import NEX scene").clicked() {
                    self.import_nex_scene();
                    ui.close_menu();
                }
                if ui.button("Export glTF...").clicked() {
                    self.export_gltf();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Exit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.button("Undo  (Ctrl+Z)").clicked() {
                    self.undo();
                    ui.close_menu();
                }
                if ui.button("Redo  (Ctrl+Y)").clicked() {
                    self.redo();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Duplicate selected").clicked() {
                    if let Some(i) = self.scene.duplicate_selected() {
                        self.scene.selected = Some(i);
                    }
                    ui.close_menu();
                }
                if ui.button("Delete selected").clicked() {
                    self.scene.remove_selected();
                    self.invalidate_edit_meshes();
                    ui.close_menu();
                }
            });
            ui.menu_button("View", |ui| {
                ui.checkbox(&mut self.show_hierarchy, "Hierarchy");
                ui.checkbox(&mut self.show_inspector, "Inspector");
                ui.checkbox(&mut self.show_assets, "Asset browser");
                ui.checkbox(&mut self.show_console, "Console");
                ui.checkbox(&mut self.show_world, "World / lighting");
                ui.checkbox(&mut self.show_ai, "AI diagnostics");
                ui.checkbox(&mut self.wireframe, "Wireframe (Z)");
                ui.checkbox(&mut self.show_materials, "Material graph");
                ui.checkbox(&mut self.show_uv, "UV editor");
                ui.checkbox(&mut self.show_timeline, "Timeline");
                ui.checkbox(&mut self.show_profiler, "Profiler");
                ui.checkbox(&mut self.show_particles, "Particles");
                ui.checkbox(&mut self.show_physics, "Physics");
                if ui.button("Add skinned demo").clicked() {
                    self.skinned_demo = Some(nex_engine::SkinnedMesh::demo_cube());
                    self.show_skinned = true;
                }
            });
            ui.menu_button("Gizmo", |ui| {
                for mode in [
                    gizmo::GizmoMode::Translate,
                    gizmo::GizmoMode::Rotate,
                    gizmo::GizmoMode::Scale,
                ] {
                    if ui
                        .selectable_label(self.gizmo_mode == mode, mode.label())
                        .clicked()
                    {
                        self.gizmo_mode = mode;
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button("AI", |ui| {
                if ui.button("Ask Nex AI").clicked() {
                    self.show_ai = true;
                    self.log(
                        Level::Warn,
                        "AI: model provider lands in Phase 4 — diagnostics context is ready",
                    );
                    ui.close_menu();
                }
                if ui.button("Fix Errors").clicked() {
                    self.show_ai = true;
                    self.poll_script(true);
                    self.log(
                        Level::Warn,
                        "AI: collected lint diagnostics; automatic patch application lands in Phase 4",
                    );
                    ui.close_menu();
                }
                if ui.button("Optimize Scene").clicked() {
                    self.log(
                        Level::Warn,
                        "AI: scene optimizer lands in Phase 4",
                    );
                    ui.close_menu();
                }
            });
            ui.separator();
            ui.label(
                RichText::new(format!("{} entities", self.scene.entities.len()))
                    .color(Color32::from_gray(150)),
            );
            if self.dirty {
                ui.label(RichText::new("● unsaved").color(Color32::from_rgb(220, 170, 70)));
            }
        });
    }

    fn ui_hierarchy(&mut self, ctx: &Context) {
        egui::SidePanel::left("hierarchy")
            .default_width(220.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                style::section(ui, "Hierarchy");
                ui.horizontal(|ui| {
                    ui.label("Filter");
                    ui.text_edit_singleline(&mut self.hierarchy_filter);
                });
                ui.separator();

                let resp = egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 90.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| -> Option<(usize, usize)> {
                        let filter = self.hierarchy_filter.to_lowercase();
                        let mut reparent: Option<(usize, usize)> = None;
                        for (i, entity) in self.scene.entities.iter().enumerate() {
                            if !filter.is_empty() && !entity.name.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let selected = self.scene.selected == Some(i);
                            let label = format!(
                                "{}  {}",
                                if entity.visible { "◉" } else { "○" },
                                entity.name
                            );
                            let rect = ui.available_rect_before_wrap();
                            let response = ui.allocate_response(
                                egui::vec2(ui.available_width(), 22.0),
                                egui::Sense::click(),
                            );
                            if selected {
                                ui.painter().rect_filled(rect, 3.0, style::SELECTION);
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(rect.min, egui::vec2(3.0, 22.0)),
                                    egui::Rounding::same(1.5),
                                    style::ACCENT,
                                );
                            } else if response.hovered() {
                                ui.painter().rect_filled(rect, 3.0, style::PANEL_ALT);
                            }
                            ui.painter().text(
                                rect.min + egui::vec2(10.0, 4.0),
                                egui::Align2::LEFT_TOP,
                                label,
                                egui::FontId::proportional(13.0),
                                if selected { egui::Color32::WHITE } else { style::TEXT },
                            );
                            if response.clicked() {
                                self.scene.selected = Some(i);
                            }
                            if response.secondary_clicked() {
                                // Reparent this entity under the currently selected one.
                                if let Some(sel) = self.scene.selected {
                                    if sel != i {
                                        reparent = Some((i, sel));
                                    }
                                }
                            }
                            if response.double_clicked() {
                                self.camera.focus(entity.transform.position, 1.0);
                            }
                        }
                        reparent
                    });

                if let Some((i, sel)) = resp.inner {
                    self.scene.entities[i].parent = Some(sel);
                    self.log(Level::Info, format!("Reparented entity {i} under {sel}"));
                }

                ui.separator();
                ui.horizontal(|ui| {
                    for primitive in Primitive::ALL {
                        if ui
                            .small_button(format!("+ {}", primitive.label()))
                            .clicked()
                        {
                            let idx = self.scene.add(nex_engine::Entity::new(
                                primitive.label(),
                                primitive,
                                Vec3::new(0.0, 0.5, 0.0),
                            ));
                            self.scene.selected = Some(idx);
                        }
                    }
                });
            });
    }

    fn ui_inspector(&mut self, ctx: &Context) {
        #[derive(Clone, Copy, PartialEq)]
        enum Action {
            None,
            Duplicate,
            Delete,
            Focus,
        }

        let mut action = Action::None;
        egui::SidePanel::right("inspector")
            .default_width(270.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                style::section(ui, "Inspector");
                let Some(index) = self.scene.selected else {
                    ui.label("No selection");
                    return;
                };
                let Some(mut entity) = self.scene.entities.get(index).cloned() else {
                    ui.label("No selection");
                    return;
                };

                let mut changed = false;
                let mesh_label = match entity.mesh {
                    MeshSource::Primitive(p) => p.label().to_string(),
                    MeshSource::Asset(i) => self
                        .scene
                        .assets
                        .get(i as usize)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|| format!("asset {i}")),
                };

                ui.horizontal(|ui| {
                    ui.label("Name");
                    changed |= ui.text_edit_singleline(&mut entity.name).changed();
                });
                ui.horizontal(|ui| {
                    changed |= ui.checkbox(&mut entity.visible, "Visible").changed();
                    if let MeshSource::Primitive(p) = entity.mesh {
                        if ui
                            .button(format!("{} \u{25b8}", p.label()))
                            .on_hover_text("Cycle primitive")
                            .clicked()
                        {
                            entity.mesh = MeshSource::Primitive(p.cycle());
                            changed = true;
                        }
                    } else {
                        ui.label(
                            RichText::new(format!("\u{25c6} {mesh_label}"))
                                .color(Color32::from_rgb(140, 200, 255)),
                        );
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Color");
                    changed |= ui.color_edit_button_rgb(&mut entity.color).changed();
                });
                ui.horizontal(|ui| {
                    ui.label("UV scale");
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.uv_scale[0], 0.1..=10.0).text("u"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.uv_scale[1], 0.1..=10.0).text("v"))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("UV offset");
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.uv_offset[0], -4.0..=4.0).text("u"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.uv_offset[1], -4.0..=4.0).text("v"))
                        .changed();
                });
                // Parent hierarchy.
                ui.horizontal(|ui| {
                    ui.label("Parent");
                    let mut parent = entity.parent.map(|p| p as i32).unwrap_or(-1);
                    let before = parent;
                    egui::ComboBox::from_id_salt("parent")
                        .selected_text(if parent < 0 {
                            "None".to_string()
                        } else {
                            self.scene
                                .entities
                                .get(parent as usize)
                                .map(|e| e.name.clone())
                                .unwrap_or_else(|| "?".to_string())
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut parent, -1, "None");
                            for (j, other) in self.scene.entities.iter().enumerate() {
                                if j == index {
                                    continue;
                                }
                                ui.selectable_value(&mut parent, j as i32, &other.name);
                            }
                        });
                    if parent != before {
                        entity.parent = if parent < 0 { None } else { Some(parent as usize) };
                        changed = true;
                    }
                });
                changed |= ui
                    .add(
                        egui::Slider::new(&mut entity.metallic, 0.0..=1.0)
                            .text("Metallic")
                            .fixed_decimals(2),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut entity.roughness, 0.02..=1.0)
                            .text("Roughness")
                            .fixed_decimals(2),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut entity.normal_scale, 0.0..=4.0)
                            .text("Normal scale")
                            .fixed_decimals(2),
                    )
                    .changed();
                changed |= ui
                    .add(
                        egui::Slider::new(&mut entity.ao, 0.0..=1.0)
                            .text("AO")
                            .fixed_decimals(2),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("Emission");
                    changed |= ui.color_edit_button_rgb(&mut entity.emission).changed();
                });

                ui.separator();
                style::section(ui, "Transform");

                egui::Grid::new("transform_grid")
                    .num_columns(4)
                    .spacing([6.0, 4.0])
                    .show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new("X").color(gizmo::AXIS_COLORS[0]));
                        ui.label(RichText::new("Y").color(gizmo::AXIS_COLORS[1]));
                        ui.label(RichText::new("Z").color(gizmo::AXIS_COLORS[2]));
                        ui.end_row();

                        ui.label("Position");
                        changed |= drag_f32(ui, &mut entity.transform.position.x);
                        changed |= drag_f32(ui, &mut entity.transform.position.y);
                        changed |= drag_f32(ui, &mut entity.transform.position.z);
                        ui.end_row();

                        ui.label("Rotation");
                        changed |= drag_f32(ui, &mut entity.transform.rotation.x);
                        changed |= drag_f32(ui, &mut entity.transform.rotation.y);
                        changed |= drag_f32(ui, &mut entity.transform.rotation.z);
                        ui.end_row();

                        ui.label("Scale");
                        changed |= drag_f32(ui, &mut entity.transform.scale.x);
                        changed |= drag_f32(ui, &mut entity.transform.scale.y);
                        changed |= drag_f32(ui, &mut entity.transform.scale.z);
                        ui.end_row();
                    });

                ui.horizontal(|ui| {
                    if ui.button("Reset transform").clicked() {
                        entity.transform = Default::default();
                        changed = true;
                    }
                    if ui.button("Focus").clicked() {
                        action = Action::Focus;
                    }
                });

                let prim = entity.primitive();
                if changed {
                    if let Some(slot) = self.scene.entities.get_mut(index) {
                        *slot = entity;
                    }
                }

                ui.separator();
                style::section(ui, "Components");
                ui.label(format!("Mesh: {}", mesh_label));
                ui.label("Material: default PBR");
                let presets = material_presets::builtin();
                let entity_mut = self.scene.entities.get_mut(index);
                material_presets::draw(ui, &presets, entity_mut);
                ui.label("Script: scripts/main.nex");

                // --- Rig (skeleton) ----------------------------------------------
                ui.separator();
                style::section(ui, "Rig");
                let entity_mut = self.scene.entities.get_mut(index);
                let _ = rig_panel::draw(ui, entity_mut);

                // --- Mesh editing (primitives only) -----------------------------
                if let Some(_prim) = prim {
                    ui.separator();
                    style::section(ui, "Mesh Edit");
                    let has_edit = self.scene.edit_meshes.contains_key(&index);
                    ui.horizontal(|ui| {
                        if ui
                            .button(if has_edit { "Reset mesh" } else { "Edit mesh" })
                            .clicked()
                        {
                            if has_edit {
                                self.scene.edit_meshes.remove(&index);
                                self.renderer
                                    .as_mut()
                                    .map(|r| r.invalidate_asset(u32::MAX - index as u32));
                            } else {
                                let data = match _prim {
                                    nex_engine::scene::Primitive::Sphere => {
                                        nex_engine::mesh::sphere(0.5, 48, 32, [1.0; 3])
                                    }
                                    nex_engine::scene::Primitive::Plane => {
                                        nex_engine::mesh::plane(1.0, [1.0; 3])
                                    }
                                    _ => nex_engine::mesh::cube(0.5, [1.0; 3]),
                                };
                                let em = nex_engine::EditableMesh::from_mesh_data(&data);
                                self.scene.edit_meshes.insert(index, em);
                            }
                        }
                    });
                    if has_edit {
                        ui.horizontal(|ui| {
                            if ui.button("Extrude").clicked() {
                                if let Some(em) = self.scene.edit_meshes.get_mut(&index) {
                                    em.extrude_face(0, 0.3);
                                    self.renderer
                                        .as_mut()
                                        .map(|r| r.invalidate_asset(u32::MAX - index as u32));
                                }
                            }
                            if ui.button("Inset").clicked() {
                                if let Some(em) = self.scene.edit_meshes.get_mut(&index) {
                                    em.inset_face(0, 0.25);
                                    self.renderer
                                        .as_mut()
                                        .map(|r| r.invalidate_asset(u32::MAX - index as u32));
                                }
                            }
                            if ui.button("Bevel").clicked() {
                                if let Some(em) = self.scene.edit_meshes.get_mut(&index) {
                                    em.bevel_face(0, 0.04);
                                    self.renderer
                                        .as_mut()
                                        .map(|r| r.invalidate_asset(u32::MAX - index as u32));
                                }
                            }
                        });
                        if let Some(em) = self.scene.edit_meshes.get(&index) {
                            ui.label(
                                RichText::new(format!(
                                    "{} verts · {} faces",
                                    em.vertices.len(),
                                    em.faces.len()
                                ))
                                .size(11.0)
                                .color(Color32::from_gray(150)),
                            );
                        }
                    }
                    let _ = _prim;
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Duplicate").clicked() {
                        action = Action::Duplicate;
                    }
                    if ui.button("Delete").clicked() {
                        action = Action::Delete;
                    }
                });
            });

        match action {
            Action::None => {}
            Action::Focus => self.focus_selected(),
            Action::Duplicate => {
                if let Some(i) = self.scene.duplicate_selected() {
                    self.scene.selected = Some(i);
                }
            }
            Action::Delete => {
                self.scene.remove_selected();
                self.invalidate_edit_meshes();
            }
        }
    }

    fn ui_world(&mut self, ctx: &Context) {
        if !self.show_world {
            return;
        }
        let mut world = self.scene.world.clone();
        let mut changed = false;
        egui::SidePanel::right("world")
            .default_width(240.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
                style::section(ui, "World");
                ui.separator();
                ui.checkbox(&mut world.point_enabled, "Point light");
                if world.point_enabled {
                    changed |= ui
                        .add(egui::Slider::new(&mut world.point_power, 0.0..=10.0).text("Power"))
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        changed |= ui.color_edit_button_rgb(&mut world.point_color).changed();
                    });
                }
                ui.separator();
                ui.checkbox(&mut world.spot_enabled, "Spot light");
                if world.spot_enabled {
                    changed |= ui.add(egui::Slider::new(&mut world.spot_power, 0.0..=20.0).text("Power")).changed();
                    changed |= ui.add(egui::Slider::new(&mut world.spot_yaw, 0.0..=360.0).text("Yaw°")).changed();
                    changed |= ui.add(egui::Slider::new(&mut world.spot_pitch, -90.0..=90.0).text("Pitch°")).changed();
                    ui.horizontal(|ui| { ui.label("Color"); changed |= ui.color_edit_button_rgb(&mut world.spot_color).changed(); });
                }
                ui.separator();
                ui.label(RichText::new("Fog").strong());
                changed |= ui.add(egui::Slider::new(&mut world.fog_density, 0.0..=0.1).text("Density")).changed();
                ui.horizontal(|ui| { ui.label("Color"); changed |= ui.color_edit_button_rgb(&mut world.fog_color).changed(); });
                ui.separator();
                ui.label(RichText::new("Sun").strong());
                changed |= ui
                    .add(egui::Slider::new(&mut world.sun_yaw, 0.0..=360.0).text("Yaw°"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut world.sun_pitch, -5.0..=90.0).text("Pitch°"))
                    .changed();
                changed |= ui
                    .add(egui::Slider::new(&mut world.sun_intensity, 0.0..=5.0).text("Power"))
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    changed |= ui.color_edit_button_rgb(&mut world.sun_color).changed();
                });

                ui.separator();
                ui.label(RichText::new("Ambient").strong());
                ui.horizontal(|ui| {
                    ui.label("Sky");
                    changed |= ui.color_edit_button_rgb(&mut world.ambient_sky).changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Ground");
                    changed |= ui
                        .color_edit_button_rgb(&mut world.ambient_ground)
                        .changed();
                });

                ui.separator();
                if ui.button("Reset lighting").clicked() {
                    world = World::default();
                    changed = true;
                }

                ui.separator();
                let dir = world.sun_dir();
                ui.label(
                    RichText::new(format!("sun dir  {:.2}  {:.2}  {:.2}", dir.x, dir.y, dir.z))
                        .monospace()
                        .size(11.0)
                        .color(Color32::from_gray(150)),
                );
                ui.label(
                    RichText::new("Physically based shading: GGX specular, hemispheric ambient.")
                        .size(11.0)
                        .color(Color32::from_gray(140)),
                );
            });
        if changed {
            self.scene.world = world;
        }
    }

    fn ui_bottom(&mut self, ctx: &Context) {
        if self.show_assets {
            egui::TopBottomPanel::bottom("assets")
            .default_height(180.0)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        style::section(ui, "Asset Browser");
                        ui.separator();
                        if ui.button("Import glTF…").clicked() {
                            if let Some(path) = rfd::FileDialog::new()
                                .add_filter("glTF / GLB", &["gltf", "glb"])
                                .set_title("Import mesh")
                                .pick_file()
                            {
                                self.import_gltf(path);
                            }
                        }
                        if ui.button("Create sample script").clicked() {
                            self.create_sample_script();
                        }
                        if ui.button("Lint script").clicked() {
                            self.poll_script(true);
                        }
                    });
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        for primitive in Primitive::ALL {
                            if ui
                                .button(format!("◆ {}", primitive.label()))
                                .on_hover_text("Add to scene")
                                .clicked()
                            {
                                let idx = self.scene.add(nex_engine::Entity::new(
                                    primitive.label(),
                                    primitive,
                                    Vec3::new(0.0, 0.5, 0.0),
                                ));
                                self.scene.selected = Some(idx);
                            }
                        }
                        let script_exists = std::path::Path::new(SCRIPT_FILE).exists();
                        let script_label = if script_exists {
                            "▶ main.nex"
                        } else {
                            "▶ main.nex (missing)"
                        };
                        ui.label(RichText::new(script_label).color(if script_exists {
                            Color32::from_rgb(140, 200, 255)
                        } else {
                            Color32::from_gray(120)
                        }));
                        ui.label(
                            RichText::new(format!("· project: {}", self.project_path.display()))
                                .color(Color32::from_gray(140)),
                        );
                    });
                    if !self.scene.assets.is_empty() {
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            let assets = self.scene.assets.clone();
                            for (i, asset) in assets.iter().enumerate() {
                                if ui
                                    .button(format!("▦ {}", asset.name))
                                    .on_hover_text(&asset.path)
                                    .clicked()
                                {
                                    let entity = Entity::from_asset(
                                        asset.name.clone(),
                                        i as u32,
                                        Vec3::new(0.0, 0.5, 0.0),
                                    );
                                    let idx = self.scene.add(entity);
                                    self.scene.selected = Some(idx);
                                    self.log(Level::Info, format!("Placed asset '{}'", asset.name));
                                }
                            }
                        });
                    }
                });
        }

        if self.show_console {
            egui::TopBottomPanel::bottom("console")
                .default_height(150.0)
                .show(ctx, |ui| {
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        style::section(ui, "Console");
                        ui.separator();
                        if ui.small_button("All").clicked() {
                            self.console_filter = 0;
                        }
                        if ui.small_button("Info").clicked() {
                            self.console_filter = 1;
                        }
                        if ui.small_button("Warn").clicked() {
                            self.console_filter = 2;
                        }
                        if ui.small_button("Error").clicked() {
                            self.console_filter = 3;
                        }
                        if ui.button("Clear").clicked() {
                            self.console.clear();
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for line in &self.console {
                                let show = match self.console_filter {
                                    1 => matches!(line.level, Level::Info),
                                    2 => matches!(line.level, Level::Warn),
                                    3 => matches!(line.level, Level::Error),
                                    _ => true,
                                };
                                if !show {
                                    continue;
                                }
                                let color = match line.level {
                                    Level::Info => Color32::from_gray(190),
                                    Level::Warn => Color32::from_rgb(230, 190, 90),
                                    Level::Error => Color32::from_rgb(240, 110, 110),
                                };
                                ui.label(
                                    RichText::new(&line.text)
                                        .monospace()
                                        .size(12.0)
                                        .color(color),
                                );
                            }
                        });
                });
        }
    }

    fn ui_menu_bar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("menubar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New  Ctrl+N").clicked() {
                        self.new_project();
                        ui.close_menu();
                    }
                ui.menu_button("New from template", |ui| {
                        if ui.button("Empty").clicked() {
                            self.new_project_template("Empty");
                            ui.close_menu();
                        }
                        if ui.button("Basic (cube+plane)").clicked() {
                            self.new_project_template("Basic");
                            ui.close_menu();
                        }
                        if ui.button("Terrain").clicked() {
                            self.new_project_template("Terrain");
                            ui.close_menu();
                        }
                    });
                    if ui.button("Open  Ctrl+O").clicked() {
                        self.open_project();
                        ui.close_menu();
                    }
                    if ui.button("Save  Ctrl+S").clicked() {
                        self.save_project();
                        ui.close_menu();
                    }
                    if ui.button("Save As...").clicked() {
                        self.save_as();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Export glTF...").clicked() {
                        self.export_gltf();
                        ui.close_menu();
                    }
                    if ui.button("Load Texture...").clicked() {
                        self.load_texture();
                        ui.close_menu();
                    }
                    if ui.button("Load Normal Map...").clicked() {
                        self.load_normal_texture();
                        ui.close_menu();
                    }
                    if ui.button("Load ORM Map...").clicked() {
                        self.load_map_texture("ORM");
                        ui.close_menu();
                    }
                    if ui.button("Load Emissive Map...").clicked() {
                        self.load_map_texture("emissive");
                        ui.close_menu();
                    }
                    if ui.button("Import NEX Scene").clicked() {
                        self.import_nex_scene();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.button("Undo  Ctrl+Z").clicked() {
                        self.undo();
                        ui.close_menu();
                    }
                    if ui.button("Redo  Ctrl+Y").clicked() {
                        self.redo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Duplicate  Ctrl+D").clicked() {
                        self.scene.duplicate_selected();
                        ui.close_menu();
                    }
                    if ui.button("Delete  Del").clicked() {
                        if self.scene.selected.is_some() {
                            self.scene.remove_selected();
                            self.invalidate_edit_meshes();
                        }
                        ui.close_menu();
                    }
                    if ui.button("Clear scene").clicked() {
                        self.scene.entities.clear();
                        self.scene.edit_meshes.clear();
                        self.scene.selected = None;
                        self.invalidate_edit_meshes();
                        self.dirty = true;
                        ui.close_menu();
                    }
                });
                ui.menu_button("View", |ui| {
                    ui.checkbox(&mut self.show_hierarchy, "Hierarchy");
                    ui.checkbox(&mut self.show_inspector, "Inspector");
                    ui.checkbox(&mut self.show_assets, "Asset Browser");
                    ui.checkbox(&mut self.show_console, "Console");
                    ui.separator();
                    ui.checkbox(&mut self.show_profiler, "Profiler");
                    ui.checkbox(&mut self.show_particles, "Particles");
                    ui.checkbox(&mut self.show_physics, "Physics");
                ui.checkbox(&mut self.show_timeline, "Timeline");
                ui.checkbox(&mut self.show_statemachine, "State Machine");
                ui.checkbox(&mut self.show_blueprint, "Blueprint");
                    ui.checkbox(&mut self.show_materials, "Material Graph");
                    ui.checkbox(&mut self.show_uv, "UV Editor");
                    ui.separator();
                    ui.label("View presets:");
                    if ui.button("Front (F1)").clicked() { self.camera.set_preset("front"); ui.close_menu(); }
                    if ui.button("Back (F2)").clicked() { self.camera.set_preset("back"); ui.close_menu(); }
                    if ui.button("Left (F3)").clicked() { self.camera.set_preset("left"); ui.close_menu(); }
                    if ui.button("Right (F4)").clicked() { self.camera.set_preset("right"); ui.close_menu(); }
                    if ui.button("Top (F5)").clicked() { self.camera.set_preset("top"); ui.close_menu(); }
                    if ui.button("Bottom (F6)").clicked() { self.camera.set_preset("bottom"); ui.close_menu(); }
                    ui.close_menu();
                });
                ui.menu_button("Help", |ui| {
                    if ui.button("Command Palette  Ctrl+K").clicked() {
                        self.palette.toggle();
                        ui.close_menu();
                    }
                    if ui.button("About").clicked() {
                        self.log(Level::Info, "Nex Studio 0.1.0 — Rust + NEX game studio");
                        ui.close_menu();
                    }
                });
            });
        });
    }

    fn ui_toolbar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(4.0);
                if ui.button("New").clicked() {
                    self.new_project();
                }
                if ui.button("Open").clicked() {
                    self.open_project();
                }
                if ui.button("Save").clicked() {
                    self.save_project();
                }
                ui.separator();
                if ui.button("▶ Play").clicked() {
                    self.toggle_play();
                }
                if ui
                    .add(egui::Button::new(if self.wireframe {
                        "Wireframe ✓"
                    } else {
                        "Wireframe"
                    }))
                    .clicked()
                {
                    self.execute_command("wireframe");
                }
                ui.separator();
                if ui.button("Add Cube").clicked() {
                    self.execute_command("add_cube");
                }
                if ui.button("Add Sphere").clicked() {
                    self.execute_command("add_sphere");
                }
                if ui.button("Skinned").clicked() {
                    self.execute_command("add_skinned");
                }
                ui.separator();
                if ui.button("Export glTF").clicked() {
                    self.export_gltf();
                }
                ui.separator();
                ui.label("Snap:");
                ui.add(egui::DragValue::new(&mut self.snap_size).speed(0.05).range(0.01..=10.0).suffix("u"));
                ui.separator();
                ui.label("FOV:");
                ui.add(egui::DragValue::new(&mut self.camera.fov_deg).speed(1.0).range(10.0..=120.0).suffix("°"));
                if ui.small_button("Reset cam").clicked() {
                    self.camera = nex_engine::Camera::default();
                }
                if ui.small_button(if self.camera.ortho { "Ortho ✓" } else { "Ortho" }).clicked() {
                    self.camera.ortho = !self.camera.ortho;
                }
                if ui.small_button(if self.tex_wrap { "Wrap ✓" } else { "Wrap" }).clicked() {
                    self.tex_wrap = !self.tex_wrap;
                    if let Some(r) = self.renderer.as_mut() { r.set_tex_wrap(self.tex_wrap); }
                }
                ui.separator();
                ui.label("Grid:");
                let before = self.grid_step;
                if ui.small_button("+").clicked() { self.grid_step += 1; }
                if ui.small_button("-").clicked() { self.grid_step = (self.grid_step - 1).max(1); }
                ui.label(format!("{}", self.grid_step));
                if self.grid_step != before {
                    if let Some(r) = self.renderer.as_mut() { r.set_grid_step(self.grid_step); }
                }
                ui.separator();
                ui.label("Debug:");
                let dbg = &mut self.debug_view;
                for (v, name) in [(0u32, "Off"), (1, "Albedo"), (2, "Normal"), (3, "Rough"), (4, "Metal"), (5, "Emit")] {
                    if ui.small_button(name).clicked() {
                        *dbg = v;
                        if let Some(r) = self.renderer.as_mut() {
                            r.set_debug_view(v);
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⌘K Commands").clicked() {
                        self.palette.toggle();
                    }
                });
            });
        });
    }

    fn ui_statusbar(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("statusbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let stats = self.renderer.as_ref().map(|r| r.stats).unwrap_or_default();
                let fps = self.fps();
                ui.label(
                    egui::RichText::new(format!(
                        "{fps:.0} fps · {} draws · {} tris · {} verts · {} particles · {} bodies · {} anims",
                        stats.draw_calls,
                        stats.triangles,
                        stats.vertices,
                        self.particles.particles.len(),
                        self.physics.bodies.len(),
                        self.scene.animations.len()
                    ))
                    .monospace()
                    .size(11.0)
                    .color(style::TEXT_DIM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let dirty = if self.dirty { "● unsaved" } else { "saved" };
                    ui.label(egui::RichText::new(dirty).size(11.0).color(if self.dirty {
                        egui::Color32::from_rgb(230, 180, 80)
                    } else {
                        egui::Color32::from_rgb(110, 210, 130)
                    }));
                });
            });
        });
    }

    fn ui_palette(&mut self, ctx: &Context) {
        if !self.palette.open {
            return;
        }
        let commands = palette::builtin_commands();
        let mut activated: Option<&'static str> = None;
        egui::Window::new("palette_overlay")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 80.0))
            .default_width(520.0)
            .show(ctx, |ui| {
                activated = palette::draw(ui, &mut self.palette, &commands);
            });
        if activated.is_some() {
            self.palette.open = false;
        }
        if let Some(id) = activated {
            self.execute_command(id);
        }
    }

    fn ui_particles(&mut self, ctx: &Context) {
        if !self.show_particles {
            return;
        }
        let mut open = self.show_particles;
        egui::Window::new("Particles")
            .open(&mut open)
            .default_width(300.0)
            .show(ctx, |ui| {
                world_panels::draw_particles(ui, &mut self.particles);
            });
        self.show_particles = open;
    }

    fn ui_physics(&mut self, ctx: &Context) {
        if !self.show_physics {
            return;
        }
        let mut open = self.show_physics;
        egui::Window::new("Physics")
            .open(&mut open)
            .default_width(320.0)
            .show(ctx, |ui| {
                world_panels::draw_physics(ui, &mut self.physics);
            });
        self.show_physics = open;
    }

    fn ui_profiler(&mut self, ctx: &Context) {
        if !self.show_profiler {
            return;
        }
        let mut open = self.show_profiler;
        egui::Window::new("Profiler")
            .open(&mut open)
            .default_width(480.0)
            .default_height(160.0)
            .show(ctx, |ui| {
                profiler::draw(ui, &self.profiler);
            });
        self.show_profiler = open;
    }

    fn ui_blueprint(&mut self, ctx: &Context) {
        if !self.show_blueprint {
            return;
        }
        let mut open = self.show_blueprint;
        egui::Window::new("Blueprint")
            .open(&mut open)
            .default_width(720.0)
            .default_height(480.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Add Print").clicked() {
                        self.blueprint.add(nex_engine::NodeKind::Print, 220.0, 60.0);
                    }
                    if ui.button("Add Move").clicked() {
                        self.blueprint.add(nex_engine::NodeKind::Move, 220.0, 160.0);
                    }
                    if ui.button("Add Spawn").clicked() {
                        self.blueprint.add(nex_engine::NodeKind::Spawn, 220.0, 260.0);
                    }
                    if ui.button("Connect last→prev").clicked() {
                        let n = self.blueprint.nodes.len();
                        if n >= 2 {
                            self.blueprint.edges.push((n - 2, 0, n - 1));
                        }
                    }
                    if ui.button("Run").clicked() {
                        let nex = self.blueprint.generate_nex();
                        std::fs::write("scripts/blueprint_main.nex", &nex).ok();
                        self.log(Level::Info, "Blueprint → NEX generated");
                        self.ai_context = nex;
                    }
                });
                if let Some(sel) = self.blueprint.selected {
                    if let Some(node) = self.blueprint.nodes.get_mut(sel) {
                        ui.horizontal(|ui| {
                            ui.label(format!("{} param:", node.kind.label()));
                            ui.text_edit_singleline(&mut node.param);
                        });
                    }
                }
                ui.separator();
                blueprint_panel::draw(ui, &mut self.blueprint);
            });
        self.show_blueprint = open;
    }

    fn ui_statemachine(&mut self, ctx: &Context) {
        if !self.show_statemachine {
            return;
        }
        let mut open = self.show_statemachine;
        egui::Window::new("State Machine")
            .open(&mut open)
            .default_width(360.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Add Walk state").clicked() {
                        let mut c = nex_engine::AnimationClip::new("walk");
                        c.add_keyframe(0.0, Default::default());
                        c.add_keyframe(1.0, nex_engine::Transform {
                            position: Vec3::new(1.0, 0.0, 0.0),
                            ..Default::default()
                        });
                        self.sm.add_state("walk", c);
                    }
                    if ui.button("Add Run state").clicked() {
                        let mut c = nex_engine::AnimationClip::new("run");
                        c.add_keyframe(0.0, Default::default());
                        c.add_keyframe(1.0, nex_engine::Transform {
                            position: Vec3::new(2.0, 0.0, 0.0),
                            ..Default::default()
                        });
                        self.sm.add_state("run", c);
                    }
                    if ui.button("Clear").clicked() {
                        self.sm = nex_engine::StateMachine::new();
                    }
                });
                ui.separator();
                ui.label(format!("current: {}", self.sm.current));
                for name in self.sm.states.keys().cloned().collect::<Vec<_>>() {
                    ui.label(format!("  state: {}", name));
                }
                ui.separator();
                if ui.button("Enter walk (fade)").clicked() {
                    self.sm.enter("walk", 0.2, None);
                }
                if ui.button("Enter run (fade)").clicked() {
                    self.sm.enter("run", 0.2, None);
                }
            });
        self.show_statemachine = open;
    }

    fn ui_timeline(&mut self, ctx: &Context) {
        if !self.show_timeline {
            return;
        }
        let mut open = self.show_timeline;
        egui::Window::new("Timeline")
            .open(&mut open)
            .default_width(640.0)
            .default_height(120.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let play_label = if self.anim_state.playing {
                        "⏸"
                    } else {
                        "▶"
                    };
                    if ui.button(play_label).clicked() {
                        if !self.anim_state.playing {
                            self.anim_state.target = self.scene.selected;
                        }
                        self.anim_state.playing = !self.anim_state.playing;
                    }
                    if ui.button("⏮").clicked() {
                        self.anim_state.time = 0.0;
                    }
                    ui.separator();
                    ui.label(format!(
                        "{:.2}s / {:.2}s",
                        self.anim_state.time, self.anim_clip.duration
                    ));
                    ui.separator();
                    if ui.button("Clear").clicked() {
                        self.anim_clip = nex_engine::AnimationClip::new("New Clip");
                        self.anim_state = nex_engine::AnimationState::default();
                    }
                    if ui.button("Save to scene").clicked() {
                        let idx = self
                            .scene
                            .animations
                            .iter()
                            .position(|c| c.name == self.anim_clip.name);
                        let clip = self.anim_clip.clone();
                        if let Some(i) = idx {
                            self.scene.animations[i] = clip;
                        } else {
                            self.scene.animations.push(clip);
                        }
                        self.log(Level::Info, "Animation saved to scene");
                    }
                    if ui.button("Duplicate clip").clicked() {
                        let mut c = self.anim_clip.clone();
                        c.name = format!("{} Copy", c.name);
                        self.anim_clip = c;
                        self.anim_state = nex_engine::AnimationState::new(self.anim_clip.clone());
                    }
                    if ui.button("Clear keys").clicked() {
                        self.anim_clip.keyframes.clear();
                        self.anim_clip.duration = 0.0;
                        self.anim_state.clip = Some(self.anim_clip.clone());
                    }
                    ui.separator();
                    ui.label("Scene clips:");
                    let names: Vec<String> =
                        self.scene.animations.iter().map(|c| c.name.clone()).collect();
                    for (i, name) in names.iter().enumerate() {
                        if ui.small_button(format!("Load {name}")).clicked() {
                            self.anim_clip = self.scene.animations[i].clone();
                            self.anim_state =
                                nex_engine::AnimationState::new(self.anim_clip.clone());
                        }
                    }
                    ui.separator();
                    ui.checkbox(&mut self.anim_clip.smooth, "Smooth");
                    if self.anim_clip.smooth {
                        ui.add(egui::Slider::new(&mut self.anim_clip.tension, 0.0..=1.0).text("Tension"));
                    }
                    ui.separator();
                    ui.label("Speed:");
                    let mut sp = self.anim_state.speed;
                    if ui.add(egui::Slider::new(&mut sp, 0.1..=4.0)).changed() {
                        self.anim_state.speed = sp;
                    }
                    ui.horizontal(|ui| {
                        let pose = self.scene.selected_entity().map(|e| e.transform);
                        if ui.button("Copy pose").clicked() {
                            self.anim_clipboard = pose;
                        }
                        if ui.button("Paste key").clicked() {
                            if let Some(t) = self.anim_clipboard {
                                self.anim_clip.add_keyframe(self.anim_state.time, t);
                                self.anim_state.clip = Some(self.anim_clip.clone());
                            }
                        }
                        if ui.button("Del key").clicked() {
                            self.anim_clip.remove_keyframe(self.anim_state.time);
                            self.anim_state.clip = Some(self.anim_clip.clone());
                        }
                    });
                });
                ui.separator();
                let transform = self.scene.selected_entity().map(|e| e.transform);
                let changed =
                    timeline::draw(ui, &mut self.anim_clip, &mut self.anim_state, transform);
                if changed {
                    // Keep state.clip in sync with the edited clip.
                    self.anim_state.clip = Some(self.anim_clip.clone());
                }
            });
        self.show_timeline = open;
    }

    fn ui_uv_editor(&mut self, ctx: &Context) {
        if !self.show_uv {
            return;
        }
        let mut open = self.show_uv;
        egui::Window::new("UV Editor")
            .open(&mut open)
            .default_width(480.0)
            .default_height(480.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("UV layout · checker background · yellow dots = vertices");
                });
                ui.separator();
                uv_editor::draw(ui, &self.scene);
            });
        self.show_uv = open;
    }

    fn ui_material_graph(&mut self, ctx: &Context) {
        if !self.show_materials {
            return;
        }
        let mut open = self.show_materials;
        egui::Window::new("Material Graph")
            .open(&mut open)
            .default_width(640.0)
            .default_height(420.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Drag nodes · values update the selected entity's material");
                    if ui.button("Reset layout").clicked() {
                        self.material_graph = material_graph::MaterialGraph::default();
                    }
                });
                ui.separator();
                let entity = self.scene.selected_entity_mut();
                let changed = material_graph::draw(ui, &mut self.material_graph, entity);
                if changed {
                    // Material graph is a visual overlay; inline inspector edits
                    // are the source of truth for now.
                }
            });
        self.show_materials = open;
    }

    fn ui_ai_window(&mut self, ctx: &Context) {
        if !self.show_ai {
            return;
        }
        let mut open = self.show_ai;
        egui::Window::new("AI diagnostics")
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.label(
                    "Phase 1 collects real diagnostics from the NEX toolchain so the AI layer \
                     (Phase 4) has grounded context instead of guessing.",
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Re-lint script").clicked() {
                        self.poll_script(true);
                    }
                    if ui.button("Check project").clicked() {
                        let report = nex_scripting::check_project(std::path::Path::new("."));
                        let level = if report.ok { Level::Info } else { Level::Error };
                        self.log(level, format!("nex check\n{}", report.output));
                        self.ai_context = report.output;
                    }
                    if ui.button("Copy context").clicked() {
                        ui.output_mut(|o| o.copied_text = self.ai_context.clone());
                        self.log(Level::Info, "AI context copied to clipboard");
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.ai_context.is_empty() {
                            ui.label(
                                RichText::new("No diagnostics collected yet.")
                                    .color(Color32::from_gray(140)),
                            );
                        } else {
                            ui.label(RichText::new(&self.ai_context).monospace().size(12.0));
                        }
                    });
            });
        self.show_ai = open;
    }

    fn ui_viewport(&mut self, ctx: &Context) -> Option<(ViewportRect, Rect)> {
        let mut result = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                let size = ui.available_size();
                let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let ppp = ui.ctx().pixels_per_point();
                let viewport = ViewportRect {
                    x: rect.min.x * ppp,
                    y: rect.min.y * ppp,
                    width: rect.width() * ppp,
                    height: rect.height() * ppp,
                };
                result = Some((viewport, rect));

                // --- camera controls -------------------------------------------------
                if response.dragged_by(egui::PointerButton::Middle) {
                    let d = response.drag_delta();
                    self.camera.orbit(d.x, d.y);
                }
                if response.dragged_by(egui::PointerButton::Secondary) {
                    let d = response.drag_delta();
                    self.camera.pan(d.x, d.y);
                }
                if response.hovered() {
                    let scroll = ui.input(|i| i.raw_scroll_delta.y);
                    if scroll.abs() > 0.0 {
                        self.camera.zoom(scroll);
                    }
                }

                // --- gizmo -----------------------------------------------------------
                let painter = ui.painter_at(rect);
                let pointer = ui.input(|i| i.pointer.hover_pos());
                let origin = self.scene.selected_entity().map(|e| e.transform.position);
                let handles = origin
                    .map(|o| gizmo::axis_handles(&self.camera, viewport, rect, o))
                    .unwrap_or_default();
                let hovered = pointer.and_then(|p| gizmo::pick_handle(&handles, p, 10.0));

                if response.drag_started_by(egui::PointerButton::Primary) {
                    if let (Some(p), Some(axis)) = (pointer, hovered) {
                        if let Some(entity) = self.scene.selected_entity() {
                            self.drag = gizmo::begin_drag(
                                self.gizmo_mode,
                                axis,
                                p,
                                &self.camera,
                                viewport,
                                rect,
                                entity.transform.position,
                                entity.transform,
                            );
                        }
                    }
                }

                if let Some(drag) = self.drag.clone() {
                    if response.dragged_by(egui::PointerButton::Primary) {
                        if let Some(p) = pointer {
                            if let Some(entity) = self.scene.selected_entity_mut() {
                                let ctrl = ctx.input(|i| i.modifiers.command);
                                let snap = if ctrl { Some(self.snap_size) } else { None };
                                drag.apply_with_snap(p, &mut entity.transform, snap);
                            }
                        }
                    }
                    if response.drag_stopped_by(egui::PointerButton::Primary) {
                        self.drag = None;
                    }
                } else if response.clicked() && hovered.is_none() {
                    if let Some(p) = pointer {
                        self.pick_entity(viewport, rect, p);
                    }
                }

                // --- overlays --------------------------------------------------------
                if let Some(entity) = self.scene.selected_entity() {
                    let half = entity.transform.scale * 0.5;
                    gizmo::draw_selection_box(
                        &painter,
                        &self.camera,
                        viewport,
                        rect,
                        entity.transform.position,
                        half,
                        Color32::from_rgba_unmultiplied(255, 190, 80, 120),
                    );
                }
                gizmo::draw(
                    &painter,
                    self.gizmo_mode,
                    &handles,
                    hovered,
                    self.drag.as_ref().map(|d| d.axis),
                );

                // --- HUD -------------------------------------------------------------
                let stats = self
                    .renderer
                    .as_ref()
                    .map(|r| r.stats)
                    .unwrap_or_default();
                let fps = self.fps();
                self.profiler.push(fps, stats.draw_calls, stats.triangles, stats.culled_entities);
                let cam = self.camera.position();
                let hud = format!(
                    "{fps:.0} fps · {} draws · {} tris · {} vis / {} culled · {} entities{}{}\ncamera ({:.2}, {:.2}, {:.2}) · gizmo: {}",
                    stats.draw_calls,
                    stats.triangles,
                    stats.visible_entities,
                    stats.culled_entities,
                    self.scene.entities.len(),
                    if self.playing { " · ▶ PLAY" } else { "" },
                    if self.wireframe { " · wireframe" } else { "" },
                    cam.x,
                    cam.y,
                    cam.z,
                    self.gizmo_mode.label(),
                );
                painter.text(
                    rect.min + egui::vec2(10.0, 8.0),
                    egui::Align2::LEFT_TOP,
                    hud,
                    FontId::monospace(12.0),
                    Color32::from_rgba_unmultiplied(210, 220, 235, 220),
                );

                if self.scene.selected.is_none() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Click an object to select · W/E/R switch gizmo",
                        FontId::proportional(14.0),
                        Color32::from_gray(140),
                    );
                }

                // Viewport border
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 100, 120, 160)),
                );
            });
        result
    }

    fn fps(&self) -> f32 {
        if self.fps_samples.is_empty() {
            return 0.0;
        }
        let sum: f32 = self.fps_samples.iter().sum();
        sum / self.fps_samples.len() as f32
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        let (save, undo, redo, delete, focus, translate, rotate, scale, play, wireframe, frame_all) =
            ctx.input(|i| {
                (
                    i.modifiers.command && i.key_pressed(egui::Key::S),
                    i.modifiers.command && i.key_pressed(egui::Key::Z),
                    i.modifiers.command && i.key_pressed(egui::Key::Y),
                    i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace),
                    i.key_pressed(egui::Key::F),
                    i.key_pressed(egui::Key::W),
                    i.key_pressed(egui::Key::E),
                    i.key_pressed(egui::Key::R),
                    i.modifiers.command && i.key_pressed(egui::Key::P),
                    i.key_pressed(egui::Key::Z) && !i.modifiers.command,
                    i.key_pressed(egui::Key::Home),
                )
            });
        let palette_key = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K));
        if palette_key {
            self.palette.toggle();
        }
        let dup = ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::D));
        if dup {
            self.scene.duplicate_selected();
        }
        let grid = ctx.input(|i| i.key_pressed(egui::Key::G) && !i.modifiers.command);
        if grid {
            if let Some(r) = self.renderer.as_mut() {
                r.set_grid(!r.grid_visible());
            }
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        if save {
            self.save_project();
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if delete && self.scene.selected.is_some() {
            self.scene.remove_selected();
            self.invalidate_edit_meshes();
        }
        if focus {
            self.focus_selected();
        }
        if translate {
            self.gizmo_mode = gizmo::GizmoMode::Translate;
        }
        if rotate {
            self.gizmo_mode = gizmo::GizmoMode::Rotate;
        }
        if scale {
            self.gizmo_mode = gizmo::GizmoMode::Scale;
        }
        if play {
            self.toggle_play();
        }
        if wireframe {
            self.wireframe = !self.wireframe;
            if let Some(r) = self.renderer.as_mut() {
                r.set_wireframe(self.wireframe);
            }
        }
        if frame_all {
            self.frame_all();
        }
        // View presets.
        let preset = ctx.input(|i| {
            if i.key_pressed(egui::Key::F1) { Some("front") }
            else if i.key_pressed(egui::Key::F2) { Some("back") }
            else if i.key_pressed(egui::Key::F3) { Some("left") }
            else if i.key_pressed(egui::Key::F4) { Some("right") }
            else if i.key_pressed(egui::Key::F5) { Some("top") }
            else if i.key_pressed(egui::Key::F6) { Some("bottom") }
            else { None }
        });
        if let Some(p) = preset {
            self.camera.set_preset(p);
            self.log(Level::Info, format!("View: {p}"));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::T)) {
            self.camera.turntable(15.0);
        }
    }

    fn render_frame(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        if dt > 0.0 {
            self.fps_samples.push_back(1.0 / dt);
            if self.fps_samples.len() > 90 {
                self.fps_samples.pop_front();
            }
        }
        self.script_poll += dt;
        self.poll_script(false);

        // --- Fly camera (WASD + QE + Shift) -------------------------------
        let fly = self.egui_ctx.input(|i| {
            let f = (i.key_down(egui::Key::W) as i32 - i.key_down(egui::Key::S) as i32) as f32;
            let r = (i.key_down(egui::Key::D) as i32 - i.key_down(egui::Key::A) as i32) as f32;
            let u = (i.key_down(egui::Key::E) as i32 - i.key_down(egui::Key::Q) as i32) as f32;
            (f, r, u, i.modifiers.shift)
        });
        if fly.0 != 0.0 || fly.1 != 0.0 || fly.2 != 0.0 {
            let boost = if fly.3 { 3.0 } else { 1.0 };
            self.camera.fly(fly.0, fly.1, fly.2, dt * boost);
        }

        // --- Particles + animation ----------------------------------------
        self.particles.update(dt);
        self.physics.step(dt);
        if self.anim_state.playing {
            if self.anim_state.advance(dt) {
                if let Some(t) = self.anim_state.sample() {
                    if let Some(idx) = self.anim_state.target {
                        if let Some(entity) = self.scene.entities.get_mut(idx) {
                            entity.transform = t;
                        }
                    }
                }
            }
        }

        let mut viewport = None;
        // Snapshot before the UI runs so a frame of edits is a single undo step.
        // Skip while an animation is playing so playback doesn't flood undo.
        if !self.anim_state.playing {
            self.pending_snapshot = Some(self.scene.clone());
        } else {
            self.pending_snapshot = None;
        }

        let ctx = self.egui_ctx.clone();
        let raw_input = self
            .egui_state
            .as_mut()
            .unwrap()
            .take_egui_input(self.window.as_ref().unwrap());
        let full_output = ctx.run(raw_input, |ctx| {
            egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
                self.ui_menu(ctx, ui);
            });
            self.handle_shortcuts(ctx);
            if self.show_hierarchy {
                self.ui_hierarchy(ctx);
            }
            if self.show_inspector {
                self.ui_inspector(ctx);
            }
            self.ui_world(ctx);
            self.ui_bottom(ctx);
            self.ui_menu_bar(ctx);
            self.ui_toolbar(ctx);
            self.ui_statusbar(ctx);
            viewport = self.ui_viewport(ctx);
            self.ui_ai_window(ctx);
            self.ui_material_graph(ctx);
            self.ui_uv_editor(ctx);
            self.ui_timeline(ctx);
            self.ui_statemachine(ctx);
            self.ui_blueprint(ctx);
            self.ui_profiler(ctx);
            self.ui_particles(ctx);
            self.ui_physics(ctx);
            self.ui_palette(ctx);
            self.toasts.draw(ctx);
        });

        let changed = self
            .pending_snapshot
            .as_ref()
            .map(|before| !before.content_eq(&self.scene))
            .unwrap_or(false);
        if changed {
            if let Some(snapshot) = self.pending_snapshot.take() {
                self.undo.push(snapshot);
                if self.undo.len() > 64 {
                    self.undo.remove(0);
                }
                self.redo.clear();
            }
            self.dirty = true;
        }
        self.pending_snapshot = None;

        let window = match self.window.clone() {
            Some(w) => w,
            None => return,
        };
        let renderer = match self.renderer.as_mut() {
            Some(r) => r,
            None => return,
        };

        let output = match renderer.surface.get_current_texture() {
            Ok(t) => t,
            Err(_) => return,
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });

        let vp_rect = viewport.map(|(vp, _)| vp).unwrap_or(ViewportRect {
            x: 0.0,
            y: 0.0,
            width: renderer.config.width as f32,
            height: renderer.config.height as f32,
        });
        renderer.draw_scene(
            &mut encoder,
            &view,
            &self.scene,
            &self.camera,
            vp_rect,
            &self.particles.particles,
        );
        if self.show_skinned {
            if let Some((mesh, skel)) = &self.skinned_demo {
                renderer.draw_skinned(&mut encoder, &view, &self.camera, vp_rect, mesh, skel);
            }
        }

        let clipped_primitives = self
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [window.inner_size().width, window.inner_size().height],
            pixels_per_point: full_output.pixels_per_point,
        };
        let egui_renderer = self.egui_renderer.as_mut().unwrap();
        for (id, image_delta) in &full_output.textures_delta.set {
            egui_renderer.update_texture(&renderer.device, &renderer.queue, *id, image_delta);
        }
        egui_renderer.update_buffers(
            &renderer.device,
            &renderer.queue,
            &mut encoder,
            &clipped_primitives,
            &screen_descriptor,
        );
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                })
                .forget_lifetime();
            egui_renderer.render(&mut pass, &clipped_primitives, &screen_descriptor);
        }
        for id in &full_output.textures_delta.free {
            egui_renderer.free_texture(id);
        }

        renderer.queue.submit(std::iter::once(encoder.finish()));

        // Screenshot: read back the frame before present.
        if let Some(path) = self.screenshot_path.clone() {
            if self.frames == 0 {
                let mut buf = Vec::new();
                let (w, h) = renderer.read_texture(&output.texture, &mut buf);
                if let Some(img) = image::RgbaImage::from_raw(w, h, buf) {
                    let _ = img.save(&path);
                    println!("screenshot: {}", path.display());
                }
            }
        }

        output.present();

        if let Some(limit) = self.smoke_frames {
            self.frames += 1;
            if self.frames >= limit {
                let stats = renderer.stats;
                println!(
                    "smoke: {} frames, {} draws, {} triangles, {} entities, {} assets",
                    self.frames,
                    stats.draw_calls,
                    stats.triangles,
                    self.scene.entities.len(),
                    self.scene.assets.len()
                );
                std::process::exit(0);
            }
        }

        self.egui_state
            .as_mut()
            .unwrap()
            .handle_platform_output(&window, full_output.platform_output);
    }
}

/// Read `--flag value` from the process arguments.
fn arg_value(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn drag_f32(ui: &mut egui::Ui, value: &mut f32) -> bool {
    ui.add(egui::DragValue::new(value).speed(0.01).max_decimals(3))
        .changed()
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (avail_w, avail_h) = event_loop
            .primary_monitor()
            .map(|m| {
                let s = m.size();
                let sf = m.scale_factor() as f32;
                (s.width as f32 / sf, s.height as f32 / sf)
            })
            .unwrap_or((1366.0, 768.0));
        let attrs = Window::default_attributes()
            .with_title("Nex Studio — Phase 1")
            .with_inner_size(winit::dpi::LogicalSize::new(
                (avail_w * 0.94).min(1600.0),
                (avail_h * 0.92).min(950.0),
            ));
        let window = Arc::new(event_loop.create_window(attrs).unwrap());
        self.window = Some(window.clone());

        let renderer = match pollster::block_on(Renderer::new(window.clone())) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("failed to create renderer: {e}");
                event_loop.exit();
                return;
            }
        };
        let surface_format = renderer.config.format;
        self.renderer = Some(renderer);

        let egui_state = EguiState::new(
            self.egui_ctx.clone(),
            self.egui_ctx.viewport_id(),
            &window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        self.egui_state = Some(egui_state);

        let egui_renderer = EguiRenderer::new(
            &self.renderer.as_ref().unwrap().device,
            surface_format,
            None,
            1,
            false,
        );
        self.egui_renderer = Some(egui_renderer);

        self.egui_ctx.style_mut(|style| {
            style.visuals = egui::Visuals::dark();
            style.visuals.window_rounding = 4.0.into();
            style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        });
        if let Some(path) = self.smoke_asset.clone() {
            self.import_gltf(path);
        }
        if let Some(n) = self.smoke_instances {
            for i in 0..n {
                let mut e = nex_engine::Entity::new(
                    format!("Cube{i}"),
                    nex_engine::scene::Primitive::Cube,
                    Vec3::new((i as f32 % 20.0) - 10.0, 0.5, (i as f32 / 20.0) - 10.0),
                );
                e.name = format!("Cube{i}");
                self.scene.entities.push(e);
            }
        }
        self.last_frame = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let (Some(state), Some(window)) = (&mut self.egui_state, &self.window) {
            let _ = state.on_window_event(window, &event);
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            _ => {}
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let event_loop = EventLoop::new().unwrap();
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

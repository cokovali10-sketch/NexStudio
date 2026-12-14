//! Nex Studio editor — modeling, animation and game-dev workspace.
//!
//! The crate root holds the `App` state, construction, logging and the winit
//! `ApplicationHandler`. Behaviour is split across child modules:
//! - `commands`  — project lifecycle, file I/O, import/export, command dispatch
//! - `panels`    — every egui panel and window
//! - `input`     — keyboard shortcuts and viewport picking
//! - `render`    — per-frame update and GPU frame rendering
//! - `crashsafe` — atomic, backup-preserving file writes
//!
//! plus the original feature panels (gizmo, timeline, blueprint, …).

mod blueprint_panel;
mod commands;
mod crashsafe;
mod edit_mode;
mod game_mode;
mod gizmo;
mod import_jobs;
mod input;
mod material_graph;
mod material_presets;
mod palette;
mod panels;
mod panels_windows;
mod profiler;
mod render;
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

use egui::Context;
use egui_wgpu::Renderer as EguiRenderer;
use egui_winit::State as EguiState;
use nex_engine::math::Vec3;
use nex_engine::{Camera, Renderer, Scene};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const PROJECT_FILE: &str = "project.nexproj";
const SCRIPT_FILE: &str = "scripts/src/main.nex";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    Info,
    Warn,
    Error,
}

pub(crate) struct ConsoleLine {
    pub(crate) level: Level,
    pub(crate) text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectMode {
    Vertex,
    Edge,
    Face,
}

impl SelectMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            SelectMode::Vertex => "Vertex",
            SelectMode::Edge => "Edge",
            SelectMode::Face => "Face",
        }
    }
}

/// Where the mesh gizmo pivots around while transforming a selection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PivotMode {
    /// Median of the selected vertices.
    Median,
    /// Each element (vertex/edge/face) around its own center.
    Individual,
    /// The 3D cursor.
    Cursor,
}

impl PivotMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            PivotMode::Median => "Median",
            PivotMode::Individual => "Individual",
            PivotMode::Cursor => "Cursor",
        }
    }
}

pub(crate) struct App {
    pub(crate) window: Option<Arc<Window>>,
    pub(crate) egui_ctx: Context,
    pub(crate) egui_state: Option<EguiState>,
    pub(crate) egui_renderer: Option<EguiRenderer>,
    pub(crate) renderer: Option<Renderer>,
    /// Shared audio mixer (game SFX + spatial scene sounds); the output
    /// stream is opened in `resumed` and stays silent if no device exists.
    /// Connected gamepad (gilrs), polled during play; `None` = keyboard only.
    pub(crate) gamepad: Option<nex_engine::Gamepad>,
    /// Binding field awaiting a key press for rebinding (World panel).
    pub(crate) rebinding: Option<String>,
    pub(crate) audio: nex_audio::SharedMixer,
    pub(crate) audio_stream: Option<nex_audio::OutputStream>,
    pub(crate) audio_collect: Option<nex_audio::ClipId>,
    pub(crate) audio_trigger: Option<nex_audio::ClipId>,
    pub(crate) audio_win: Option<nex_audio::ClipId>,
    /// Looping voices started for entity sounds in the current play session.
    pub(crate) scene_audio_voices: Vec<nex_audio::VoiceId>,
    /// WAV path -> registered clip, reused across play sessions.
    pub(crate) sound_clips: std::collections::HashMap<PathBuf, nex_audio::ClipId>,

    pub(crate) scene: Scene,
    pub(crate) camera: Camera,
    pub(crate) gizmo_mode: gizmo::GizmoMode,
    pub(crate) drag: Option<gizmo::DragState>,
    pub(crate) mesh_drag: Option<edit_mode::MeshDrag>,
    /// Screen-space start corner of an in-progress box select (Edit Mode).
    pub(crate) box_select_start: Option<egui::Pos2>,

    pub(crate) show_hierarchy: bool,
    pub(crate) show_inspector: bool,
    pub(crate) show_assets: bool,
    /// Asset browser search filter (matches asset name or path, case-insensitive).
    pub(crate) asset_search: String,
    pub(crate) show_console: bool,
    pub(crate) show_ai: bool,
    pub(crate) show_world: bool,
    pub(crate) wireframe: bool,
    pub(crate) show_materials: bool,
    pub(crate) show_uv: bool,
    pub(crate) show_timeline: bool,
    pub(crate) show_statemachine: bool,
    pub(crate) show_blueprint: bool,
    pub(crate) show_modifiers: bool,
    pub(crate) modifiers: Vec<nex_engine::Modifier>,
    /// Second entity used by the boolean CSG operator.
    pub(crate) boolean_target: Option<usize>,
    pub(crate) show_sculpt: bool,
    pub(crate) sculpt_brush: nex_engine::Brush,
    pub(crate) sculpt_radius: f32,
    pub(crate) sculpt_strength: f32,
    pub(crate) show_shapekeys: bool,
    pub(crate) shapekeys: nex_engine::ShapeKeySet,
    pub(crate) show_paint: bool,
    pub(crate) paint_mode: nex_engine::PaintMode,
    pub(crate) paint_radius: f32,
    pub(crate) paint_strength: f32,
    pub(crate) paint_color: [f32; 4],
    pub(crate) paint_meshes: std::collections::HashMap<usize, nex_engine::PaintableMesh>,
    /// Lazily loaded image thumbnails for the asset browser (path -> texture).
    pub(crate) asset_thumbs: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    pub(crate) edit_mode: bool,
    pub(crate) select_mode: SelectMode,
    pub(crate) edit_all: bool,
    pub(crate) mesh_selection: std::collections::BTreeSet<usize>,
    pub(crate) edit_target: Option<usize>,
    /// Select through the mesh (ignore back-face occlusion).
    pub(crate) xray: bool,
    pub(crate) pivot_mode: PivotMode,
    /// World-space 3D cursor used by `PivotMode::Cursor`.
    pub(crate) pivot_cursor: Vec3,
    pub(crate) show_retopo: bool,
    pub(crate) retopo: nex_engine::Retopo,
    pub(crate) show_nla: bool,
    pub(crate) nla: nex_engine::NlaStack,
    pub(crate) blueprint: nex_engine::Blueprint,
    pub(crate) sm: nex_engine::StateMachine,
    pub(crate) show_profiler: bool,
    pub(crate) profiler: profiler::ProfilerHistory,
    pub(crate) particles: nex_engine::ParticleSystem,
    pub(crate) physics: nex_engine::PhysicsWorld,
    pub(crate) show_particles: bool,
    pub(crate) show_physics: bool,
    pub(crate) skinned_demo: Option<(nex_engine::SkinnedMesh, nex_engine::Skeleton)>,
    pub(crate) show_skinned: bool,
    pub(crate) palette: palette::Palette,
    pub(crate) toasts: toasts::Toasts,
    pub(crate) anim_clip: nex_engine::AnimationClip,
    pub(crate) anim_clipboard: Option<nex_engine::Transform>,
    pub(crate) anim_state: nex_engine::AnimationState,
    pub(crate) material_graph: material_graph::MaterialGraph,

    pub(crate) console: Vec<ConsoleLine>,
    pub(crate) project_path: PathBuf,
    pub(crate) dirty: bool,
    /// When the last autosave was written (dirty projects autosave periodically).
    pub(crate) last_autosave: Instant,
    /// An autosave file exists from a previous session (crash recovery).
    pub(crate) autosave_available: bool,

    pub(crate) watcher: nex_scripting::ScriptWatcher,
    pub(crate) import_jobs: Vec<import_jobs::ImportJob>,
    pub(crate) next_import_id: u64,
    pub(crate) nex_version: Option<String>,
    pub(crate) script_poll: f32,

    pub(crate) fps_samples: VecDeque<f32>,
    pub(crate) last_frame: Instant,
    /// Duration of the previous frame in milliseconds (for the frame budget HUD).
    pub(crate) last_dt_ms: f32,

    pub(crate) undo: Vec<Scene>,
    pub(crate) redo: Vec<Scene>,
    pub(crate) pending_snapshot: Option<Scene>,
    /// True while a pointer drag or focused-widget edit is still ongoing, so
    /// a continuous edit produces one undo entry instead of one per frame.
    pub(crate) edit_in_progress: bool,
    pub(crate) hierarchy_filter: String,
    pub(crate) ai_context: String,
    pub(crate) smoke_frames: Option<u32>,
    pub(crate) smoke_asset: Option<PathBuf>,
    pub(crate) smoke_instances: Option<u32>,
    /// Disable vertical sync at startup (`--novsync`), uncapping the frame rate
    /// for benchmarks and high-refresh displays.
    pub(crate) novsync: bool,
    pub(crate) screenshot_path: Option<PathBuf>,
    pub(crate) snap_size: f32,
    /// Keep gizmo snapping enabled without holding Ctrl.
    pub(crate) snap_enabled: bool,
    /// Snap edit-mode translation to nearby vertices/edges/faces.
    pub(crate) snap_vertex: bool,
    /// Show a ghost preview of Symmetrize without applying it.
    pub(crate) symmetrize_preview: bool,
    /// Bumped whenever an edit mesh changes; keys the symmetrize ghost cache.
    pub(crate) edit_revision: u64,
    /// Cached symmetrize ghost: (entity index, edit revision, axis, mesh).
    pub(crate) sym_ghost: Option<(usize, u64, usize, nex_engine::EditableMesh)>,
    /// Cached per-asset missing-file flags for the asset browser.
    pub(crate) asset_missing: Vec<bool>,
    /// When `asset_missing` was last recomputed.
    pub(crate) asset_missing_at: Instant,
    /// Axis (0=X, 1=Y, 2=Z) used by the knife plane cut.
    pub(crate) knife_axis: usize,
    /// Sweep angle in degrees used by the spin operator.
    pub(crate) spin_angle_deg: f32,
    /// Number of rings generated by the spin operator.
    pub(crate) spin_steps: u32,
    pub(crate) debug_view: u32,
    pub(crate) console_filter: u32,
    pub(crate) grid_step: i32,
    pub(crate) tex_wrap: bool,
    pub(crate) frames: u32,
    pub(crate) playing: bool,
    /// First-person arena playtest (`--game` / menu / palette).
    pub(crate) game_mode: bool,
    pub(crate) game_session: Option<nex_engine::GameSession>,
    /// Title shown in the play HUD (the played scene's name).
    pub(crate) game_title: String,
    /// Editor scene stashed while the arena is loaded.
    pub(crate) pre_game_scene: Option<Scene>,
    /// True only when the window holds a Locked cursor grab (relative motion).
    pub(crate) game_pointer_locked: bool,
}

impl App {
    fn new() -> Self {
        let mut app = Self {
            window: None,
            egui_ctx: Context::default(),
            egui_state: None,
            egui_renderer: None,
            renderer: None,
            gamepad: nex_engine::Gamepad::new(),
            rebinding: None,
            audio: nex_audio::Mixer::shared(48_000),
            audio_stream: None,
            audio_collect: None,
            audio_trigger: None,
            audio_win: None,
            scene_audio_voices: Vec::new(),
            sound_clips: std::collections::HashMap::new(),
            scene: Scene::demo(),
            camera: Camera::default(),
            gizmo_mode: gizmo::GizmoMode::Translate,
            drag: None,
            mesh_drag: None,
            box_select_start: None,
            show_hierarchy: true,
            show_inspector: true,
            show_assets: true,
            asset_search: String::new(),
            show_console: true,
            show_ai: false,
            show_world: true,
            wireframe: false,
            show_materials: false,
            show_uv: false,
            show_timeline: false,
            show_statemachine: false,
            show_blueprint: false,
            show_modifiers: false,
            modifiers: Vec::new(),
            boolean_target: None,
            show_sculpt: false,
            sculpt_brush: nex_engine::Brush::Draw,
            sculpt_radius: 0.5,
            sculpt_strength: 0.5,
            show_shapekeys: false,
            shapekeys: nex_engine::ShapeKeySet::new(),
            show_paint: false,
            paint_mode: nex_engine::PaintMode::Color,
            paint_radius: 0.5,
            paint_strength: 0.5,
            paint_color: [1.0, 0.0, 0.0, 1.0],
            paint_meshes: std::collections::HashMap::new(),
            asset_thumbs: std::collections::HashMap::new(),
            edit_mode: false,
            select_mode: SelectMode::Vertex,
            edit_all: false,
            mesh_selection: std::collections::BTreeSet::new(),
            edit_target: None,
            xray: false,
            pivot_mode: PivotMode::Median,
            pivot_cursor: Vec3::ZERO,
            show_retopo: false,
            retopo: nex_engine::Retopo::new(),
            show_nla: false,
            nla: nex_engine::NlaStack::new(),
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
            last_autosave: Instant::now(),
            autosave_available: false,
            watcher: nex_scripting::ScriptWatcher::new(SCRIPT_FILE),
            import_jobs: Vec::new(),
            next_import_id: 1,
            nex_version: None,
            script_poll: 0.0,
            fps_samples: VecDeque::with_capacity(90),
            last_frame: Instant::now(),
            last_dt_ms: 0.0,
            undo: Vec::new(),
            redo: Vec::new(),
            pending_snapshot: None,
            edit_in_progress: false,
            hierarchy_filter: String::new(),
            ai_context: String::new(),
            smoke_frames: arg_value("--smoke").and_then(|v| v.parse().ok()),
            smoke_asset: arg_value("--asset").map(PathBuf::from),
            smoke_instances: arg_value("--instances").and_then(|v| v.parse().ok()),
            novsync: std::env::args().any(|a| a == "--novsync"),
            screenshot_path: arg_value("--screenshot").map(PathBuf::from),
            snap_size: 0.25,
            snap_enabled: false,
            snap_vertex: false,
            symmetrize_preview: false,
            edit_revision: 0,
            sym_ghost: None,
            asset_missing: Vec::new(),
            asset_missing_at: Instant::now(),
            knife_axis: 1,
            spin_angle_deg: 360.0,
            spin_steps: 8,
            debug_view: 0,
            console_filter: 0,
            grid_step: 20,
            tex_wrap: true,
            frames: 0,
            playing: false,
            game_mode: false,
            game_session: None,
            game_title: String::new(),
            pre_game_scene: None,
            game_pointer_locked: false,
        };
        style::apply(&app.egui_ctx);
        if std::env::args().any(|a| a == "--game" || a == "--arena") {
            app.enter_game_mode();
        }
        if std::env::args().any(|a| a == "--play") {
            app.enter_scene_play();
        }
        // Developer/smoke helper: boot straight into face edit mode so the
        // viewport overlay can be captured and inspected headlessly.
        if std::env::args().any(|a| a == "--edit") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.select_mode = SelectMode::Face;
            app.ensure_edit_mesh();
            app.mesh_selection.insert(0);
        }
        // Smoke helper: apply one subdivision level to the cube so the demo
        // screenshot exercises the Catmull–Clark pipeline end to end.
        if std::env::args().any(|a| a == "--subsurf") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.ensure_edit_mesh();
            app.apply_mesh_op(edit_mode::MeshOp::SubdivideSurface);
        }
        // Smoke helper: bake a red paint layer onto the cube (visual check).
        if std::env::args().any(|a| a == "--paint") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.paint_radius = 10.0;
            app.paint_strength = 1.0;
            app.paint_color = [1.0, 0.1, 0.1, 1.0];
            app.apply_paint();
        }
        // Smoke helper: revolve the ground plane into a curved sheet (visual check).
        if std::env::args().any(|a| a == "--spin") {
            let target = app
                .scene
                .entities
                .iter()
                .position(|e| e.name == "Ground")
                .or_else(|| app.scene.entities.iter().position(|e| e.name == "Cube"));
            if let Some(i) = target {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.ensure_edit_mesh();
            app.select_mode = SelectMode::Face;
            app.knife_axis = 0;
            app.spin_angle_deg = 180.0;
            app.spin_steps = 6;
            if let Some(i) = app.scene.selected
                && let Some(em) = app.scene.edit_meshes.get(&i)
            {
                app.mesh_selection = (0..em.faces.len()).collect();
            }
            app.apply_mesh_op(edit_mode::MeshOp::Spin);
        }
        // Smoke helper: select two vertices to show the measurement overlay.
        if std::env::args().any(|a| a == "--measure") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.select_mode = SelectMode::Vertex;
            app.ensure_edit_mesh();
            app.mesh_selection.insert(0);
            app.mesh_selection.insert(1);
        }
        // Smoke helper: show the symmetrize ghost preview over the cube.
        if std::env::args().any(|a| a == "--sympreview") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.ensure_edit_mesh();
            app.symmetrize_preview = true;
        }
        // Smoke helper: write an autosave and recover it back (round-trip).
        if std::env::args().any(|a| a == "--autosave") {
            let json = app.scene.save_json();
            let path = app.autosave_path();
            if crate::crashsafe::write_atomic(&path, json.as_bytes()).is_ok() {
                app.autosave_available = true;
                app.recover_autosave();
            }
        }
        // Smoke helper: box-select the whole viewport (all faces highlighted).
        if std::env::args().any(|a| a == "--boxselect") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.ensure_edit_mesh();
            let area = egui::Rect::from_two_pos(egui::pos2(0.0, 0.0), egui::pos2(4000.0, 4000.0));
            app.select_in_screen_rect(
                nex_engine::ViewportRect {
                    x: 0.0,
                    y: 0.0,
                    width: 1280.0,
                    height: 800.0,
                },
                area,
                area,
                false,
            );
        }
        // Smoke helper: apply a bevel modifier stack to the cube.
        if std::env::args().any(|a| a == "--bevel") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.modifiers = vec![nex_engine::Modifier::Bevel {
                width: 0.08,
                segments: 2,
            }];
            app.show_modifiers = true;
            app.apply_modifier_stack();
        }
        // Smoke helper: open the material graph to verify node value editing.
        if std::env::args().any(|a| a == "--materials") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.show_materials = true;
        }
        // Smoke helper: union the cube with the sphere to verify boolean CSG.
        if std::env::args().any(|a| a == "--boolean") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.boolean_target = app.scene.entities.iter().position(|e| e.name == "Sphere");
            app.edit_mode = true;
            app.apply_boolean(nex_engine::BoolOp::Union);
        }
        // Smoke helper: mirror the half-mesh to verify symmetrize headlessly.
        if std::env::args().any(|a| a == "--symmetrize") {
            if let Some(i) = app.scene.entities.iter().position(|e| e.name == "Cube") {
                app.scene.selected = Some(i);
            }
            app.edit_mode = true;
            app.ensure_edit_mesh();
            app.apply_mesh_op(edit_mode::MeshOp::Symmetrize);
        }
        // Crash recovery: surface a leftover autosave from a previous session.
        if app.autosave_path().exists() {
            app.autosave_available = true;
            app.log(
                Level::Warn,
                "Autosave found — use File > Recover Autosave to restore it",
            );
        }
        app.log(Level::Info, "Nex Studio 0.2.0 — editor shell");
        if cfg!(debug_assertions) {
            app.log(
                Level::Warn,
                "Debug build: rendering and UI are much slower than release. Use `cargo run -p nex-editor --release` for smooth interactive work.",
            );
        }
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

    pub(crate) fn log(&mut self, level: Level, text: impl Into<String>) {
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
}

/// Read `--flag value` from the process arguments.
fn arg_value(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

pub(crate) fn drag_f32(ui: &mut egui::Ui, value: &mut f32) -> bool {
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
            .with_title("Nex Studio")
            .with_inner_size(winit::dpi::LogicalSize::new(
                (avail_w * 0.94).min(1600.0),
                (avail_h * 0.92).min(950.0),
            ));
        let window = Arc::new(event_loop.create_window(attrs).unwrap());
        self.window = Some(window.clone());

        let mut renderer = match pollster::block_on(Renderer::new(window.clone())) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("failed to create renderer: {e}");
                event_loop.exit();
                return;
            }
        };
        if self.novsync {
            renderer.set_vsync(false);
        }
        if std::env::args().any(|a| a == "--nofxaa") {
            renderer.fxaa = false;
        }
        if std::env::args().any(|a| a == "--nossao") {
            renderer.ssao = 0.0;
        }
        if let Some(v) = arg_value("--ssao").and_then(|v| v.parse::<f32>().ok()) {
            renderer.ssao = v.clamp(0.0, 1.0);
        }
        if let Some(v) = arg_value("--exposure").and_then(|v| v.parse::<f32>().ok()) {
            renderer.exposure = v.clamp(0.1, 8.0);
        }
        if let Some(v) = arg_value("--bloom").and_then(|v| v.parse::<f32>().ok()) {
            renderer.bloom = v.clamp(0.0, 4.0);
        }
        if self.game_mode {
            renderer.set_grid(false);
        }
        let surface_format = renderer.config.format;
        self.renderer = Some(renderer);

        // Audio output is best-effort: no device (headless CI) stays silent.
        self.audio_stream = nex_audio::open_output(&self.audio);
        if self.audio_stream.is_none() {
            self.log(Level::Warn, "Audio output unavailable — running silent");
        }
        self.apply_audio_settings();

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

        if self.game_mode {
            self.set_game_cursor(true);
        }

        self.egui_ctx.style_mut(|style| {
            style.visuals = egui::Visuals::dark();
            style.visuals.window_rounding = 4.0.into();
            style.spacing.item_spacing = egui::vec2(6.0, 4.0);
        });
        if let Some(path) = self.smoke_asset.clone() {
            // Smoke screenshots must be deterministic: load synchronously.
            self.import_gltf_sync(path);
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
        // Bloom demo: make the cube/sphere emissive so HDR glow is visible.
        if std::env::args().any(|a| a == "--emissive") {
            for e in &mut self.scene.entities {
                match e.mesh {
                    nex_engine::MeshSource::Primitive(nex_engine::scene::Primitive::Cube) => {
                        e.color = [0.9, 0.25, 0.1];
                        e.emission = [6.0, 0.8, 0.2];
                    }
                    nex_engine::MeshSource::Primitive(nex_engine::scene::Primitive::Sphere) => {
                        e.color = [0.2, 0.5, 1.0];
                        e.emission = [0.2, 1.5, 6.0];
                    }
                    _ => {}
                }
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
            WindowEvent::DroppedFile(path) => {
                let is_gltf = path
                    .extension()
                    .map(|e| e.eq_ignore_ascii_case("gltf") || e.eq_ignore_ascii_case("glb"))
                    .unwrap_or(false);
                if is_gltf {
                    self.import_gltf(path);
                } else {
                    self.log(
                        Level::Warn,
                        format!("Unsupported dropped file: {}", path.display()),
                    );
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if self.game_mode
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                    && event.state == ElementState::Pressed =>
            {
                self.exit_game_mode();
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

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if !self.game_mode || !self.game_pointer_locked {
            return;
        }
        if let DeviceEvent::MouseMotion { delta } = event
            && let Some(session) = self.game_session.as_mut()
            && session.phase == nex_engine::GamePhase::Playing
        {
            session.player.add_look(delta.0 as f32, delta.1 as f32);
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let event_loop = EventLoop::new().unwrap();
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

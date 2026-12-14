//! `nex-player` — standalone game runtime for Nex Studio.
//!
//! Runs a `.nexproj` saved by the editor (compiled into a level from its
//! gameplay tags) or the bundled Neon Arena demo, with no editor UI:
//! first-person controller, fixed-step `GameSession`, pickup bursts and the
//! same wgpu renderer the editor uses. Assets referenced by the project are
//! re-imported at startup (paths resolve relative to the project file).

use nex_engine::math::Vec3;
use nex_engine::{
    Camera, GameLevel, GamePhase, GameSession, Particle, PlayerInput, Renderer, Scene, ViewportRect,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window};

const USAGE: &str = "\
nex-player — run a Nex Studio game without the editor

Usage:
  nex-player <project.nexproj> [options]
  nex-player --arena [options]

Options:
  --arena            Play the bundled Neon Arena demo level
  --smoke N          Run N frames, print a summary line, exit
  --screenshot PATH  Save the first frame as a PNG
  --novsync          Disable VSync (uncapped frame rate)
  --nofxaa           Skip the FXAA composite pass
  --nossao           Disable SSAO (same as --ssao 0)
  --ssao X           SSAO strength 0..1 (default 0.6)
  --exposure X       Exposure multiplier (default 1.0)
  --bloom X          Bloom intensity (default 0.35)
  --volume X         Master audio volume 0..1 (default: project setting)
  --mute             Mute audio
  --save-file PATH   Save slot file (default: <project>.save.json)
  --ignore-save      Do not auto-load an existing save
  -h, --help         Show this help

Controls: WASD/arrows move · Shift sprint · Space jump · mouse look ·
P pause · R restart · F6 save · F8 load · Esc quit
";

#[derive(Debug, Default)]
struct PlayerArgs {
    project: Option<PathBuf>,
    arena: bool,
    smoke_frames: Option<u32>,
    screenshot: Option<PathBuf>,
    novsync: bool,
    nofxaa: bool,
    ssao: Option<f32>,
    exposure: Option<f32>,
    bloom: Option<f32>,
    mute: bool,
    volume: Option<f32>,
    save_file: Option<PathBuf>,
    ignore_save: bool,
}

fn parse_args<I: Iterator<Item = String>>(mut iter: I) -> Result<PlayerArgs, String> {
    let mut args = PlayerArgs::default();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--arena" => args.arena = true,
            "--novsync" => args.novsync = true,
            "--mute" => args.mute = true,
            "--ignore-save" => args.ignore_save = true,
            "--save-file" => {
                let v = iter.next().ok_or("--save-file needs a path")?;
                args.save_file = Some(PathBuf::from(v));
            }
            "--volume" => {
                let v = iter.next().ok_or("--volume needs a value")?;
                let parsed: f32 = v
                    .parse()
                    .map_err(|_| format!("--volume: '{v}' is not a number"))?;
                args.volume = Some(parsed.clamp(0.0, 1.0));
            }
            "--nofxaa" => args.nofxaa = true,
            "--nossao" => args.ssao = Some(0.0),
            "--smoke" => {
                let v = iter.next().ok_or("--smoke needs a frame count")?;
                args.smoke_frames = Some(
                    v.parse()
                        .map_err(|_| format!("--smoke: '{v}' is not a number"))?,
                );
            }
            "--screenshot" => {
                let v = iter.next().ok_or("--screenshot needs a path")?;
                args.screenshot = Some(PathBuf::from(v));
            }
            "--ssao" | "--exposure" | "--bloom" => {
                let flag = arg.clone();
                let v = iter.next().ok_or_else(|| format!("{flag} needs a value"))?;
                let parsed: f32 = v
                    .parse()
                    .map_err(|_| format!("{flag}: '{v}' is not a number"))?;
                match flag.as_str() {
                    "--ssao" => args.ssao = Some(parsed.clamp(0.0, 1.0)),
                    "--exposure" => args.exposure = Some(parsed.clamp(0.1, 8.0)),
                    _ => args.bloom = Some(parsed.clamp(0.0, 4.0)),
                }
            }
            other if other.starts_with("--") => return Err(format!("unknown option '{other}'")),
            other => {
                if args.project.is_some() {
                    return Err(format!(
                        "unexpected extra argument '{other}' (one project expected)"
                    ));
                }
                args.project = Some(PathBuf::from(other));
            }
        }
    }
    if args.project.is_none() && !args.arena {
        return Err("no project given (pass a .nexproj path or --arena)".to_string());
    }
    Ok(args)
}

/// Compile project JSON into a playable level plus its display title.
fn level_from_project_json(json: &str) -> Result<(GameLevel, String), String> {
    let scene = Scene::load_json(json)?;
    let title = if scene.name.trim().is_empty() {
        "Nex Game".to_string()
    } else {
        scene.name.clone()
    };
    Ok((GameLevel::from_scene(&scene), title))
}

fn load_level(args: &PlayerArgs) -> Result<(GameLevel, String, PathBuf), String> {
    if args.arena {
        return Ok((
            nex_engine::neon_arena(),
            "Neon Arena".to_string(),
            PathBuf::from("."),
        ));
    }
    let path = args.project.as_ref().expect("checked in parse_args");
    let json = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let (level, title) = level_from_project_json(&json)?;
    let base = path
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    Ok((level, title, base))
}

/// Resolve an asset path from the project file: relative paths are tried
/// against the project directory first, then the working directory.
fn resolve_asset_path(base: &Path, rel: &str) -> PathBuf {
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

fn preload_assets(renderer: &mut Renderer, scene: &Scene, base: &Path) {
    for (i, asset) in scene.assets.iter().enumerate() {
        let path = resolve_asset_path(base, &asset.path);
        // Cooked (.nexmesh) assets carry their LOD chain; glTF loads raw.
        if path.extension().is_some_and(|e| e == "nexmesh") {
            match nex_engine::read_mesh(&path) {
                Ok(levels) => {
                    renderer.preload_asset_levels(i as u32, &levels);
                }
                Err(e) => {
                    eprintln!(
                        "nex-player: warning: asset '{}' failed to load: {e}",
                        asset.name
                    );
                }
            }
            continue;
        }
        match nex_engine::gltf_import::load(&path) {
            Ok(data) => {
                renderer.preload_asset(i as u32, &data);
            }
            Err(e) => {
                eprintln!(
                    "nex-player: warning: asset '{}' failed to load: {e}",
                    asset.name
                );
            }
        }
    }
}

/// Start looping spatial voices for entities that carry a `sound` path.
/// Missing files warn and are skipped — a broken sound never blocks a run.
fn start_scene_sounds(
    scene: &Scene,
    base: &Path,
    audio: &nex_audio::SharedMixer,
) -> Vec<nex_audio::VoiceId> {
    let Ok(mut mixer) = audio.lock() else {
        return Vec::new();
    };
    let mut voices = Vec::new();
    for entity in &scene.entities {
        let Some(sound) = &entity.sound else { continue };
        if !entity.visible {
            continue;
        }
        let path = resolve_asset_path(base, sound);
        match mixer.register_wav(&path) {
            Ok(clip) => {
                if let Some(v) = mixer.play(
                    clip,
                    nex_audio::PlayOptions {
                        volume: 0.9,
                        position: Some(entity.transform.position),
                        looping: true,
                        ..Default::default()
                    },
                ) {
                    voices.push(v);
                }
            }
            Err(e) => eprintln!("nex-player: warning: sound for '{}': {e}", entity.name),
        }
    }
    voices
}

fn spawn_collect_burst(particles: &mut Vec<Particle>, at: Vec3) {
    for i in 0..22u32 {
        let angle = (i as f32) * 2.39996; // golden-angle spread
        let speed = 1.2 + (i % 5) as f32 * 0.35;
        particles.push(Particle {
            position: at,
            velocity: Vec3::new(
                angle.cos() * speed,
                1.5 + (i % 4) as f32 * 0.5,
                angle.sin() * speed,
            ),
            color: [0.25, 1.4, 1.9],
            size: 0.09 + (i % 3) as f32 * 0.035,
            life: 0.55 + (i % 4) as f32 * 0.12,
            max_life: 0.55 + (i % 4) as f32 * 0.12,
        });
    }
}

struct PlayerApp {
    args: PlayerArgs,
    save_path: PathBuf,
    title: String,
    base_dir: PathBuf,
    scene: Scene,
    session: GameSession,
    camera: Camera,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    keys: HashSet<KeyCode>,
    jump_queued: bool,
    pointer_locked: bool,
    particles: Vec<Particle>,
    gamepad: Option<nex_engine::Gamepad>,
    audio: nex_audio::SharedMixer,
    audio_stream: Option<nex_audio::OutputStream>,
    audio_collect: Option<nex_audio::ClipId>,
    audio_trigger: Option<nex_audio::ClipId>,
    audio_win: Option<nex_audio::ClipId>,
    audio_volume: f32,
    audio_muted: bool,
    last_frame: Instant,
    frames: u32,
    screenshot_done: bool,
}

impl PlayerApp {
    fn set_cursor(&mut self, locked: bool) {
        let Some(window) = self.window.clone() else {
            self.pointer_locked = false;
            return;
        };
        if locked {
            let mut grabbed = window.set_cursor_grab(CursorGrabMode::Locked).is_ok();
            if !grabbed {
                grabbed = window.set_cursor_grab(CursorGrabMode::Confined).is_ok();
            }
            self.pointer_locked = grabbed;
            window.set_cursor_visible(!grabbed);
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.pointer_locked = false;
        }
    }

    fn save_game(&mut self) {
        let data = self.session.snapshot(&self.scene);
        match nex_engine::write_save(&self.save_path, &data) {
            Ok(()) => println!("nex-player: game saved ({})", self.save_path.display()),
            Err(e) => eprintln!("nex-player: save failed: {e}"),
        }
    }

    fn load_game(&mut self) {
        match nex_engine::read_save(&self.save_path) {
            Ok(data) => match self.session.restore(&data, &mut self.scene) {
                Ok(()) => println!("nex-player: game loaded ({})", self.save_path.display()),
                Err(e) => eprintln!("nex-player: load failed: {e}"),
            },
            Err(e) => eprintln!("nex-player: no game to load: {e}"),
        }
    }

    fn input(&self) -> PlayerInput {
        let bindings = &self.scene.world.key_bindings;
        let held = |field: &str| bindings.code(field).is_some_and(|c| self.keys.contains(&c));
        let held_code = |c: KeyCode| self.keys.contains(&c);
        // Arrow keys always supplement the bound movement keys.
        let f = (held("forward") || held_code(KeyCode::ArrowUp)) as i32
            - (held("back") || held_code(KeyCode::ArrowDown)) as i32;
        let r = (held("right") || held_code(KeyCode::ArrowRight)) as i32
            - (held("left") || held_code(KeyCode::ArrowLeft)) as i32;
        PlayerInput {
            move_forward: f as f32,
            move_right: r as f32,
            sprint: held("sprint")
                || held_code(KeyCode::ShiftLeft)
                || held_code(KeyCode::ShiftRight),
            jump_pressed: self.jump_queued,
        }
    }

    fn toggle_pause(&mut self) {
        self.session.toggle_pause();
        let locked = self.session.phase == GamePhase::Playing;
        if let Ok(mut mixer) = self.audio.lock() {
            mixer.set_muted(!locked || self.audio_muted);
            mixer.set_master_volume(self.audio_volume);
        }
        self.set_cursor(locked);
    }

    fn update_title(&self) {
        let Some(window) = &self.window else { return };
        let s = &self.session;
        let state = match s.phase {
            GamePhase::Playing => String::new(),
            GamePhase::Paused => " · paused (P)".to_string(),
            GamePhase::Won => format!(" · won in {:.2}s (R)", s.final_time.unwrap_or(s.elapsed)),
        };
        let deaths = if s.deaths > 0 {
            format!(" · deaths {}", s.deaths)
        } else {
            String::new()
        };
        window.set_title(&format!(
            "{} — pickups {}/{} · time {:.1}s · score {}{}{}",
            self.title,
            s.collected_count(),
            s.total_count(),
            s.final_time.unwrap_or(s.elapsed),
            s.collected_count() * 100,
            deaths,
            state
        ));
    }

    fn render_frame(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let dt = self.last_frame.elapsed().as_secs_f32().clamp(0.0, 0.05);
        self.last_frame = Instant::now();

        let mut input = self.input();
        self.jump_queued = false;
        if let Some(pad) = self.gamepad.as_mut() {
            let frame = pad.poll();
            input.move_forward = (input.move_forward + frame.input.move_forward).clamp(-1.0, 1.0);
            input.move_right = (input.move_right + frame.input.move_right).clamp(-1.0, 1.0);
            input.sprint |= frame.input.sprint;
            input.jump_pressed |= frame.input.jump_pressed;
            if frame.pause_pressed {
                self.toggle_pause();
            }
            self.session
                .player
                .add_look_degrees(frame.look_deg_per_sec.0 * dt, frame.look_deg_per_sec.1 * dt);
        }
        let events = self.session.update(dt, input, &mut self.scene);
        if let Ok(mut mixer) = self.audio.lock() {
            let p = &self.session.player;
            mixer.set_listener(p.eye_position(), p.forward());
        }
        for pos in &events.collected_positions {
            spawn_collect_burst(&mut self.particles, *pos);
            if let (Some(clip), Ok(mut mixer)) = (self.audio_collect, self.audio.lock()) {
                let _ = mixer.play(
                    clip,
                    nex_audio::PlayOptions {
                        volume: 0.8,
                        position: Some(*pos),
                        ..Default::default()
                    },
                );
            }
        }
        for text in &events.script_prints {
            println!("script: {text}");
        }
        for (name, pitch) in &events.script_sounds {
            if let Some(pos) = self
                .scene
                .entities
                .iter()
                .find(|e| &e.name == name)
                .map(|e| e.transform.position)
                && let (Some(clip), Ok(mut mixer)) = (self.audio_collect, self.audio.lock())
            {
                let _ = mixer.play(
                    clip,
                    nex_audio::PlayOptions {
                        volume: 0.8,
                        position: Some(pos),
                        pitch: *pitch,
                        ..Default::default()
                    },
                );
            }
        }
        if events.hazard_hit {
            let pos = self.session.player.eye_position();
            spawn_collect_burst(&mut self.particles, pos);
            if let (Some(clip), Ok(mut mixer)) = (self.audio_trigger, self.audio.lock()) {
                let _ = mixer.play(clip, nex_audio::PlayOptions::default());
            }
        }
        for idx in &events.trigger_entered {
            if let Some(e) = self.scene.entities.get(*idx) {
                let pos = e.transform.position;
                spawn_collect_burst(&mut self.particles, pos);
                if let (Some(clip), Ok(mut mixer)) = (self.audio_trigger, self.audio.lock()) {
                    let _ = mixer.play(
                        clip,
                        nex_audio::PlayOptions {
                            volume: 0.8,
                            position: Some(pos),
                            ..Default::default()
                        },
                    );
                }
            }
        }
        if events.just_won {
            if let (Some(clip), Ok(mut mixer)) = (self.audio_win, self.audio.lock()) {
                let _ = mixer.play(clip, nex_audio::PlayOptions::default());
            }
            self.set_cursor(false);
        }

        // Simple burst integration (gravity + lifetime fade).
        for p in &mut self.particles {
            p.velocity.y -= 4.0 * dt;
            p.position += p.velocity * dt;
            p.life -= dt;
        }
        self.particles.retain(|p| p.life > 0.0);

        let player = &self.session.player;
        self.camera
            .set_first_person(player.eye_position(), player.yaw_deg, player.pitch_deg);
        let sprinting =
            player.is_sprinting() && player.horizontal_speed() > 0.5 && player.body.grounded;
        let target_fov = if sprinting { 82.0 } else { 75.0 };
        self.camera.fov_deg += (target_fov - self.camera.fov_deg) * (dt * 8.0).min(1.0);

        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let output = match renderer.surface.get_current_texture() {
            Ok(o) => o,
            Err(_) => {
                window.request_redraw();
                return;
            }
        };
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("nex-player frame"),
            });
        let rect = ViewportRect {
            x: 0.0,
            y: 0.0,
            width: renderer.config.width as f32,
            height: renderer.config.height as f32,
        };
        renderer.draw_scene(
            &mut encoder,
            &view,
            &self.scene,
            &self.camera,
            rect,
            &self.particles,
        );

        // Engine HUD text (no editor UI in the standalone player).
        {
            let s = &self.session;
            let elapsed = s.final_time.unwrap_or(s.elapsed);
            let mut progress = format!(
                "PICKUPS {}/{} · TIME {:.1}S · SCORE {}",
                s.collected_count(),
                s.total_count(),
                elapsed,
                s.collected_count() * 100
            );
            if s.deaths > 0 {
                progress.push_str(&format!(" · DEATHS {}", s.deaths));
            }
            let b = &self.scene.world.key_bindings;
            let lbl = |f: &str| nex_engine::binding_label(b.get(f).unwrap_or("?"));
            let hint = format!(
                "MOVE {} · SPRINT {} · JUMP {} · PAUSE {} · RESTART {} · SAVE {} · LOAD {} · PAD OK",
                lbl("forward"),
                lbl("sprint"),
                lbl("jump"),
                lbl("pause"),
                lbl("restart"),
                lbl("save"),
                lbl("load")
            );
            let mut hud = vec![
                nex_engine::HudLine::new(self.title.to_uppercase(), 12.0, 10.0, 2.0)
                    .with_color([1.0, 1.0, 1.0, 0.95]),
                nex_engine::HudLine::new(progress, 12.0, 34.0, 1.75)
                    .with_color([0.85, 0.92, 1.0, 0.95]),
                nex_engine::HudLine::new(hint, 12.0, rect.height - 28.0, 1.5)
                    .with_color([0.7, 0.78, 0.88, 0.8]),
            ];
            let center = |text: &str, scale: f32, y: f32, color: [f32; 4]| {
                let w = nex_engine::hud::text_width(text, scale);
                nex_engine::HudLine::new(text.to_string(), (rect.width - w) * 0.5, y, scale)
                    .with_color(color)
            };
            match s.phase {
                nex_engine::GamePhase::Paused => {
                    hud.push(center(
                        "PAUSED",
                        4.0,
                        rect.height * 0.5 - 16.0,
                        [1.0, 1.0, 1.0, 0.95],
                    ));
                }
                nex_engine::GamePhase::Won => {
                    hud.push(center(
                        "LEVEL COMPLETE",
                        4.0,
                        rect.height * 0.5 - 32.0,
                        [0.55, 1.0, 0.85, 0.95],
                    ));
                    hud.push(center(
                        &format!("TIME {elapsed:.2}S · SCORE {}", s.collected_count() * 100),
                        2.0,
                        rect.height * 0.5 + 8.0,
                        [1.0, 1.0, 1.0, 0.9],
                    ));
                }
                nex_engine::GamePhase::Playing => {}
            }
            renderer.draw_hud(&mut encoder, &view, &hud);
        }

        renderer.queue.submit(std::iter::once(encoder.finish()));
        renderer.poll_gpu_times();

        // Screenshot after submit (queue order guarantees the copy runs
        // after the scene passes) but before present.
        if let Some(path) = &self.args.screenshot
            && !self.screenshot_done
        {
            self.screenshot_done = true;
            let mut buf = Vec::new();
            let (w, h) = renderer.read_texture(&output.texture, &mut buf);
            if let Some(img) = image::RgbaImage::from_raw(w, h, buf) {
                let _ = img.save(path);
                println!("screenshot: {}", path.display());
            }
        }

        output.present();

        self.frames += 1;
        let stats = renderer.stats;
        if self.frames.is_multiple_of(15) {
            self.update_title();
        }
        if let Some(limit) = self.args.smoke_frames
            && self.frames >= limit
        {
            println!(
                "player smoke: {} frames, {} draws, {} triangles, {} entities, {} assets, \
cpu {:.2}ms, gpu {:.2}ms (scene {:.2} ssao {:.2} bloom {:.2} fxaa {:.2}), \
pickups {}/{}, {:.2}s, {:?}",
                self.frames,
                stats.draw_calls,
                stats.triangles,
                self.scene.entities.len(),
                self.scene.assets.len(),
                stats.cpu_ms,
                stats.gpu_total_ms(),
                stats.gpu_scene_ms,
                stats.gpu_ssao_ms,
                stats.gpu_bloom_ms,
                stats.gpu_fxaa_ms,
                self.session.collected_count(),
                self.session.total_count(),
                self.session.final_time.unwrap_or(self.session.elapsed),
                self.session.phase,
            );
            std::process::exit(0);
        }
        window.request_redraw();
    }
}

impl ApplicationHandler for PlayerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!("{} — Nex Player", self.title))
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(event_loop.create_window(attrs).unwrap());
        self.window = Some(window.clone());

        let mut renderer = match pollster::block_on(Renderer::new(window.clone())) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("nex-player: failed to create renderer: {e}");
                event_loop.exit();
                return;
            }
        };
        if self.args.novsync {
            renderer.set_vsync(false);
        }
        if self.args.nofxaa {
            renderer.fxaa = false;
        }
        if let Some(v) = self.args.ssao {
            renderer.ssao = v;
        }
        if let Some(v) = self.args.exposure {
            renderer.exposure = v;
        }
        if let Some(v) = self.args.bloom {
            renderer.bloom = v;
        }
        renderer.set_grid(false);
        preload_assets(&mut renderer, &self.scene, &self.base_dir.clone());
        self.renderer = Some(renderer);

        // Audio is best-effort: no device (headless CI) means a silent run.
        self.audio_stream = nex_audio::open_output(&self.audio);
        if self.audio_stream.is_none() {
            eprintln!("nex-player: no audio output device — running silent");
        }

        let player = &self.session.player;
        self.camera
            .set_first_person(player.eye_position(), player.yaw_deg, player.pitch_deg);
        self.camera.fov_deg = 75.0;
        self.set_cursor(true);
        self.last_frame = Instant::now();
        println!(
            "nex-player: {} — WASD move · Shift sprint · Space jump · mouse look · P pause · R restart · F6 save · F8 load · Esc quit",
            self.title
        );
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                match event.state {
                    ElementState::Pressed => {
                        self.keys.insert(code);
                        let b = self.scene.world.key_bindings.clone();
                        if code == KeyCode::Escape {
                            event_loop.exit();
                        } else if b.code("jump") == Some(code) {
                            self.jump_queued = true;
                        } else if b.code("pause") == Some(code) {
                            self.toggle_pause();
                        } else if b.code("save") == Some(code) {
                            self.save_game();
                        } else if b.code("load") == Some(code) {
                            self.load_game();
                        } else if b.code("restart") == Some(code) {
                            self.session.reset(&mut self.scene);
                            self.set_cursor(true);
                        }
                    }
                    ElementState::Released => {
                        self.keys.remove(&code);
                    }
                }
            }
            WindowEvent::RedrawRequested => self.render_frame(),
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: DeviceId,
        event: DeviceEvent,
    ) {
        if self.pointer_locked
            && self.session.phase == GamePhase::Playing
            && let DeviceEvent::MouseMotion { delta } = event
        {
            self.session.player.add_look(delta.0 as f32, delta.1 as f32);
        }
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return;
    }
    let args = match parse_args(argv.into_iter()) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("nex-player: {e}\n\n{USAGE}");
            std::process::exit(2);
        }
    };
    let (level, title, base_dir) = match load_level(&args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("nex-player: {e}");
            std::process::exit(1);
        }
    };
    let mut scene = level.scene.clone();
    let mut session = GameSession::from_level(level);

    let save_path = args
        .save_file
        .clone()
        .unwrap_or_else(|| match &args.project {
            Some(p) => p.with_extension("save.json"),
            None => PathBuf::from("neon-arena.save.json"),
        });
    if !args.ignore_save && save_path.exists() {
        match nex_engine::read_save(&save_path) {
            Ok(data) => match session.restore(&data, &mut scene) {
                Ok(()) => println!("nex-player: save loaded ({})", save_path.display()),
                Err(e) => eprintln!("nex-player: save ignored: {e}"),
            },
            Err(e) => eprintln!("nex-player: save ignored: {e}"),
        }
    }

    // Audio: project world settings, overridden by CLI flags.
    let audio_volume = args.volume.unwrap_or(scene.world.audio_volume);
    let audio_muted = args.mute || scene.world.audio_muted;
    let audio = nex_audio::Mixer::shared(48_000);
    let (audio_collect, audio_trigger, audio_win) = {
        let mut mixer = audio.lock().unwrap();
        mixer.set_master_volume(audio_volume);
        mixer.set_muted(audio_muted);
        let collect = mixer.register_clip(nex_audio::synth_tone(880.0, 140, 48_000, 0.7));
        let trigger = mixer.register_clip(nex_audio::synth_tone(330.0, 160, 48_000, 0.7));
        let win = mixer.register_clip(nex_audio::synth_melody(
            &[(523.0, 120), (659.0, 120), (784.0, 120), (1047.0, 320)],
            48_000,
            0.7,
        ));
        (Some(collect), Some(trigger), Some(win))
    };
    let _scene_voices = start_scene_sounds(&scene, &base_dir, &audio);
    let mut camera = Camera::default();
    let player = &session.player;
    camera.set_first_person(player.eye_position(), player.yaw_deg, player.pitch_deg);
    camera.fov_deg = 75.0;

    let mut app = PlayerApp {
        args,
        save_path,
        title,
        base_dir,
        scene,
        session,
        camera,
        window: None,
        renderer: None,
        keys: HashSet::new(),
        jump_queued: false,
        pointer_locked: false,
        particles: Vec::new(),
        gamepad: nex_engine::Gamepad::new(),
        audio,
        audio_stream: None,
        audio_collect,
        audio_trigger,
        audio_win,
        audio_volume,
        audio_muted,
        last_frame: Instant::now(),
        frames: 0,
        screenshot_done: false,
    };
    let event_loop = EventLoop::new().unwrap();
    event_loop.run_app(&mut app).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_arena_and_project() {
        let a = parse_args(["--arena".to_string()].into_iter()).unwrap();
        assert!(a.arena);
        assert!(a.project.is_none());

        let a = parse_args(
            [
                "game.nexproj",
                "--smoke",
                "30",
                "--ssao",
                "0",
                "--novsync",
                "--mute",
                "--volume",
                "0.25",
            ]
            .iter()
            .map(|s| s.to_string()),
        )
        .unwrap();
        assert_eq!(a.project, Some(PathBuf::from("game.nexproj")));
        assert_eq!(a.smoke_frames, Some(30));
        assert_eq!(a.ssao, Some(0.0));
        assert!(a.novsync);
        assert!(a.mute);
        assert_eq!(a.volume, Some(0.25));
    }

    #[test]
    fn parse_rejects_unknown_missing_and_duplicate() {
        assert!(parse_args(["--bogus".to_string()].into_iter()).is_err());
        assert!(parse_args(["--smoke".to_string()].into_iter()).is_err());
        assert!(parse_args(["--ssao".to_string(), "x".to_string()].into_iter()).is_err());
        assert!(
            parse_args(["a.nexproj".to_string(), "b.nexproj".to_string()].into_iter()).is_err()
        );
        assert!(parse_args(std::iter::empty()).is_err());
    }

    #[test]
    fn scene_sounds_start_looping_voices() {
        // Minimal PCM16 mono WAV written by hand.
        let dir =
            std::env::temp_dir().join(format!("nex-player-sound-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut bytes = Vec::new();
        bytes.extend(b"RIFF");
        bytes.extend(36u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(48_000u32.to_le_bytes());
        bytes.extend(96_000u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(4u32.to_le_bytes());
        bytes.extend(0i16.to_le_bytes());
        bytes.extend(1000i16.to_le_bytes());
        std::fs::write(dir.join("tone.wav"), &bytes).unwrap();

        let mut scene = Scene::demo();
        scene.entities[0].sound = Some("tone.wav".to_string());
        scene.entities[1].sound = Some("missing.wav".to_string());
        let audio = nex_audio::Mixer::shared(48_000);
        let voices = start_scene_sounds(&scene, &dir, &audio);
        assert_eq!(voices.len(), 1, "only the loadable sound starts");
        assert_eq!(audio.lock().unwrap().voice_count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn project_json_compiles_to_level() {
        let mut scene = Scene::demo();
        scene.entities[0].gameplay = nex_engine::GameplayRole::PlayerStart;
        scene.entities[1].gameplay = nex_engine::GameplayRole::Pickup;
        let (level, title) = level_from_project_json(&scene.save_json()).unwrap();
        assert_eq!(title, "Untitled");
        assert_eq!(level.collectibles.len(), 1);
        assert_eq!(level.spawn_feet, nex_engine::math::Vec3::ZERO);
        assert!(level_from_project_json("{not json").is_err());
    }
}

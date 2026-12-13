//! First-person game mode: swaps the editor scene for the neon arena, runs
//! the player controller and draws the in-game HUD.

use super::*;
use egui::{Align2, Color32, FontId, Rect, Stroke};
use nex_engine::{GamePhase, GameSession, PlayerInput};
use winit::window::CursorGrabMode;

impl App {
    /// Play the current editor scene: build its level from gameplay tags
    /// (spawn marker, pickups, colliders) and stash the authoring scene.
    pub(crate) fn enter_scene_play(&mut self) {
        if self.game_mode {
            return;
        }
        let level = nex_engine::GameLevel::from_scene(&self.scene);
        let title = if level.scene.name.trim().is_empty() {
            "Untitled Scene".to_string()
        } else {
            level.scene.name.clone()
        };
        self.begin_game(level, title);
    }

    /// Enter the bundled Neon Arena demo. The editor scene is stashed and
    /// restored on exit, so playtesting never destroys work in progress.
    pub(crate) fn enter_game_mode(&mut self) {
        if self.game_mode {
            return;
        }
        self.begin_game(nex_engine::neon_arena(), "Neon Arena".to_string());
    }

    fn begin_game(&mut self, level: nex_engine::GameLevel, title: String) {
        self.pending_snapshot = None;
        self.pre_game_scene = Some(self.scene.clone());
        self.scene = level.scene.clone();
        self.game_session = Some(GameSession::from_level(level));
        self.game_mode = true;
        self.game_title = title;
        self.playing = false;
        self.edit_mode = false;
        self.drag = None;
        self.mesh_drag = None;
        self.box_select_start = None;
        self.mesh_selection.clear();
        self.scene.selected = None;
        self.show_hierarchy = false;
        self.show_inspector = false;
        self.show_assets = false;
        self.show_console = false;
        self.show_world = false;
        self.show_ai = false;
        self.show_materials = false;
        self.show_uv = false;
        self.show_timeline = false;
        self.show_statemachine = false;
        self.show_blueprint = false;
        self.show_modifiers = false;
        self.show_sculpt = false;
        self.show_shapekeys = false;
        self.show_paint = false;
        self.show_retopo = false;
        self.show_nla = false;
        self.show_profiler = false;
        self.show_particles = false;
        self.show_physics = false;

        self.particles.emitter = nex_engine::Emitter::default();
        self.particles.emitter.rate = 0.0;
        self.particles.emitter.gravity = -4.0;
        self.particles.emitter.drag = 0.2;
        if let Some(r) = self.renderer.as_mut() {
            r.set_grid(false);
        }
        if let Some(session) = &self.game_session {
            self.particles.emitter.position =
                session.player.feet_position() + Vec3::new(0.0, 1.0, 0.0);
            self.camera.set_first_person(
                session.player.eye_position(),
                session.player.yaw_deg,
                session.player.pitch_deg,
            );
            self.camera.fov_deg = 75.0;
        }
        self.set_game_cursor(true);
        self.audio_begin();
        self.log(
            Level::Info,
            format!(
                "Play mode: {} — WASD move · Shift sprint · Space jump · \
                 mouse look · P pause · R restart · F6 save · F8 load · Esc exit",
                self.game_title
            ),
        );
    }

    /// Push the scene's audio settings (master volume / mute) into the mixer.
    pub(crate) fn apply_audio_settings(&self) {
        if let Ok(mut mixer) = self.audio.lock() {
            mixer.set_master_volume(self.scene.world.audio_volume);
            mixer.set_muted(self.scene.world.audio_muted);
        }
    }

    /// Register synth SFX once and start looping spatial sounds for entities
    /// that carry a `sound` path in the played scene.
    fn audio_begin(&mut self) {
        self.audio_stop_scene();
        self.apply_audio_settings();
        let base = self
            .project_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let mut to_start: Vec<(std::path::PathBuf, Vec3)> = Vec::new();
        for entity in &self.scene.entities {
            let Some(sound) = &entity.sound else { continue };
            if !entity.visible {
                continue;
            }
            let rel = std::path::Path::new(sound);
            let resolved = if rel.is_absolute() {
                rel.to_path_buf()
            } else {
                let joined = base.join(rel);
                if joined.exists() {
                    joined
                } else {
                    rel.to_path_buf()
                }
            };
            to_start.push((resolved, entity.transform.position));
        }
        let Ok(mut mixer) = self.audio.lock() else {
            return;
        };
        if self.audio_collect.is_none() {
            self.audio_collect =
                Some(mixer.register_clip(nex_audio::synth_tone(880.0, 140, 48_000, 0.7)));
        }
        if self.audio_trigger.is_none() {
            self.audio_trigger =
                Some(mixer.register_clip(nex_audio::synth_tone(330.0, 160, 48_000, 0.7)));
        }
        if self.audio_win.is_none() {
            self.audio_win = Some(mixer.register_clip(nex_audio::synth_melody(
                &[(523.0, 120), (659.0, 120), (784.0, 120), (1047.0, 320)],
                48_000,
                0.7,
            )));
        }
        let mut errors: Vec<String> = Vec::new();
        for (path, pos) in to_start {
            let clip = match self.sound_clips.get(&path) {
                Some(id) => *id,
                None => match mixer.register_wav(&path) {
                    Ok(id) => {
                        self.sound_clips.insert(path.clone(), id);
                        id
                    }
                    Err(e) => {
                        errors.push(format!("Sound '{}': {e}", path.display()));
                        continue;
                    }
                },
            };
            if let Some(voice) = mixer.play(
                clip,
                nex_audio::PlayOptions {
                    volume: 0.9,
                    position: Some(pos),
                    looping: true,
                    ..Default::default()
                },
            ) {
                self.scene_audio_voices.push(voice);
            }
        }
        drop(mixer);
        for e in errors {
            self.log(Level::Warn, e);
        }
    }

    fn audio_stop_scene(&mut self) {
        if let Ok(mut mixer) = self.audio.lock() {
            for voice in self.scene_audio_voices.drain(..) {
                mixer.stop(voice);
            }
        } else {
            self.scene_audio_voices.clear();
        }
    }

    fn audio_play_collect(&self, at: Vec3) {
        let (Some(clip), Ok(mut mixer)) = (self.audio_collect, self.audio.lock()) else {
            return;
        };
        let _ = mixer.play(
            clip,
            nex_audio::PlayOptions {
                volume: 0.8,
                position: Some(at),
                ..Default::default()
            },
        );
    }

    fn audio_play_trigger(&self, at: Vec3) {
        let (Some(clip), Ok(mut mixer)) = (self.audio_trigger, self.audio.lock()) else {
            return;
        };
        let _ = mixer.play(
            clip,
            nex_audio::PlayOptions {
                volume: 0.8,
                position: Some(at),
                ..Default::default()
            },
        );
    }

    /// Save file next to the project (`<project>.save.json`).
    fn save_path(&self) -> std::path::PathBuf {
        self.project_path.with_extension("save.json")
    }

    fn save_game(&mut self) {
        let Some(session) = &self.game_session else {
            return;
        };
        let data = session.snapshot(&self.scene);
        let path = self.save_path();
        match nex_engine::write_save(&path, &data) {
            Ok(()) => self.log(Level::Info, format!("Game saved ({})", path.display())),
            Err(e) => self.log(Level::Error, format!("Save failed: {e}")),
        }
    }

    fn load_game(&mut self) {
        let path = self.save_path();
        match nex_engine::read_save(&path) {
            Ok(data) => {
                let Some(session) = self.game_session.as_mut() else {
                    return;
                };
                match session.restore(&data, &mut self.scene) {
                    Ok(()) => self.log(Level::Info, format!("Game loaded ({})", path.display())),
                    Err(e) => self.log(Level::Error, format!("Load failed: {e}")),
                }
            }
            Err(e) => self.log(Level::Warn, format!("No game to load: {e}")),
        }
    }

    fn audio_play_win(&self) {
        let (Some(clip), Ok(mut mixer)) = (self.audio_win, self.audio.lock()) else {
            return;
        };
        let _ = mixer.play(clip, nex_audio::PlayOptions::default());
    }

    pub(crate) fn exit_game_mode(&mut self) {
        if !self.game_mode {
            return;
        }
        self.audio_stop_scene();
        self.game_mode = false;
        self.game_session = None;
        self.game_title.clear();
        self.particles.emitter = nex_engine::Emitter::default();
        if let Some(r) = self.renderer.as_mut() {
            r.set_grid(true);
        }
        self.set_game_cursor(false);
        if let Some(previous) = self.pre_game_scene.take() {
            self.pending_snapshot = None;
            self.scene = previous;
        }
        self.camera = Camera::default();
        self.show_hierarchy = true;
        self.show_inspector = true;
        self.show_assets = true;
        self.show_console = true;
        self.show_world = true;
        self.log(Level::Info, "Game mode stopped — editor scene restored");
    }

    pub(crate) fn toggle_game_mode(&mut self) {
        if self.game_mode {
            self.exit_game_mode();
        } else {
            self.enter_game_mode();
        }
    }

    /// Grab/release the OS cursor for mouse-look. `Locked` gives true
    /// relative motion; platforms that refuse it fall back to `Confined`
    /// (the viewport's right-drag look then takes over).
    pub(crate) fn set_game_cursor(&mut self, locked: bool) {
        let Some(window) = self.window.clone() else {
            self.game_pointer_locked = false;
            return;
        };
        if locked {
            let mut grabbed = window.set_cursor_grab(CursorGrabMode::Locked).is_ok();
            self.game_pointer_locked = grabbed;
            if !grabbed {
                grabbed = window.set_cursor_grab(CursorGrabMode::Confined).is_ok();
            }
            window.set_cursor_visible(!grabbed);
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.game_pointer_locked = false;
        }
    }

    /// Per-frame game update: input, fixed-step simulation, pickup bursts
    /// and the first-person camera (with a sprint FOV kick).
    pub(crate) fn update_game_mode(&mut self, dt: f32) {
        let (input, restart, pause, save, load) = self.egui_ctx.input(|i| {
            let f = (i.key_down(egui::Key::W) || i.key_down(egui::Key::ArrowUp)) as i32
                - (i.key_down(egui::Key::S) || i.key_down(egui::Key::ArrowDown)) as i32;
            let r = (i.key_down(egui::Key::D) || i.key_down(egui::Key::ArrowRight)) as i32
                - (i.key_down(egui::Key::A) || i.key_down(egui::Key::ArrowLeft)) as i32;
            (
                PlayerInput {
                    move_forward: f as f32,
                    move_right: r as f32,
                    sprint: i.modifiers.shift,
                    jump_pressed: i.key_pressed(egui::Key::Space),
                },
                i.key_pressed(egui::Key::R),
                i.key_pressed(egui::Key::P),
                i.key_pressed(egui::Key::F6),
                i.key_pressed(egui::Key::F8),
            )
        });

        if restart && let Some(session) = self.game_session.as_mut() {
            session.reset(&mut self.scene);
            self.set_game_cursor(true);
            self.log(Level::Info, "Run restarted");
        }
        if pause && let Some(session) = self.game_session.as_mut() {
            session.toggle_pause();
            match session.phase {
                GamePhase::Paused => {
                    self.set_game_cursor(false);
                    if let Ok(mut mixer) = self.audio.lock() {
                        mixer.set_muted(true);
                    }
                    self.log(Level::Info, "Paused — P to resume, Esc to exit");
                }
                GamePhase::Playing => {
                    self.set_game_cursor(true);
                    self.apply_audio_settings();
                    self.log(Level::Info, "Resumed");
                }
                GamePhase::Won => {}
            }
        }

        if save {
            self.save_game();
        }
        if load {
            self.load_game();
        }

        let (events, won_time, eye, yaw_deg, pitch_deg, sprinting, forward) = {
            let Some(session) = self.game_session.as_mut() else {
                return;
            };
            let events = session.update(dt, input, &mut self.scene);
            let won_time = events
                .just_won
                .then(|| session.final_time.unwrap_or(session.elapsed));
            let player = &session.player;
            (
                events,
                won_time,
                player.eye_position(),
                player.yaw_deg,
                player.pitch_deg,
                player.is_sprinting() && player.horizontal_speed() > 0.5 && player.body.grounded,
                player.forward(),
            )
        };
        if let Ok(mut mixer) = self.audio.lock() {
            mixer.set_listener(eye, forward);
        }
        for pos in &events.collected_positions {
            self.spawn_collect_burst(*pos);
            self.audio_play_collect(*pos);
        }
        for text in &events.script_prints {
            self.log(Level::Info, format!("[script] {text}"));
        }
        for name in &events.script_sounds {
            if let Some(pos) = self
                .scene
                .entities
                .iter()
                .find(|e| &e.name == name)
                .map(|e| e.transform.position)
            {
                self.audio_play_collect(pos);
            }
        }
        if events.hazard_hit {
            self.spawn_collect_burst(eye);
            self.audio_play_trigger(eye);
            self.log(Level::Warn, "Hazard hit — returned to spawn");
        }
        for idx in &events.trigger_entered {
            if let Some(e) = self.scene.entities.get(*idx) {
                let pos = e.transform.position;
                self.audio_play_trigger(pos);
            }
        }
        if let Some(time) = won_time {
            self.audio_play_win();
            self.set_game_cursor(false);
            self.log(
                Level::Info,
                format!("Level complete in {time:.2}s — R to run again"),
            );
        }

        self.camera.set_first_person(eye, yaw_deg, pitch_deg);
        let target_fov = if sprinting { 82.0 } else { 75.0 };
        let blend = (dt * 8.0).min(1.0);
        self.camera.fov_deg += (target_fov - self.camera.fov_deg) * blend;
    }

    fn spawn_collect_burst(&mut self, at: Vec3) {
        for i in 0..22u32 {
            let angle = (i as f32) * 2.39996; // golden angle spread
            let speed = 1.2 + (i % 5) as f32 * 0.35;
            self.particles.particles.push(nex_engine::Particle {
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

    /// In-game overlay: crosshair, score/timer, controls and end states.
    pub(crate) fn game_hud(&mut self, painter: &egui::Painter, rect: Rect) {
        let stats = self.renderer.as_ref().map(|r| r.stats).unwrap_or_default();
        let fps = self.fps();
        self.profiler.push(
            fps,
            self.last_dt_ms,
            stats.gpu_total_ms(),
            stats.draw_calls,
            stats.triangles,
            stats.culled_entities,
        );
        let Some(session) = &self.game_session else {
            return;
        };

        // Crosshair.
        let c = rect.center();
        let arm = 7.0;
        let gap = 3.0;
        let cross = Color32::from_rgba_unmultiplied(220, 245, 255, 210);
        for (a, b) in [
            (c + egui::vec2(-arm - gap, 0.0), c + egui::vec2(-gap, 0.0)),
            (c + egui::vec2(gap, 0.0), c + egui::vec2(arm + gap, 0.0)),
            (c + egui::vec2(0.0, -arm - gap), c + egui::vec2(0.0, -gap)),
            (c + egui::vec2(0.0, gap), c + egui::vec2(0.0, arm + gap)),
        ] {
            painter.line_segment([a, b], Stroke::new(1.5_f32, cross));
        }

        // Score / timer panel (top-left), sized to the longest line.
        let (p50, p99) = self.profiler.percentiles();
        let progress = if session.total_count() > 0 {
            format!(
                "pickups {}/{} · time {:.1}s · score {}",
                session.collected_count(),
                session.total_count(),
                session.elapsed,
                session.collected_count() * 100
            )
        } else {
            format!("sandbox · time {:.1}s", session.elapsed)
        };
        let progress = if session.deaths > 0 {
            format!("{progress} · deaths {}", session.deaths)
        } else {
            progress
        };
        let title = self.game_title.to_uppercase();
        let stats_line = format!(
            "{:.0} fps · frame {:.1}/{:.1} ms · cpu {:.1} · gpu {:.1} ms · {} draws",
            fps,
            p50,
            p99,
            stats.cpu_ms,
            stats.gpu_total_ms(),
            stats.draw_calls,
        );
        let longest = [title.len(), progress.len(), stats_line.len()]
            .into_iter()
            .max()
            .unwrap_or(0);
        // Monospace 13px is ~7.8pt/char; add padding and clamp to the window.
        let panel_w =
            ((longest as f32 * 8.0) + 24.0).clamp(340.0, (rect.width() - 20.0).max(340.0));
        let panel =
            Rect::from_min_size(rect.min + egui::vec2(10.0, 10.0), egui::vec2(panel_w, 92.0));
        painter.rect_filled(panel, 6.0, Color32::from_rgba_unmultiplied(7, 11, 19, 175));
        painter.text(
            panel.min + egui::vec2(10.0, 8.0),
            Align2::LEFT_TOP,
            format!("{title}\n{progress}\n{stats_line}"),
            FontId::monospace(13.0),
            Color32::from_rgba_unmultiplied(205, 230, 245, 235),
        );

        // Controls hint (bottom-left).
        painter.text(
            rect.min + egui::vec2(10.0, rect.height() - 34.0),
            Align2::LEFT_TOP,
            "WASD move · Shift sprint · Space jump · mouse look · P pause · R restart · F6 save · F8 load · Esc editor",
            FontId::proportional(12.5),
            Color32::from_rgba_unmultiplied(180, 200, 220, 190),
        );

        match session.phase {
            GamePhase::Paused => {
                let box_rect = Rect::from_center_size(c, egui::vec2(340.0, 110.0));
                painter.rect_filled(
                    box_rect,
                    8.0,
                    Color32::from_rgba_unmultiplied(7, 11, 19, 210),
                );
                painter.text(
                    box_rect.center() + egui::vec2(0.0, -22.0),
                    Align2::CENTER_CENTER,
                    "PAUSED",
                    FontId::proportional(28.0),
                    Color32::WHITE,
                );
                painter.text(
                    box_rect.center() + egui::vec2(0.0, 18.0),
                    Align2::CENTER_CENTER,
                    "P resume · R restart · Esc editor",
                    FontId::proportional(14.0),
                    Color32::from_gray(180),
                );
            }
            GamePhase::Won => {
                let time = session.final_time.unwrap_or(session.elapsed);
                let box_rect = Rect::from_center_size(c, egui::vec2(420.0, 140.0));
                painter.rect_filled(
                    box_rect,
                    8.0,
                    Color32::from_rgba_unmultiplied(7, 11, 19, 215),
                );
                painter.text(
                    box_rect.center() + egui::vec2(0.0, -32.0),
                    Align2::CENTER_CENTER,
                    "ARENA CLEAR",
                    FontId::proportional(32.0),
                    Color32::from_rgb(140, 255, 220),
                );
                painter.text(
                    box_rect.center() + egui::vec2(0.0, 8.0),
                    Align2::CENTER_CENTER,
                    format!(
                        "all {} pickups in {:.2}s — score {}",
                        session.total_count(),
                        time,
                        session.collected_count() * 100
                    ),
                    FontId::proportional(15.0),
                    Color32::WHITE,
                );
                painter.text(
                    box_rect.center() + egui::vec2(0.0, 38.0),
                    Align2::CENTER_CENTER,
                    "R run again · Esc editor",
                    FontId::proportional(13.0),
                    Color32::from_gray(180),
                );
            }
            GamePhase::Playing => {}
        }
    }
}

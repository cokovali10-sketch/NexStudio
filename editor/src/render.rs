//! Per-frame update + GPU frame rendering (scene, skinned meshes, egui overlay,
//! screenshot readback, smoke-mode exit).

use super::*;
use nex_engine::ViewportRect;
use std::time::Instant;

impl App {
    pub(crate) fn fps(&self) -> f32 {
        if self.fps_samples.is_empty() {
            return 0.0;
        }
        let sum: f32 = self.fps_samples.iter().sum();
        sum / self.fps_samples.len() as f32
    }

    /// Take the pre-edit snapshot once per continuous interaction. While a
    /// pointer drag or a focused widget keeps `interactive` true across
    /// frames, no fresh snapshot is taken after the first one was consumed,
    /// so the whole drag is a single undo step.
    pub(crate) fn begin_edit_frame(&mut self, interactive: bool) {
        if interactive && !self.edit_in_progress && self.pending_snapshot.is_none() {
            self.pending_snapshot = Some(self.scene.clone());
        }
        self.edit_in_progress = interactive;
    }

    /// Push the pending pre-edit snapshot if the scene changed since it was
    /// taken, otherwise keep it for the next frame (so a continuous edit or a
    /// long camera orbit costs one scene clone, not one per frame).
    pub(crate) fn commit_pending_snapshot(&mut self) {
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
    }

    pub(crate) fn render_frame(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32();
        self.last_frame = now;
        self.last_dt_ms = dt * 1000.0;
        if dt > 0.0 {
            self.fps_samples.push_back(1.0 / dt);
            if self.fps_samples.len() > 90 {
                self.fps_samples.pop_front();
            }
        }
        self.script_poll += dt;
        self.poll_script(false);
        self.poll_import_jobs();
        self.maybe_autosave();

        // --- Game mode or fly camera ---------------------------------------
        if self.game_mode {
            self.update_game_mode(dt);
        } else {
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
        }

        // --- Particles + animation ----------------------------------------
        self.particles.update(dt);
        self.physics.step_fixed(dt);
        if self.anim_state.playing {
            let prev_t = self.anim_state.time;
            if self.anim_state.advance(dt) {
                if let Some(clip) = self.anim_state.clip.clone() {
                    for label in clip.crossed_events(prev_t, self.anim_state.time) {
                        self.log(Level::Info, format!("[anim event] {label}"));
                    }
                }
                if let Some(t) = self.anim_state.sample()
                    && let Some(idx) = self.anim_state.target
                    && let Some(entity) = self.scene.entities.get_mut(idx)
                {
                    entity.transform = t;
                }
            }
        }

        let mut viewport = None;
        let ctx = self.egui_ctx.clone();
        let raw_input = self
            .egui_state
            .as_mut()
            .unwrap()
            .take_egui_input(self.window.as_ref().unwrap());

        // Snapshot before the UI runs so a frame of edits is a single undo step.
        // Cloning the whole scene is the editor's hottest cost, so a snapshot
        // is taken at most once per continuous edit: it is kept across frames
        // while the scene is unchanged (orbiting the camera, hovering, holding
        // a drag) and only replaced after it has been consumed by a change.
        // A frame counts as interactive when it can actually mutate the scene:
        // a press/key/text/wheel event, a pointer held from last frame, or a
        // focused widget. Pure pointer movement cannot edit anything.
        let pointer_was_down = ctx.input(|i| i.pointer.any_down());
        let widget_focused = ctx.memory(|m| m.focused()).is_some();
        let interactive = !self.game_mode
            && !self.anim_state.playing
            && (pointer_was_down
                || widget_focused
                || raw_input.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerButton { pressed: true, .. }
                            | egui::Event::Key { pressed: true, .. }
                            | egui::Event::Text(_)
                            | egui::Event::MouseWheel { .. }
                    )
                }));
        self.begin_edit_frame(interactive);
        let full_output = ctx.run(raw_input, |ctx| {
            if !self.game_mode {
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
            }
            viewport = self.ui_viewport(ctx);
            if !self.game_mode {
                self.ui_ai_window(ctx);
                self.ui_material_graph(ctx);
                self.ui_uv_editor(ctx);
                self.ui_timeline(ctx);
                self.ui_statemachine(ctx);
                self.ui_blueprint(ctx);
                self.ui_modifiers(ctx);
                self.ui_sculpt(ctx);
                self.ui_shapekeys(ctx);
                self.ui_paint(ctx);
                self.ui_retopo(ctx);
                self.ui_nla(ctx);
                self.ui_profiler(ctx);
                self.ui_particles(ctx);
                self.ui_physics(ctx);
                self.ui_palette(ctx);
            }
            self.toasts.draw(ctx);
        });

        self.commit_pending_snapshot();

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
        if self.show_skinned
            && let Some((mesh, skel)) = &self.skinned_demo
        {
            renderer.draw_skinned(&mut encoder, &view, &self.camera, vp_rect, mesh, skel);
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
        renderer.poll_gpu_times();

        // Screenshot: read back the frame before present.
        if let Some(path) = self.screenshot_path.clone()
            && self.frames == 0
        {
            let mut buf = Vec::new();
            let (w, h) = renderer.read_texture(&output.texture, &mut buf);
            if let Some(img) = image::RgbaImage::from_raw(w, h, buf) {
                let _ = img.save(&path);
                println!("screenshot: {}", path.display());
            }
        }

        output.present();

        if let Some(limit) = self.smoke_frames {
            self.frames += 1;
            if self.frames >= limit {
                let stats = renderer.stats;
                let (p50, p99) = self.profiler.percentiles();
                let game_info = self
                    .game_session
                    .as_ref()
                    .map(|s| {
                        format!(
                            ", game {}/{} pickups, {:.2}s, {:?}",
                            s.collected_count(),
                            s.total_count(),
                            s.final_time.unwrap_or(s.elapsed),
                            s.phase
                        )
                    })
                    .unwrap_or_default();
                println!(
                    "smoke: {} frames, {} draws, {} triangles, {} entities, {} assets, \
cpu {:.2}ms, gpu {:.2}ms (scene {:.2} ssao {:.2} bloom {:.2} fxaa {:.2}), frame p50 {:.2}ms p99 {:.2}ms{}",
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
                    p50,
                    p99,
                    game_info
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_snapshot_is_reused_until_the_scene_changes() {
        let mut app = App::new();
        app.pending_snapshot = Some(app.scene.clone());

        // Unchanged frame: the clone survives for the next frame.
        app.commit_pending_snapshot();
        assert!(app.pending_snapshot.is_some());
        assert!(app.undo.is_empty());

        // Edit: the pre-edit state is pushed exactly once.
        app.scene.entities[0].transform.position.x = 7.0;
        app.commit_pending_snapshot();
        assert_eq!(app.undo.len(), 1);
        assert_eq!(app.undo[0].entities[0].transform.position.x, 0.0);
        assert!(app.pending_snapshot.is_none());
        assert!(app.dirty);

        // A later frame without a pending snapshot adds nothing.
        app.commit_pending_snapshot();
        assert_eq!(app.undo.len(), 1);
    }

    #[test]
    fn continuous_edit_is_one_undo_step() {
        let mut app = App::new();

        // Frame 1 of a drag: the pre-drag state is captured and pushed.
        app.begin_edit_frame(true);
        app.scene.entities[0].transform.position.x = 1.0;
        app.commit_pending_snapshot();
        assert_eq!(app.undo.len(), 1);
        assert_eq!(app.undo[0].entities[0].transform.position.x, 0.0);

        // Frames 2..N of the same drag: no extra snapshots or undo entries.
        app.begin_edit_frame(true);
        app.scene.entities[0].transform.position.x = 2.0;
        app.commit_pending_snapshot();
        assert_eq!(app.undo.len(), 1);

        // Release, then start a new edit: a fresh snapshot is taken.
        app.begin_edit_frame(false);
        assert!(!app.edit_in_progress);
        app.begin_edit_frame(true);
        app.scene.entities[0].transform.position.x = 3.0;
        app.commit_pending_snapshot();
        assert_eq!(app.undo.len(), 2);
        assert_eq!(app.undo[1].entities[0].transform.position.x, 2.0);
    }
}

use egui::Context;
use egui_wgpu::Renderer as EguiRenderer;
use egui_winit::State as EguiState;
use nex_engine::Renderer;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::{Window, WindowId};

struct App {
    window: Option<Arc<Window>>,
    egui_ctx: Context,
    egui_state: Option<EguiState>,
    egui_renderer: Option<EguiRenderer>,
    wgpu_renderer: Option<Renderer>,
    // Scene state
    entities: Vec<String>,
    selected: Option<usize>,
    show_hierarchy: bool,
    show_inspector: bool,
    show_assets: bool,
    show_console: bool,
    console_log: Vec<String>,
}

impl App {
    fn new() -> Self {
        Self {
            window: None,
            egui_ctx: Context::default(),
            egui_state: None,
            egui_renderer: None,
            wgpu_renderer: None,
            entities: vec!["Cube".to_string(), "Camera".to_string(), "Light".to_string()],
            selected: Some(0),
            show_hierarchy: true,
            show_inspector: true,
            show_assets: true,
            show_console: true,
            console_log: vec!["Nex Studio Phase 1 - ready.".to_string()],
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes()
                .with_title("Nex Studio")
                .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
            let window = event_loop.create_window(attrs).unwrap();
            let window = Arc::new(window);
            self.window = Some(window.clone());

            // WGPU renderer
            let renderer = pollster::block_on(Renderer::new(window.clone())).unwrap();
            let surface_format = renderer.config.format;
            self.wgpu_renderer = Some(renderer);

            // Egui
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
                &self.wgpu_renderer.as_ref().unwrap().device,
                surface_format,
                None,
                1,
                false,
            );
            self.egui_renderer = Some(egui_renderer);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // Feed egui
        if let (Some(state), Some(window)) = (&mut self.egui_state, &self.window) {
            let _ = state.on_window_event(window, &event);
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.wgpu_renderer.as_mut() {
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

impl App {
    fn render_frame(&mut self) {
        // Run egui
        let ctx = self.egui_ctx.clone();
        let mut entities = std::mem::take(&mut self.entities);
        let mut selected = self.selected;
        let mut show_hierarchy = self.show_hierarchy;
        let mut show_inspector = self.show_inspector;
        let mut show_assets = self.show_assets;
        let mut show_console = self.show_console;
        let mut console_log = std::mem::take(&mut self.console_log);

        let raw_input = self.egui_state.as_mut().unwrap().take_egui_input(self.window.as_ref().unwrap());
        let full_output = ctx.run(raw_input, |ctx| {
            // Menu bar
            egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.menu_button("File", |ui| {
                        if ui.button("New Project").clicked() { ui.close_menu(); }
                        if ui.button("Open...").clicked() { ui.close_menu(); }
                        if ui.button("Save").clicked() { ui.close_menu(); }
                        if ui.button("Exit").clicked() { std::process::exit(0); }
                    });
                    ui.menu_button("Edit", |ui| {
                        if ui.button("Undo").clicked() { ui.close_menu(); }
                        if ui.button("Redo").clicked() { ui.close_menu(); }
                    });
                    ui.menu_button("AI", |ui| {
                        if ui.button("Ask Nex AI").clicked() { ui.close_menu(); }
                        if ui.button("Fix Errors").clicked() { ui.close_menu(); }
                        if ui.button("Optimize Scene").clicked() { ui.close_menu(); }
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("Documentation").clicked() { ui.close_menu(); }
                        if ui.button("About").clicked() { ui.close_menu(); }
                    });
                });
            });

            // Hierarchy panel (left)
            if show_hierarchy {
                egui::SidePanel::left("hierarchy")
                    .default_width(220.0)
                    .show(ctx, |ui| {
                        ui.heading("Hierarchy");
                        ui.separator();
                        for (i, name) in entities.iter().enumerate() {
                            let is_sel = selected == Some(i);
                            if ui.selectable_label(is_sel, name).clicked() {
                                selected = Some(i);
                            }
                        }
                        ui.separator();
                        if ui.button("+ Add Entity").clicked() {
                            entities.push(format!("Entity {}", entities.len()));
                        }
                    });
            }

            // Inspector panel (right)
            if show_inspector {
                egui::SidePanel::right("inspector")
                    .default_width(260.0)
                    .show(ctx, |ui| {
                        ui.heading("Inspector");
                        ui.separator();
                        if let Some(idx) = selected {
                            if let Some(name) = entities.get(idx) {
                                ui.label(format!("Name: {}", name));
                                ui.separator();
                                ui.label("Transform");
                                ui.label("  Position: (0, 0, 0)");
                                ui.label("  Rotation: (0, 0, 0)");
                                ui.label("  Scale: (1, 1, 1)");
                                ui.separator();
                                ui.label("Components");
                                ui.label("  Mesh: Cube");
                                ui.label("  Material: Default");
                            }
                        } else {
                            ui.label("No selection");
                        }
                    });
            }

            // Asset browser (bottom)
            if show_assets {
                egui::TopBottomPanel::bottom("assets")
                    .default_height(140.0)
                    .show(ctx, |ui| {
                        ui.heading("Asset Browser");
                        ui.separator();
                        ui.horizontal(|ui| {
                            for name in ["Cube", "Sphere", "Material", "Texture", "Script.nex"] {
                                ui.label(format!("[{}]", name));
                            }
                        });
                    });
            }

            // Console (bottom, above assets)
            if show_console {
                egui::TopBottomPanel::bottom("console")
                    .default_height(100.0)
                    .show(ctx, |ui| {
                        ui.heading("Console");
                        ui.separator();
                        for line in &console_log {
                            ui.label(line);
                        }
                    });
            }

            // Central viewport
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Viewport");
                ui.label("Phase 1: egui panels integrated. 3D viewport rendering below.");
            });
        });

        // Restore state
        self.entities = entities;
        self.selected = selected;
        self.show_hierarchy = show_hierarchy;
        self.show_inspector = show_inspector;
        self.show_assets = show_assets;
        self.show_console = show_console;
        self.console_log = console_log;

        // Render
        let window = self.window.as_ref().unwrap();
        let renderer = self.wgpu_renderer.as_mut().unwrap();
        let output = match renderer.surface.get_current_texture() {
            Ok(t) => t,
            Err(_) => return,
        };
        let view = output.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = renderer.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("frame"),
        });

        // WGPU render pass (clear + triangle)
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("triangle pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.1, g: 0.1, b: 0.15, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&renderer.render_pipeline);
            pass.set_vertex_buffer(0, renderer.vertex_buffer.slice(..));
            pass.draw(0..renderer.num_vertices, 0..1);
        }

        // Egui render pass
        let egui_state = self.egui_state.as_mut().unwrap();
        let clipped_primitives = self.egui_ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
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
        output.present();
        egui_state.handle_platform_output(window, full_output.platform_output);
    }
}

fn main() {
    env_logger::init();
    let event_loop = EventLoop::new().unwrap();
    let mut app = App::new();
    event_loop.run_app(&mut app).unwrap();
}

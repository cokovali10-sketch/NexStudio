//! Keyboard shortcut handling and viewport entity picking.

use super::*;
use crate::gizmo;
use egui::{Context, Pos2, Rect};
use nex_engine::ViewportRect;

impl App {
    pub(crate) fn pick_entity(&mut self, viewport: ViewportRect, screen: Rect, pointer: Pos2) {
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
            if self.scene.selected != Some(i) {
                self.mesh_selection.clear();
                self.edit_target = None;
            }
            self.scene.selected = Some(i);
        }
    }

    pub(crate) fn handle_shortcuts(&mut self, ctx: &Context) {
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
                    i.key_pressed(egui::Key::Z) && !i.modifiers.command && !i.modifiers.alt,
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
        if grid && let Some(r) = self.renderer.as_mut() {
            r.set_grid(!r.grid_visible());
        }
        let play_scene = ctx.input(|i| i.key_pressed(egui::Key::F5));
        if play_scene {
            self.enter_scene_play();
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
        if delete {
            if self.edit_mode && !self.mesh_selection.is_empty() {
                if self.delete_mesh_selection() {
                    self.log(Level::Info, "Deleted mesh selection");
                }
            } else if self.scene.selected.is_some() {
                self.scene.remove_selected();
                self.invalidate_edit_meshes();
            }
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
            if i.key_pressed(egui::Key::F1) {
                Some("front")
            } else if i.key_pressed(egui::Key::F2) {
                Some("back")
            } else if i.key_pressed(egui::Key::F3) {
                Some("left")
            } else if i.key_pressed(egui::Key::F4) {
                Some("right")
            } else if i.key_pressed(egui::Key::F5) {
                Some("top")
            } else if i.key_pressed(egui::Key::F6) {
                Some("bottom")
            } else {
                None
            }
        });
        if let Some(p) = preset {
            self.camera.set_preset(p);
            self.log(Level::Info, format!("View: {p}"));
        }
        let preset = ctx.input(|i| {
            if i.key_pressed(egui::Key::F1) {
                Some("front")
            } else if i.key_pressed(egui::Key::F2) {
                Some("back")
            } else if i.key_pressed(egui::Key::F3) {
                Some("left")
            } else if i.key_pressed(egui::Key::F4) {
                Some("right")
            } else if i.key_pressed(egui::Key::F5) {
                Some("top")
            } else if i.key_pressed(egui::Key::F6) {
                Some("bottom")
            } else {
                None
            }
        });
        if let Some(p) = preset {
            self.camera.set_preset(p);
            self.log(Level::Info, format!("View: {p}"));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::T)) {
            self.camera.turntable(15.0);
        }
        // Blender-style edit-mode hotkeys.
        if ctx.input(|i| i.key_pressed(egui::Key::Tab)) {
            self.edit_mode = !self.edit_mode;
            self.mesh_selection.clear();
            if self.edit_mode {
                self.ensure_edit_mesh();
            }
            self.log(Level::Info, format!("Edit mode: {}", self.edit_mode));
        }
        if self.edit_mode {
            let mut mode_changed = false;
            if ctx.input(|i| i.key_pressed(egui::Key::Num1)) {
                self.select_mode = SelectMode::Vertex;
                mode_changed = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num2)) {
                self.select_mode = SelectMode::Edge;
                mode_changed = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Num3)) {
                self.select_mode = SelectMode::Face;
                mode_changed = true;
            }
            if mode_changed {
                self.mesh_selection.clear();
            }
            if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::Z)) {
                self.xray = !self.xray;
                self.log(
                    Level::Info,
                    format!("X-ray: {}", if self.xray { "on" } else { "off" }),
                );
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::L)) {
                self.select_linked();
            }
            if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::L)) {
                self.select_edge_loop();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::A) && !i.modifiers.alt) {
                self.edit_all = !self.edit_all;
                self.mesh_selection.clear();
                if self.edit_all
                    && let Some(index) = self.ensure_edit_mesh()
                {
                    let count = self
                        .scene
                        .edit_meshes
                        .get(&index)
                        .map(|em| match self.select_mode {
                            SelectMode::Vertex => em.vertices.len(),
                            SelectMode::Edge => Self::edit_edges(em).len(),
                            SelectMode::Face => em.faces.len(),
                        })
                        .unwrap_or(0);
                    self.mesh_selection.extend(0..count);
                }
                self.log(
                    Level::Info,
                    format!(
                        "Select all: {} ({} elements)",
                        self.edit_all,
                        self.mesh_selection.len()
                    ),
                );
            }
            if ctx.input(|i| i.modifiers.alt && i.key_pressed(egui::Key::A)) {
                self.mesh_select_none();
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::I)) {
                self.mesh_select_invert();
            }
        }
    }
}

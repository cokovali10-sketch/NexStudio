//! Floating tool windows split out of `panels.rs`: modifiers, material
//! graph, animation state machine and NLA stack. Same `App` impl block,
//! just a separate module file to keep `panels.rs` navigable.

use super::*;
use crate::material_graph;
use egui::{Color32, Context, RichText};
use nex_engine::math::Vec3;

impl App {
    pub(crate) fn ui_modifiers(&mut self, ctx: &Context) {
        if !self.show_modifiers {
            return;
        }
        let mut open = self.show_modifiers;
        egui::Window::new("Modifiers")
            .open(&mut open)
            .default_width(320.0)
            .default_height(360.0)
            .show(ctx, |ui| {
                let target = self
                    .scene
                    .selected
                    .and_then(|i| self.scene.entities.get(i))
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "No selection".to_string());
                ui.label(format!("Target: {target}"));
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Subdivide").clicked() {
                        self.modifiers
                            .push(nex_engine::Modifier::Subdivide { levels: 1 });
                    }
                    if ui.button("Mirror X").clicked() {
                        self.modifiers.push(nex_engine::Modifier::Mirror {
                            axis: nex_engine::Axis::X,
                        });
                    }
                    if ui.button("Array").clicked() {
                        self.modifiers.push(nex_engine::Modifier::Array {
                            count: 2,
                            offset: Vec3::new(1.5, 0.0, 0.0),
                        });
                    }
                    if ui.button("Solidify").clicked() {
                        self.modifiers
                            .push(nex_engine::Modifier::Solidify { thickness: 0.1 });
                    }
                    if ui.button("Bevel").clicked() {
                        self.modifiers.push(nex_engine::Modifier::Bevel {
                            width: 0.05,
                            segments: 2,
                        });
                    }
                    if ui.button("Weighted Normals").clicked() {
                        self.modifiers.push(nex_engine::Modifier::WeightedNormals);
                    }
                    if ui.button("Decimate").clicked() {
                        self.modifiers
                            .push(nex_engine::Modifier::Decimate { grid: 12 });
                    }
                });
                ui.separator();
                let mut remove: Option<usize> = None;
                let mut move_up: Option<usize> = None;
                let mut move_down: Option<usize> = None;
                for (i, m) in self.modifiers.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}. {}", i + 1, m.label()));
                        if ui.small_button("↑").on_hover_text("Move earlier").clicked() {
                            move_up = Some(i);
                        }
                        if ui.small_button("↓").on_hover_text("Move later").clicked() {
                            move_down = Some(i);
                        }
                        if ui.small_button("✕").on_hover_text("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                    match m {
                        nex_engine::Modifier::Subdivide { levels } => {
                            ui.horizontal(|ui| {
                                ui.label("Levels");
                                ui.add(egui::DragValue::new(levels).range(1..=4));
                            });
                        }
                        nex_engine::Modifier::Mirror { axis } => {
                            ui.horizontal(|ui| {
                                ui.label("Axis");
                                for (a, label) in [
                                    (nex_engine::Axis::X, "X"),
                                    (nex_engine::Axis::Y, "Y"),
                                    (nex_engine::Axis::Z, "Z"),
                                ] {
                                    if ui.selectable_label(*axis == a, label).clicked() {
                                        *axis = a;
                                    }
                                }
                            });
                        }
                        nex_engine::Modifier::Array { count: n, offset } => {
                            ui.horizontal(|ui| {
                                ui.add(egui::DragValue::new(n).range(1..=64).prefix("n "));
                                ui.add(
                                    egui::DragValue::new(&mut offset.x).speed(0.05).prefix("x "),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut offset.y).speed(0.05).prefix("y "),
                                );
                                ui.add(
                                    egui::DragValue::new(&mut offset.z).speed(0.05).prefix("z "),
                                );
                            });
                        }
                        nex_engine::Modifier::Solidify { thickness } => {
                            ui.horizontal(|ui| {
                                ui.label("Thickness");
                                ui.add(
                                    egui::DragValue::new(thickness)
                                        .speed(0.01)
                                        .range(0.001..=1.0),
                                );
                            });
                        }
                        nex_engine::Modifier::Bevel { width, segments } => {
                            ui.horizontal(|ui| {
                                ui.label("Width");
                                ui.add(egui::DragValue::new(width).speed(0.005).range(0.001..=1.0));
                                ui.add(
                                    egui::DragValue::new(segments)
                                        .speed(0.2)
                                        .range(1..=8)
                                        .prefix("segments "),
                                );
                            });
                        }
                        nex_engine::Modifier::Decimate { grid } => {
                            ui.horizontal(|ui| {
                                ui.label("Grid cells");
                                ui.add(egui::DragValue::new(grid).range(1..=128));
                            });
                        }
                        nex_engine::Modifier::WeightedNormals => {}
                    }
                }
                if let Some(i) = move_up
                    && i > 0
                {
                    self.modifiers.swap(i, i - 1);
                }
                if let Some(i) = move_down
                    && i + 1 < self.modifiers.len()
                {
                    self.modifiers.swap(i, i + 1);
                }
                if let Some(i) = remove {
                    self.modifiers.remove(i);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Apply to mesh").clicked() {
                        self.apply_modifier_stack();
                    }
                    if ui.button("Clear stack").clicked() {
                        self.modifiers.clear();
                    }
                });
                if self.modifiers.is_empty() {
                    ui.label(
                        RichText::new("Stack is empty — add modifiers above.")
                            .size(11.0)
                            .color(Color32::from_gray(140)),
                    );
                }
            });
        self.show_modifiers = open;
    }

    pub(crate) fn ui_material_graph(&mut self, ctx: &Context) {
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
                    ui.label("Drag nodes · click a node and edit its value · applies live to the selected entity");
                    if ui.button("Reset layout").clicked() {
                        self.material_graph = material_graph::MaterialGraph::default();
                    }
                });
                ui.separator();
                let entity_index = self.scene.selected;
                let entity = self.scene.selected_entity_mut();
                let changed =
                    material_graph::draw(ui, &mut self.material_graph, entity, entity_index);
                if changed {
                    self.dirty = true;
                }
            });
        self.show_materials = open;
    }

    pub(crate) fn ui_statemachine(&mut self, ctx: &Context) {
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
                        c.add_keyframe(
                            1.0,
                            nex_engine::Transform {
                                position: Vec3::new(1.0, 0.0, 0.0),
                                ..Default::default()
                            },
                        );
                        self.sm.add_state("walk", c);
                    }
                    if ui.button("Add Run state").clicked() {
                        let mut c = nex_engine::AnimationClip::new("run");
                        c.add_keyframe(0.0, Default::default());
                        c.add_keyframe(
                            1.0,
                            nex_engine::Transform {
                                position: Vec3::new(2.0, 0.0, 0.0),
                                ..Default::default()
                            },
                        );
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

    pub(crate) fn ui_nla(&mut self, ctx: &Context) {
        if !self.show_nla {
            return;
        }
        let mut open = self.show_nla;
        egui::Window::new("NLA / Animation")
            .open(&mut open)
            .default_width(340.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Add track from clip").clicked() {
                        self.nla.add_track(nex_engine::NlaTrack::new(
                            format!("Track {}", self.nla.tracks.len() + 1),
                            self.anim_clip.clone(),
                        ));
                    }
                    if ui.button("Clear").clicked() {
                        self.nla = nex_engine::NlaStack::new();
                    }
                });
                ui.separator();
                let mut remove: Option<usize> = None;
                for (i, track) in self.nla.tracks.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(format!("{}. {}", i + 1, track.name));
                        let mut w = track.weight;
                        if ui.add(egui::Slider::new(&mut w, 0.0..=1.0)).changed() {
                            track.weight = w;
                        }
                        let mut s = track.start;
                        if ui
                            .add(egui::Slider::new(&mut s, 0.0..=100.0).text("Start"))
                            .changed()
                        {
                            track.start = s;
                        }
                        if ui
                            .selectable_label(
                                track.blend_mode == nex_engine::BlendMode::Replace,
                                "Replace",
                            )
                            .clicked()
                        {
                            track.blend_mode = nex_engine::BlendMode::Replace;
                        }
                        if ui
                            .selectable_label(
                                track.blend_mode == nex_engine::BlendMode::Additive,
                                "Additive",
                            )
                            .clicked()
                        {
                            track.blend_mode = nex_engine::BlendMode::Additive;
                        }
                        if ui.small_button("✕").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.nla.remove_track(i);
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let mut t = self.anim_state.time;
                    if ui
                        .add(egui::Slider::new(&mut t, 0.0..=100.0).text("Time"))
                        .changed()
                    {
                        self.anim_state.time = t;
                    }
                    if let Some(blended) = self.nla.evaluate(self.anim_state.time) {
                        ui.label(format!(
                            "Blend: {:.2} {:.2} {:.2}",
                            blended.position.x, blended.position.y, blended.position.z
                        ));
                    } else {
                        ui.label("Blend: (no active tracks)");
                    }
                });
            });
        self.show_nla = open;
    }
}

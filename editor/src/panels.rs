//! All egui panels and windows (menu, hierarchy, inspector, world, bottom
//! docks, timeline, blueprint, etc.). Split out of `main.rs`.

use super::*;
use crate::{
    blueprint_panel, edit_mode::MeshOp, gizmo, material_presets, palette, profiler, rig_panel,
    style, timeline, uv_editor, world_panels,
};
use egui::{Color32, Context, FontId, Rect, RichText, Sense, Stroke};
use nex_engine::math::Vec3;
use nex_engine::{GameplayRole, MeshSource, TriggerAction};

impl App {
    pub(crate) fn ui_menu(&mut self, ctx: &Context, ui: &mut egui::Ui) {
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
                if ui
                    .add_enabled(
                        self.autosave_available,
                        egui::Button::new("Recover Autosave…"),
                    )
                    .clicked()
                {
                    self.recover_autosave();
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
                if ui.button("▶ Play Scene  (F5)").clicked() {
                    self.enter_scene_play();
                    ui.close_menu();
                }
                if ui.button("▶ Play Neon Arena").clicked() {
                    self.enter_game_mode();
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
                if ui.button("Build Cooked Game...").clicked() {
                    self.build_cooked_game();
                    ui.close_menu();
                }
                if ui.button("Build Standalone Player...").clicked() {
                    self.build_standalone_player();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Exit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Game", |ui| {
                if ui.button("Play Scene  (F5)").clicked() {
                    self.enter_scene_play();
                    ui.close_menu();
                }
                if ui.button("Play Neon Arena").clicked() {
                    self.enter_game_mode();
                    ui.close_menu();
                }
                ui.separator();
                if ui.button("Add Player Start").clicked() {
                    self.add_player_start();
                    ui.close_menu();
                }
                if ui.button("Add Pickup").clicked() {
                    self.add_pickup();
                    ui.close_menu();
                }
                if ui.button("Add Trigger").clicked() {
                    self.add_trigger();
                    ui.close_menu();
                }
                if ui.button("Add Hazard").clicked() {
                    self.add_hazard();
                    ui.close_menu();
                }
                if ui.button("Add Enemy").clicked() {
                    self.add_enemy();
                    ui.close_menu();
                }
                if ui.button("Add Vehicle Start").clicked() {
                    self.add_vehicle_start();
                    ui.close_menu();
                }
                if ui.button("Add Vehicle (prefab)").clicked() {
                    self.add_vehicle_prefab();
                    ui.close_menu();
                }
                if ui.button("Add Garage Pad (prefab)").clicked() {
                    self.add_garage_prefab();
                    ui.close_menu();
                }
                if ui.button("Add Moving Platform").clicked() {
                    self.add_mover();
                    ui.close_menu();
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
                let mut vsync = self.renderer.as_ref().map(Renderer::vsync).unwrap_or(true);
                if ui.checkbox(&mut vsync, "VSync").changed()
                    && let Some(r) = self.renderer.as_mut()
                {
                    r.set_vsync(vsync);
                }
                let mut fxaa = self.renderer.as_ref().map(|r| r.fxaa).unwrap_or(true);
                if ui.checkbox(&mut fxaa, "FXAA").changed()
                    && let Some(r) = self.renderer.as_mut()
                {
                    r.fxaa = fxaa;
                }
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
                        "AI: model provider is planned (roadmap M7) — diagnostics context is ready",
                    );
                    ui.close_menu();
                }
                if ui.button("Fix Errors").clicked() {
                    self.show_ai = true;
                    self.poll_script(true);
                    self.log(
                        Level::Warn,
                        "AI: collected lint diagnostics; automatic patch application is planned (roadmap M7)",
                    );
                    ui.close_menu();
                }
                if ui.button("Optimize Scene").clicked() {
                    self.log(
                        Level::Warn,
                        "AI: scene optimizer is planned (roadmap M7)",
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

    pub(crate) fn ui_hierarchy(&mut self, ctx: &Context) {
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

                // Rows are 22 px; virtualise so a 10k-entity scene only lays
                // out the ~30 rows actually on screen.
                const ROW_H: f32 = 22.0;
                let filter = self.hierarchy_filter.to_lowercase();
                let filtered: Vec<usize> = self
                    .scene
                    .entities
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| filter.is_empty() || e.name.to_lowercase().contains(&filter))
                    .map(|(i, _)| i)
                    .collect();
                let resp = egui::ScrollArea::vertical()
                    .max_height(ui.available_height() - 90.0)
                    .auto_shrink([false, false])
                    .show_rows(
                        ui,
                        ROW_H,
                        filtered.len(),
                        |ui, rows| -> Option<(usize, usize)> {
                            let mut reparent: Option<(usize, usize)> = None;
                            for row in rows {
                                let i = filtered[row];
                                let (name, visible, position) = {
                                    let entity = &self.scene.entities[i];
                                    (
                                        entity.name.clone(),
                                        entity.visible,
                                        entity.transform.position,
                                    )
                                };
                                let selected = self.scene.selected == Some(i);
                                let label =
                                    format!("{}  {}", if visible { "◉" } else { "○" }, name);
                                let response = ui.allocate_response(
                                    egui::vec2(ui.available_width(), ROW_H),
                                    egui::Sense::click(),
                                );
                                let rect = response.rect;
                                if selected {
                                    ui.painter().rect_filled(rect, 3.0, style::SELECTION);
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(rect.min, egui::vec2(3.0, ROW_H)),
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
                                    if selected {
                                        egui::Color32::WHITE
                                    } else {
                                        style::TEXT
                                    },
                                );
                                if response.clicked() {
                                    self.scene.selected = Some(i);
                                }
                                if response.secondary_clicked() {
                                    // Reparent this entity under the currently selected one.
                                    if let Some(sel) = self.scene.selected
                                        && sel != i
                                    {
                                        reparent = Some((i, sel));
                                    }
                                }
                                if response.double_clicked() {
                                    self.camera.focus(position, 1.0);
                                }
                            }
                            reparent
                        },
                    );

                if let Some((i, sel)) = resp.inner {
                    self.scene.entities[i].parent = Some(sel);
                    self.log(Level::Info, format!("Reparented entity {i} under {sel}"));
                }

                ui.separator();
                ui.horizontal(|ui| {
                    for primitive in nex_engine::Primitive::ALL {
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

    pub(crate) fn ui_inspector(&mut self, ctx: &Context) {
        #[derive(Clone, Copy, PartialEq)]
        enum Action {
            None,
            Duplicate,
            Delete,
            CreatePrefab,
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
                    ui.label("Gameplay");
                    egui::ComboBox::from_id_salt("gameplay_role")
                        .selected_text(entity.gameplay.label())
                        .show_ui(ui, |ui| {
                            for role in GameplayRole::ALL {
                                changed |= ui
                                    .selectable_value(&mut entity.gameplay, role, role.label())
                                    .changed();
                            }
                        });
                    changed |= ui
                        .checkbox(&mut entity.collides, "Collides")
                        .on_hover_text("Blocks the player in play mode")
                        .changed();
                });
                if entity.gameplay == GameplayRole::Trigger {
                    ui.horizontal(|ui| {
                        ui.label("On enter");
                        egui::ComboBox::from_id_salt("trigger_action")
                            .selected_text(entity.trigger_action.label())
                            .show_ui(ui, |ui| {
                                for action in TriggerAction::ALL {
                                    changed |= ui
                                        .selectable_value(
                                            &mut entity.trigger_action,
                                            action,
                                            action.label(),
                                        )
                                        .changed();
                                }
                            });
                        changed |= ui.checkbox(&mut entity.trigger_once, "Once").changed();
                    });
                    ui.horizontal(|ui| {
                        ui.label("Target");
                        let mut target =
                            entity.trigger_target.map(|t| t as i32).unwrap_or(-1);
                        let before = target;
                        egui::ComboBox::from_id_salt("trigger_target")
                            .selected_text(if target < 0 {
                                "None (self)".to_string()
                            } else {
                                self.scene
                                    .entities
                                    .get(target as usize)
                                    .map(|e| e.name.clone())
                                    .unwrap_or_else(|| "?".to_string())
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut target, -1, "None (self)");
                                for (j, other) in self.scene.entities.iter().enumerate() {
                                    if j == index {
                                        continue;
                                    }
                                    ui.selectable_value(&mut target, j as i32, &other.name);
                                }
                            });
                        if target != before {
                            entity.trigger_target = if target < 0 {
                                None
                            } else {
                                Some(target as usize)
                            };
                            changed = true;
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.label("Sound");
                    let mut sound = entity.sound.clone().unwrap_or_default();
                    if ui
                        .text_edit_singleline(&mut sound)
                        .on_hover_text(
                            "WAV path (relative to the project file): loops as a \
                             spatial source at this entity in play mode",
                        )
                        .changed()
                    {
                        changed = true;
                        entity.sound = if sound.trim().is_empty() {
                            None
                        } else {
                            Some(sound.trim().to_string())
                        };
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Motion");
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.mover_offset.x, -10.0..=10.0).text("x"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.mover_offset.y, -10.0..=10.0).text("y"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.mover_offset.z, -10.0..=10.0).text("z"))
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label("Period")
                        .on_hover_text("Oscillation cycle in seconds; 0 = static");
                    changed |= ui
                        .add(egui::Slider::new(&mut entity.mover_period, 0.0..=20.0).text("s"))
                        .changed();
                });
                if entity.gameplay == GameplayRole::Enemy {
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut entity.enemy_speed, 0.0..=10.0)
                                .text("Enemy speed m/s"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut entity.enemy_range, 0.0..=30.0)
                                .text("Aggro range m"),
                        )
                        .changed();
                    changed |= ui
                        .add(
                            egui::Slider::new(&mut entity.enemy_stop, 0.3..=5.0)
                                .text("Stop distance m"),
                        )
                        .changed();
                }
                // Gameplay script (in-process DSL run by the play session).
                if entity.script.is_some() {
                    let mut remove = false;
                    ui.horizontal(|ui| {
                        ui.label("Script");
                        if ui.button("Remove").clicked() {
                            remove = true;
                        }
                    });
                    let mut text = entity.script.clone().unwrap_or_default();
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut text)
                                .desired_width(240.0)
                                .desired_rows(5),
                        )
                        .changed()
                    {
                        entity.script = Some(text);
                        changed = true;
                    }
                    if remove {
                        entity.script = None;
                        changed = true;
                    } else if let Some(script) = &entity.script
                        && let Some(first) = nex_engine::script_errors(script).first()
                    {
                        ui.label(
                            RichText::new(first.clone()).color(Color32::from_rgb(255, 110, 110)),
                        );
                    }
                } else if ui
                    .button("Add gameplay script")
                    .on_hover_text("Runs in Play mode: on_start/on_update/on_enter/on_pickup…")
                    .clicked()
                {
                    entity.script = Some(
                        "# Gameplay script — runs in Play mode\non_start:\n  print \"hello\"\n"
                            .to_string(),
                    );
                    changed = true;
                }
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
                        entity.parent = if parent < 0 {
                            None
                        } else {
                            Some(parent as usize)
                        };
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
                        changed |= super::drag_f32(ui, &mut entity.transform.position.x);
                        changed |= super::drag_f32(ui, &mut entity.transform.position.y);
                        changed |= super::drag_f32(ui, &mut entity.transform.position.z);
                        ui.end_row();

                        ui.label("Rotation");
                        changed |= super::drag_f32(ui, &mut entity.transform.rotation.x);
                        changed |= super::drag_f32(ui, &mut entity.transform.rotation.y);
                        changed |= super::drag_f32(ui, &mut entity.transform.rotation.z);
                        ui.end_row();

                        ui.label("Scale");
                        changed |= super::drag_f32(ui, &mut entity.transform.scale.x);
                        changed |= super::drag_f32(ui, &mut entity.transform.scale.y);
                        changed |= super::drag_f32(ui, &mut entity.transform.scale.z);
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
                if changed && let Some(slot) = self.scene.entities.get_mut(index) {
                    *slot = entity;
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
                if prim.is_some() {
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
                                self.invalidate_edit_mesh(index);
                            } else if let Some(base) = self.entity_base_mesh(index) {
                                let em = nex_engine::EditableMesh::from_mesh_data(&base);
                                self.scene.edit_meshes.insert(index, em);
                            }
                        }
                        if ui.selectable_label(self.edit_mode, "Edit Mode").clicked() {
                            self.edit_mode = !self.edit_mode;
                            self.mesh_selection.clear();
                            if self.edit_mode {
                                self.ensure_edit_mesh();
                            }
                        }
                    });
                    if has_edit {
                        ui.horizontal(|ui| {
                            for mode in [SelectMode::Vertex, SelectMode::Edge, SelectMode::Face]
                            {
                                if ui
                                    .selectable_label(self.select_mode == mode, mode.label())
                                    .clicked()
                                {
                                    self.select_mode = mode;
                                    self.mesh_selection.clear();
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Extrude").clicked() {
                                self.apply_mesh_op(MeshOp::Extrude);
                            }
                            if ui.button("Inset").clicked() {
                                self.apply_mesh_op(MeshOp::Inset);
                            }
                            if ui.button("Bevel").clicked() {
                                self.apply_mesh_op(MeshOp::Bevel);
                            }
                            if ui.button("Delete").clicked() {
                                self.delete_mesh_selection();
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Merge").clicked() {
                                self.apply_mesh_op(MeshOp::Merge);
                            }
                            if ui
                                .button("Subdivide")
                                .on_hover_text("Split the selected faces into four")
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::Subdivide);
                            }
                            if ui
                                .button("Subsurf")
                                .on_hover_text("One Catmull–Clark level over the whole mesh")
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::SubdivideSurface);
                            }
                            ui.label("Axis");
                            for (axis, label) in [(0usize, "X"), (1, "Y"), (2, "Z")] {
                                if ui
                                    .selectable_label(self.knife_axis == axis, label)
                                    .clicked()
                                {
                                    self.knife_axis = axis;
                                }
                            }
                            if ui
                                .button("Knife")
                                .on_hover_text(
                                    "Slice the whole mesh at the selection pivot along the axis",
                                )
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::Knife);
                            }
                            if ui
                                .button("Loop cut")
                                .on_hover_text(
                                    "Slice only the selected faces (a localized edge loop)",
                                )
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::LoopCut);
                            }
                            if ui
                                .button("Symmetrize")
                                .on_hover_text("Mirror the positive half onto the negative side")
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::Symmetrize);
                            }
                            ui.checkbox(&mut self.symmetrize_preview, "Preview")
                                .on_hover_text(
                                    "Show the symmetrized mesh as an orange ghost (not applied)",
                                );
                        });
                        ui.horizontal(|ui| {
                            if ui.button("Spin").on_hover_text(
                                "Revolve the selected faces around the axis (pivot = selection or 3D cursor)",
                            ).clicked() {
                                self.apply_mesh_op(MeshOp::Spin);
                            }
                            ui.add(
                                egui::DragValue::new(&mut self.spin_angle_deg)
                                    .speed(5.0)
                                    .range(-360.0..=360.0)
                                    .suffix("°"),
                            );
                            ui.add(
                                egui::DragValue::new(&mut self.spin_steps)
                                    .speed(0.2)
                                    .range(1..=64)
                                    .prefix("rings "),
                            );
                        });
                        let current = self.scene.selected;
                        let boolean_label = self
                            .boolean_target
                            .and_then(|i| self.scene.entities.get(i))
                            .map(|e| e.name.clone())
                            .unwrap_or_else(|| "—".to_string());
                        let options: Vec<(usize, String)> = self
                            .scene
                            .entities
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| Some(*i) != current)
                            .map(|(i, e)| (i, e.name.clone()))
                            .collect();
                        ui.horizontal(|ui| {
                            ui.label("Boolean");
                            egui::ComboBox::from_id_salt("bool_target")
                                .selected_text(boolean_label)
                                .show_ui(ui, |ui| {
                                    for (i, name) in &options {
                                        if ui
                                            .selectable_label(
                                                self.boolean_target == Some(*i),
                                                name,
                                            )
                                            .clicked()
                                        {
                                            self.boolean_target = Some(*i);
                                        }
                                    }
                                });
                            if ui
                                .button("Union")
                                .on_hover_text("Merge the two meshes")
                                .clicked()
                            {
                                self.apply_boolean(nex_engine::BoolOp::Union);
                            }
                            if ui
                                .button("Subtract")
                                .on_hover_text("Remove the second mesh from the selection")
                                .clicked()
                            {
                                self.apply_boolean(nex_engine::BoolOp::Difference);
                            }
                            if ui
                                .button("Intersect")
                                .on_hover_text("Keep only the shared volume")
                                .clicked()
                            {
                                self.apply_boolean(nex_engine::BoolOp::Intersection);
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui
                                .button("Bridge")
                                .on_hover_text("Connect exactly two selected faces with a tube")
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::Bridge);
                            }
                            if ui
                                .button("Fill holes")
                                .on_hover_text("Cap every open boundary loop")
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::Fill);
                            }
                            if ui
                                .button("Dissolve")
                                .on_hover_text("Remove selected interior edges (Edge mode)")
                                .clicked()
                            {
                                self.apply_mesh_op(MeshOp::Dissolve);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.xray, "X-ray")
                                .on_hover_text("Select and draw through the mesh (Alt+Z)");
                            ui.separator();
                            ui.label("Pivot");
                            for mode in
                                [PivotMode::Median, PivotMode::Individual, PivotMode::Cursor]
                            {
                                if ui
                                    .selectable_label(self.pivot_mode == mode, mode.label())
                                    .clicked()
                                {
                                    self.pivot_mode = mode;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.snap_enabled, "Snap")
                                .on_hover_text("Always snap gizmo drags (Ctrl also works)");
                            ui.checkbox(&mut self.snap_vertex, "Vertex")
                                .on_hover_text("Snap translation to the nearest vertex");
                            ui.add(
                                egui::DragValue::new(&mut self.snap_size)
                                    .speed(0.01)
                                    .range(0.01..=10.0),
                            );
                        });
                        if self.pivot_mode == PivotMode::Cursor {
                            ui.horizontal(|ui| {
                                ui.label("Cursor");
                                for (axis, value) in [
                                    ("X", &mut self.pivot_cursor.x),
                                    ("Y", &mut self.pivot_cursor.y),
                                    ("Z", &mut self.pivot_cursor.z),
                                ] {
                                    ui.label(axis);
                                    ui.add(
                                        egui::DragValue::new(value).speed(0.05).fixed_decimals(2),
                                    );
                                }
                                if ui.button("Reset").clicked() {
                                    self.pivot_cursor = Vec3::ZERO;
                                }
                            });
                        }
                        ui.horizontal(|ui| {
                            if ui.button("All").clicked() {
                                self.mesh_select_all();
                            }
                            if ui.button("None").clicked() {
                                self.mesh_select_none();
                            }
                            if ui
                                .button("Invert")
                                .on_hover_text("Invert the selection (Ctrl+I)")
                                .clicked()
                            {
                                self.mesh_select_invert();
                            }
                            if ui
                                .button("Select linked")
                                .on_hover_text(
                                    "Expand the selection to the connected component (Ctrl+L)",
                                )
                                .clicked()
                            {
                                self.select_linked();
                            }
                            if ui
                                .button("Edge loop")
                                .on_hover_text(
                                    "Grow selected edges along the straightest band (Alt+L)",
                                )
                                .clicked()
                            {
                                self.select_edge_loop();
                            }
                        });
                        if let Some(em) = self.scene.edit_meshes.get(&index) {
                            ui.label(
                                RichText::new(format!(
                                    "{} verts · {} faces · {} selected",
                                    em.vertices.len(),
                                    em.faces.len(),
                                    self.mesh_selection.len()
                                ))
                                .size(11.0)
                                .color(Color32::from_gray(150)),
                            );
                        }
                    }
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Duplicate").clicked() {
                        action = Action::Duplicate;
                    }
                    if ui.button("Delete").clicked() {
                        action = Action::Delete;
                    }
                    if ui
                        .button("Prefab from subtree")
                        .on_hover_text("Save this entity and its children as a reusable prefab")
                        .clicked()
                    {
                        action = Action::CreatePrefab;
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
            Action::CreatePrefab => self.create_prefab_from_selection(),
        }
    }

    pub(crate) fn ui_world(&mut self, ctx: &Context) {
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
                    changed |= ui
                        .add(egui::Slider::new(&mut world.spot_power, 0.0..=20.0).text("Power"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut world.spot_yaw, 0.0..=360.0).text("Yaw°"))
                        .changed();
                    changed |= ui
                        .add(egui::Slider::new(&mut world.spot_pitch, -90.0..=90.0).text("Pitch°"))
                        .changed();
                    ui.horizontal(|ui| {
                        ui.label("Color");
                        changed |= ui.color_edit_button_rgb(&mut world.spot_color).changed();
                    });
                }
                ui.separator();
                ui.label(RichText::new("Fog").strong());
                changed |= ui
                    .add(egui::Slider::new(&mut world.fog_density, 0.0..=0.1).text("Density"))
                    .changed();
                ui.horizontal(|ui| {
                    ui.label("Color");
                    changed |= ui.color_edit_button_rgb(&mut world.fog_color).changed();
                });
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
                ui.label(RichText::new("Camera").strong());
                let mut exposure = self.renderer.as_ref().map(|r| r.exposure).unwrap_or(1.0);
                if ui
                    .add(
                        egui::Slider::new(&mut exposure, 0.1..=4.0)
                            .logarithmic(true)
                            .text("Exposure"),
                    )
                    .changed()
                    && let Some(r) = self.renderer.as_mut()
                {
                    r.exposure = exposure;
                }
                let mut bloom = self.renderer.as_ref().map(|r| r.bloom).unwrap_or(0.35);
                if ui
                    .add(egui::Slider::new(&mut bloom, 0.0..=2.0).text("Bloom"))
                    .changed()
                    && let Some(r) = self.renderer.as_mut()
                {
                    r.bloom = bloom;
                }

                ui.separator();
                ui.label(RichText::new("Audio").strong());
                changed |= ui
                    .add(
                        egui::Slider::new(&mut world.audio_volume, 0.0..=1.0).text("Master volume"),
                    )
                    .changed();
                changed |= ui.checkbox(&mut world.audio_muted, "Muted").changed();

                ui.separator();
                egui::CollapsingHeader::new("Keys (rebindable)")
                    .default_open(false)
                    .show(ui, |ui| {
                        // Capture the next key press for the armed binding.
                        if self.rebinding.is_some() {
                            let pressed = ui.ctx().input(|i| {
                                i.events.iter().find_map(|e| match e {
                                    egui::Event::Key {
                                        key, pressed: true, ..
                                    } => Some(*key),
                                    _ => None,
                                })
                            });
                            if let Some(key) = pressed {
                                let field = self.rebinding.clone().unwrap();
                                if key != egui::Key::Escape
                                    && let Some(name) = crate::game_mode::key_name_from_egui(key)
                                {
                                    world.key_bindings.set(&field, &name);
                                    changed = true;
                                }
                                self.rebinding = None;
                            }
                        }
                        for (field, label) in [
                            ("forward", "Forward"),
                            ("back", "Back"),
                            ("left", "Left"),
                            ("right", "Right"),
                            ("sprint", "Sprint"),
                            ("jump", "Jump"),
                            ("pause", "Pause"),
                            ("restart", "Restart"),
                            ("save", "Save"),
                            ("load", "Load"),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(label);
                                let listening = self.rebinding.as_deref() == Some(field);
                                let text = if listening {
                                    "press a key…".to_string()
                                } else {
                                    nex_engine::binding_label(
                                        world.key_bindings.get(field).unwrap_or("?"),
                                    )
                                };
                                if ui.button(text).clicked() {
                                    self.rebinding = Some(field.to_string());
                                }
                            });
                        }
                        for conflict in world.key_bindings.conflicts() {
                            ui.label(
                                RichText::new(conflict).color(Color32::from_rgb(255, 150, 110)),
                            );
                        }
                    });

                ui.separator();
                if ui.button("Reset lighting").clicked() {
                    world = nex_engine::World::default();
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
            self.apply_audio_settings();
        }
    }

    pub(crate) fn ui_bottom(&mut self, ctx: &Context) {
        if self.show_assets {
            egui::TopBottomPanel::bottom("assets")
                .default_height(180.0)
                .show(ctx, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        style::section(ui, "Asset Browser");
                        ui.separator();
                        if ui.button("Import glTF…").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("glTF / GLB", &["gltf", "glb"])
                                .set_title("Import mesh")
                                .pick_file()
                        {
                            self.import_gltf(path);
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
                        for primitive in nex_engine::Primitive::ALL {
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
                    // Prefabs: scene templates, instantiated at the 3D cursor.
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Prefabs").strong());
                        if self.scene.prefabs.is_empty() {
                            ui.label(
                                RichText::new(
                                    "(none — select an entity, then Inspector → Prefab from subtree)",
                                )
                                .color(Color32::from_gray(140)),
                            );
                        }
                    });
                    let prefab_list: Vec<(usize, String, usize)> = self
                        .scene
                        .prefabs
                        .iter()
                        .enumerate()
                        .map(|(i, p)| (i, p.name.clone(), p.entities.len()))
                        .collect();
                    let mut prefab_deleted = false;
                    for (i, name, count) in prefab_list {
                        if prefab_deleted {
                            break; // snapshot indices are stale after a delete
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .button(format!("+ {name} ({count})"))
                                .on_hover_text("Instantiate at the 3D cursor")
                                .clicked()
                            {
                                self.instantiate_prefab(i);
                            }
                            if ui.button("Delete").clicked() {
                                self.delete_prefab(i);
                                prefab_deleted = true;
                            }
                        });
                    }
                    if !self.import_jobs.is_empty() {
                        ui.separator();
                        let mut cancel_ids = Vec::new();
                        let jobs: Vec<(u64, String, String, Option<f32>, f64, bool)> = self
                            .import_jobs
                            .iter()
                            .map(|job| {
                                let (phase, cancelled) = {
                                    let progress = job.progress.lock().unwrap();
                                    (progress.phase.clone(), progress.cancelled)
                                };
                                (
                                    job.id,
                                    job.path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| "mesh".to_string()),
                                    phase,
                                    job.fraction(),
                                    job.started.elapsed().as_secs_f64(),
                                    cancelled,
                                )
                            })
                            .collect();
                        for (id, name, phase, fraction, elapsed, cancelled) in jobs {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(format!(
                                    "Importing {name} · {phase} · {elapsed:.1}s{}",
                                    if cancelled { " · cancelling…" } else { "" }
                                ));
                                if let Some(fraction) = fraction {
                                    ui.add(egui::ProgressBar::new(fraction).desired_width(170.0));
                                }
                                if ui.button("Cancel").clicked() {
                                    cancel_ids.push(id);
                                }
                            });
                        }
                        for id in cancel_ids {
                            self.cancel_import_job(id);
                        }
                    }
                    if !self.scene.assets.is_empty() {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label("Search:");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.asset_search)
                                    .hint_text("filter assets by name or path")
                                    .desired_width(220.0),
                            );
                        });
                        let query = self.asset_search.to_lowercase();
                        ui.horizontal_wrapped(|ui| {
                            let assets = self.scene.assets.clone();
                            // Missing-file flags are stat calls; cache them
                            // instead of hitting the disk every frame.
                            if self.asset_missing.len() != assets.len()
                                || self.asset_missing_at.elapsed()
                                    > std::time::Duration::from_secs(2)
                            {
                                self.asset_missing = assets
                                    .iter()
                                    .map(|a| !std::path::Path::new(&a.path).exists())
                                    .collect();
                                self.asset_missing_at = std::time::Instant::now();
                            }
                            for (i, asset) in assets.iter().enumerate() {
                                if !query.is_empty()
                                    && !asset.name.to_lowercase().contains(&query)
                                    && !asset.path.to_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                let missing = self.asset_missing.get(i).copied().unwrap_or(false);
                                let path = asset.path.clone();
                                let is_image = std::path::Path::new(&path)
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| {
                                        matches!(
                                            e.to_ascii_lowercase().as_str(),
                                            "png" | "jpg" | "jpeg" | "bmp"
                                        )
                                    });
                                let thumb = if is_image {
                                    if !self.asset_thumbs.contains_key(&path) {
                                        let tex = image::open(&path).ok().map(|img| {
                                            let rgba = img.to_rgba8();
                                            let small = image::imageops::thumbnail(&rgba, 40, 40);
                                            let (w, h) = small.dimensions();
                                            let color =
                                                egui::ColorImage::from_rgba_unmultiplied(
                                                    [w as usize, h as usize],
                                                    small.as_raw(),
                                                );
                                            ctx.load_texture(
                                                format!("asset-thumb-{path}"),
                                                color,
                                                egui::TextureOptions::LINEAR,
                                            )
                                        });
                                        self.asset_thumbs.insert(path.clone(), tex);
                                    }
                                    self.asset_thumbs.get(&path).and_then(|t| t.clone())
                                } else {
                                    None
                                };
                                ui.horizontal(|ui| {
                                    if let Some(tex) = &thumb {
                                        ui.image((tex.id(), egui::vec2(26.0, 26.0)));
                                    }
                                    if ui
                                        .button(format!("▦ {}", asset.name))
                                        .on_hover_text(&asset.path)
                                        .clicked()
                                    {
                                        let entity = nex_engine::Entity::from_asset(
                                            asset.name.clone(),
                                            i as u32,
                                            Vec3::new(0.0, 0.5, 0.0),
                                        );
                                        let idx = self.scene.add(entity);
                                        self.scene.selected = Some(idx);
                                        self.log(
                                            Level::Info,
                                            format!("Placed asset '{}'", asset.name),
                                        );
                                    }
                                });
                                if missing {
                                    ui.label(
                                        RichText::new("⚠ missing file")
                                            .size(11.0)
                                            .color(Color32::from_rgb(230, 120, 90)),
                                    );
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

    pub(crate) fn ui_menu_bar(&mut self, ctx: &Context) {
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
                    ui.checkbox(&mut self.show_modifiers, "Modifiers");
                    ui.checkbox(&mut self.show_sculpt, "Sculpt");
                    ui.checkbox(&mut self.show_shapekeys, "Shape Keys");
                    ui.checkbox(&mut self.show_paint, "Paint");
                    ui.checkbox(&mut self.show_retopo, "Retopo");
                    ui.checkbox(&mut self.show_nla, "NLA / Animation");
                    ui.checkbox(&mut self.show_materials, "Material Graph");
                    ui.checkbox(&mut self.show_uv, "UV Editor");
                    ui.separator();
                    ui.label("View presets:");
                    if ui.button("Front (F1)").clicked() {
                        self.camera.set_preset("front");
                        ui.close_menu();
                    }
                    if ui.button("Back (F2)").clicked() {
                        self.camera.set_preset("back");
                        ui.close_menu();
                    }
                    if ui.button("Left (F3)").clicked() {
                        self.camera.set_preset("left");
                        ui.close_menu();
                    }
                    if ui.button("Right (F4)").clicked() {
                        self.camera.set_preset("right");
                        ui.close_menu();
                    }
                    if ui.button("Top (F5)").clicked() {
                        self.camera.set_preset("top");
                        ui.close_menu();
                    }
                    if ui.button("Bottom (F6)").clicked() {
                        self.camera.set_preset("bottom");
                        ui.close_menu();
                    }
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

    pub(crate) fn ui_toolbar(&mut self, ctx: &Context) {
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
                if ui.button("Auto-weight").clicked() {
                    self.execute_command("add_skinned_auto");
                }
                ui.separator();
                if ui.button("Export glTF").clicked() {
                    self.export_gltf();
                }
                ui.separator();
                ui.label("Snap:");
                ui.add(
                    egui::DragValue::new(&mut self.snap_size)
                        .speed(0.05)
                        .range(0.01..=10.0)
                        .suffix("u"),
                );
                ui.separator();
                ui.label("FOV:");
                ui.add(
                    egui::DragValue::new(&mut self.camera.fov_deg)
                        .speed(1.0)
                        .range(10.0..=120.0)
                        .suffix("°"),
                );
                if ui.small_button("Reset cam").clicked() {
                    self.camera = nex_engine::Camera::default();
                }
                if ui
                    .small_button(if self.camera.ortho {
                        "Ortho ✓"
                    } else {
                        "Ortho"
                    })
                    .clicked()
                {
                    self.camera.ortho = !self.camera.ortho;
                }
                if ui
                    .small_button(if self.tex_wrap { "Wrap ✓" } else { "Wrap" })
                    .clicked()
                {
                    self.tex_wrap = !self.tex_wrap;
                    if let Some(r) = self.renderer.as_mut() {
                        r.set_tex_wrap(self.tex_wrap);
                    }
                }
                ui.separator();
                ui.label("Grid:");
                let before = self.grid_step;
                if ui.small_button("+").clicked() {
                    self.grid_step += 1;
                }
                if ui.small_button("-").clicked() {
                    self.grid_step = (self.grid_step - 1).max(1);
                }
                ui.label(format!("{}", self.grid_step));
                if self.grid_step != before
                    && let Some(r) = self.renderer.as_mut()
                {
                    r.set_grid_step(self.grid_step);
                }
                ui.separator();
                ui.label("Debug:");
                let dbg = &mut self.debug_view;
                for (v, name) in [
                    (0u32, "Off"),
                    (1, "Albedo"),
                    (2, "Normal"),
                    (3, "Rough"),
                    (4, "Metal"),
                    (5, "Emit"),
                ] {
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

    pub(crate) fn ui_statusbar(&mut self, ctx: &Context) {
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

    pub(crate) fn ui_palette(&mut self, ctx: &Context) {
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

    pub(crate) fn ui_particles(&mut self, ctx: &Context) {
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

    pub(crate) fn ui_physics(&mut self, ctx: &Context) {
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

    pub(crate) fn ui_profiler(&mut self, ctx: &Context) {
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

    pub(crate) fn ui_blueprint(&mut self, ctx: &Context) {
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
                        self.blueprint
                            .add(nex_engine::NodeKind::Spawn, 220.0, 260.0);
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
                if let Some(sel) = self.blueprint.selected
                    && let Some(node) = self.blueprint.nodes.get_mut(sel)
                {
                    ui.horizontal(|ui| {
                        ui.label(format!("{} param:", node.kind.label()));
                        ui.text_edit_singleline(&mut node.param);
                    });
                }
                ui.separator();
                blueprint_panel::draw(ui, &mut self.blueprint);
            });
        self.show_blueprint = open;
    }

    pub(crate) fn ui_shapekeys(&mut self, ctx: &Context) {
        if !self.show_shapekeys {
            return;
        }
        let mut open = self.show_shapekeys;
        egui::Window::new("Shape Keys")
            .open(&mut open)
            .default_width(320.0)
            .show(ctx, |ui| {
                let target = self
                    .scene
                    .selected
                    .and_then(|i| self.scene.entities.get(i))
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "No selection".to_string());
                ui.label(format!("Target: {target}"));
                ui.horizontal(|ui| {
                    if ui.button("Add Key from current").clicked() {
                        self.add_shape_key_from_current();
                    }
                    if ui.button("Apply (blend)").clicked() {
                        self.apply_shape_keys();
                    }
                });
                ui.separator();
                let mut remove: Option<usize> = None;
                for i in 0..self.shapekeys.keys.len() {
                    let name = self.shapekeys.keys[i].name.clone();
                    ui.horizontal(|ui| {
                        let mut w = self.shapekeys.weights[i];
                        if ui
                            .add(egui::Slider::new(&mut w, 0.0..=1.0).text(&name))
                            .changed()
                        {
                            self.shapekeys.set_weight(i, w);
                        }
                        if ui.small_button("✕").clicked() {
                            remove = Some(i);
                        }
                    });
                }
                if let Some(i) = remove {
                    self.shapekeys.keys.remove(i);
                    self.shapekeys.weights.remove(i);
                }
                if self.shapekeys.keys.is_empty() {
                    ui.label(
                        RichText::new("Sculpt or edit the mesh, then 'Add Key from current'.")
                            .size(11.0)
                            .color(Color32::from_gray(140)),
                    );
                }
            });
        self.show_shapekeys = open;
    }

    pub(crate) fn ui_retopo(&mut self, ctx: &Context) {
        if !self.show_retopo {
            return;
        }
        let mut open = self.show_retopo;
        egui::Window::new("Retopo")
            .open(&mut open)
            .default_width(300.0)
            .show(ctx, |ui| {
                let target = self
                    .scene
                    .selected
                    .and_then(|i| self.scene.entities.get(i))
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "No selection".to_string());
                ui.label(format!("Target: {target}"));
                ui.horizontal(|ui| {
                    if ui.button("Add vertex").clicked()
                        && let Some(i) = self.scene.selected
                    {
                        let p = self.scene.entities[i].transform.position;
                        self.retopo.add_vertex(p);
                    }
                    if ui.button("Snap vertex to surface").clicked()
                        && let Some(i) = self.scene.selected
                        && let Some(last) = self.retopo.vertices.last().cloned()
                        && let Some(base) = self.entity_base_mesh(i)
                        && let Some(snapped) = nex_engine::snap_to_surface(&base, last)
                        && let Some(v) = self.retopo.vertices.last_mut()
                    {
                        *v = snapped;
                    }
                });
                ui.label(format!("Vertices: {}", self.retopo.vertices.len()));
                ui.label(format!("Quads: {}", self.retopo.quads.len()));
                if ui.button("Add quad (last 4)").clicked() {
                    let n = self.retopo.vertices.len() as u32;
                    if n >= 4 {
                        self.retopo.add_quad(n - 4, n - 3, n - 2, n - 1);
                    }
                }
                if ui.button("Convert to mesh").clicked()
                    && let Some(i) = self.scene.selected
                {
                    let data = self.retopo.to_mesh_data();
                    let em = nex_engine::EditableMesh::from_mesh_data(&data);
                    self.scene.edit_meshes.insert(i, em);
                    if let Some(r) = self.renderer.as_mut() {
                        r.invalidate_asset(u32::MAX - i as u32);
                    }
                    self.dirty = true;
                }
            });
        self.show_retopo = open;
    }

    pub(crate) fn ui_paint(&mut self, ctx: &Context) {
        if !self.show_paint {
            return;
        }
        let mut open = self.show_paint;
        egui::Window::new("Paint")
            .open(&mut open)
            .default_width(300.0)
            .show(ctx, |ui| {
                let target = self
                    .scene
                    .selected
                    .and_then(|i| self.scene.entities.get(i))
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "No selection".to_string());
                ui.label(format!("Target: {target}"));
                ui.horizontal(|ui| {
                    for mode in [nex_engine::PaintMode::Color, nex_engine::PaintMode::Erase] {
                        if ui
                            .selectable_label(self.paint_mode == mode, mode.label())
                            .clicked()
                        {
                            self.paint_mode = mode;
                        }
                    }
                });
                ui.color_edit_button_rgba_unmultiplied(&mut self.paint_color);
                ui.add(egui::Slider::new(&mut self.paint_radius, 0.05..=5.0).text("Radius"));
                ui.add(egui::Slider::new(&mut self.paint_strength, 0.0..=1.0).text("Strength"));
                ui.label(
                    RichText::new("Applies the brush at the selected entity's origin.")
                        .size(11.0)
                        .color(Color32::from_gray(140)),
                );
                if let Some(i) = self.scene.selected
                    && let Some(p) = self.paint_meshes.get_mut(&i)
                {
                    p.sync();
                    ui.horizontal(|ui| {
                        ui.label(format!("Layer {}/{}", p.active + 1, p.layers.len()));
                        if ui.small_button("◀").on_hover_text("Lower layer").clicked() {
                            p.active = p.active.saturating_sub(1);
                        }
                        if ui.small_button("▶").on_hover_text("Upper layer").clicked() {
                            p.active = (p.active + 1).min(p.layers.len() - 1);
                        }
                        if ui.small_button("+").on_hover_text("Add layer").clicked() {
                            p.add_layer();
                        }
                        if ui.small_button("−").on_hover_text("Remove layer").clicked() {
                            p.remove_layer(p.active);
                        }
                    });
                } else {
                    ui.label(
                        RichText::new("Paint once to create a paint layer stack.")
                            .size(11.0)
                            .color(Color32::from_gray(140)),
                    );
                }
                if ui.button("Apply paint").clicked() {
                    self.execute_command("paint");
                }
            });
        self.show_paint = open;
    }

    pub(crate) fn ui_sculpt(&mut self, ctx: &Context) {
        if !self.show_sculpt {
            return;
        }
        let mut open = self.show_sculpt;
        egui::Window::new("Sculpt")
            .open(&mut open)
            .default_width(300.0)
            .show(ctx, |ui| {
                let target = self
                    .scene
                    .selected
                    .and_then(|i| self.scene.entities.get(i))
                    .map(|e| e.name.clone())
                    .unwrap_or_else(|| "No selection".to_string());
                ui.label(format!("Target: {target}"));
                ui.horizontal(|ui| {
                    ui.label("Brush");
                    for b in [
                        nex_engine::Brush::Draw,
                        nex_engine::Brush::Crease,
                        nex_engine::Brush::Grab,
                        nex_engine::Brush::Smooth,
                    ] {
                        if ui
                            .selectable_label(self.sculpt_brush == b, b.label())
                            .clicked()
                        {
                            self.sculpt_brush = b;
                        }
                    }
                });
                ui.add(egui::Slider::new(&mut self.sculpt_radius, 0.05..=5.0).text("Radius"));
                ui.add(egui::Slider::new(&mut self.sculpt_strength, -1.0..=1.0).text("Strength"));
                ui.label(
                    RichText::new(
                        "Applies at the selected entity's origin. Radius/strength in world units.",
                    )
                    .size(11.0)
                    .color(Color32::from_gray(140)),
                );
                if ui.button("Apply brush").clicked() {
                    self.apply_sculpt_brush();
                }
            });
        self.show_sculpt = open;
    }

    pub(crate) fn ui_timeline(&mut self, ctx: &Context) {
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
                    let names: Vec<String> = self
                        .scene
                        .animations
                        .iter()
                        .map(|c| c.name.clone())
                        .collect();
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
                        ui.add(
                            egui::Slider::new(&mut self.anim_clip.tension, 0.0..=1.0)
                                .text("Tension"),
                        );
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
                        if ui.button("Paste key").clicked()
                            && let Some(t) = self.anim_clipboard
                        {
                            self.anim_clip.add_keyframe(self.anim_state.time, t);
                            self.anim_state.clip = Some(self.anim_clip.clone());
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

    pub(crate) fn ui_uv_editor(&mut self, ctx: &Context) {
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
                    if ui
                        .button("Smart UV Project")
                        .on_hover_text("Unwrap + pack islands into 0..1")
                        .clicked()
                        && let Some(index) = self.scene.selected
                    {
                        let data = match self.scene.entities[index].mesh {
                            MeshSource::Primitive(p) => match p {
                                nex_engine::Primitive::Cube => {
                                    nex_engine::mesh::cube(0.5, [1.0; 3])
                                }
                                nex_engine::Primitive::Sphere => {
                                    nex_engine::mesh::sphere(0.5, 48, 32, [1.0; 3])
                                }
                                nex_engine::Primitive::Plane => {
                                    nex_engine::mesh::plane(1.0, [1.0; 3])
                                }
                                nex_engine::Primitive::Cone => {
                                    nex_engine::mesh::cone(0.5, 1.0, 32, [1.0; 3])
                                }
                                nex_engine::Primitive::Torus => {
                                    nex_engine::mesh::torus(0.7, 0.2, 32, 12, [1.0; 3])
                                }
                                nex_engine::Primitive::Terrain => {
                                    nex_engine::mesh::terrain(4.0, 16, 0.8, 7, [1.0; 3])
                                }
                                nex_engine::Primitive::Cylinder => {
                                    nex_engine::mesh::cylinder(0.5, 1.0, 32, [1.0; 3])
                                }
                                nex_engine::Primitive::Capsule => {
                                    nex_engine::mesh::capsule(0.5, 1.5, 32, 16, [1.0; 3])
                                }
                            },
                            MeshSource::Asset(ai) => match self.scene.assets.get(ai as usize) {
                                Some(asset) => {
                                    match nex_engine::gltf_import::load(std::path::Path::new(
                                        &asset.path,
                                    )) {
                                        Ok(d) => d,
                                        Err(e) => {
                                            self.log(
                                                Level::Error,
                                                format!("UV unwrap: load failed: {e}"),
                                            );
                                            return;
                                        }
                                    }
                                }
                                None => {
                                    self.log(Level::Error, "UV unwrap: missing asset");
                                    return;
                                }
                            },
                        };
                        let unwrapped = nex_engine::smart_project(&data, 0.02);
                        let em = nex_engine::EditableMesh::from_mesh_data(&unwrapped);
                        self.scene.edit_meshes.insert(index, em);
                        if let Some(r) = self.renderer.as_mut() {
                            r.invalidate_asset(u32::MAX - index as u32);
                        }
                        self.dirty = true;
                        self.log(Level::Info, "Smart UV Project applied");
                    }
                });
                ui.separator();
                uv_editor::draw(ui, &self.scene);
            });
        self.show_uv = open;
    }

    pub(crate) fn ui_ai_window(&mut self, ctx: &Context) {
        if !self.show_ai {
            return;
        }
        let mut open = self.show_ai;
        egui::Window::new("AI diagnostics")
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                ui.label(
                    "Collects real diagnostics from the NEX toolchain so the AI layer \
                     has grounded context instead of guessing.",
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

    pub(crate) fn ui_viewport(
        &mut self,
        ctx: &Context,
    ) -> Option<(nex_engine::ViewportRect, Rect)> {
        let mut result = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                let size = ui.available_size();
                let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                let ppp = ui.ctx().pixels_per_point();
                let viewport = nex_engine::ViewportRect {
                    x: rect.min.x * ppp,
                    y: rect.min.y * ppp,
                    width: rect.width() * ppp,
                    height: rect.height() * ppp,
                };
                result = Some((viewport, rect));

                // Game mode replaces every editor interaction with the FPS HUD.
                if self.game_mode {
                    if !self.game_pointer_locked
                        && response.dragged_by(egui::PointerButton::Secondary)
                    {
                        let d = response.drag_delta();
                        if let Some(session) = self.game_session.as_mut()
                            && session.phase == nex_engine::GamePhase::Playing
                        {
                            session.player.add_look(d.x, d.y);
                        }
                    }
                    let painter = ui.painter_at(rect);
                    self.game_hud(&painter, rect);
                    return;
                }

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
                // In Edit Mode with a selection the gizmo targets the selected
                // vertices; otherwise it transforms the whole entity.
                let mesh_pivot = if self.edit_mode {
                    self.mesh_selection_pivot_world()
                } else {
                    None
                };
                let origin = mesh_pivot
                    .or_else(|| self.scene.selected_entity().map(|e| e.transform.position));
                let handles = origin
                    .map(|o| gizmo::axis_handles(&self.camera, viewport, rect, o))
                    .unwrap_or_default();
                let hovered = pointer.and_then(|p| gizmo::pick_handle(&handles, p, 10.0));

                if response.drag_started_by(egui::PointerButton::Primary)
                    && let (Some(p), Some(axis)) = (pointer, hovered)
                {
                    if mesh_pivot.is_some() {
                        self.mesh_drag = self.begin_mesh_drag(axis, p, viewport, rect);
                    } else if let Some(entity) = self.scene.selected_entity() {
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

                // Box select: LMB drag on empty viewport area (Edit Mode).
                if self.edit_mode
                    && hovered.is_none()
                    && self.mesh_drag.is_none()
                    && self.drag.is_none()
                {
                    if response.drag_started_by(egui::PointerButton::Primary)
                        && let Some(p) = pointer
                    {
                        self.box_select_start = Some(p);
                    }
                    if let Some(start) = self.box_select_start {
                        if response.dragged_by(egui::PointerButton::Primary)
                            && let Some(p) = pointer
                        {
                            let area = Rect::from_two_pos(start, p);
                            painter.rect_filled(
                                area,
                                2.0,
                                Color32::from_rgba_unmultiplied(90, 150, 255, 40),
                            );
                            painter.rect_stroke(
                                area,
                                2.0,
                                Stroke::new(1.5_f32, style::ACCENT),
                            );
                        }
                        if response.drag_stopped_by(egui::PointerButton::Primary) {
                            self.box_select_start = None;
                            if let Some(p) = pointer {
                                let area = Rect::from_two_pos(start, p);
                                if area.width() > 4.0 && area.height() > 4.0 {
                                    let additive = ctx.input(|i| i.modifiers.shift);
                                    self.select_in_screen_rect(viewport, rect, area, additive);
                                }
                            }
                        }
                    }
                }

                if let Some(md) = self.mesh_drag.clone() {
                    if response.dragged_by(egui::PointerButton::Primary)
                        && let Some(p) = pointer
                    {
                        let ctrl = ctx.input(|i| i.modifiers.command);
                        let snap = if ctrl || self.snap_enabled {
                            Some(self.snap_size)
                        } else {
                            None
                        };
                        self.apply_mesh_drag(&md, p, snap);
                    }
                    if response.drag_stopped_by(egui::PointerButton::Primary) {
                        self.mesh_drag = None;
                        self.log(Level::Info, "Mesh transform applied");
                    }
                } else if let Some(drag) = self.drag.clone() {
                    if response.dragged_by(egui::PointerButton::Primary)
                        && let Some(p) = pointer
                            && let Some(entity) = self.scene.selected_entity_mut() {
                                let ctrl = ctx.input(|i| i.modifiers.command);
                                let snap = if ctrl || self.snap_enabled {
                                    Some(self.snap_size)
                                } else {
                                    None
                                };
                                drag.apply_with_snap(p, &mut entity.transform, snap);
                            }
                    if response.drag_stopped_by(egui::PointerButton::Primary) {
                        self.drag = None;
                    }
                } else if response.clicked() && hovered.is_none()
                    && let Some(p) = pointer {
                        if self.edit_mode {
                            let additive = ctx.input(|i| i.modifiers.shift);
                            self.pick_mesh_element(viewport, rect, p, additive);
                        } else {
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
                if self.edit_mode {
                    self.draw_edit_overlay(&painter, viewport, rect);
                }
                gizmo::draw(
                    &painter,
                    self.gizmo_mode,
                    &handles,
                    hovered,
                    self.mesh_drag
                        .as_ref()
                        .map(|d| d.drag.axis)
                        .or_else(|| self.drag.as_ref().map(|d| d.axis)),
                );

                // --- HUD -------------------------------------------------------------
                let stats = self
                    .renderer
                    .as_ref()
                    .map(|r| r.stats)
                    .unwrap_or_default();
                let fps = self.fps();
                self.profiler.push(
                    fps,
                    self.last_dt_ms,
                    stats.gpu_total_ms(),
                    stats.draw_calls,
                    stats.triangles,
                    stats.culled_entities,
                );
                let (p50, p99) = self.profiler.percentiles();
                let cam = self.camera.position();
                let hud = format!(
                    "{fps:.0} fps · frame {p50:.1}/{p99:.1} ms · cpu {:.1} ms · gpu {:.1} ms · {} draws · {} tris · {} vis / {} culled · {} entities{}{}\ncamera ({:.2}, {:.2}, {:.2}) · gizmo: {}",
                    stats.cpu_ms,
                    stats.gpu_total_ms(),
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
                let hud_color = if p99 > profiler::BUDGET_MS * 1.25 {
                    Color32::from_rgb(255, 140, 120)
                } else if p99 > profiler::BUDGET_MS {
                    Color32::from_rgb(245, 205, 120)
                } else {
                    Color32::from_rgba_unmultiplied(210, 220, 235, 220)
                };
                painter.text(
                    rect.min + egui::vec2(10.0, 8.0),
                    egui::Align2::LEFT_TOP,
                    hud,
                    FontId::monospace(12.0),
                    hud_color,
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
}

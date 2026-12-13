//! Command palette (Ctrl+K) with fuzzy search.

use egui::{Color32, Key, Sense, Vec2};

/// A palette command.
#[derive(Clone)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

/// Built-in command list.
pub fn builtin_commands() -> Vec<Command> {
    vec![
        Command {
            id: "new",
            label: "New Project",
            shortcut: "Ctrl+N",
        },
        Command {
            id: "open",
            label: "Open Project",
            shortcut: "Ctrl+O",
        },
        Command {
            id: "save",
            label: "Save Project",
            shortcut: "Ctrl+S",
        },
        Command {
            id: "build_cooked",
            label: "Build Cooked Game (bake assets)",
            shortcut: "",
        },
        Command {
            id: "build_player",
            label: "Build Standalone Player",
            shortcut: "",
        },
        Command {
            id: "export_gltf",
            label: "Export glTF",
            shortcut: "",
        },
        Command {
            id: "import_nex",
            label: "Import NEX Scene",
            shortcut: "",
        },
        Command {
            id: "play",
            label: "Play / Stop NEX",
            shortcut: "Ctrl+P",
        },
        Command {
            id: "undo",
            label: "Undo",
            shortcut: "Ctrl+Z",
        },
        Command {
            id: "redo",
            label: "Redo",
            shortcut: "Ctrl+Y",
        },
        Command {
            id: "delete",
            label: "Delete Selected",
            shortcut: "Del",
        },
        Command {
            id: "duplicate",
            label: "Duplicate Selected",
            shortcut: "Ctrl+D",
        },
        Command {
            id: "focus",
            label: "Focus Selected",
            shortcut: "F",
        },
        Command {
            id: "frame_all",
            label: "Frame All",
            shortcut: "Home",
        },
        Command {
            id: "gizmo_translate",
            label: "Gizmo: Translate",
            shortcut: "W",
        },
        Command {
            id: "gizmo_rotate",
            label: "Gizmo: Rotate",
            shortcut: "E",
        },
        Command {
            id: "gizmo_scale",
            label: "Gizmo: Scale",
            shortcut: "R",
        },
        Command {
            id: "wireframe",
            label: "Toggle Wireframe",
            shortcut: "Z",
        },
        Command {
            id: "panel_hierarchy",
            label: "Toggle Hierarchy",
            shortcut: "",
        },
        Command {
            id: "panel_inspector",
            label: "Toggle Inspector",
            shortcut: "",
        },
        Command {
            id: "panel_assets",
            label: "Toggle Asset Browser",
            shortcut: "",
        },
        Command {
            id: "panel_console",
            label: "Toggle Console",
            shortcut: "",
        },
        Command {
            id: "panel_profiler",
            label: "Toggle Profiler",
            shortcut: "",
        },
        Command {
            id: "toggle_vsync",
            label: "Toggle VSync",
            shortcut: "",
        },
        Command {
            id: "toggle_fxaa",
            label: "Toggle FXAA",
            shortcut: "",
        },
        Command {
            id: "play_scene",
            label: "Play Current Scene",
            shortcut: "F5",
        },
        Command {
            id: "add_player_start",
            label: "Add Player Start",
            shortcut: "",
        },
        Command {
            id: "add_pickup",
            label: "Add Pickup",
            shortcut: "",
        },
        Command {
            id: "add_trigger",
            label: "Add Trigger",
            shortcut: "",
        },
        Command {
            id: "add_hazard",
            label: "Add Hazard",
            shortcut: "",
        },
        Command {
            id: "add_enemy",
            label: "Add Enemy",
            shortcut: "",
        },
        Command {
            id: "add_vehicle_start",
            label: "Add Vehicle Start",
            shortcut: "",
        },
        Command {
            id: "add_vehicle_prefab",
            label: "Add Vehicle (prefab)",
            shortcut: "",
        },
        Command {
            id: "add_garage_prefab",
            label: "Add Garage Pad (prefab)",
            shortcut: "",
        },
        Command {
            id: "add_mover",
            label: "Add Moving Platform",
            shortcut: "",
        },
        Command {
            id: "create_prefab",
            label: "Create Prefab from Selected Subtree",
            shortcut: "",
        },
        Command {
            id: "toggle_game_mode",
            label: "Toggle Neon Arena (demo game)",
            shortcut: "",
        },
        Command {
            id: "panel_particles",
            label: "Toggle Particles",
            shortcut: "",
        },
        Command {
            id: "panel_physics",
            label: "Toggle Physics",
            shortcut: "",
        },
        Command {
            id: "panel_timeline",
            label: "Toggle Timeline",
            shortcut: "",
        },
        Command {
            id: "panel_materials",
            label: "Toggle Material Graph",
            shortcut: "",
        },
        Command {
            id: "panel_uv",
            label: "Toggle UV Editor",
            shortcut: "",
        },
        Command {
            id: "add_cube",
            label: "Add Cube",
            shortcut: "",
        },
        Command {
            id: "add_sphere",
            label: "Add Sphere",
            shortcut: "",
        },
        Command {
            id: "add_plane",
            label: "Add Plane",
            shortcut: "",
        },
        Command {
            id: "add_skinned",
            label: "Add Skinned Demo",
            shortcut: "",
        },
    ]
}

/// State of the palette.
#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub query: String,
    pub selected: usize,
}

impl Palette {
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.query.clear();
            self.selected = 0;
        }
    }

    /// Filtered commands matching the query (substring, case-insensitive).
    pub fn filtered(&self, commands: &[Command]) -> Vec<Command> {
        let q = self.query.to_lowercase();
        commands
            .iter()
            .filter(|c| q.is_empty() || c.label.to_lowercase().contains(&q))
            .cloned()
            .collect()
    }
}

/// Draw the palette. Returns the activated command id, if any.
pub fn draw(
    ui: &mut egui::Ui,
    palette: &mut Palette,
    commands: &[Command],
) -> Option<&'static str> {
    if !palette.open {
        return None;
    }
    let filtered = palette.filtered(commands);
    let mut activated: Option<&'static str> = None;

    // Input handling.
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let up = ui.input(|i| i.key_pressed(Key::ArrowUp));
    let down = ui.input(|i| i.key_pressed(Key::ArrowDown));
    let esc = ui.input(|i| i.key_pressed(Key::Escape));
    if esc {
        palette.open = false;
        return None;
    }
    if up && palette.selected > 0 {
        palette.selected -= 1;
    }
    if down && palette.selected + 1 < filtered.len() {
        palette.selected += 1;
    }

    egui::Frame::none()
        .fill(Color32::from_rgb(30, 33, 40))
        .inner_margin(egui::Margin::same(8.0))
        .rounding(egui::Rounding::same(6.0))
        .show(ui, |ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut palette.query)
                    .hint_text("Type a command...")
                    .desired_width(f32::INFINITY),
            );
            if resp.changed() {
                palette.selected = 0;
            }
            if enter && !filtered.is_empty() {
                activated = Some(filtered[palette.selected].id);
            }
            ui.separator();
            for (row, cmd) in filtered.iter().enumerate() {
                let selected = row == palette.selected;
                let text = if cmd.shortcut.is_empty() {
                    cmd.label.to_string()
                } else {
                    format!("{}\t{}", cmd.label, cmd.shortcut)
                };
                let rect = ui.available_rect_before_wrap();
                let resp =
                    ui.allocate_response(Vec2::new(ui.available_width(), 24.0), Sense::click());
                if selected {
                    ui.painter()
                        .rect_filled(rect, 3.0, Color32::from_rgb(60, 90, 140));
                }
                if resp.hovered() {
                    palette.selected = row;
                }
                if resp.clicked() {
                    activated = Some(cmd.id);
                }
                let text_pos = rect.min + Vec2::new(8.0, 5.0);
                ui.painter().text(
                    text_pos,
                    egui::Align2::LEFT_TOP,
                    text,
                    egui::FontId::proportional(13.0),
                    if selected {
                        Color32::WHITE
                    } else {
                        Color32::from_gray(200)
                    },
                );
            }
            if filtered.is_empty() {
                ui.label("No matching commands");
            }
        });

    activated
}

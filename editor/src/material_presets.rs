//! Material presets: named PBR parameter sets.

use egui::{Color32, RichText};
use nex_engine::scene::Entity;

#[derive(Clone, Debug)]
pub struct MaterialPreset {
    pub name: String,
    pub color: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub emission: [f32; 3],
    pub ao: f32,
}

impl MaterialPreset {
    #[allow(dead_code)] // capture API, not yet exposed in the preset UI.
    pub fn capture(name: impl Into<String>, e: &Entity) -> Self {
        Self {
            name: name.into(),
            color: e.color,
            metallic: e.metallic,
            roughness: e.roughness,
            emission: e.emission,
            ao: e.ao,
        }
    }

    pub fn apply(&self, e: &mut Entity) {
        e.color = self.color;
        e.metallic = self.metallic;
        e.roughness = self.roughness;
        e.emission = self.emission;
        e.ao = self.ao;
    }
}

pub fn builtin() -> Vec<MaterialPreset> {
    vec![
        MaterialPreset {
            name: "Gold".into(),
            color: [1.0, 0.76, 0.33],
            metallic: 1.0,
            roughness: 0.15,
            emission: [0.0; 3],
            ao: 1.0,
        },
        MaterialPreset {
            name: "Plastic".into(),
            color: [0.8, 0.2, 0.2],
            metallic: 0.0,
            roughness: 0.4,
            emission: [0.0; 3],
            ao: 1.0,
        },
        MaterialPreset {
            name: "Rubber".into(),
            color: [0.1, 0.1, 0.1],
            metallic: 0.0,
            roughness: 0.9,
            emission: [0.0; 3],
            ao: 1.0,
        },
        MaterialPreset {
            name: "Neon".into(),
            color: [0.1, 0.8, 1.0],
            metallic: 0.0,
            roughness: 0.3,
            emission: [0.1, 0.8, 1.0],
            ao: 1.0,
        },
    ]
}

/// Draw the preset list. Returns true if a preset was applied.
pub fn draw(ui: &mut egui::Ui, presets: &[MaterialPreset], entity: Option<&mut Entity>) -> bool {
    let Some(e) = entity else {
        ui.label("No selection");
        return false;
    };
    let mut applied = false;
    ui.horizontal_wrapped(|ui| {
        for p in presets {
            if ui
                .button(RichText::new(&p.name).color(Color32::from_rgb(200, 200, 210)))
                .clicked()
            {
                p.apply(e);
                applied = true;
            }
        }
    });
    applied
}

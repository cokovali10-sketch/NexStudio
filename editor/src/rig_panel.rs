//! Rig panel: bone hierarchy of the selected entity's skeleton.

use egui::{Color32, RichText};
use nex_engine::Skeleton;
use nex_engine::scene::Entity;

/// Draw the rig panel for an entity. Returns true if the skeleton changed.
pub fn draw(ui: &mut egui::Ui, entity: Option<&mut Entity>) -> bool {
    let Some(entity) = entity else {
        ui.label("No selection");
        return false;
    };

    let Some(skeleton) = entity.skeleton.as_mut() else {
        ui.label(RichText::new("No skeleton").color(Color32::from_gray(140)));
        if ui.button("Add 2-bone skeleton").clicked() {
            entity.skeleton = Some(default_skeleton());
            return true;
        }
        return false;
    };

    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("Bones: {}", skeleton.bones.len())).strong());
        if ui.button("Clear").clicked() {
            skeleton.bones.clear();
            changed = true;
        }
    });
    ui.separator();

    // Show bones as an indented tree.
    for i in 0..skeleton.bones.len() {
        let depth = depth_of(skeleton, i);
        let indent = "  ".repeat(depth);
        let name = skeleton.bones[i].name.clone();
        let pos = skeleton.bones[i].local.position;
        ui.label(
            RichText::new(format!(
                "{indent}{i}: {name}  ({:.1}, {:.1}, {:.1})",
                pos.x, pos.y, pos.z
            ))
            .monospace()
            .size(12.0),
        );
    }

    changed
}

fn depth_of(skeleton: &Skeleton, mut i: usize) -> usize {
    let mut depth = 0;
    loop {
        match skeleton.bones[i].parent {
            Some(p) if p < skeleton.bones.len() => {
                depth += 1;
                i = p;
            }
            _ => break,
        }
        if depth > 64 {
            break;
        }
    }
    depth
}

fn default_skeleton() -> Skeleton {
    use nex_engine::Vec3;
    use nex_engine::rig::{Bone, Transform};
    Skeleton {
        bones: vec![
            Bone {
                name: "root".into(),
                parent: None,
                local: Transform::default(),
                inverse_bind: identity(),
            },
            Bone {
                name: "child".into(),
                parent: Some(0),
                local: Transform {
                    position: Vec3::new(0.0, 1.0, 0.0),
                    ..Default::default()
                },
                inverse_bind: identity(),
            },
        ],
    }
}

fn identity() -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

//! UV editor panel for the editor.
//!
//! Draws the selected entity's UV layout on a 0..1 grid with a checkerboard
//! background. For primitives the UVs come from the mesh generators (box/spherical/
//! planar). For edited meshes the UVs are carried through EditableMesh.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use nex_engine::math::Vec3;
use nex_engine::{EditableMesh, MeshSource, Primitive, Scene};

const TILE: f32 = 32.0;

/// Draw the UV editor. Returns true if the UVs changed (not yet editable).
pub fn draw(ui: &mut egui::Ui, scene: &Scene) -> bool {
    let Some(entity) = scene.selected_entity() else {
        ui.label("No selection");
        return false;
    };

    let mesh_data = match entity.mesh {
        MeshSource::Primitive(p) => match p {
            Primitive::Cube => nex_engine::mesh::cube(0.5, [1.0; 3]),
            Primitive::Sphere => nex_engine::mesh::sphere(0.5, 48, 32, [1.0; 3]),
            Primitive::Plane => nex_engine::mesh::plane(1.0, [1.0; 3]),
            Primitive::Cone => nex_engine::mesh::cone(0.5, 1.0, 32, [1.0; 3]),
            Primitive::Torus => nex_engine::mesh::torus(0.7, 0.2, 32, 12, [1.0; 3]),
            Primitive::Terrain => nex_engine::mesh::terrain(4.0, 16, 0.8, 7, [1.0; 3]),
            Primitive::Cylinder => nex_engine::mesh::cylinder(0.5, 1.0, 32, [1.0; 3]),
            Primitive::Capsule => nex_engine::mesh::capsule(0.5, 1.5, 32, 16, [1.0; 3]),
        },
        MeshSource::Asset(i) => {
            let Some(asset) = scene.assets.get(i as usize) else {
                ui.label("Missing asset");
                return false;
            };
            match nex_engine::gltf_import::load(std::path::Path::new(&asset.path)) {
                Ok(d) => d,
                Err(e) => {
                    ui.label(format!("Load failed: {e}"));
                    return false;
                }
            }
        }
    };

    let edited = scene.edit_meshes.get(&scene.selected.unwrap_or(usize::MAX));
    let mesh_data = edited
        .map(|em: &EditableMesh| em.to_mesh_data())
        .unwrap_or(mesh_data);

    let (canvas_rect, _response) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let painter = ui.painter_at(canvas_rect);

    // Checkerboard background.
    let cols = (canvas_rect.width() / TILE).ceil() as i32;
    let rows = (canvas_rect.height() / TILE).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            let light = (r + c) % 2 == 0;
            let color = if light {
                Color32::from_rgb(52, 56, 66)
            } else {
                Color32::from_rgb(40, 44, 54)
            };
            let x = canvas_rect.min.x + c as f32 * TILE;
            let y = canvas_rect.min.y + r as f32 * TILE;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(x, y), Vec2::new(TILE, TILE)),
                0.0,
                color,
            );
        }
    }

    // 0..1 border.
    painter.rect_stroke(
        canvas_rect,
        0.0,
        Stroke::new(1.5_f32, Color32::from_rgb(120, 130, 150)),
    );

    // UV triangles.
    let to_screen = |uv: [f32; 2]| -> Pos2 {
        Pos2::new(
            canvas_rect.min.x + uv[0] * canvas_rect.width(),
            canvas_rect.min.y + (1.0 - uv[1]) * canvas_rect.height(),
        )
    };

    let verts = &mesh_data.vertices;
    let indices = &mesh_data.indices;
    let mesh_color = Color32::from_rgba_unmultiplied(120, 200, 255, 220);
    for tri in indices.as_chunks::<3>().0 {
        let a = to_screen(verts[tri[0] as usize].uv);
        let b = to_screen(verts[tri[1] as usize].uv);
        let c = to_screen(verts[tri[2] as usize].uv);
        painter.line_segment([a, b], Stroke::new(1.0_f32, mesh_color));
        painter.line_segment([b, c], Stroke::new(1.0_f32, mesh_color));
        painter.line_segment([c, a], Stroke::new(1.0_f32, mesh_color));
    }

    // UV vertices as small dots.
    for v in verts {
        let p = to_screen(v.uv);
        painter.circle_filled(p, 2.0, Color32::from_rgb(255, 200, 100));
    }

    // Axis labels.
    painter.text(
        canvas_rect.min + Vec2::new(4.0, 4.0),
        egui::Align2::LEFT_TOP,
        "UV (0,0)",
        egui::FontId::monospace(10.0),
        Color32::from_gray(160),
    );
    painter.text(
        canvas_rect.max - Vec2::new(4.0, 4.0),
        egui::Align2::RIGHT_BOTTOM,
        "(1,1)",
        egui::FontId::monospace(10.0),
        Color32::from_gray(160),
    );

    let _ = Vec3::ZERO; // silence unused import warning
    false
}

//! Blueprint editor panel.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use nex_engine::blueprint::{Blueprint, NodeKind};

const NW: f32 = 140.0;
const NH: f32 = 70.0;

/// Draw the blueprint canvas. Returns true if changed.
pub fn draw(ui: &mut egui::Ui, bp: &mut Blueprint) -> bool {
    let mut changed = false;
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    // Grid.
    let grid = Color32::from_rgba_unmultiplied(40, 44, 54, 160);
    for x in (0..rect.width() as i32).step_by(24) {
        painter.line_segment(
            [rect.min + Vec2::new(x as f32, 0.0), rect.min + Vec2::new(x as f32, rect.height())],
            Stroke::new(0.5, grid),
        );
    }
    for y in (0..rect.height() as i32).step_by(24) {
        painter.line_segment(
            [rect.min + Vec2::new(0.0, y as f32), rect.min + Vec2::new(rect.width(), y as f32)],
            Stroke::new(0.5, grid),
        );
    }

    // Edges.
    for (from, port, to) in &bp.edges {
        if let (Some(a), Some(b)) = (bp.nodes.get(*from), bp.nodes.get(*to)) {
            let pa = Pos2::new(a.x + NW, a.y + NH * 0.5);
            let pb = Pos2::new(b.x, b.y + NH * 0.5);
            let col = if *port == 0 {
                Color32::from_rgb(200, 200, 210)
            } else if *port == 1 {
                Color32::from_rgb(120, 220, 140)
            } else {
                Color32::from_rgb(230, 120, 120)
            };
            painter.line_segment([pa, pb], Stroke::new(2.0, col));
        }
    }

    // Nodes.
    let mut drag: Option<usize> = None;
    for (i, n) in bp.nodes.iter_mut().enumerate() {
        let r = Rect::from_min_size(Pos2::new(n.x, n.y), Vec2::new(NW, NH));
        let color = match n.kind {
            NodeKind::Event => Color32::from_rgb(90, 150, 255),
            NodeKind::Print => Color32::from_rgb(120, 180, 120),
            NodeKind::Move => Color32::from_rgb(200, 160, 100),
            NodeKind::Branch => Color32::from_rgb(180, 120, 200),
            NodeKind::Spawn => Color32::from_rgb(120, 180, 200),
        };
        painter.rect_filled(r, 4.0, Color32::from_rgb(32, 36, 44));
        painter.rect_stroke(r, 4.0, Stroke::new(1.5, color));
        painter.rect_filled(Rect::from_min_size(r.min, Vec2::new(NW, 20.0)), 4.0, color);
        painter.text(
            r.min + Vec2::new(8.0, 4.0),
            egui::Align2::LEFT_TOP,
            n.kind.label(),
            egui::FontId::proportional(12.0),
            Color32::from_rgb(20, 22, 28),
        );
        painter.text(
            r.min + Vec2::new(8.0, 28.0),
            egui::Align2::LEFT_TOP,
            &n.param,
            egui::FontId::monospace(11.0),
            Color32::from_gray(190),
        );
        // Output port.
        painter.circle_filled(Pos2::new(n.x + NW, n.y + NH * 0.5), 5.0, color);

        if response.dragged() {
            if let Some(p) = response.interact_pointer_pos() {
                if r.contains(p) {
                    drag = Some(i);
                }
            }
        }
        // Click node to select; if another is already selected, connect them.
        if response.clicked() {
            if let Some(p) = response.interact_pointer_pos() {
                if r.contains(p) {
                    let sel = bp.selected;
                    bp.selected = Some(i);
                    if let Some(from) = sel {
                        if from != i {
                            bp.edges.push((from, 0, i));
                            changed = true;
                        }
                    }
                }
            }
        }
    }
    if let Some(i) = drag {
        if let Some(p) = response.interact_pointer_pos() {
            bp.nodes[i].x = p.x - NW * 0.5;
            bp.nodes[i].y = p.y - NH * 0.5;
            changed = true;
        }
    }

    let _ = response;
    changed
}
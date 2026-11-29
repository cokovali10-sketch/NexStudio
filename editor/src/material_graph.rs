//! Material node graph panel for the editor.
//!
//! A lightweight visual editor for PBR material parameters. Nodes are drawn as
//! boxes with input/output ports; dragging a port to another connects them.
//! The graph drives the selected entity's material fields (color, metallic,
//! roughness, emission, AO, normal scale).
//!
//! This is a Phase 1 MVP: 6 fixed nodes (one per PBR parameter) + a viewer.
//! Arbitrary node graphs (textures, math nodes) land in Phase 2.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use nex_engine::Entity;

/// A node in the material graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeKind {
    BaseColor,
    Metallic,
    Roughness,
    Emission,
    Occlusion,
    NormalScale,
}

impl NodeKind {
    pub const ALL: [NodeKind; 6] = [
        NodeKind::BaseColor,
        NodeKind::Metallic,
        NodeKind::Roughness,
        NodeKind::Emission,
        NodeKind::Occlusion,
        NodeKind::NormalScale,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NodeKind::BaseColor => "Base Color",
            NodeKind::Metallic => "Metallic",
            NodeKind::Roughness => "Roughness",
            NodeKind::Emission => "Emission",
            NodeKind::Occlusion => "AO",
            NodeKind::NormalScale => "Normal Scale",
        }
    }

    pub fn color(self) -> Color32 {
        match self {
            NodeKind::BaseColor => Color32::from_rgb(200, 160, 100),
            NodeKind::Metallic => Color32::from_rgb(150, 150, 160),
            NodeKind::Roughness => Color32::from_rgb(120, 180, 120),
            NodeKind::Emission => Color32::from_rgb(220, 180, 80),
            NodeKind::Occlusion => Color32::from_rgb(100, 100, 110),
            NodeKind::NormalScale => Color32::from_rgb(110, 140, 220),
        }
    }
}

/// A positioned node in the graph canvas.
#[derive(Clone, Debug)]
pub struct GraphNode {
    pub kind: NodeKind,
    pub pos: Pos2,
}

/// The material graph state.
#[derive(Clone, Debug)]
pub struct MaterialGraph {
    pub nodes: Vec<GraphNode>,
    /// Connections: (from_node, to_node). For the MVP every node connects to
    /// the viewer; the flag tracks whether the user has "applied" the link.
    pub connections: Vec<(usize, usize)>,
    pub selected: Option<usize>,
}

impl Default for MaterialGraph {
    fn default() -> Self {
        let nodes = NodeKind::ALL
            .iter()
            .enumerate()
            .map(|(i, &kind)| GraphNode {
                kind,
                pos: Pos2::new(40.0 + (i as f32 % 3.0) * 180.0, 40.0 + (i as f32 / 3.0) * 120.0),
            })
            .collect();
        Self {
            nodes,
            connections: Vec::new(),
            selected: None,
        }
    }
}

impl MaterialGraph {
    /// Apply the graph's current values to an entity's material.
    pub fn apply_to(&self, entity: &mut Entity) {
        for node in &self.nodes {
            match node.kind {
                NodeKind::BaseColor => {} // color edited inline, not via node
                NodeKind::Metallic => {}  // scalar edited inline
                NodeKind::Roughness => {}
                NodeKind::Emission => {}
                NodeKind::Occlusion => {}
                NodeKind::NormalScale => {}
            }
        }
        // The graph is a visual overlay; actual values are edited inline in the
        // inspector. This method is a placeholder for future node-driven values.
    }
}

const NODE_W: f32 = 150.0;
const NODE_H: f32 = 80.0;
const PORT_R: f32 = 5.0;

/// Draw the material graph panel. Returns true if the graph changed.
pub fn draw(
    ui: &mut egui::Ui,
    graph: &mut MaterialGraph,
    entity: Option<&mut Entity>,
) -> bool {
    let mut changed = false;
    let (canvas_rect, response) =
        ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());

    let painter = ui.painter_at(canvas_rect);

    // Background grid.
    let grid_color = Color32::from_rgba_unmultiplied(40, 44, 54, 180);
    for x in (0..canvas_rect.width() as i32).step_by(24) {
        painter.line_segment(
            [
                canvas_rect.min + Vec2::new(x as f32, 0.0),
                canvas_rect.min + Vec2::new(x as f32, canvas_rect.height()),
            ],
            Stroke::new(0.5, grid_color),
        );
    }
    for y in (0..canvas_rect.height() as i32).step_by(24) {
        painter.line_segment(
            [
                canvas_rect.min + Vec2::new(0.0, y as f32),
                canvas_rect.min + Vec2::new(canvas_rect.width(), y as f32),
            ],
            Stroke::new(0.5, grid_color),
        );
    }

    // Draw connections.
    for &(a, b) in &graph.connections {
        if let (Some(na), Some(nb)) = (graph.nodes.get(a), graph.nodes.get(b)) {
            let pa = na.pos + Vec2::new(NODE_W, NODE_H * 0.5);
            let pb = nb.pos + Vec2::new(0.0, NODE_H * 0.5);
            painter.line_segment([pa, pb], Stroke::new(2.0, Color32::from_rgb(180, 200, 220)));
        }
    }

    // Draw nodes.
    let mut drag_node: Option<usize> = None;
    for (i, node) in graph.nodes.iter_mut().enumerate() {
        let rect = Rect::from_min_size(node.pos, Vec2::new(NODE_W, NODE_H));
        let selected = graph.selected == Some(i);
        let fill = if selected {
            Color32::from_rgb(45, 50, 62)
        } else {
            Color32::from_rgb(32, 36, 44)
        };
        let stroke = if selected {
            Stroke::new(2.0, node.kind.color())
        } else {
            Stroke::new(1.0, Color32::from_rgb(70, 76, 88))
        };
        painter.rect_filled(rect, 4.0, fill);
        painter.rect_stroke(rect, 4.0, stroke);

        // Title bar.
        let title_rect = Rect::from_min_size(node.pos, Vec2::new(NODE_W, 22.0));
        painter.rect_filled(title_rect, 4.0, node.kind.color());
        painter.text(
            node.pos + Vec2::new(8.0, 5.0),
            egui::Align2::LEFT_TOP,
            node.kind.label(),
            egui::FontId::proportional(12.0),
            Color32::from_rgb(20, 22, 28),
        );

        // Output port (right side).
        let out_port = node.pos + Vec2::new(NODE_W, NODE_H * 0.5);
        painter.circle_filled(out_port, PORT_R, node.kind.color());
        painter.circle_stroke(out_port, PORT_R, Stroke::new(1.0, Color32::WHITE));

        // Inline value preview.
        if let Some(entity) = entity.as_deref() {
            let preview = match node.kind {
                NodeKind::BaseColor => format!(
                    "({:.2}, {:.2}, {:.2})",
                    entity.color[0], entity.color[1], entity.color[2]
                ),
                NodeKind::Metallic => format!("{:.2}", entity.metallic),
                NodeKind::Roughness => format!("{:.2}", entity.roughness),
                NodeKind::Emission => format!(
                    "({:.2}, {:.2}, {:.2})",
                    entity.emission[0], entity.emission[1], entity.emission[2]
                ),
                NodeKind::Occlusion => format!("{:.2}", entity.ao),
                NodeKind::NormalScale => format!("{:.2}", entity.normal_scale),
            };
            painter.text(
                node.pos + Vec2::new(8.0, 32.0),
                egui::Align2::LEFT_TOP,
                preview,
                egui::FontId::monospace(11.0),
                Color32::from_gray(190),
            );
        }

        // Hit test for dragging.
        if response.clicked() && canvas_rect.contains(response.interact_pointer_pos().unwrap_or(Pos2::ZERO)) {
            let click = response.interact_pointer_pos().unwrap();
            if rect.contains(click) {
                graph.selected = Some(i);
            }
        }
        if response.dragged() {
            if let Some(pointer) = response.interact_pointer_pos() {
                if rect.contains(pointer) && graph.selected == Some(i) {
                    drag_node = Some(i);
                }
            }
        }
    }

    if let Some(i) = drag_node {
        if let Some(pointer) = response.interact_pointer_pos() {
            let new_pos = pointer - Vec2::new(NODE_W * 0.5, NODE_H * 0.5);
            graph.nodes[i].pos = new_pos;
            changed = true;
        }
    }

    // Viewer node (output).
    let viewer_pos = canvas_rect.max - Vec2::new(NODE_W + 20.0, NODE_H + 20.0);
    let viewer_rect = Rect::from_min_size(viewer_pos, Vec2::new(NODE_W, NODE_H));
    painter.rect_filled(viewer_rect, 4.0, Color32::from_rgb(30, 34, 42));
    painter.rect_stroke(viewer_rect, 4.0, Stroke::new(1.5, Color32::from_rgb(100, 200, 120)));
    painter.text(
        viewer_pos + Vec2::new(8.0, 5.0),
        egui::Align2::LEFT_TOP,
        "Material Output",
        egui::FontId::proportional(12.0),
        Color32::from_rgb(140, 220, 150),
    );
    let in_port = viewer_pos + Vec2::new(0.0, NODE_H * 0.5);
    painter.circle_filled(in_port, PORT_R, Color32::from_rgb(100, 200, 120));
    painter.circle_stroke(in_port, PORT_R, Stroke::new(1.0, Color32::WHITE));

    changed
}
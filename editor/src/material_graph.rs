//! Material node graph panel for the editor.
//!
//! A lightweight visual editor for PBR material parameters. Nodes are drawn as
//! boxes with input/output ports; each node carries its own editable value
//! (scalar or RGB) which is applied live to the selected entity's material
//! fields (color, metallic, roughness, emission, AO, normal scale).
//!
//! The graph holds the canonical 7 parameter nodes. Values sync *from* the
//! entity when the selection changes and apply *to* the entity on every edit,
//! so the inspector and the graph can be used interchangeably.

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
    Texture,
}

impl NodeKind {
    pub const ALL: [NodeKind; 7] = [
        NodeKind::BaseColor,
        NodeKind::Metallic,
        NodeKind::Roughness,
        NodeKind::Emission,
        NodeKind::Occlusion,
        NodeKind::NormalScale,
        NodeKind::Texture,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NodeKind::BaseColor => "Base Color",
            NodeKind::Metallic => "Metallic",
            NodeKind::Roughness => "Roughness",
            NodeKind::Emission => "Emission",
            NodeKind::Occlusion => "AO",
            NodeKind::NormalScale => "Normal Scale",
            NodeKind::Texture => "Texture",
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
            NodeKind::Texture => Color32::from_rgb(180, 120, 200),
        }
    }
}

/// A positioned node in the graph canvas.
#[derive(Clone)]
pub struct GraphNode {
    pub kind: NodeKind,
    pub pos: Pos2,
    /// Scalar value for Metallic/Roughness/Occlusion/NormalScale nodes.
    pub scalar: f32,
    /// RGB value for BaseColor/Emission nodes.
    pub rgb: [f32; 3],
    /// Average colour of the loaded texture (Texture node only), sampled at
    /// load time. `[1,1,1]` (no-op tint) until a texture is loaded.
    pub avg_color: [f32; 3],
    /// Loaded texture image (for Texture nodes).
    pub texture: Option<egui::TextureHandle>,
    /// Texture file path.
    pub texture_path: Option<String>,
}

impl GraphNode {
    fn new(kind: NodeKind, pos: Pos2) -> Self {
        let (scalar, rgb) = match kind {
            NodeKind::BaseColor => (0.0, [0.62, 0.66, 0.74]),
            NodeKind::Metallic => (0.0, [0.0; 3]),
            NodeKind::Roughness => (0.55, [0.0; 3]),
            NodeKind::Emission => (0.0, [0.0; 3]),
            NodeKind::Occlusion => (1.0, [0.0; 3]),
            NodeKind::NormalScale => (1.0, [0.0; 3]),
            NodeKind::Texture => (0.0, [0.0; 3]),
        };
        Self {
            kind,
            pos,
            scalar,
            rgb,
            avg_color: [1.0, 1.0, 1.0],
            texture: None,
            texture_path: None,
        }
    }

    /// Allowed range for the scalar/editable channels of this node kind.
    pub fn scalar_range(&self) -> (f32, f32) {
        match self.kind {
            NodeKind::Metallic | NodeKind::Roughness | NodeKind::Occlusion => (0.0, 1.0),
            NodeKind::NormalScale | NodeKind::Emission => (0.0, 4.0),
            NodeKind::BaseColor | NodeKind::Texture => (0.0, 1.0),
        }
    }
}

/// The material graph state.
#[derive(Clone)]
pub struct MaterialGraph {
    pub nodes: Vec<GraphNode>,
    /// Connections: (from_node, to_node). For the MVP every node connects to
    /// the viewer; the flag tracks whether the user has "applied" the link.
    pub connections: Vec<(usize, usize)>,
    pub selected: Option<usize>,
    /// (entity index, name) the node values were last synced from; a mismatch
    /// triggers a re-sync so switching selection loads that entity's values.
    /// The index guards against two entities sharing a name.
    pub source_entity: Option<(usize, String)>,
    /// Pointer offset from node origin at drag start (avoids the node jumping).
    drag_offset: Option<Vec2>,
}

impl Default for MaterialGraph {
    fn default() -> Self {
        let nodes = NodeKind::ALL
            .iter()
            .enumerate()
            .map(|(i, &kind)| {
                GraphNode::new(
                    kind,
                    Pos2::new(
                        40.0 + (i as f32 % 3.0) * 180.0,
                        40.0 + (i as f32 / 3.0) * 120.0,
                    ),
                )
            })
            .collect();
        Self {
            nodes,
            connections: Vec::new(),
            selected: Some(0),
            source_entity: None,
            drag_offset: None,
        }
    }
}

impl MaterialGraph {
    /// Copy an entity's material values into the nodes.
    pub fn sync_from(&mut self, entity: &Entity, index: usize) {
        for node in &mut self.nodes {
            match node.kind {
                NodeKind::BaseColor => node.rgb = entity.color,
                NodeKind::Metallic => node.scalar = entity.metallic,
                NodeKind::Roughness => node.scalar = entity.roughness,
                NodeKind::Emission => node.rgb = entity.emission,
                NodeKind::Occlusion => node.scalar = entity.ao,
                NodeKind::NormalScale => node.scalar = entity.normal_scale,
                NodeKind::Texture => {}
            }
        }
        self.source_entity = Some((index, entity.name.clone()));
    }

    /// Apply the node values to an entity's material (clamped to sane ranges).
    /// The Texture node is preview-only: entities have no texture-map slot yet.
    pub fn apply_to(&self, entity: &mut Entity) {
        for node in &self.nodes {
            match node.kind {
                NodeKind::BaseColor => {
                    entity.color = node.rgb.map(|c| c.clamp(0.0, 1.0));
                }
                NodeKind::Metallic => entity.metallic = node.scalar.clamp(0.0, 1.0),
                NodeKind::Roughness => entity.roughness = node.scalar.clamp(0.0, 1.0),
                NodeKind::Emission => {
                    entity.emission = node.rgb.map(|c| c.clamp(0.0, 4.0));
                }
                NodeKind::Occlusion => entity.ao = node.scalar.clamp(0.0, 1.0),
                NodeKind::NormalScale => entity.normal_scale = node.scalar.clamp(0.0, 4.0),
                NodeKind::Texture => {
                    // Texture evaluation (average-colour approximation until
                    // per-entity GPU texture bindings land): the texture
                    // tints the BaseColor node's value. Recomputed from the
                    // node value each apply, so repeated applies are stable.
                    let base = self
                        .nodes
                        .iter()
                        .find(|n| n.kind == NodeKind::BaseColor)
                        .map(|n| n.rgb.map(|c| c.clamp(0.0, 1.0)))
                        .unwrap_or(entity.color);
                    entity.color = std::array::from_fn(|i| {
                        (base[i] * node.avg_color[i].clamp(0.0, 1.0)).clamp(0.0, 1.0)
                    });
                }
            }
        }
    }
}

const NODE_W: f32 = 150.0;
const NODE_H: f32 = 80.0;
const PORT_R: f32 = 5.0;

fn pointer_pos(response: &egui::Response) -> Pos2 {
    response.interact_pointer_pos().unwrap_or(Pos2::ZERO)
}

/// Load an image file, upload it as an egui texture, and compute its average
/// colour (sampled) for material evaluation.
fn load_texture_file(
    path: &std::path::Path,
    ctx: &egui::Context,
) -> Result<(egui::TextureHandle, [f32; 3]), String> {
    let img = image::open(path).map_err(|e| format!("decode: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let stride = ((w * h) / 4096).max(1) as usize;
    let mut sum = [0f64; 3];
    let mut count = 0f64;
    for px in rgba.pixels().step_by(stride) {
        sum[0] += px[0] as f64;
        sum[1] += px[1] as f64;
        sum[2] += px[2] as f64;
        count += 1.0;
    }
    let avg = if count > 0.0 {
        [
            (sum[0] / count / 255.0) as f32,
            (sum[1] / count / 255.0) as f32,
            (sum[2] / count / 255.0) as f32,
        ]
    } else {
        [1.0, 1.0, 1.0]
    };
    let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    Ok((
        ctx.load_texture(
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "texture".to_string()),
            color_image,
            egui::TextureOptions::default(),
        ),
        avg,
    ))
}

/// Draw the material graph panel. Returns true if the graph changed.
pub fn draw(
    ui: &mut egui::Ui,
    graph: &mut MaterialGraph,
    mut entity: Option<&mut Entity>,
    entity_index: Option<usize>,
) -> bool {
    let mut changed = false;

    // Load the selected entity's material into the nodes when it changes.
    if let (Some(entity), Some(index)) = (entity.as_deref(), entity_index) {
        let key = Some((index, entity.name.clone()));
        if graph.source_entity != key {
            graph.sync_from(entity, index);
        }
    }
    // Fixed canvas size: taking all available space expands the window to the
    // whole screen on its first frame.
    let (canvas_rect, response) =
        ui.allocate_exact_size(Vec2::new(620.0, 320.0), Sense::click_and_drag());

    let painter = ui.painter_at(canvas_rect);

    // Background grid.
    let grid_color = Color32::from_rgba_unmultiplied(40, 44, 54, 180);
    for x in (0..canvas_rect.width() as i32).step_by(24) {
        painter.line_segment(
            [
                canvas_rect.min + Vec2::new(x as f32, 0.0),
                canvas_rect.min + Vec2::new(x as f32, canvas_rect.height()),
            ],
            Stroke::new(0.5_f32, grid_color),
        );
    }
    for y in (0..canvas_rect.height() as i32).step_by(24) {
        painter.line_segment(
            [
                canvas_rect.min + Vec2::new(0.0, y as f32),
                canvas_rect.min + Vec2::new(canvas_rect.width(), y as f32),
            ],
            Stroke::new(0.5_f32, grid_color),
        );
    }

    // Node positions are canvas-relative; painter coordinates are absolute.
    let origin = canvas_rect.min;

    // Draw connections.
    for &(a, b) in &graph.connections {
        if let (Some(na), Some(nb)) = (graph.nodes.get(a), graph.nodes.get(b)) {
            let pa = origin + na.pos.to_vec2() + Vec2::new(NODE_W, NODE_H * 0.5);
            let pb = origin + nb.pos.to_vec2() + Vec2::new(0.0, NODE_H * 0.5);
            painter.line_segment(
                [pa, pb],
                Stroke::new(2.0_f32, Color32::from_rgb(180, 200, 220)),
            );
        }
    }

    // Draw nodes.
    let mut drag_node: Option<usize> = None;
    let mut load_texture: Option<usize> = None;
    let mut edit_changed = false;
    for (i, node) in graph.nodes.iter_mut().enumerate() {
        let npos = origin + node.pos.to_vec2();
        let rect = Rect::from_min_size(npos, Vec2::new(NODE_W, NODE_H));
        let selected = graph.selected == Some(i);
        let fill = if selected {
            Color32::from_rgb(45, 50, 62)
        } else {
            Color32::from_rgb(32, 36, 44)
        };
        let stroke = if selected {
            Stroke::new(2.0_f32, node.kind.color())
        } else {
            Stroke::new(1.0_f32, Color32::from_rgb(70, 76, 88))
        };
        painter.rect_filled(rect, 4.0, fill);
        painter.rect_stroke(rect, 4.0, stroke);

        // Title bar.
        let title_rect = Rect::from_min_size(npos, Vec2::new(NODE_W, 22.0));
        painter.rect_filled(title_rect, 4.0, node.kind.color());
        painter.text(
            npos + Vec2::new(8.0, 5.0),
            egui::Align2::LEFT_TOP,
            node.kind.label(),
            egui::FontId::proportional(12.0),
            Color32::from_rgb(20, 22, 28),
        );

        // Output port (right side).
        let out_port = npos + Vec2::new(NODE_W, NODE_H * 0.5);
        painter.circle_filled(out_port, PORT_R, node.kind.color());
        painter.circle_stroke(out_port, PORT_R, Stroke::new(1.0_f32, Color32::WHITE));

        // Inline value preview (the node's own value, mirrored to the entity).
        let preview = match node.kind {
            NodeKind::BaseColor => format!(
                "({:.2}, {:.2}, {:.2})",
                node.rgb[0], node.rgb[1], node.rgb[2]
            ),
            NodeKind::Metallic
            | NodeKind::Roughness
            | NodeKind::Occlusion
            | NodeKind::NormalScale => format!("{:.2}", node.scalar),
            NodeKind::Emission => format!(
                "({:.2}, {:.2}, {:.2})",
                node.rgb[0], node.rgb[1], node.rgb[2]
            ),
            NodeKind::Texture => node
                .texture_path
                .as_deref()
                .unwrap_or("click to load")
                .to_string(),
        };
        painter.text(
            npos + Vec2::new(8.0, 32.0),
            egui::Align2::LEFT_TOP,
            preview,
            egui::FontId::monospace(11.0),
            Color32::from_gray(190),
        );

        // Editable value widget on the selected node (applies live below).
        if selected && entity.is_some() {
            match node.kind {
                NodeKind::Metallic
                | NodeKind::Roughness
                | NodeKind::Occlusion
                | NodeKind::NormalScale => {
                    let (min, max) = node.scalar_range();
                    let rect = Rect::from_min_size(
                        npos + Vec2::new(8.0, 52.0),
                        Vec2::new(NODE_W - 16.0, 20.0),
                    );
                    if ui
                        .put(
                            rect,
                            egui::DragValue::new(&mut node.scalar)
                                .speed(0.01)
                                .range(min..=max),
                        )
                        .changed()
                    {
                        edit_changed = true;
                    }
                }
                NodeKind::BaseColor | NodeKind::Emission => {
                    let (_, max) = node.scalar_range();
                    for (c, value) in node.rgb.iter_mut().enumerate() {
                        let rect = Rect::from_min_size(
                            npos + Vec2::new(8.0 + c as f32 * 45.0, 52.0),
                            Vec2::new(43.0, 20.0),
                        );
                        if ui
                            .put(
                                rect,
                                egui::DragValue::new(value).speed(0.01).range(0.0..=max),
                            )
                            .changed()
                        {
                            edit_changed = true;
                        }
                    }
                }
                NodeKind::Texture => {}
            }
        }

        // Texture preview thumbnail.
        if node.kind == NodeKind::Texture
            && let Some(tex) = &node.texture
        {
            let thumb_rect =
                Rect::from_min_size(npos + Vec2::new(8.0, 52.0), Vec2::new(64.0, 24.0));
            let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(tex.id(), thumb_rect, uv, Color32::WHITE);
        }

        // Hit test for dragging.
        let click = response.interact_pointer_pos().unwrap_or(Pos2::ZERO);
        if response.clicked() && canvas_rect.contains(click) && rect.contains(click) {
            graph.selected = Some(i);
            if node.kind == NodeKind::Texture {
                load_texture = Some(i);
            }
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
            && rect.contains(pointer)
            && graph.selected == Some(i)
        {
            drag_node = Some(i);
        }
        // Capture the grab offset on drag start so the node doesn't jump.
        if response.drag_started()
            && rect.contains(pointer_pos(&response))
            && graph.selected == Some(i)
        {
            graph.drag_offset = Some(pointer_pos(&response) - npos);
        }
    }

    if let Some(i) = drag_node {
        if let Some(pointer) = response.interact_pointer_pos() {
            let offset = graph
                .drag_offset
                .unwrap_or(Vec2::new(NODE_W * 0.5, NODE_H * 0.5));
            let rel = (pointer - origin) - offset;
            graph.nodes[i].pos = Pos2::new(rel.x, rel.y);
            changed = true;
        }
    } else {
        graph.drag_offset = None;
    }

    // Texture loading: open file dialog, decode, upload to egui.
    if let Some(i) = load_texture
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Image", &["png", "jpg", "jpeg", "bmp"])
            .set_title("Load texture")
            .pick_file()
    {
        match load_texture_file(&path, ui.ctx()) {
            Ok((tex, avg)) => {
                graph.nodes[i].texture = Some(tex);
                graph.nodes[i].avg_color = avg;
                graph.nodes[i].texture_path = Some(path.display().to_string());
                changed = true;
            }
            Err(e) => {
                graph.nodes[i].texture_path = Some(format!("error: {e}"));
            }
        }
    }

    // Apply edits to the entity immediately so the viewport updates live.
    if edit_changed {
        if let Some(entity) = entity.as_mut() {
            graph.apply_to(entity);
        }
        changed = true;
    }

    // Viewer node (output).
    let viewer_pos = canvas_rect.max - Vec2::new(NODE_W + 20.0, NODE_H + 20.0);
    let viewer_rect = Rect::from_min_size(viewer_pos, Vec2::new(NODE_W, NODE_H));
    painter.rect_filled(viewer_rect, 4.0, Color32::from_rgb(30, 34, 42));
    painter.rect_stroke(
        viewer_rect,
        4.0,
        Stroke::new(1.5_f32, Color32::from_rgb(100, 200, 120)),
    );
    painter.text(
        viewer_pos + Vec2::new(8.0, 5.0),
        egui::Align2::LEFT_TOP,
        "Material Output",
        egui::FontId::proportional(12.0),
        Color32::from_rgb(140, 220, 150),
    );
    let in_port = viewer_pos + Vec2::new(0.0, NODE_H * 0.5);
    painter.circle_filled(in_port, PORT_R, Color32::from_rgb(100, 200, 120));
    painter.circle_stroke(in_port, PORT_R, Stroke::new(1.0_f32, Color32::WHITE));

    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use nex_engine::{Primitive, Vec3};

    fn entity() -> Entity {
        let mut e = Entity::new("MatTest", Primitive::Cube, Vec3::ZERO);
        e.color = [0.1, 0.2, 0.3];
        e.metallic = 0.25;
        e.roughness = 0.4;
        e.emission = [0.5, 0.25, 0.0];
        e.ao = 0.8;
        e.normal_scale = 1.5;
        e
    }

    #[test]
    fn sync_from_loads_entity_values_into_nodes() {
        let mut graph = MaterialGraph::default();
        graph.sync_from(&entity(), 0);
        let node = |kind: NodeKind| graph.nodes.iter().find(|n| n.kind == kind).unwrap();
        assert_eq!(node(NodeKind::BaseColor).rgb, [0.1, 0.2, 0.3]);
        assert_eq!(node(NodeKind::Metallic).scalar, 0.25);
        assert_eq!(node(NodeKind::Roughness).scalar, 0.4);
        assert_eq!(node(NodeKind::Emission).rgb, [0.5, 0.25, 0.0]);
        assert_eq!(node(NodeKind::Occlusion).scalar, 0.8);
        assert_eq!(node(NodeKind::NormalScale).scalar, 1.5);
        assert_eq!(graph.source_entity, Some((0, "MatTest".to_string())));
    }

    #[test]
    fn apply_to_writes_node_values_back_and_clamps() {
        let mut graph = MaterialGraph::default();
        graph.sync_from(&entity(), 0);
        for node in &mut graph.nodes {
            match node.kind {
                NodeKind::Metallic => node.scalar = 2.0,   // clamps to 1
                NodeKind::Roughness => node.scalar = -0.5, // clamps to 0
                NodeKind::Emission => node.rgb = [5.0, 0.5, -1.0],
                NodeKind::NormalScale => node.scalar = 9.0, // clamps to 4
                _ => {}
            }
        }
        let mut e = entity();
        graph.apply_to(&mut e);
        assert_eq!(e.metallic, 1.0);
        assert_eq!(e.roughness, 0.0);
        assert_eq!(e.emission, [4.0, 0.5, 0.0]);
        assert_eq!(e.normal_scale, 4.0);
        // Untouched channels round-trip unchanged.
        assert_eq!(e.color, [0.1, 0.2, 0.3]);
        assert_eq!(e.ao, 0.8);
    }

    #[test]
    fn texture_node_tints_base_color_and_apply_is_idempotent() {
        let mut graph = MaterialGraph::default();
        graph.sync_from(&entity(), 0);
        if let Some(tex) = graph.nodes.iter_mut().find(|n| n.kind == NodeKind::Texture) {
            tex.avg_color = [0.5, 1.0, 0.0];
        }
        if let Some(base) = graph
            .nodes
            .iter_mut()
            .find(|n| n.kind == NodeKind::BaseColor)
        {
            base.rgb = [0.8, 0.5, 0.25];
        }
        let mut e = entity();
        graph.apply_to(&mut e);
        assert_eq!(e.color, [0.4, 0.5, 0.0]);
        // Applying again must not multiply the tint a second time.
        graph.apply_to(&mut e);
        assert_eq!(e.color, [0.4, 0.5, 0.0]);
    }
}

//! Screen-space transform gizmo for the viewport.
//!
//! Handles are drawn as 2D overlays from projected 3D axes, which keeps them a
//! constant pixel size and makes hit-testing exact.

use egui::{Color32, Pos2, Rect, Stroke};
use nex_engine::math::{Projected, Vec3, project};
use nex_engine::{Camera, Transform, ViewportRect};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoMode {
    Translate,
    Rotate,
    Scale,
}

impl GizmoMode {
    pub fn label(self) -> &'static str {
        match self {
            GizmoMode::Translate => "Move",
            GizmoMode::Rotate => "Rotate",
            GizmoMode::Scale => "Scale",
        }
    }
}

pub const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
pub const AXIS_COLORS: [Color32; 3] = [
    Color32::from_rgb(235, 96, 96),
    Color32::from_rgb(126, 214, 116),
    Color32::from_rgb(104, 152, 255),
];

#[derive(Clone, Copy, Debug)]
pub struct AxisHandle {
    pub axis: usize,
    pub origin: Pos2,
    pub tip: Pos2,
}

impl AxisHandle {
    pub fn color(&self) -> Color32 {
        AXIS_COLORS[self.axis]
    }

    pub fn distance_to(&self, p: Pos2) -> f32 {
        distance_to_segment(p, self.origin, self.tip)
    }
}

fn to_screen(rect: Rect, p: Projected) -> Pos2 {
    Pos2::new(
        rect.min.x + p.x * rect.width(),
        rect.min.y + p.y * rect.height(),
    )
}

fn project_point(camera: &Camera, viewport: ViewportRect, p: Vec3) -> Option<Projected> {
    project(camera.view_projection(viewport.aspect()), p)
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq <= f32::EPSILON {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let closest = a + ab * t;
    (p - closest).length()
}

/// World-space length of the gizmo arms for the given origin.
pub fn gizmo_length(camera: &Camera, origin: Vec3) -> f32 {
    (camera.position().distance(origin) * 0.18).clamp(0.3, 4.0)
}

pub fn axis_handles(
    camera: &Camera,
    viewport: ViewportRect,
    screen: Rect,
    origin: Vec3,
) -> Vec<AxisHandle> {
    let len = gizmo_length(camera, origin);
    let Some(o) = project_point(camera, viewport, origin) else {
        return Vec::new();
    };
    let origin_screen = to_screen(screen, o);
    AXES.iter()
        .enumerate()
        .filter_map(|(axis, dir)| {
            let tip_world = origin + *dir * len;
            let tip = project_point(camera, viewport, tip_world)?;
            Some(AxisHandle {
                axis,
                origin: origin_screen,
                tip: to_screen(screen, tip),
            })
        })
        .collect()
}

pub fn pick_handle(handles: &[AxisHandle], pointer: Pos2, tolerance: f32) -> Option<usize> {
    handles
        .iter()
        .map(|h| (h.axis, h.distance_to(pointer)))
        .filter(|(_, d)| *d <= tolerance)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(axis, _)| axis)
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub mode: GizmoMode,
    pub axis: usize,
    pub start_mouse: Pos2,
    pub start_transform: Transform,
    pub screen_dir: egui::Vec2,
    /// Screen pixels per world unit along the dragged axis.
    pub pixels_per_unit: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn begin_drag(
    mode: GizmoMode,
    axis: usize,
    pointer: Pos2,
    camera: &Camera,
    viewport: ViewportRect,
    screen: Rect,
    origin: Vec3,
    transform: Transform,
) -> Option<DragState> {
    let o = to_screen(screen, project_point(camera, viewport, origin)?);
    let unit = gizmo_length(camera, origin).max(1e-3);
    let tip_world = origin + AXES[axis] * unit;
    let tip = to_screen(screen, project_point(camera, viewport, tip_world)?);
    let screen_dir = (tip - o).normalized();
    let pixels_per_unit = (tip - o).length() / unit;
    if !pixels_per_unit.is_finite() || pixels_per_unit <= 1e-3 {
        return None;
    }
    Some(DragState {
        mode,
        axis,
        start_mouse: pointer,
        start_transform: transform,
        screen_dir,
        pixels_per_unit,
    })
}

impl DragState {
    /// Signed drag distance in world units along the active axis.
    pub fn world_delta(&self, pointer: Pos2) -> f32 {
        let delta = pointer - self.start_mouse;
        let along = delta.dot(self.screen_dir);
        along / self.pixels_per_unit.max(1e-3)
    }

    #[allow(dead_code)] // convenience wrapper; editor uses apply_with_snap.
    pub fn apply(&self, pointer: Pos2, transform: &mut Transform) {
        self.apply_with_snap(pointer, transform, None)
    }

    /// Apply the drag, optionally snapping translation to a grid step.
    pub fn apply_with_snap(&self, pointer: Pos2, transform: &mut Transform, snap: Option<f32>) {
        let world = self.world_delta(pointer);

        match self.mode {
            GizmoMode::Translate => {
                let mut p = self.start_transform.position;
                let step = snap.unwrap_or(0.0);
                let snap_axis = |v: f32| -> f32 {
                    if step > 0.0 {
                        (v / step).round() * step
                    } else {
                        v
                    }
                };
                match self.axis {
                    0 => p.x = snap_axis(p.x + world),
                    1 => p.y = snap_axis(p.y + world),
                    _ => p.z = snap_axis(p.z + world),
                }
                transform.position = p;
            }
            GizmoMode::Scale => {
                let factor = (1.0 + world * 0.5).clamp(0.02, 100.0);
                let mut s = self.start_transform.scale;
                match self.axis {
                    0 => s.x = self.start_transform.scale.x * factor,
                    1 => s.y = self.start_transform.scale.y * factor,
                    _ => s.z = self.start_transform.scale.z * factor,
                }
                transform.scale = s;
            }
            GizmoMode::Rotate => {
                let mut degrees = world * 45.0;
                if let Some(_step) = snap {
                    // Rotation snaps to 15° increments, not the translate grid.
                    degrees = (degrees / 15.0).round() * 15.0;
                }
                let mut r = self.start_transform.rotation;
                match self.axis {
                    0 => r.x = self.start_transform.rotation.x + degrees,
                    1 => r.y = self.start_transform.rotation.y + degrees,
                    _ => r.z = self.start_transform.rotation.z + degrees,
                }
                transform.rotation = r;
            }
        }
    }
}

/// Rotate `p` around `pivot` about a world axis (`0` = X, `1` = Y, `2` = Z).
///
/// Rodrigues' rotation formula; used by the Edit Mode gizmo to rotate the
/// selected mesh elements without converting the whole mesh to quaternions.
pub fn rotate_around_axis(p: Vec3, pivot: Vec3, axis: usize, radians: f32) -> Vec3 {
    let k = AXES[axis.min(2)];
    let v = p - pivot;
    let (sin, cos) = radians.sin_cos();
    pivot + v * cos + k.cross(v) * sin + k * (k.dot(v) * (1.0 - cos))
}

/// Snap `value` to the nearest multiple of `step` (no-op for `step <= 0`).
pub fn snap_value(value: f32, step: f32) -> f32 {
    if step > 0.0 {
        (value / step).round() * step
    } else {
        value
    }
}

/// Draw the gizmo (and optional screen-space selection outline) into `painter`.
pub fn draw(
    painter: &egui::Painter,
    mode: GizmoMode,
    handles: &[AxisHandle],
    hovered: Option<usize>,
    active: Option<usize>,
) {
    for handle in handles {
        let highlight = hovered == Some(handle.axis) || active == Some(handle.axis);
        let width = if highlight { 3.5_f32 } else { 2.0_f32 };
        let color = if highlight {
            Color32::WHITE
        } else {
            handle.color()
        };
        painter.line_segment([handle.origin, handle.tip], Stroke::new(width, color));
        painter.circle_filled(handle.origin, 4.0_f32, Color32::from_gray(235));

        match mode {
            GizmoMode::Translate => {
                let dir = (handle.tip - handle.origin).normalized();
                let side = egui::vec2(-dir.y, dir.x) * 5.0_f32;
                let back = dir * 9.0_f32;
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        handle.tip,
                        handle.tip - back + side,
                        handle.tip - back - side,
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
            GizmoMode::Scale => {
                painter.rect_filled(
                    Rect::from_center_size(handle.tip, egui::vec2(8.0, 8.0)),
                    1.0,
                    color,
                );
            }
            GizmoMode::Rotate => {
                painter.circle_stroke(handle.tip, 5.0, Stroke::new(2.0_f32, color));
            }
        }
    }
}

/// Faint outline for the selected object, drawn as a projected wire box.
pub fn draw_selection_box(
    painter: &egui::Painter,
    camera: &Camera,
    viewport: ViewportRect,
    screen: Rect,
    center: Vec3,
    half: Vec3,
    color: Color32,
) {
    let corners = [
        Vec3::new(-1.0, -1.0, -1.0),
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(1.0, 1.0, -1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(-1.0, 1.0, 1.0),
    ];
    let projected: Vec<Option<Pos2>> = corners
        .iter()
        .map(|c| {
            let world = Vec3::new(
                center.x + c.x * half.x,
                center.y + c.y * half.y,
                center.z + c.z * half.z,
            );
            project_point(camera, viewport, world).map(|p| to_screen(screen, p))
        })
        .collect();

    let edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in edges {
        if let (Some(pa), Some(pb)) = (projected[a], projected[b]) {
            painter.line_segment([pa, pb], Stroke::new(1.0_f32, color));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nex_engine::Camera;

    fn viewport() -> ViewportRect {
        ViewportRect {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        }
    }

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))
    }

    #[test]
    fn handles_project_three_axes() {
        let cam = Camera::default();
        let handles = axis_handles(&cam, viewport(), screen(), Vec3::ZERO);
        assert_eq!(handles.len(), 3);
        for h in &handles {
            assert!(screen().contains(h.tip));
        }
    }

    #[test]
    fn picking_prefers_nearest_axis() {
        let cam = Camera::default();
        let handles = axis_handles(&cam, viewport(), screen(), Vec3::ZERO);
        for h in &handles {
            let mid = h.origin + (h.tip - h.origin) * 0.6;
            assert_eq!(pick_handle(&handles, mid, 8.0), Some(h.axis));
        }
    }

    #[test]
    fn translate_drag_moves_only_its_axis() {
        let cam = Camera::default();
        let origin = Vec3::ZERO;
        let handles = axis_handles(&cam, viewport(), screen(), origin);
        let h = handles[0];
        let start = h.origin;
        let drag = begin_drag(
            GizmoMode::Translate,
            0,
            start,
            &cam,
            viewport(),
            screen(),
            origin,
            Transform::default(),
        )
        .expect("drag");
        let mut t = Transform::default();
        drag.apply(start + drag.screen_dir * 40.0, &mut t);
        assert!(t.position.x.abs() > 0.05, "x moved: {:?}", t.position);
        assert_eq!(t.position.y, 0.0);
        assert_eq!(t.position.z, 0.0);
    }

    #[test]
    fn snap_rounds_translation_to_grid() {
        let cam = Camera::default();
        let origin = Vec3::ZERO;
        let handles = axis_handles(&cam, viewport(), screen(), origin);
        let h = handles[0];
        let start = h.origin;
        let drag = begin_drag(
            GizmoMode::Translate,
            0,
            start,
            &cam,
            viewport(),
            screen(),
            origin,
            Transform::default(),
        )
        .expect("drag");
        let mut t = Transform::default();
        drag.apply_with_snap(start + drag.screen_dir * 40.0, &mut t, Some(0.25));
        // Snapped to a 0.25 multiple.
        let rem = (t.position.x / 0.25).fract().abs();
        assert!(rem < 1e-4 || (rem - 1.0).abs() < 1e-4, "x={}", t.position.x);
    }

    #[test]
    fn rotate_around_axis_is_orthogonal_and_keeps_pivot() {
        let pivot = Vec3::new(1.0, 2.0, 3.0);
        let p = pivot + Vec3::new(1.0, 0.0, 0.0);
        let q = rotate_around_axis(p, pivot, 2, std::f32::consts::FRAC_PI_2);
        // +90° around Z maps +X to +Y.
        assert!((q.x - pivot.x).abs() < 1e-4);
        assert!((q.y - (pivot.y + 1.0)).abs() < 1e-4);
        assert!((q.z - pivot.z).abs() < 1e-4);
        // The pivot itself never moves.
        let same = rotate_around_axis(pivot, pivot, 1, 0.7);
        assert!((same - pivot).length() < 1e-5);
    }

    #[test]
    fn snap_value_rounds_to_step() {
        assert!((snap_value(0.62, 0.25) - 0.5).abs() < 1e-5);
        assert!((snap_value(-0.4, 0.25) + 0.5).abs() < 1e-5);
        assert_eq!(snap_value(1.234, 0.0), 1.234);
    }
}

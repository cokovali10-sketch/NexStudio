//! Timeline panel: keyframe track with playhead, add/remove keyframes.

use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use nex_engine::{AnimationClip, AnimationState, Transform};

const TRACK_H: f32 = 28.0;
const RULER_H: f32 = 20.0;
const KEY_R: f32 = 5.0;

/// Draw the timeline. Returns true if the state changed.
pub fn draw(
    ui: &mut egui::Ui,
    clip: &mut AnimationClip,
    state: &mut AnimationState,
    current_transform: Option<Transform>,
) -> bool {
    let mut changed = false;
    let available = ui.available_size();
    let canvas_height = RULER_H + TRACK_H + 8.0;
    let (canvas_rect, response) = ui.allocate_exact_size(
        Vec2::new(available.x, canvas_height),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(canvas_rect);

    let track_y = canvas_rect.min.y + RULER_H;
    let track_rect = Rect::from_min_size(
        Pos2::new(canvas_rect.min.x, track_y),
        Vec2::new(canvas_rect.width(), TRACK_H),
    );

    // Background.
    painter.rect_filled(canvas_rect, 2.0, Color32::from_rgb(28, 31, 38));
    painter.rect_filled(track_rect, 2.0, Color32::from_rgb(36, 40, 48));
    painter.rect_stroke(
        track_rect,
        2.0,
        Stroke::new(1.0, Color32::from_rgb(60, 66, 78)),
    );

    let duration = clip.duration.max(1.0);
    let time_to_x = |t: f32| -> f32 { canvas_rect.min.x + (t / duration) * canvas_rect.width() };
    let x_to_time = |x: f32| -> f32 {
        ((x - canvas_rect.min.x) / canvas_rect.width() * duration).clamp(0.0, duration)
    };

    // Ruler ticks.
    let tick_count = 10;
    for i in 0..=tick_count {
        let t = duration * i as f32 / tick_count as f32;
        let x = time_to_x(t);
        painter.line_segment(
            [Pos2::new(x, track_y), Pos2::new(x, track_y + 4.0)],
            Stroke::new(1.0, Color32::from_gray(90)),
        );
        if i % 2 == 0 {
            painter.text(
                Pos2::new(x + 2.0, canvas_rect.min.y + 2.0),
                egui::Align2::LEFT_TOP,
                format!("{t:.1}s"),
                egui::FontId::monospace(9.0),
                Color32::from_gray(120),
            );
        }
    }

    // Keyframe diamonds.
    let mut remove_key: Option<f32> = None;
    for k in &clip.keyframes {
        let x = time_to_x(k.t);
        let center = Pos2::new(x, track_y + TRACK_H * 0.5);
        let color = if (state.time - k.t).abs() < 0.05 {
            Color32::from_rgb(255, 200, 100)
        } else {
            Color32::from_rgb(120, 180, 255)
        };
        painter.add(egui::Shape::convex_polygon(
            vec![
                center + Vec2::new(0.0, -KEY_R),
                center + Vec2::new(KEY_R, 0.0),
                center + Vec2::new(0.0, KEY_R),
                center + Vec2::new(-KEY_R, 0.0),
            ],
            color,
            Stroke::new(1.0, Color32::WHITE),
        ));

        // Right-click to remove.
        let key_rect = Rect::from_center_size(center, Vec2::new(KEY_R * 2.5, KEY_R * 2.5));
        if response.clicked_by(egui::PointerButton::Secondary)
            && key_rect.contains(pointer_pos(&response))
        {
            remove_key = Some(k.t);
        }
    }
    if let Some(t) = remove_key {
        clip.remove_keyframe(t);
        changed = true;
    }

    // Playhead.
    let px = time_to_x(state.time);
    painter.line_segment(
        [
            Pos2::new(px, canvas_rect.min.y),
            Pos2::new(px, canvas_rect.max.y),
        ],
        Stroke::new(2.0, Color32::from_rgb(255, 120, 120)),
    );
    painter.circle_filled(
        Pos2::new(px, canvas_rect.min.y + 3.0),
        4.0,
        Color32::from_rgb(255, 120, 120),
    );

    // Click to scrub.
    if response.clicked() {
        if let Some(p) = response.interact_pointer_pos() {
            if canvas_rect.contains(p) {
                state.time = x_to_time(p.x);
                changed = true;
            }
        }
    }

    // Drag playhead.
    if response.dragged() {
        if let Some(p) = response.interact_pointer_pos() {
            state.time = x_to_time(p.x);
            changed = true;
        }
    }

    // Add keyframe button (Space) — only when the timeline is focused.
    let timeline_focused = response.has_focus() || canvas_rect.contains(pointer_pos(&response));
    if timeline_focused && ui.input(|i| i.key_pressed(egui::Key::Space)) {
        if let Some(t) = current_transform {
            clip.add_keyframe(state.time, t);
            changed = true;
        }
    }

    changed
}

fn pointer_pos(response: &egui::Response) -> Pos2 {
    response.interact_pointer_pos().unwrap_or(Pos2::ZERO)
}

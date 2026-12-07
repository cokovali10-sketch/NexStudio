//! Profiler panel: FPS graph and render-stat history.

use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use std::collections::VecDeque;

const HISTORY: usize = 120;

/// Rolling history of per-frame stats.
#[derive(Default)]
pub struct ProfilerHistory {
    pub fps: VecDeque<f32>,
    pub draws: VecDeque<u32>,
    pub triangles: VecDeque<u32>,
    pub culled: VecDeque<u32>,
    pub frame_ms: VecDeque<f32>,
}

impl ProfilerHistory {
    pub fn push(&mut self, fps: f32, draws: u32, triangles: u32, culled: u32) {
        self.fps.push_back(fps);
        self.draws.push_back(draws);
        self.triangles.push_back(triangles);
        self.culled.push_back(culled);
        let ms = if fps > 0.0 { 1000.0 / fps } else { 0.0 };
        self.frame_ms.push_back(ms);
        if self.fps.len() > HISTORY {
            self.fps.pop_front();
            self.draws.pop_front();
            self.triangles.pop_front();
            self.culled.pop_front();
            self.frame_ms.pop_front();
        }
    }

    pub fn frame_time_stats(&self) -> (f32, f32, f32) {
        if self.frame_ms.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let min = self.frame_ms.iter().cloned().fold(f32::INFINITY, f32::min);
        let max = self.frame_ms.iter().cloned().fold(0.0f32, f32::max);
        let avg = self.frame_ms.iter().sum::<f32>() / self.frame_ms.len() as f32;
        (min, avg, max)
    }

    pub fn avg_fps(&self) -> f32 {
        if self.fps.is_empty() {
            return 0.0;
        }
        self.fps.iter().sum::<f32>() / self.fps.len() as f32
    }
}

/// Draw the profiler. Call once per frame with the current stats.
pub fn draw(ui: &mut egui::Ui, hist: &ProfilerHistory) {
    let graph_h = 80.0;
    let (graph_rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), graph_h),
        egui::Sense::hover(),
    );
    let painter = ui.painter_at(graph_rect);

    // Background.
    painter.rect_filled(graph_rect, 2.0, Color32::from_rgb(24, 27, 33));
    painter.rect_stroke(
        graph_rect,
        2.0,
        Stroke::new(1.0_f32, Color32::from_rgb(50, 55, 65)),
    );

    if hist.fps.len() < 2 {
        painter.text(
            graph_rect.center(),
            egui::Align2::CENTER_CENTER,
            "collecting frames...",
            egui::FontId::proportional(12.0),
            Color32::from_gray(120),
        );
        return;
    }

    let max_fps = hist.fps.iter().cloned().fold(60.0f32, f32::max).max(1.0);
    let n = hist.fps.len();
    let w = graph_rect.width();
    let h = graph_rect.height();
    let x_at = |i: usize| graph_rect.min.x + (i as f32 / (n - 1) as f32) * w;
    let y_at = |fps: f32| graph_rect.max.y - (fps / max_fps) * h;

    // 60 FPS reference line.
    let y60 = y_at(60.0);
    if y60 > graph_rect.min.y {
        painter.line_segment(
            [
                Pos2::new(graph_rect.min.x, y60),
                Pos2::new(graph_rect.max.x, y60),
            ],
            Stroke::new(0.5_f32, Color32::from_rgba_unmultiplied(80, 80, 90, 120)),
        );
    }

    // FPS line.
    let points: Vec<Pos2> = hist
        .fps
        .iter()
        .enumerate()
        .map(|(i, &f)| Pos2::new(x_at(i), y_at(f)))
        .collect();
    painter.add(egui::Shape::line(
        points,
        Stroke::new(1.5_f32, Color32::from_rgb(120, 220, 140)),
    ));

    // Stats text.
    let avg = hist.avg_fps();
    let last_draws = hist.draws.back().copied().unwrap_or(0);
    let last_tris = hist.triangles.back().copied().unwrap_or(0);
    let last_culled = hist.culled.back().copied().unwrap_or(0);
    let (mn, av, mx) = hist.frame_time_stats();
    painter.text(
        graph_rect.min + Vec2::new(6.0, 4.0),
        egui::Align2::LEFT_TOP,
        format!(
            "avg {:.0} fps · {} draws · {} tris · {} culled · frame {:.1}/{:.1}/{:.1}ms",
            avg, last_draws, last_tris, last_culled, mn, av, mx
        ),
        egui::FontId::monospace(10.0),
        Color32::from_gray(180),
    );

    let _ = Rect::from_min_size(Pos2::ZERO, Vec2::ZERO); // silence unused import
}

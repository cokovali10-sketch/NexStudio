//! Profiler panel: FPS graph, frame-time percentiles and render-stat history.

use egui::{Color32, Pos2, Rect, Stroke, Vec2};
use std::collections::VecDeque;

const HISTORY: usize = 240;
/// Startup frames include shader compilation/pipeline creation spikes, which
/// would poison p99; skip them before recording.
const WARMUP_FRAMES: u32 = 10;
/// 60 Hz frame budget in milliseconds.
pub const BUDGET_MS: f32 = 1000.0 / 60.0;

/// Rolling history of per-frame stats.
#[derive(Default)]
pub struct ProfilerHistory {
    pub fps: VecDeque<f32>,
    pub draws: VecDeque<u32>,
    pub triangles: VecDeque<u32>,
    pub culled: VecDeque<u32>,
    pub frame_ms: VecDeque<f32>,
    pub gpu_ms: VecDeque<f32>,
    warmup: u32,
}

impl ProfilerHistory {
    pub fn push(
        &mut self,
        fps: f32,
        frame_ms: f32,
        gpu_ms: f32,
        draws: u32,
        triangles: u32,
        culled: u32,
    ) {
        if self.warmup < WARMUP_FRAMES {
            self.warmup += 1;
            return;
        }
        self.fps.push_back(fps);
        self.draws.push_back(draws);
        self.triangles.push_back(triangles);
        self.culled.push_back(culled);
        self.frame_ms.push_back(frame_ms);
        self.gpu_ms.push_back(gpu_ms);
        if self.fps.len() > HISTORY {
            self.fps.pop_front();
            self.draws.pop_front();
            self.triangles.pop_front();
            self.culled.pop_front();
            self.frame_ms.pop_front();
            self.gpu_ms.pop_front();
        }
    }

    /// Percentile of frame time over the window (`p` in 0..=100).
    pub fn frame_time_percentile(&self, p: f32) -> f32 {
        if self.frame_ms.is_empty() {
            return 0.0;
        }
        let mut sorted: Vec<f32> = self.frame_ms.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        let idx = ((p / 100.0) * (sorted.len() - 1) as f32).round() as usize;
        sorted[idx.min(sorted.len() - 1)]
    }

    /// 50th/99th percentile frame time in milliseconds.
    pub fn percentiles(&self) -> (f32, f32) {
        (
            self.frame_time_percentile(50.0),
            self.frame_time_percentile(99.0),
        )
    }

    /// Share of frames in the window that missed the 60 Hz budget (0..1).
    pub fn budget_miss_ratio(&self) -> f32 {
        if self.frame_ms.is_empty() {
            return 0.0;
        }
        let misses = self.frame_ms.iter().filter(|ms| **ms > BUDGET_MS).count();
        misses as f32 / self.frame_ms.len() as f32
    }

    pub fn avg_fps(&self) -> f32 {
        if self.fps.is_empty() {
            return 0.0;
        }
        self.fps.iter().sum::<f32>() / self.fps.len() as f32
    }

    /// Mean summed GPU pass time over the window (0 without timestamp support).
    pub fn avg_gpu_ms(&self) -> f32 {
        if self.gpu_ms.is_empty() {
            return 0.0;
        }
        self.gpu_ms.iter().sum::<f32>() / self.gpu_ms.len() as f32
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

    // Stats text: p50/p99 are what actually matters for smoothness, not avg.
    let avg = hist.avg_fps();
    let last_draws = hist.draws.back().copied().unwrap_or(0);
    let last_tris = hist.triangles.back().copied().unwrap_or(0);
    let last_culled = hist.culled.back().copied().unwrap_or(0);
    let (p50, p99) = hist.percentiles();
    let misses = hist.budget_miss_ratio() * 100.0;
    let gpu = hist.avg_gpu_ms();
    let color = if p99 > BUDGET_MS * 1.25 {
        Color32::from_rgb(255, 120, 110)
    } else if p99 > BUDGET_MS {
        Color32::from_rgb(240, 200, 110)
    } else {
        Color32::from_gray(180)
    };
    painter.text(
        graph_rect.min + Vec2::new(6.0, 4.0),
        egui::Align2::LEFT_TOP,
        format!(
            "avg {:.0} fps · p50 {:.1}ms · p99 {:.1}ms · gpu {:.1}ms · miss {:.0}% · {} draws · {} tris · {} culled",
            avg, p50, p99, gpu, misses, last_draws, last_tris, last_culled
        ),
        egui::FontId::monospace(10.0),
        color,
    );

    let _ = Rect::from_min_size(Pos2::ZERO, Vec2::ZERO); // silence unused import
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_track_spikes() {
        let mut hist = ProfilerHistory {
            warmup: WARMUP_FRAMES,
            ..Default::default()
        };
        for i in 0..100 {
            // 5% of frames spike to 40 ms, the rest run at 10 ms.
            hist.push(100.0, if i % 20 == 0 { 40.0 } else { 10.0 }, 2.5, 1, 1, 0);
        }
        let (p50, p99) = hist.percentiles();
        assert!((p50 - 10.0).abs() < 1e-6, "p50 = {p50}");
        assert!((p99 - 40.0).abs() < 1e-6, "p99 = {p99}");
        assert!((hist.budget_miss_ratio() - 0.05).abs() < 1e-6);
        assert!((hist.avg_gpu_ms() - 2.5).abs() < 1e-6);
    }

    #[test]
    fn empty_history_is_zeroed() {
        let hist = ProfilerHistory::default();
        assert_eq!(hist.percentiles(), (0.0, 0.0));
        assert_eq!(hist.budget_miss_ratio(), 0.0);
    }
}

//! Lightweight toast notifications.

use egui::{Color32, FontId, Vec2};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)] // Info/Success are part of the toast API; Phase 1 only raises Warn/Error.
pub enum ToastKind {
    Info,
    Success,
    Warn,
    Error,
}

struct Toast {
    id: u64,
    text: String,
    kind: ToastKind,
    created: Instant,
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
    next_id: u64,
}

impl Toasts {
    pub fn push(&mut self, text: impl Into<String>, kind: ToastKind) {
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Toast {
            id,
            text: text.into(),
            kind,
            created: Instant::now(),
        });
        if self.items.len() > 5 {
            self.items.remove(0);
        }
    }

    #[allow(dead_code)]
    pub fn info(&mut self, t: impl Into<String>) {
        self.push(t, ToastKind::Info);
    }
    #[allow(dead_code)]
    pub fn success(&mut self, t: impl Into<String>) {
        self.push(t, ToastKind::Success);
    }
    pub fn warn(&mut self, t: impl Into<String>) {
        self.push(t, ToastKind::Warn);
    }
    pub fn error(&mut self, t: impl Into<String>) {
        self.push(t, ToastKind::Error);
    }

    fn color(kind: ToastKind) -> Color32 {
        match kind {
            ToastKind::Info => Color32::from_rgb(90, 150, 255),
            ToastKind::Success => Color32::from_rgb(110, 210, 130),
            ToastKind::Warn => Color32::from_rgb(230, 180, 80),
            ToastKind::Error => Color32::from_rgb(230, 90, 90),
        }
    }

    pub fn draw(&mut self, ctx: &egui::Context) {
        self.items
            .retain(|t| t.created.elapsed().as_secs_f32() < 4.0);
        for (i, t) in self.items.iter().enumerate() {
            let age = t.created.elapsed().as_secs_f32();
            let alpha = if age > 3.0 {
                (4.0 - age).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let y = 100.0 + i as f32 * 40.0;
            egui::Area::new(egui::Id::new(("toast", t.id)))
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-16.0, y))
                .show(ctx, |ui| {
                    let color = Self::color(t.kind);
                    let frame = egui::Frame::none()
                        .fill(Color32::from_rgba_unmultiplied(
                            30,
                            33,
                            40,
                            (alpha * 255.0) as u8,
                        ))
                        .inner_margin(egui::Margin::same(10.0))
                        .rounding(egui::Rounding::same(6.0))
                        .stroke(egui::Stroke::new(
                            1.5_f32,
                            Color32::from_rgba_unmultiplied(
                                color.r(),
                                color.g(),
                                color.b(),
                                (alpha * 255.0) as u8,
                            ),
                        ));
                    frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("●").color(
                                Color32::from_rgba_unmultiplied(
                                    color.r(),
                                    color.g(),
                                    color.b(),
                                    (alpha * 255.0) as u8,
                                ),
                            ));
                            ui.label(
                                egui::RichText::new(&t.text)
                                    .font(FontId::proportional(12.0))
                                    .color(Color32::from_rgba_unmultiplied(
                                        220,
                                        224,
                                        232,
                                        (alpha * 255.0) as u8,
                                    )),
                            );
                        });
                    });
                });
        }
    }

    /// Unused helper to keep Vec2 import.
    #[allow(dead_code)]
    fn _v(_: Vec2) {}
}

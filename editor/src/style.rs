//! Custom dark studio theme for egui.

use egui::{Color32, FontId, TextStyle, Visuals};

/// Palette (Unreal/Blender-inspired dark studio).
#[allow(dead_code)] // BG/ACCENT_HOVER reserved for Phase 2 theming.
pub const BG: Color32 = Color32::from_rgb(24, 26, 32);
pub const PANEL: Color32 = Color32::from_rgb(30, 33, 40);
pub const PANEL_ALT: Color32 = Color32::from_rgb(36, 40, 48);
pub const BORDER: Color32 = Color32::from_rgb(52, 57, 68);
pub const ACCENT: Color32 = Color32::from_rgb(90, 150, 255);
#[allow(dead_code)] // reserved for Phase 2 theming.
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(120, 175, 255);
pub const TEXT: Color32 = Color32::from_rgb(220, 224, 232);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 156, 168);
pub const SELECTION: Color32 = Color32::from_rgb(60, 90, 140);

/// Apply the studio theme to an egui context.
pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();

    style.visuals = Visuals {
        dark_mode: true,
        override_text_color: Some(TEXT),
        panel_fill: PANEL,
        window_fill: PANEL,
        window_stroke: egui::Stroke::new(1.0_f32, BORDER),
        window_rounding: egui::Rounding::same(6.0),
        widgets: egui::style::Widgets {
            noninteractive: widget(PANEL_ALT, TEXT, BORDER, 4.0, 0.0),
            inactive: widget(PANEL_ALT, TEXT, BORDER, 4.0, 0.0),
            hovered: widget(
                Color32::from_rgb(48, 53, 64),
                TEXT,
                Color32::from_rgb(80, 88, 104),
                4.0,
                1.0,
            ),
            active: widget(SELECTION, Color32::WHITE, ACCENT, 4.0, 1.0),
            open: widget(SELECTION, Color32::WHITE, ACCENT, 4.0, 1.0),
        },
        selection: egui::style::Selection {
            bg_fill: ACCENT,
            stroke: egui::Stroke::new(1.5_f32, Color32::WHITE),
        },
        hyperlink_color: ACCENT,
        faint_bg_color: Color32::from_rgb(28, 31, 37),
        extreme_bg_color: Color32::from_rgb(20, 22, 27),
        code_bg_color: Color32::from_rgb(20, 22, 27),
        ..Default::default()
    };

    style.text_styles = [
        (TextStyle::Heading, FontId::proportional(20.0)),
        (TextStyle::Body, FontId::proportional(13.0)),
        (TextStyle::Button, FontId::proportional(13.0)),
        (TextStyle::Small, FontId::proportional(11.0)),
        (TextStyle::Monospace, FontId::monospace(12.0)),
    ]
    .into();

    style.spacing.button_padding = egui::vec2(8.0, 5.0);
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.window_margin = egui::Margin::same(8.0);
    style.spacing.indent = 18.0;

    ctx.set_style(style);
}

fn widget(
    bg: Color32,
    fg: Color32,
    border: Color32,
    rounding: f32,
    expansion: f32,
) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        fg_stroke: egui::Stroke::new(1.0_f32, fg),
        bg_stroke: egui::Stroke::new(1.0_f32, border),
        rounding: egui::Rounding::same(rounding),
        expansion,
    }
}

/// Draw a section header with an accent bar.
pub fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0);
    let rect = ui.available_rect_before_wrap();
    let row = ui.allocate_response(egui::vec2(ui.available_width(), 20.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        egui::Rect::from_min_size(rect.min, egui::vec2(3.0, 16.0)),
        egui::Rounding::same(1.5),
        ACCENT,
    );
    painter.text(
        rect.min + egui::vec2(10.0, 2.0),
        egui::Align2::LEFT_TOP,
        title,
        egui::FontId::proportional(13.0),
        TEXT,
    );
    let _ = row;
    ui.add_space(2.0);
}

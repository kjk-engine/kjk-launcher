//! Device-aware controller glyphs and the contextual bottom hint bar.
//!
//! All colors, sizes and radii come from `theme`. PlayStation face shapes
//! (`✕`, `○`, `□`, `△`) are drawn with the painter so they never depend on
//! Unicode glyph coverage in the embedded fonts.

use crate::pad::PadKind;
use crate::theme::{self, Text};
use crate::widgets;
use eframe::egui::{self, CornerRadius, Stroke};

/// One controller button/stick glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Confirm,
    Back,
    ActionX,
    ActionY,
    Lb,
    Rb,
    Dpad,
    RightStick,
}

/// Paints a bumper badge (`[LB]`/`[L1]`/`[L]` or `[RB]`/`[R1]`/`[R]`) at
/// `(left, middle_y)` and returns its right edge x.
pub fn paint_bumper(
    ui: &egui::Ui,
    kind: PadKind,
    left_bumper: bool,
    enabled: bool,
    left: f32,
    middle_y: f32,
) -> f32 {
    let label = bumper_label(kind, left_bumper);
    let size = egui::vec2(theme::BUMPER_WIDTH, theme::BUMPER_HEIGHT);
    let rect = egui::Rect::from_min_size(egui::pos2(left, middle_y - size.y / 2.0), size);
    let (fill, border, ink) = if enabled {
        (theme::SURFACE_RAISED, theme::CONTROL_BORDER, theme::INK)
    } else {
        (theme::SURFACE, theme::LINE, theme::INK_FAINT)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(theme::RADIUS_SM), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        Stroke::new(theme::HAIRLINE, border),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        theme::font(Text::Label),
        ink,
    );
    rect.right()
}

/// Renders one `(glyph, label)` hint pair inside a horizontal layout.
pub fn hint(ui: &mut egui::Ui, kind: PadKind, glyph: Glyph, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_1 + 2.0;
        draw_glyph(ui, kind, glyph);
        ui.label(widgets::text(label, Text::Label, theme::INK_MUTED));
    });
}

/// Renders a paired `[LB][RB] Tabs` hint cleanly.
pub fn tab_hint(ui: &mut egui::Ui, kind: PadKind, label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = theme::SPACE_1;
        draw_glyph(ui, kind, Glyph::Lb);
        draw_glyph(ui, kind, Glyph::Rb);
        ui.add_space(2.0);
        ui.label(widgets::text(label, Text::Label, theme::INK_MUTED));
    });
}

/// Draws a single controller glyph badge and allocates its exact space.
pub fn draw_glyph(ui: &mut egui::Ui, kind: PadKind, glyph: Glyph) {
    match glyph {
        Glyph::Confirm | Glyph::Back | Glyph::ActionX | Glyph::ActionY => {
            let size = egui::vec2(theme::GLYPH_SIZE, theme::GLYPH_SIZE);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            let center = rect.center();
            let radius = theme::GLYPH_SIZE / 2.0;
            let (fill, border, ink) = if glyph == Glyph::Confirm {
                (theme::INK, theme::INK, theme::ON_INK)
            } else {
                (
                    theme::SURFACE_RAISED,
                    theme::CONTROL_BORDER,
                    theme::INK_BRIGHT,
                )
            };
            painter.circle_filled(center, radius, fill);
            painter.circle_stroke(center, radius, Stroke::new(theme::HAIRLINE, border));
            if kind == PadKind::PlayStation {
                paint_ps_shape(painter, center, glyph, ink);
            } else {
                let text = face_label(kind, glyph);
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    text,
                    theme::font(Text::Label),
                    ink,
                );
            }
        }
        Glyph::Lb | Glyph::Rb => {
            let label = bumper_label(kind, glyph == Glyph::Lb);
            draw_pill(ui, label, theme::BUMPER_WIDTH);
        }
        Glyph::RightStick => {
            let label = match kind {
                PadKind::PlayStation => "R",
                _ => "RS",
            };
            draw_pill(ui, label, theme::BUMPER_WIDTH);
        }
        Glyph::Dpad => {
            let size = egui::vec2(theme::GLYPH_SIZE, theme::GLYPH_SIZE);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                CornerRadius::same(theme::RADIUS_SM),
                theme::SURFACE_RAISED,
            );
            painter.rect_stroke(
                rect,
                CornerRadius::same(theme::RADIUS_SM),
                Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER),
                egui::StrokeKind::Inside,
            );
            let c = rect.center();
            let arm = 4.5;
            let stroke = Stroke::new(theme::GLYPH_STROKE, theme::INK);
            painter.line_segment(
                [c + egui::vec2(-arm, 0.0), c + egui::vec2(arm, 0.0)],
                stroke,
            );
            painter.line_segment(
                [c + egui::vec2(0.0, -arm), c + egui::vec2(0.0, arm)],
                stroke,
            );
        }
    }
}

fn draw_pill(ui: &mut egui::Ui, label: &str, min_width: f32) {
    let w = (widgets::width(ui, label, Text::Label) + theme::SPACE_2 + 2.0).max(min_width);
    let size = egui::vec2(w, theme::BUMPER_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        theme::SURFACE_RAISED,
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(theme::RADIUS_SM),
        Stroke::new(theme::HAIRLINE, theme::CONTROL_BORDER),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        theme::font(Text::Label),
        theme::INK,
    );
}

fn paint_ps_shape(painter: &egui::Painter, c: egui::Pos2, glyph: Glyph, color: egui::Color32) {
    let stroke = Stroke::new(theme::GLYPH_STROKE, color);
    let r = 4.2;
    match glyph {
        Glyph::Confirm => {
            // Cross (✕)
            let d = r * 0.85;
            painter.line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], stroke);
            painter.line_segment([c + egui::vec2(d, -d), c + egui::vec2(-d, d)], stroke);
        }
        Glyph::Back => {
            // Circle (○)
            painter.circle_stroke(c, r, stroke);
        }
        Glyph::ActionX => {
            // Square (□)
            let rect = egui::Rect::from_center_size(c, egui::vec2(r * 1.7, r * 1.7));
            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Middle);
        }
        Glyph::ActionY => {
            // Triangle (△)
            let pts = vec![
                c + egui::vec2(0.0, -r),
                c + egui::vec2(r, r * 0.85),
                c + egui::vec2(-r, r * 0.85),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        _ => {}
    }
}

pub fn bumper_label(kind: PadKind, left: bool) -> &'static str {
    match (kind, left) {
        (PadKind::Xbox, true) => "LB",
        (PadKind::Xbox, false) => "RB",
        (PadKind::Nintendo, true) => "L",
        (PadKind::Nintendo, false) => "R",
        (PadKind::PlayStation | PadKind::Deck, true) => "L1",
        (PadKind::PlayStation | PadKind::Deck, false) => "R1",
    }
}

fn face_label(kind: PadKind, glyph: Glyph) -> &'static str {
    match (kind, glyph) {
        // Nintendo labels South/East/West/North across Xbox's positions.
        (PadKind::Nintendo, Glyph::Confirm) => "B",
        (PadKind::Nintendo, Glyph::Back) => "A",
        (PadKind::Nintendo, Glyph::ActionX) => "Y",
        (PadKind::Nintendo, Glyph::ActionY) => "X",
        (_, Glyph::Confirm) => "A",
        (_, Glyph::Back) => "B",
        (_, Glyph::ActionX) => "X",
        (_, Glyph::ActionY) => "Y",
        _ => "?",
    }
}

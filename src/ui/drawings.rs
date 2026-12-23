//! The plain drawing on the card of a mod without a picture. The mods of
//! templates that make similar things share one drawing.

use super::*;
use egui::{vec2, Color32, CornerRadius, Pos2, Rect, Shape, Stroke};

/// The size of the field that the drawings below are made for.
const FIELD: egui::Vec2 = vec2(120.0, 80.0);

const DARK: Color32 = theme::LINE;
const MIDDLE: Color32 = theme::over_ground(theme::INK, 260);
const LIGHT: Color32 = theme::INK_FAINT;
const BRIGHT: Color32 = theme::INK_MUTED;

/// What the drawing of a mod shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Drawing {
    Weapon,
    Person,
    Texture,
    Rules,
    Table,
    Conversation,
    Quest,
    Area,
    Code,
    Music,
    Menu,
    /// Any other mod. kjk may not know the template of a folder that it
    /// cannot read.
    Folder,
}

impl Drawing {
    /// The drawing for a mod from `template`, a template of `kjk mod new`.
    pub(super) fn of(template: Option<&str>) -> Drawing {
        match template.unwrap_or_default() {
            "item" | "saber" => Drawing::Weapon,
            "armor" | "look" => Drawing::Person,
            "texture" => Drawing::Texture,
            "rules" | "tier1-rules" => Drawing::Rules,
            "records" | "tier1-records" | "tier1-hybrid" => Drawing::Table,
            "conversation" => Drawing::Conversation,
            "quest" => Drawing::Quest,
            "area" | "studio" => Drawing::Area,
            "code" => Drawing::Code,
            "music" => Drawing::Music,
            "ui" => Drawing::Menu,
            _ => Drawing::Folder,
        }
    }

    /// Paints the drawing in the middle of `rect`.
    pub(super) fn paint(self, painter: &egui::Painter, rect: Rect) {
        let scale = (rect.width() / FIELD.x).min(rect.height() / FIELD.y);
        let pen = Pen {
            painter,
            corner: rect.center() - FIELD * scale / 2.0,
            scale,
        };
        match self {
            Drawing::Weapon => {
                pen.bar(12.0, 37.0, 68.0, 6.0, 3.0, BRIGHT);
                pen.bar(80.0, 35.0, 28.0, 10.0, 2.0, MIDDLE);
                pen.bar(84.0, 35.0, 3.0, 10.0, 0.0, LIGHT);
                pen.bar(100.0, 35.0, 3.0, 10.0, 0.0, LIGHT);
            }
            Drawing::Person => {
                pen.circle(60.0, 22.0, 12.0, LIGHT);
                pen.shape(
                    &[(36.0, 70.0), (42.0, 44.0), (78.0, 44.0), (84.0, 70.0)],
                    MIDDLE,
                );
                pen.shape(&[(54.0, 44.0), (66.0, 44.0), (60.0, 58.0)], BRIGHT);
            }
            Drawing::Texture => {
                for (row, y) in [12.0, 31.0, 50.0].into_iter().enumerate() {
                    for (column, x) in [32.0, 51.0, 70.0].into_iter().enumerate() {
                        let color = [MIDDLE, LIGHT, DARK][(row + 2 * column) % 3];
                        pen.bar(x, y, 18.0, 18.0, 2.0, color);
                    }
                }
            }
            Drawing::Rules => {
                for (y, filled, color) in [
                    (20.0, 60.0, theme::INK),
                    (38.0, 38.0, BRIGHT),
                    (56.0, 70.0, BRIGHT),
                ] {
                    pen.bar(18.0, y, 84.0, 8.0, 4.0, DARK);
                    pen.bar(18.0, y, filled, 8.0, 4.0, color);
                }
            }
            Drawing::Table => {
                pen.bar(24.0, 14.0, 72.0, 12.0, 2.0, LIGHT);
                for y in [30.0, 44.0, 58.0] {
                    for (x, width) in [(24.0, 20.0), (47.0, 32.0), (82.0, 14.0)] {
                        pen.bar(
                            x,
                            y,
                            width,
                            10.0,
                            2.0,
                            if x == 47.0 { MIDDLE } else { DARK },
                        );
                    }
                }
            }
            Drawing::Conversation => {
                pen.bar(20.0, 12.0, 56.0, 28.0, 6.0, MIDDLE);
                pen.shape(&[(30.0, 39.0), (42.0, 39.0), (30.0, 48.0)], MIDDLE);
                pen.bar(28.0, 20.0, 40.0, 4.0, 2.0, BRIGHT);
                pen.bar(28.0, 28.0, 26.0, 4.0, 2.0, BRIGHT);
                pen.bar(50.0, 46.0, 50.0, 20.0, 6.0, LIGHT);
                pen.shape(&[(78.0, 65.0), (90.0, 65.0), (90.0, 73.0)], LIGHT);
            }
            Drawing::Quest => {
                pen.bar(34.0, 8.0, 52.0, 64.0, 4.0, DARK);
                for (y, width, done) in
                    [(18.0, 28.0, true), (34.0, 22.0, true), (50.0, 28.0, false)]
                {
                    let color = if done { BRIGHT } else { MIDDLE };
                    pen.bar(41.0, y, 8.0, 8.0, 2.0, color);
                    pen.bar(53.0, y + 2.0, width, 4.0, 2.0, color);
                }
            }
            Drawing::Area => {
                pen.bar(10.0, 44.0, 100.0, 26.0, 0.0, DARK);
                pen.bar(20.0, 26.0, 24.0, 18.0, 0.0, MIDDLE);
                pen.bar(52.0, 14.0, 20.0, 30.0, 0.0, MIDDLE);
                pen.bar(80.0, 28.0, 22.0, 16.0, 0.0, MIDDLE);
                pen.circle(62.0, 22.0, 3.0, BRIGHT);
                pen.circle(30.0, 34.0, 2.0, BRIGHT);
            }
            Drawing::Code => {
                pen.line(&[(44.0, 22.0), (24.0, 40.0), (44.0, 58.0)], 5.0, LIGHT);
                pen.line(&[(76.0, 22.0), (96.0, 40.0), (76.0, 58.0)], 5.0, LIGHT);
                pen.line(&[(66.0, 16.0), (54.0, 64.0)], 5.0, MIDDLE);
            }
            Drawing::Music => {
                pen.line(
                    &[(50.0, 58.0), (50.0, 20.0), (82.0, 14.0), (82.0, 52.0)],
                    4.0,
                    LIGHT,
                );
                pen.line(&[(50.0, 28.0), (82.0, 22.0)], 4.0, LIGHT);
                pen.circle(44.0, 58.0, 8.0, BRIGHT);
                pen.circle(76.0, 52.0, 8.0, BRIGHT);
            }
            Drawing::Menu => {
                pen.bar(26.0, 10.0, 68.0, 60.0, 4.0, DARK);
                for (y, color) in [(18.0, BRIGHT), (34.0, MIDDLE), (50.0, MIDDLE)] {
                    pen.bar(34.0, y, 52.0, 11.0, 3.0, color);
                }
            }
            Drawing::Folder => {
                pen.bar(32.0, 18.0, 26.0, 14.0, 3.0, MIDDLE);
                pen.bar(32.0, 25.0, 56.0, 38.0, 3.0, MIDDLE);
                pen.bar(32.0, 32.0, 56.0, 31.0, 3.0, LIGHT);
            }
        }
    }
}

/// Paints shapes with places in the field of the drawings.
struct Pen<'a> {
    painter: &'a egui::Painter,
    corner: Pos2,
    scale: f32,
}

impl Pen<'_> {
    fn at(&self, (x, y): (f32, f32)) -> Pos2 {
        self.corner + vec2(x, y) * self.scale
    }

    fn bar(&self, x: f32, y: f32, width: f32, height: f32, round: f32, color: Color32) {
        let rect = Rect::from_min_size(self.at((x, y)), vec2(width, height) * self.scale);
        let round = CornerRadius::same((round * self.scale).round() as u8);
        self.painter.rect_filled(rect, round, color);
    }

    fn circle(&self, x: f32, y: f32, radius: f32, color: Color32) {
        let center = self.at((x, y));
        (self.painter).circle_filled(center, radius * self.scale, color);
    }

    fn shape(&self, corners: &[(f32, f32)], color: Color32) {
        let corners = corners.iter().map(|at| self.at(*at)).collect();
        let shape = Shape::convex_polygon(corners, color, Stroke::NONE);
        self.painter.add(shape);
    }

    fn line(&self, places: &[(f32, f32)], width: f32, color: Color32) {
        let places = places.iter().map(|at| self.at(*at)).collect();
        let stroke = Stroke::new(width * self.scale, color);
        self.painter.add(Shape::line(places, stroke));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_that_make_similar_things_share_a_drawing() {
        let groups = [
            (Drawing::Weapon, &["item", "saber"][..]),
            (Drawing::Person, &["armor", "look"]),
            (Drawing::Texture, &["texture"]),
            (Drawing::Rules, &["rules", "tier1-rules"]),
            (
                Drawing::Table,
                &["records", "tier1-records", "tier1-hybrid"],
            ),
            (Drawing::Conversation, &["conversation"]),
            (Drawing::Quest, &["quest"]),
            (Drawing::Area, &["area", "studio"]),
            (Drawing::Code, &["code"]),
            (Drawing::Music, &["music"]),
            (Drawing::Menu, &["ui"]),
            (Drawing::Folder, &["", "a template of a later kjk"]),
        ];
        for (drawing, templates) in groups {
            for template in templates {
                assert_eq!(Drawing::of(Some(template)), drawing, "{template}");
            }
        }
        assert_eq!(Drawing::of(None), Drawing::Folder);
    }
}

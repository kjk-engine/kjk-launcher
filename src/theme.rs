//! The kjk design system's tokens: colors, spacing, corner radii and text
//! styles. No other module writes a color, a font size or a radius as a
//! literal. The names follow the design system's token names.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle,
};
use std::num::NonZeroUsize;

pub const GROUND: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
pub const SURFACE: Color32 = Color32::from_rgb(0x1a, 0x1b, 0x1a);
pub const SURFACE_RAISED: Color32 = Color32::from_rgb(0x22, 0x24, 0x23);
pub const LINE: Color32 = Color32::from_rgb(0x2a, 0x2c, 0x2b);
pub const CONTROL_BORDER: Color32 = Color32::from_rgb(0x6b, 0x70, 0x6d);
pub const INK: Color32 = Color32::from_rgb(0xe6, 0xe9, 0xe7);
pub const INK_BRIGHT: Color32 = Color32::from_rgb(0xf7, 0xf8, 0xf7);
pub const INK_MUTED: Color32 = Color32::from_rgb(0xa3, 0xa8, 0xa5);
pub const INK_FAINT: Color32 = Color32::from_rgb(0x86, 0x8b, 0x88);
pub const ON_INK: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
pub const OK: Color32 = Color32::from_rgb(0x73, 0xd1, 0x85);
pub const WARN: Color32 = Color32::from_rgb(0xf2, 0xad, 0x4d);
pub const ERROR: Color32 = Color32::from_rgb(0xf2, 0x73, 0x6b);
/// The shade over the page while a dialog is open.
pub const SCRIM: Color32 = Color32::from_black_alpha(140);
/// AI blue. It marks an AI's presence, an AI's waiting plans and the names
/// of AIs, and nothing else. Nothing decorative uses it.
pub const AI: Color32 = Color32::from_rgb(0x8f, 0xb8, 0xff);
/// `AI` at 12% over `GROUND`, worked out ahead so that it is opaque: the
/// fill of the cards about an AI's work and the tint of rows an AI changed.
pub const AI_WASH: Color32 = Color32::from_rgb(0x21, 0x26, 0x2e);
/// The tint of a row that an AI changed a moment ago: `AI` at 18% over
/// `GROUND`.
pub const AI_FLASH: Color32 = over_ground(AI, 180);
/// The tint of a row that someone other than an AI changed a moment ago,
/// such as kjk Studio.
pub const FLASH: Color32 = over_ground(INK, 80);
/// The light wash of a mod that the selected mod replaces files of: `OK`
/// at 6.5% over `GROUND`.
pub const EARLIER_WASH: Color32 = over_ground(OK, 65);
/// The light wash of a mod that replaces files of the selected mod: `WARN`
/// at 6.5% over `GROUND`.
pub const LATER_WASH: Color32 = over_ground(WARN, 65);
/// The fills of the chips on mod rows: the status colour at 14% over the
/// row.
pub const WARN_CHIP: Color32 = over_ground(WARN, 140);
pub const ERROR_CHIP: Color32 = over_ground(ERROR, 140);

/// `color` at `permille` thousandths of full strength over `GROUND`,
/// worked out ahead so that the result is opaque.
pub const fn over_ground(color: Color32, permille: u32) -> Color32 {
    const fn mix(top: u8, ground: u8, permille: u32) -> u8 {
        ((top as u32 * permille + ground as u32 * (1000 - permille) + 500) / 1000) as u8
    }
    Color32::from_rgb(
        mix(color.r(), GROUND.r(), permille),
        mix(color.g(), GROUND.g(), permille),
        mix(color.b(), GROUND.b(), permille),
    )
}

pub const SPACE_1: f32 = 4.0;
pub const SPACE_2: f32 = 8.0;
pub const SPACE_3: f32 = 12.0;
pub const SPACE_4: f32 = 16.0;
pub const SPACE_6: f32 = 24.0;
pub const SPACE_8: f32 = 32.0;

pub const RADIUS_SM: u8 = 4;
pub const RADIUS_MD: u8 = 6;
pub const RADIUS_LG: u8 = 10;

/// A hairline, a control's outline and the progress line.
pub const HAIRLINE: f32 = 1.0;
/// The keyboard focus outline: this wide, this far outside the control.
pub const FOCUS_WIDTH: f32 = 2.0;
pub const FOCUS_GAP: f32 = 2.0;
/// The status dot's diameter.
pub const DOT: f32 = 8.0;
/// The top bar's height, with its hairline at the bottom.
pub const TOP_BAR: f32 = 48.0;
/// The mark's height in the top bar. Its width follows the picture.
pub const MARK: f32 = 26.0;
/// The progress line's height.
pub const PROGRESS: f32 = 2.0;
/// The chevron after the version title.
pub const CHEVRON: f32 = 10.0;

/// The version menu's width.
pub const MENU_WIDTH: f32 = 360.0;
/// The most height the version menu's rows take before they scroll.
pub const MENU_HEIGHT: f32 = 320.0;
/// A menu row's height.
pub const ROW: f32 = 32.0;
/// A line's height in the lists of versions and backups.
pub const LIST_ROW: f32 = 36.0;
/// The height of a compact button and a number field.
pub const COMPACT: f32 = 24.0;
/// The height of a line with a segmented control on it.
pub const SEGMENTED: f32 = 26.0;
/// A number field's smallest width.
pub const NUMBER_WIDTH: f32 = 40.0;
/// The room a row keeps free for its controls at the right end.
pub const ROW_CONTROLS: f32 = 240.0;
/// The widest a column of a list can be, such as the tag on the Versions page.
pub const COLUMN_MAX: f32 = 300.0;
/// The height of the footer's line.
pub const FOOTER_ROW: f32 = 32.0;
/// The width of the list of pages on the left of Settings.
pub const SETTINGS_NAV: f32 = 160.0;
/// The height of a game's line under Mods on the Play page.
pub const GAME_LINE: f32 = 44.0;
/// The height of a pill, such as a game's profile on the Play page.
pub const PILL: f32 = 28.0;
/// A pill's room at each side of its words.
pub const PILL_PAD: f32 = 10.0;
/// The width of a game's name on its line on the Play page.
pub const GAME_NAME: f32 = 68.0;

/// The height of every row of the Mods list: a mod, a group's header and
/// the folded Game setup row. `LIST_ROW` stays for Settings.
pub const MOD_ROW: f32 = 28.0;
/// The height of the Mods header, with the game switch and the profile.
pub const MODS_HEADER: f32 = 40.0;
/// The height of the filter strip under the Mods header.
pub const FILTER_STRIP: f32 = 32.0;
/// The height of the alert bar above the list, which has `SPACE_1` above it.
pub const ALERT_BAR: f32 = 28.0;
/// The width of the priority number at the start of a mod row.
pub const MOD_NUMBER: f32 = 22.0;
/// The side of the check box of a mod row.
pub const MOD_CHECK: f32 = 16.0;
/// The side of the pin button of a mod row.
pub const MOD_PIN: f32 = 20.0;
/// How strong a check box is painted that has no effect now, such as the
/// one of a mod that waits for Jedi Academy.
pub const DIMMED: f32 = 0.4;
/// The width of the drag handle at the end of a mod row.
pub const MOD_HANDLE: f32 = 8.0;
/// The width of the search field of the Mods tab.
pub const SEARCH_WIDTH: f32 = 210.0;
/// Below this window width, the health status of the Mods header shows
/// only its dot and its counts.
pub const MODS_NARROW: f32 = 880.0;
/// The size of a switch, and of the knob inside it.
pub const SWITCH: egui::Vec2 = egui::vec2(34.0, 20.0);
pub const SWITCH_KNOB: f32 = 16.0;
/// The room between a switch and its words.
pub const SWITCH_GAP: f32 = 10.0;
/// The size of the painted signs on mod rows: the fold chevron, the pin
/// and the lock.
pub const SIGN: f32 = 8.0;
/// The width of the left bar of a row that conflicts with the selected mod
/// or that changed a moment ago.
pub const ROW_BAR: f32 = 2.0;
/// A card of a mod on the Create page: the least width, the height of its
/// picture, the room around its text, and the height of the whole card.
pub const CARD_MIN: f32 = 220.0;
pub const CARD_PICTURE: f32 = 112.0;
pub const CARD_PAD: egui::Vec2 = egui::vec2(SPACE_3, 10.0);
pub const CARD: f32 = CARD_PICTURE + CARD_NAME + CARD_LINE + SPACE_2 + COMPACT + 2.0 * CARD_PAD.y;
/// The height of a card's name and of the line below it.
pub const CARD_NAME: f32 = 20.0;
pub const CARD_LINE: f32 = 16.0;
/// The background of a card's picture.
pub const PICTURE: Color32 = Color32::from_rgb(0x16, 0x17, 0x16);
/// The room between the buttons of a card.
pub const CARD_BUTTONS: f32 = 6.0;
/// The row of kjk Studio on the Create page: the room around its words, and
/// the height and the side of its drawing.
pub const TOOL_PAD: egui::Margin = egui::Margin::symmetric(16, 10);
pub const TOOL: f32 = 34.0;
/// The space around the line of controls in a bar.
pub const BAR_PAD: egui::Margin = egui::Margin::symmetric(14, 10);
/// The height of the controller hint bar under the footer.
pub const HINT_ROW: f32 = 28.0;
/// Face button badge diameter and painter stroke width for PlayStation shapes.
pub const GLYPH_SIZE: f32 = 18.0;
pub const GLYPH_STROKE: f32 = 1.5;
/// Bumper / stick badge dimensions (`LB`, `RB`, `L1`, `R1`, `RS`).
pub const BUMPER_WIDTH: f32 = 28.0;
pub const BUMPER_HEIGHT: f32 = 18.0;

/// A dialog's widest content.
pub const DIALOG_WIDTH: f32 = 440.0;

/// macOS: the room the three window buttons take at the left of the top
/// bar.
pub const MAC_BUTTONS: f32 = 100.0;

/// Windows: a window button's area (as high as the top bar), the size of its glyph, how far the
/// two squares of the restore glyph are apart, and the edge zone that
/// resizes the window.
pub const WINDOW_BUTTON: egui::Vec2 = egui::vec2(46.0, TOP_BAR);
pub const WINDOW_GLYPH: f32 = 10.0;
pub const RESTORE_OFFSET: f32 = 2.0;
pub const RESIZE_EDGE: f32 = 6.0;

/// The window's size when it opens, and the smallest it can be made.
pub const WINDOW: [f32; 2] = [960.0, 600.0];
pub const WINDOW_MIN: [f32; 2] = [800.0, 520.0];

/// The signs that the launcher writes as text. Geist and egui's own fonts
/// lack chevrons and check marks, so the launcher paints those.
pub const TEXT_SIGNS: &str = "‹›×▲▼·…";

/// The text styles of the design system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    /// The version number: 40, Jost SemiBold.
    Display,
    /// Page and dialog titles: 22, Jost SemiBold.
    Title,
    /// Row names: 15, Geist SemiBold.
    Heading,
    /// Sentences: 14, Geist Regular.
    Body,
    /// Tabs, status words and section labels: 12, Geist Medium.
    Label,
    /// Paths and tags: 12, Geist Mono Regular.
    Mono,
    /// "kjk-engine" in the top bar: 14, Geist Mono Medium.
    Wordmark,
}

/// The design system's fonts, embedded in the program: (family name, file).
/// Their licence texts are `assets/fonts/OFL-Jost.txt` and `OFL-Geist.txt`.
const FONTS: [(&str, &[u8]); 6] = [
    (
        JOST_SEMIBOLD,
        include_bytes!("../assets/fonts/Jost-SemiBold.ttf"),
    ),
    (
        GEIST_REGULAR,
        include_bytes!("../assets/fonts/Geist-Regular.ttf"),
    ),
    (
        GEIST_MEDIUM,
        include_bytes!("../assets/fonts/Geist-Medium.ttf"),
    ),
    (
        GEIST_SEMIBOLD,
        include_bytes!("../assets/fonts/Geist-SemiBold.ttf"),
    ),
    (
        GEIST_MONO_REGULAR,
        include_bytes!("../assets/fonts/GeistMono-Regular.ttf"),
    ),
    (
        GEIST_MONO_MEDIUM,
        include_bytes!("../assets/fonts/GeistMono-Medium.ttf"),
    ),
];
const JOST_SEMIBOLD: &str = "Jost SemiBold";
const GEIST_REGULAR: &str = "Geist Regular";
const GEIST_MEDIUM: &str = "Geist Medium";
const GEIST_SEMIBOLD: &str = "Geist SemiBold";
const GEIST_MONO_REGULAR: &str = "Geist Mono Regular";
const GEIST_MONO_MEDIUM: &str = "Geist Mono Medium";

/// The size and font of a text style. Body text is egui's proportional
/// family and mono text its monospace family, both set to Geist, so plain
/// egui widgets use them too.
pub fn font(text: Text) -> FontId {
    let named = |name: &str| FontFamily::Name(name.into());
    let (size, family) = match text {
        Text::Display => (40.0, named(JOST_SEMIBOLD)),
        Text::Title => (22.0, named(JOST_SEMIBOLD)),
        Text::Heading => (15.0, named(GEIST_SEMIBOLD)),
        Text::Body => (14.0, FontFamily::Proportional),
        Text::Label => (12.0, named(GEIST_MEDIUM)),
        Text::Mono => (12.0, FontFamily::Monospace),
        Text::Wordmark => (14.0, named(GEIST_MONO_MEDIUM)),
    };
    FontId::new(size, family)
}

/// Sets the fonts, the colors and the spacing of the whole window.
pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    // A frame is drawn again when something new changes the width of the
    // controls at the end of a line. An answer of the mod service can come
    // during that second drawing, and then the frame needs a third one.
    ctx.options_mut(|options| options.max_passes = const { NonZeroUsize::new(3).unwrap() });
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Heading, font(Text::Title)),
            (TextStyle::Body, font(Text::Body)),
            (TextStyle::Button, font(Text::Body)),
            (TextStyle::Small, font(Text::Label)),
            (TextStyle::Monospace, font(Text::Mono)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(SPACE_2, SPACE_2);
        style.spacing.button_padding = egui::vec2(SPACE_4, SPACE_2);
        style.spacing.window_margin = Margin::same(SPACE_6 as i8);
        style.spacing.menu_margin = Margin::same(SPACE_2 as i8);
        visuals(&mut style.visuals);
    });
}

/// The one place that loads fonts. Each font of the design system is its
/// own family, followed by egui's own fonts for the signs Geist and Jost do
/// not have. egui's proportional family starts with Geist Regular and its
/// monospace family with Geist Mono Regular.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (name, bytes) in FONTS {
        fonts.font_data.insert(
            name.to_string(),
            std::sync::Arc::new(egui::FontData::from_static(bytes)),
        );
        let mut family = vec![name.to_string()];
        family.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), family);
    }
    for (family, first) in [
        (FontFamily::Proportional, GEIST_REGULAR),
        (FontFamily::Monospace, GEIST_MONO_REGULAR),
    ] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, first.to_string());
    }
    ctx.set_fonts(fonts);
}

fn visuals(v: &mut egui::Visuals) {
    *v = egui::Visuals::dark();
    let stroke = |color| Stroke::new(HAIRLINE, color);
    v.panel_fill = GROUND;
    v.window_fill = SURFACE_RAISED;
    v.window_stroke = stroke(LINE);
    v.window_corner_radius = CornerRadius::same(RADIUS_LG);
    v.menu_corner_radius = CornerRadius::same(RADIUS_LG);
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow::NONE;
    v.faint_bg_color = SURFACE;
    v.extreme_bg_color = SURFACE;
    v.code_bg_color = SURFACE;
    v.hyperlink_color = INK;
    v.warn_fg_color = WARN;
    v.error_fg_color = ERROR;
    v.weak_text_color = Some(INK_MUTED);
    v.selection.bg_fill = SURFACE_RAISED;
    v.selection.stroke = Stroke::new(FOCUS_WIDTH, INK);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = GROUND;
    w.noninteractive.weak_bg_fill = GROUND;
    w.noninteractive.bg_stroke = stroke(LINE);
    w.noninteractive.fg_stroke = stroke(INK);
    w.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);
    for (state, fill, border, ink) in [
        (&mut w.inactive, Color32::TRANSPARENT, CONTROL_BORDER, INK),
        (&mut w.hovered, SURFACE_RAISED, INK, INK_BRIGHT),
        (&mut w.active, LINE, INK, INK_BRIGHT),
        (&mut w.open, SURFACE_RAISED, INK, INK_BRIGHT),
    ] {
        state.weak_bg_fill = fill;
        state.bg_fill = SURFACE_RAISED;
        state.bg_stroke = stroke(border);
        state.fg_stroke = stroke(ink);
        state.corner_radius = CornerRadius::same(RADIUS_MD);
        state.expansion = 0.0;
    }
}

/// The kjk mark for the top bar: the band of kjk's logo (`docs/logo/kjk.svg`
/// in kjk) without its square, cropped to the band. The picture is four times
/// the bar's height. egui's wgpu renderer makes no mipmaps, so drawing it
/// straight away at a quarter of its size skips most of its thin lines and
/// they look jagged. The mark is therefore scaled on the CPU to the exact
/// number of screen pixels it covers, and scaled again when the window moves
/// to a screen with another scale.
pub struct Mark {
    source: image::RgbaImage,
    texture: Option<(f32, egui::TextureHandle)>,
}

impl Mark {
    pub fn new() -> Option<Self> {
        let mut source = picture(include_bytes!("../assets/kjk-bar-mark.png"))?;
        // Scaling mixes neighbouring pixels. Without premultiplying, the colour
        // of the transparent pixels around the lines would darken their edges.
        for pixel in source.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let scale = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
            pixel.0 = [scale(r), scale(g), scale(b), a];
        }
        Some(Self {
            source,
            texture: None,
        })
    }

    /// The mark's size in points.
    pub fn size(&self) -> egui::Vec2 {
        let aspect = self.source.width() as f32 / self.source.height() as f32;
        egui::vec2(MARK * aspect, MARK)
    }

    /// The mark's size in screen pixels at `pixels_per_point`.
    fn pixels(&self, pixels_per_point: f32) -> [u32; 2] {
        let size = self.size() * pixels_per_point;
        [
            size.x.round().max(1.0) as u32,
            size.y.round().max(1.0) as u32,
        ]
    }

    /// Scales the picture for the window's current scale, if it changed.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        let ppp = ctx.pixels_per_point();
        if self
            .texture
            .as_ref()
            .is_some_and(|(built, _)| *built == ppp)
        {
            return;
        }
        let [width, height] = self.pixels(ppp);
        let scaled = image::imageops::resize(
            &self.source,
            width,
            height,
            image::imageops::FilterType::Triangle,
        );
        let image = egui::ColorImage::from_rgba_premultiplied(
            [width as usize, height as usize],
            scaled.as_raw(),
        );
        let texture = ctx.load_texture("kjk-mark", image, egui::TextureOptions::LINEAR);
        self.texture = Some((ppp, texture));
    }

    /// Paints the mark with its left edge at `left`, centred on `middle`, and
    /// returns where it ends. The corner sits on a whole screen pixel, so each
    /// pixel of the texture covers exactly one pixel of the screen.
    pub fn paint(&self, ui: &egui::Ui, left: f32, middle: f32) -> f32 {
        let size = self.size();
        let Some((ppp, texture)) = &self.texture else {
            return left + size.x;
        };
        let [width, height] = self.pixels(*ppp);
        let exact = egui::vec2(width as f32, height as f32) / *ppp;
        let corner = (egui::pos2(left, middle - exact.y / 2.0) * *ppp).round() / *ppp;
        egui::Image::new(texture).paint_at(ui, egui::Rect::from_min_size(corner, exact));
        left + size.x
    }
}

/// The window's icon for the taskbar and the window list: kjk's logo.
pub fn app_icon() -> Option<egui::IconData> {
    let rgba = picture(include_bytes!("../assets/kjk-launcher-1024.png"))?;
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

fn picture(bytes: &[u8]) -> Option<image::RgbaImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()
        .map(|picture| picture.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_styles_keep_the_design_system_sizes() {
        let sizes = [
            (Text::Display, 40.0),
            (Text::Title, 22.0),
            (Text::Heading, 15.0),
            (Text::Body, 14.0),
            (Text::Label, 12.0),
            (Text::Mono, 12.0),
            (Text::Wordmark, 14.0),
        ];
        for (text, size) in sizes {
            assert_eq!(font(text).size, size, "{text:?}");
        }
        assert_eq!(font(Text::Mono).family, FontFamily::Monospace);
    }

    /// The signs the launcher writes as text must be in its fonts, or the
    /// window shows empty boxes in their place.
    #[test]
    fn the_fonts_have_every_sign_the_launcher_writes() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        for text in [Text::Body, Text::Label, Text::Mono, Text::Heading] {
            let id = font(text);
            for sign in TEXT_SIGNS.chars() {
                assert!(
                    ctx.fonts_mut(|f| f.has_glyph(&id, sign)),
                    "{sign} in {text:?}"
                );
            }
        }
    }

    #[test]
    fn ai_wash_is_ai_at_twelve_percent_over_the_ground() {
        let blend = |ai: u8, ground: u8| (0.12 * ai as f32 + 0.88 * ground as f32).round() as u8;
        let expected = Color32::from_rgb(
            blend(AI.r(), GROUND.r()),
            blend(AI.g(), GROUND.g()),
            blend(AI.b(), GROUND.b()),
        );
        assert_eq!(AI_WASH, expected);
        assert_eq!(over_ground(AI, 120), AI_WASH);
    }
}

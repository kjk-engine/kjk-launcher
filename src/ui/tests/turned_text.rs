//! Text of a mod that has U+202E in it, which turns the direction of the text
//! after it around. The launcher shows the text without that character, also
//! to screen readers, and kjk still receives each name as it is.

use super::controller::Opens;
use super::create::mine;
use super::*;

const TURN: char = '\u{202e}';

/// Adds the words of `shape`, and of the shapes inside it, to `all`, with
/// their places.
fn drawn(shape: &egui::Shape, all: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => {
            all.push((text.galley.job.text.clone(), text.visual_bounding_rect()));
        }
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| drawn(shape, all)),
        _ => {}
    }
}

/// Each text that a window draws, and its place.
pub(super) fn painted<State>(harness: &Harness<'_, State>) -> Vec<(String, egui::Rect)> {
    let mut all = Vec::new();
    for clipped in &harness.output().shapes {
        drawn(&clipped.shape, &mut all);
    }
    all
}

/// Each text that a window draws, and each one that a screen reader reads.
fn every_text<State>(harness: &Harness<'_, State>) -> Vec<String> {
    let painted = painted(harness).into_iter();
    let mut all: Vec<String> = painted.map(|(words, _)| words).collect();
    for node in harness.query_all(egui_kittest::kittest::by().recursive(true)) {
        let node = node.accesskit_node();
        all.extend(
            [node.label(), node.value(), node.description()]
                .into_iter()
                .flatten(),
        );
    }
    all
}

/// Fails when a text has the character that turns the text around.
fn turns_nothing(what: &str, texts: Vec<String>) {
    let turned: Vec<_> = texts.iter().filter(|text| text.contains(TURN)).collect();
    assert!(turned.is_empty(), "{what}: {turned:?}");
}

impl Window {
    /// Waits for `words` of a mod in the view `what`, which turns no text
    /// around.
    fn view_turns_nothing(&mut self, what: &str, words: &str) {
        self.wait_until(what, |window| {
            let all = every_text(&window.harness);
            all.iter().any(|text| text.contains(words))
        });
        turns_nothing(what, every_text(&self.harness));
    }
}

#[test]
fn no_view_shows_the_characters_of_a_mod_that_turn_text_around() {
    let k1: (&str, &[(&str, Opens, &str)]) = (
        K1,
        &[
            ("the list", |_| {}, "K1 Community Patch"),
            (
                "the inspector",
                |window| window.click("K1 Community Patch"),
                "k1cp-1.10.0.zip",
            ),
            (
                "the activity",
                |window| window.ready().show_side(inspector::Side::Activity),
                "Turned on",
            ),
            (
                "the library",
                |window| window.ready().open_pane(panes::Pane::Library),
                "Old Robes",
            ),
            (
                "the history",
                |window| window.ready().open_pane(panes::Pane::History),
                "Turned on",
            ),
            (
                "the sheet",
                |window| window.ready().add_files(vec!["/mods/new.zip".into()]),
                "Full install",
            ),
            (
                "Play",
                |window| {
                    window.ready().mods.sheet = None;
                    window.ready().open_tab(Tab::Play);
                },
                "Restored and fixed",
            ),
        ],
    );
    let tsl: (&str, &[(&str, Opens, &str)]) = (
        TSL,
        &[
            ("the list", |_| {}, "Saber Forms Expanded"),
            (
                "the Steam Workshop",
                |window| {
                    window.click("Game setup");
                    window.click("Steam Workshop items");
                },
                "The Sith Lords Restored Content Mod",
            ),
        ],
    );
    for (game, views) in [k1, tsl] {
        let mut window = Window::mods(&format!("turned-{game}"), "turned", game);
        for (view, open, words) in views {
            open(&mut window);
            window.view_turns_nothing(&format!("{game}: {view}"), words);
        }
    }
}

#[test]
fn create_shows_no_characters_of_a_mod_that_turn_text_around() {
    let name = format!("{TURN}Saber of the Jedi who left the Order a long time ago");
    let maker = format!("Cla{TURN}ude");
    let mods = vec![mine("saber-one", &name, &maker, K1, &["restored"])];
    let mut window = Window::create_with("turned-create", "turned", mods);
    window.wait_for_my_mods();
    window.view_turns_nothing("the row", "By Claude");
    let row = window.rect_of(&name.replace(TURN, ""));
    window.harness.hover_at(row.center());
    window.view_turns_nothing("the pointer", "In Restored and fixed");
    window.right_click(&name.replace(TURN, ""));
    window.view_turns_nothing("the menu", "Show in Mods");
}

#[test]
fn no_control_shows_the_characters_that_turn_text_around() {
    type Draws = fn(&mut egui::Ui, &str) -> egui::Response;
    let controls: [(&str, Draws); 16] = [
        ("text", |ui, words| {
            ui.label(widgets::text(words, Text::Body, theme::INK))
        }),
        ("button", widgets::secondary_button),
        ("menu button", widgets::compact_primary_menu),
        ("ghost button", |ui, words| {
            widgets::ghost_button(ui, words, None)
        }),
        ("check box", |ui, words| {
            widgets::checkbox(ui, &mut true, words)
        }),
        ("switch", |ui, words| widgets::switch(ui, &mut true, words)),
        ("pill", |ui, words| widgets::pill(ui, words, None, true)),
        ("health", |ui, words| {
            widgets::health_pill(ui, &[(mod_view::Meaning::Ready, words.to_string())])
        }),
        ("menu row", |ui, words| {
            widgets::menu_row(ui, words, Text::Body, words)
        }),
        ("menu item", |ui, words| {
            mods_list::menu_item(ui, words, words, true, true)
        }),
        ("version title", widgets::version_title),
        ("command", |ui, words| {
            widgets::command_line(ui, words, 200.0);
            ui.label("")
        }),
        ("row with a check box", |ui, words| {
            let row = ui.allocate_response(egui::vec2(80.0, 24.0), egui::Sense::click());
            widgets::name_check(&row, true, words);
            row
        }),
        ("description", |ui, words| {
            let button = ui.button("Works");
            widgets::describe(ui, &button, words);
            button
        }),
        ("words for the pointer", |ui, words| {
            ui.button("Works").tip(words)
        }),
        ("words for a control that is off", |ui, words| {
            ui.add_enabled(false, egui::Button::new("Off"))
                .tip_disabled(words)
        }),
    ];
    let words = format!("{TURN}Red {TURN}Saber");
    for (what, draw) in controls {
        let shown = words.clone();
        let mut installed = false;
        let mut harness = Harness::new_ui(move |ui| {
            // The fonts are there from the second frame on.
            if std::mem::replace(&mut installed, true) {
                draw(ui, &shown);
            } else {
                theme::install(ui.ctx());
            }
        });
        harness.hover_at(egui::pos2(20.0, 16.0));
        harness.run_steps(60);
        let texts = every_text(&harness);
        assert!(
            texts.iter().any(|text| text == "Red Saber"),
            "{what}: {texts:?}"
        );
        turns_nothing(what, texts);
    }
}

#[test]
fn kjk_receives_the_names_in_a_mod_as_they_are() {
    let mut window = Window::mods("turned-sent", "turned", K1);
    window.ready().add_files(vec!["/mods/new.zip".into()]);
    window.wait_for("Full install");
    window.click("Add mod @1");
    window.sent(&format!("{TURN}Full install"));
}

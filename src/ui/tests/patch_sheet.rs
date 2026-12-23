//! The sheet that makes a patch of two mods, against a stand-in in which
//! Bigger Blasters and the K1 Community Patch set the same fields.

use super::controller::{height, DOWN};
use super::create_focus::by_tab;
use super::leaving::hints;
use super::turned_text::{painted, TURN};
use super::*;
use crate::patch::tests::{answer, field};
use crate::service::Edit;
use serde_json::{json, Value};

/// The buttons that open the sheet and that make the patch.
pub(super) const CHOOSE: &str = "Choose the value of each field";
const MAKE: &str = "Make patch";

/// The two mods, as the sheet names them.
const FIRST: &str = "\"K1 Community Patch\"";
const SECOND: &str = "\"Bigger Blasters\"";

/// The patch, as the list names it.
const PATCH: &str = "Patch for K1 Community Patch and Bigger Blasters";

/// A part of each request for the values, and of each one that makes a patch.
const READ: &str = r#""op":"patch_values""#;
const SEND: &str = r#""cmd":"patch""#;

/// What a screen reader says about the value that the mod `of` has for the
/// field `name`.
fn choice(name: &str, of: &str) -> String {
    format!("{name} in {of}")
}

/// What a screen reader says about the name of the mod `of` above its values.
fn every(of: &str) -> String {
    format!("Use the value of {of} for every field in the list.")
}

/// `count` fields with the names `field-1`, `field-2` and so on. The game uses
/// the values of Bigger Blasters.
pub(super) fn numbered(count: usize) -> Vec<Value> {
    let one = |n| field(&format!("field-{n}"), json!({}));
    (1..=count).map(one).collect()
}

/// The Mods tab with two mods that set `fields` to different values.
pub(super) fn two_mods(name: &str, mode: &str, fields: Vec<Value>) -> Window {
    let window = Window::mods(name, mode, K1);
    window.set_answer(&answer(fields));
    window
}

/// The open sheet for a patch of the two mods.
fn sheet(name: &str, mode: &str, fields: Vec<Value>) -> Window {
    let mut window = two_mods(name, mode, fields);
    from_alert(&mut window, CHOOSE);
    window.wait_for("The patch is a small mod with these values.");
    window
}

/// Presses the button `fix` of the second issue in the card above the list.
fn from_alert(window: &mut Window, fix: &str) {
    window.click("1 of 2 · Show");
    window.click("›");
    window.click(fix);
}

/// Presses the button `fix` in the tab Conflicts of the mod `of`.
fn from_conflicts(window: &mut Window, of: &str, fix: &str) {
    window.click(of);
    window.click("Conflicts");
    window.click(fix);
}

impl Window {
    /// Sets what kjk answers when the sheet asks for the values.
    fn set_answer(&self, answer: &Value) {
        fs::write(self.dir.join("patch_values.json"), answer.to_string()).unwrap();
    }

    /// What a screen reader says about each choice of the sheet that is on.
    fn chosen(&self) -> Vec<String> {
        let on = self.placed(|node| {
            let on = node.toggled() == Some(egui::accesskit::Toggled::True);
            on && node.role() == egui::Role::RadioButton
        });
        on.into_iter().map(|((_, about), _)| about).collect()
    }

    /// Whether the sheet has a button `words` that works.
    fn has_button(&self, words: &str) -> bool {
        let button = self.placed(|node| node.label().as_deref() == Some(words));
        !button.is_empty()
    }

    /// Whether the launcher draws `words`.
    fn draws(&self, words: &str) -> bool {
        (painted(&self.harness).iter()).any(|(text, _)| text == words)
    }

    /// Where the launcher draws `words`.
    #[track_caller]
    fn drawn_at(&self, words: &str) -> egui::Rect {
        let all = painted(&self.harness);
        let found = all.iter().find(|(text, _)| text == words);
        found.unwrap_or_else(|| panic!("no {words} in {all:#?}")).1
    }

    fn has_sheet(&mut self) -> bool {
        self.ready().mods.patch.is_some()
    }

    /// Presses the main button and waits until the list has the patch.
    fn make_patch(&mut self) {
        self.click(MAKE);
        self.wait_until("the patch", |window| window.selected() == [PATCH]);
        assert!(!self.has_sheet());
    }

    /// Makes another change of the mods, as another program can.
    fn change_the_mods(&mut self) {
        let command = json!({ "cmd": "disable", "name": "robes" });
        let service = &mut self.ready().service;
        service.edit(Edit::Commands(vec![command]), |_| {});
    }
}

#[test]
fn the_button_of_a_fix_asks_for_the_values_and_changes_nothing() {
    type Opens = fn(&mut Window, &str);
    let ways: [(&str, Opens); 2] = [
        ("alert", from_alert),
        ("conflicts", |window, fix| {
            from_conflicts(window, "Bigger Blasters", fix);
        }),
    ];
    for (name, open) in ways {
        let mut window = two_mods(&format!("patch-{name}"), "patch", numbered(3));
        open(&mut window, CHOOSE);
        assert!(window.shows("Use the values of \"K1 Community Patch\""));
        assert!(!window.shows("Choose the files"), "no page asks for these");
        window.wait_until(name, |window| window.has_button(MAKE));
        assert!(window.draws(&format!("Patch for {FIRST} and {SECOND}")));
        // Neither the command of the fix nor the one of the fix without a
        // button goes to kjk.
        for command in ["patch k1cp", "prefer bigger-blasters", r#""op":"apply""#] {
            window.never_sent(command);
        }
    }
}

#[test]
fn the_patch_has_the_choices_of_the_player_and_undo_removes_it() {
    let mut window = sheet(
        "patch-make",
        "patch",
        vec![
            field("cost", json!({})),
            field("range", json!({ "used": "k1cp" })),
            // The game uses the value of another mod for these two.
            field("time", json!({ "used": "robes" })),
            field("speed", json!({ "used": "robes" })),
            field("list", json!({ "can_choose": false })),
        ],
    );
    let start = [choice("cost", SECOND), choice("range", FIRST)];
    assert_eq!(window.chosen(), start);
    window.click(&choice("cost", FIRST));
    window.click(&choice("time", SECOND));
    assert_eq!(window.chosen(), {
        let first = ["cost", "range"].map(|name| choice(name, FIRST));
        [first.to_vec(), vec![choice("time", SECOND)]].concat()
    });
    window.make_patch();
    window.sent(
        &json!({
            "cmd": "patch",
            "mods": ["k1cp", "bigger-blasters"],
            "take": {
                "tsl:2da/spells/shared/cost": "k1cp",
                "tsl:2da/spells/shared/range": "k1cp",
                "tsl:2da/spells/shared/time": "bigger-blasters",
            },
            "again": false,
        })
        .to_string(),
    );
    window.wait_until("the history", |window| window.ready().service.can_undo());
    window.ready().undo_newest();
    window.wait_until("no patch", |window| !window.shows(PATCH));
}

#[test]
fn the_name_of_a_mod_takes_its_value_for_every_field() {
    let mut window = sheet("patch-all", "patch", numbered(3));
    let all = |of| {
        let mut all = vec![every(of)];
        all.extend((1..=3).map(|n| choice(&format!("field-{n}"), of)));
        all
    };
    for of in [SECOND, FIRST, SECOND] {
        window.click(&every(of));
        assert_eq!(window.chosen(), all(of));
    }
    window.click(&choice("field-2", FIRST));
    let mixed = [("field-1", SECOND), ("field-2", FIRST), ("field-3", SECOND)];
    let mixed = mixed.map(|(name, of)| choice(name, of));
    assert_eq!(window.chosen(), mixed, "neither name is on");
}

#[test]
fn a_search_is_there_from_20_fields_on_and_limits_the_names_of_the_mods() {
    const HINT: &str = "Search records or fields";
    let few = sheet("patch-19", "patch", numbered(19));
    assert!(!few.draws(HINT));
    let mut window = sheet("patch-20", "patch", numbered(20));
    let search = window.drawn_at(HINT).center();
    let into_search = |window: &mut Window| {
        click(&mut window.harness, search, egui::PointerButton::Primary);
        window.settle();
    };
    let main = window.rect_of(MAKE);
    into_search(&mut window);
    window.type_text("FIELD-2");
    assert_eq!(window.rect_of(MAKE), main, "the sheet keeps its height");
    let found = |of| [every(of), choice("field-2", of), choice("field-20", of)];
    assert_eq!(window.chosen(), found(SECOND));
    window.click(&every(FIRST));
    assert_eq!(window.chosen(), found(FIRST));
    // Escape leaves the search, and the sheet stays.
    into_search(&mut window);
    window.key(egui::Key::Escape);
    assert!(window.has_sheet() && window.chosen() == found(FIRST));
    into_search(&mut window);
    window.type_text("x");
    assert!(window.shows("No record or field matches these words."));
    window.click("× @2");
    let shown = window.chosen();
    assert!(shown.contains(&choice("field-1", SECOND)), "{shown:?}");
    window.make_patch();
    let take: serde_json::Map<String, Value> = (1..=20)
        .map(|n| {
            let of = if [2, 20].contains(&n) {
                "k1cp"
            } else {
                "bigger-blasters"
            };
            (format!("tsl:2da/spells/shared/field-{n}"), json!(of))
        })
        .collect();
    window.sent(&json!(take).to_string());
}

#[test]
fn a_field_without_a_choice_shows_its_values_and_the_reason() {
    let why = "One of the two mods removes this record.";
    let removed = json!({ "values": [null, "20"], "can_choose": false, "why_not": why });
    let mut window = sheet(
        "patch-reason",
        "patch",
        vec![field("cost", json!({})), field("(row)", removed)],
    );
    let choices = window.placed(|node| node.role() == egui::Role::RadioButton);
    let row = ["cost", "Whole record"].map(|name| {
        let named = |about: &str| about.starts_with(&format!("{name} in "));
        (choices.iter().filter(|((_, about), _)| named(about))).count()
    });
    assert_eq!(row, [2, 0], "{choices:?}");
    assert!(window.shows(why), "a screen reader says the reason");
    for part in ["Whole record", "Removed", "Changed"] {
        assert!(!window.draws(why));
        window.harness.hover_at(window.drawn_at(part).center());
        window.wait_until(part, |window| window.draws(why));
        window.harness.hover_at(window.drawn_at(MAKE).center());
        window.wait_until("no reason", |window| !window.draws(why));
    }
}

#[test]
fn the_value_of_a_mod_that_loads_later_has_a_reason_at_its_field() {
    let fields = vec![field("cost", json!({ "used": "robes" }))];
    let mut window = sheet("patch-other", "patch", fields);
    let why =
        "\"Robes\" loads after both mods and sets this field too, so the game uses its value.";
    assert!(window.shows(why) && !window.draws(why));
    assert!(window.chosen().is_empty() && !window.has_button(MAKE));
    window.harness.hover_at(window.drawn_at("cost").center());
    window.wait_until("the reason", |window| window.draws(why));
}

#[test]
fn the_line_below_the_title_says_why_there_is_nothing_to_choose() {
    let mut many = answer(numbered(3));
    many["count"] = json!(700);
    let mut strange = answer(numbered(3));
    strange["mods"] = json!(["k1cp"]);
    let off = field("list", json!({ "can_choose": false }));
    let cases = [
        (
            "many",
            Some(many),
            "The list has the first 3 of 700 fields, and the patch changes only these.",
            true,
        ),
        (
            "none",
            Some(answer(vec![])),
            "The two mods do not set any field to different values now.",
            false,
        ),
        (
            "off",
            Some(answer(vec![off])),
            "Choose the value of each field.",
            false,
        ),
        (
            "strange",
            Some(strange),
            "The launcher cannot read the values of the two mods.",
            false,
        ),
        (
            "refused",
            None,
            "\"Bigger Blasters\" is off, and a patch is for two mods that the game loads.",
            false,
        ),
    ];
    at_once(&cases, |(name, answer, words, works)| {
        let mut window = Window::mods(&format!("patch-words-{name}"), "patch", K1);
        if let Some(answer) = answer {
            window.set_answer(answer);
        }
        from_alert(&mut window, CHOOSE);
        window.wait_for(words);
        assert_eq!(window.has_button(MAKE), *works, "{name}");
        window.click("Cancel");
        assert!(!window.has_sheet(), "{name}");
        window.never_sent(SEND);
    });
}

#[test]
fn a_patch_for_a_locked_profile_asks_first() {
    let mut window = sheet("patch-locked", "patch_locked", numbered(3));
    window.click(&choice("field-1", FIRST));
    let chosen = window.chosen();
    for (answer, sent) in [("Cancel @1", false), ("Change it", true)] {
        window.click(MAKE);
        window.wait_for("Change it");
        window.never_sent(SEND);
        assert!(window.has_sheet() && window.chosen() == chosen);
        match sent {
            true => window.click(answer),
            false => window.key(egui::Key::Escape),
        }
        assert!(!window.shows("Change it"), "{answer}");
    }
    window.sent(SEND);
    window.wait_until("the patch", |window| window.selected() == [PATCH]);
}

#[test]
fn a_refusal_shows_in_the_sheet_and_the_choices_stay() {
    let mut window = sheet("patch-refused", "patch_refused", numbered(3));
    window.click(&choice("field-1", FIRST));
    let chosen = window.chosen();
    for press in 1..=2 {
        window.click(MAKE);
        window.wait_until("the answer", |window| {
            window.log().matches(SEND).count() == press && window.has_button(MAKE)
        });
        assert!(window.shows(&format!(
            "kjk cannot make a patch of {FIRST} and {SECOND}, because the disk is full."
        )));
        assert_eq!(window.chosen(), chosen);
        assert_eq!(window.focused().0, MAKE);
    }
}

#[test]
fn nothing_in_the_sheet_works_while_kjk_makes_the_patch() {
    let mut window = sheet("patch-waits", "patch", numbered(3));
    window.hold_back(Some(SEND));
    let chosen = window.chosen();
    let main = find(&window.harness, MAKE);
    for _ in 0..2 {
        click(&mut window.harness, main, egui::PointerButton::Primary);
    }
    window.wait_for("kjk is making the patch…");
    let other = choice("field-1", FIRST);
    assert!(!window.has_button(MAKE) && !window.has_button("Cancel"));
    window.click(&other);
    window.key(egui::Key::Escape);
    assert!(window.has_sheet());
    assert!(window.chosen().is_empty(), "the choices are off");
    window.sent(SEND);
    window.hold_back(None);
    window.wait_until("the patch", |window| window.selected() == [PATCH]);
    assert_eq!(window.log().matches(SEND).count(), 1);
    let first = json!({ "tsl:2da/spells/shared/field-1": "bigger-blasters" }).to_string();
    let first = first.trim_matches(['{', '}']);
    assert!(window.log().contains(first), "{chosen:?}: {}", window.log());
}

#[test]
fn the_sheet_reads_the_values_again_after_a_change_and_keeps_the_choices() {
    let mut window = sheet("patch-change", "patch", numbered(2));
    window.click(&choice("field-1", FIRST));
    let values = json!({ "values": ["11", "21"] });
    let new = ["field-1", "field-2"].map(|name| field(name, values.clone()));
    // The two mods load in the other order now.
    let mut new = answer(new.to_vec());
    new["mods"] = json!(["bigger-blasters", "k1cp"]);
    window.set_answer(&new);
    window.change_the_mods();
    window.wait_until("the new values", |window| window.draws("21"));
    let chosen = [choice("field-1", FIRST), choice("field-2", SECOND)];
    assert_eq!(window.chosen(), chosen);
    assert!(!window.draws("20"));
    assert!(window.draws(&format!("Patch for {SECOND} and {FIRST}")));
    assert_eq!(window.log().matches(READ).count(), 2);
}

#[test]
fn the_sheet_waits_for_a_service_that_stopped() {
    let mut window = sheet("patch-crash", "patch_crash", numbered(3));
    window.wait_until("the button", |window| window.has_button(MAKE));
    assert_eq!(window.log().matches(READ).count(), 2, "it asked again");
    window.stop_service();
    window.settle();
    assert!(window.has_sheet() && !window.has_button(MAKE));
    window.hold_back(None);
    window.wait_until("the button again", |window| window.has_button(MAKE));
}

#[test]
fn another_profile_closes_the_sheet_and_a_late_refusal_is_a_notice() {
    let mut window = sheet("patch-leave", "patch_refused", numbered(3));
    window.hold_back(Some(SEND));
    window.click(MAKE);
    window.sent(SEND);
    window.ready().show_mods_of(Game::Tsl);
    window.settle();
    assert!(!window.has_sheet());
    window.hold_back(None);
    // The list of the other profile does not have the names of these mods.
    window.wait_for("kjk did not make the patch. kjk cannot make a patch of");
}

#[test]
fn the_selected_value_of_the_first_field_has_the_focus_at_the_start() {
    for couch in [false, true] {
        let used = field("cost", json!({ "used": "k1cp" }));
        let fields = [vec![used], numbered(2)].concat();
        let mut window = two_mods(&format!("patch-focus-{couch}"), "patch", fields);
        window.ready().couch = couch;
        from_alert(&mut window, CHOOSE);
        window.wait_until("the button", |window| window.has_button(MAKE));
        window.settle();
        assert_eq!(window.focused().1, choice("cost", FIRST), "couch: {couch}");
        window.key(egui::Key::Escape);
        assert!(!window.has_sheet(), "couch: {couch}");
    }
}

#[test]
fn the_tab_key_reaches_every_control_of_the_sheet() {
    let mut window = sheet("patch-tab", "patch", numbered(3));
    let reached: Vec<String> = (by_tab(&mut window).into_iter())
        .map(|(name, about)| if about.is_empty() { name } else { about })
        .collect();
    let mut expected = vec![every(FIRST), every(SECOND)];
    for n in 1..=3 {
        expected.extend([FIRST, SECOND].map(|of| choice(&format!("field-{n}"), of)));
    }
    expected.extend(["Cancel", MAKE].map(String::from));
    // The focus started at the selected value of the first field.
    let start = expected.iter().position(|control| *control == reached[0]);
    expected.rotate_left(start.unwrap());
    assert_eq!(reached, expected);
}

#[test]
fn the_d_pad_goes_through_a_long_list_and_every_field_comes_into_view() {
    let mut window = two_mods("patch-d-pad", "patch", numbered(60));
    window.ready().couch = true;
    window.harness.set_size(theme::WINDOW_MIN.into());
    from_alert(&mut window, CHOOSE);
    window.wait_until("the button", |window| window.has_button(MAKE));
    window.settle();
    let place = |window: &Window, words: &str| {
        let control = |node: &egui_kittest::kittest::AccessKitNode<'_>| {
            [node.label(), node.description()].contains(&Some(words.to_string()))
        };
        window.placed(control)[0].1
    };
    let top = place(&window, &every(FIRST)).bottom();
    let bottom = place(&window, MAKE).top();
    for n in 1..=60 {
        let field = choice(&format!("field-{n}"), SECOND);
        assert_eq!(window.focused().1, field);
        window.wait_until(&field, |window| {
            let row = place(window, &field);
            row.top() > top - 1.0 && row.bottom() < bottom
        });
        window.pad(DOWN);
    }
    assert_eq!(window.focused().0, MAKE);
    window.pad(PadAction::Confirm);
    window.sent(SEND);
}

#[test]
fn the_right_stick_scrolls_the_sheet_and_not_the_page_behind_it() {
    let mut window = two_mods("patch-stick", "patch", numbered(60));
    window.ready().couch = true;
    window.harness.set_size(egui::vec2(960.0, 420.0));
    from_alert(&mut window, CHOOSE);
    window.wait_until("the button", |window| window.has_button(MAKE));
    window.settle();
    assert!(hints(&window).contains(&"Scroll".to_string()));
    let first = choice("field-1", SECOND);
    let heights = |window: &Window| ["Fixes", &first].map(|words| height(window, words));
    let before = heights(&window);
    window.ready().scroll_velocity = 300.0;
    let moved = (0..60).any(|_| {
        window.harness.step();
        window.focus().is_some_and(|(_, about)| about != first)
    });
    let after = heights(&window);
    assert!(
        before[0].is_some() && before[0] == after[0],
        "{before:?} {after:?}"
    );
    assert!(before[1] != after[1] && moved, "{before:?} {after:?}");
}

#[test]
fn long_texts_stay_in_their_columns_and_the_sheet_in_the_window() {
    let long = ["name", "record", "one", "other"].map(|word| format!("{word} ").repeat(40));
    let [name, record, one, other] = long.each_ref().map(|words| words.trim());
    let fields = (0..60)
        .map(|n| {
            let id = format!("tsl:{n}");
            field(
                name,
                json!({ "field": id, "record": record, "values": [one, other] }),
            )
        })
        .collect();
    let mut window = two_mods("patch-long", "patch", fields);
    window.ready().couch = true;
    from_alert(&mut window, CHOOSE);
    for size in [theme::WINDOW, theme::WINDOW_MIN].map(egui::Vec2::from) {
        window.harness.set_size(size);
        window.wait_until("the button", |window| window.has_button(MAKE));
        window.settle();
        let row = [name, record, one, other].map(|words| window.drawn_at(words));
        for pair in row.windows(2) {
            assert!(pair[0].right() < pair[1].left(), "{size}: {row:?}");
        }
        let main = window.rect_of(MAKE);
        assert!(row[3].right() <= main.right() + 0.5, "{size}: {row:?}");
        // The tabs above the sheet and the hints below it stay in sight.
        let room = window
            .harness
            .ctx
            .content_rect()
            .shrink2(egui::vec2(0.0, theme::TOP_BAR));
        let title = window.drawn_at(&format!("Patch for {FIRST} and {SECOND}"));
        assert!(
            room.contains_rect(main) && room.contains_rect(title),
            "{size}"
        );
    }
}

#[test]
fn the_buttons_of_a_sheet_are_on_one_line() {
    let patch = sheet("patch-buttons", "patch", numbered(3));
    let mut add = Window::mods("add-buttons", "ok", TSL);
    add.ready().add_files(vec!["/mods/duel.zip".into()]);
    add.wait_for("Load order in");
    for (window, main) in [(patch, MAKE), (add, "Add mod")] {
        let [cancel, main] = ["Cancel", main].map(|words| window.rect_of(words).center().y);
        assert!((cancel - main).abs() < 0.6, "{cancel} and {main}");
    }
}

#[test]
fn the_sheet_shows_no_characters_that_turn_text_around() {
    let turned = |words: &str| format!("{TURN}{words}{TURN}");
    let texts = json!({ "record": turned("k1:spells"), "values": [turned("ten"), turned("six")] });
    let mut list = texts.clone();
    list["can_choose"] = json!(false);
    list["why_not"] = json!(turned("A patch cannot change a list."));
    let fields = vec![field(&turned("cost"), texts), field(&turned("list"), list)];
    let mut window = sheet("patch-turned", "patch", fields);
    for words in [
        "cost",
        "spells",
        "ten",
        "six",
        "A patch cannot change a list.",
    ] {
        window.view_turns_nothing(words, words);
    }
    window.harness.hover_at(window.drawn_at("list").center());
    window.wait_until("the reason", |window| {
        window.draws("A patch cannot change a list.")
    });
    window.view_turns_nothing("the pointer", "list");
    // kjk gets the name of the field as it is.
    window.click(MAKE);
    window.sent(&format!("{}\":\"bigger-blasters\"", turned("cost")));
}

#[test]
fn a_patch_that_no_longer_fits_its_mods_has_two_fixes() {
    let again = (
        "Make the patch again with the same choices",
        "patch k1cp bigger-blasters --again",
        true,
    );
    let remove = (
        "Remove the patch",
        "remove patch-k1cp-bigger-blasters",
        false,
    );
    let cases: Vec<_> = [again, remove]
        .into_iter()
        .flat_map(|fix| [(fix, true), (fix, false)])
        .collect();
    at_once(&cases, |((fix, line, stays), alert)| {
        let name = format!("patch-old-{stays}-{alert}");
        let mut window = sheet(&name, "patch", numbered(3));
        window.make_patch();
        window.click("Hide");
        fs::write(window.dir.join("log.outdated"), "").unwrap();
        window.change_the_mods();
        window.wait_for("1 of 2 · Show");
        match alert {
            true => from_alert(&mut window, fix),
            false => from_conflicts(&mut window, PATCH, fix),
        }
        window.sent(&format!(r#""line":"{line}""#));
        window.wait_until("no issue", |window| {
            let listing = window.ready().service.view().listing.clone();
            listing.is_some_and(|l| l.issues.iter().all(|issue| issue.code != "M210"))
        });
        window.answered();
        assert_eq!(window.shows(PATCH), *stays, "{fix}");
        // The patch that is made again has another name.
        let selected: &[&str] = if *stays { &[PATCH] } else { &[] };
        window.wait_until("the selection", |window| window.selected() == selected);
        assert!(!window.has_sheet());
    });
}

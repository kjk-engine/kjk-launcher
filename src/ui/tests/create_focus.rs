//! Create with the keyboard and with a controller, and the way from a mod in
//! Mods to its row on Create.

use super::controller::{focus_on, DOWN};
use super::create::{broken, every_kind, mine, some_kinds};
use super::leaving::hints;
use super::*;
use crate::pad::NavDir;
use serde_json::{json, Value};

pub(super) const LEFT: PadAction = PadAction::Move(NavDir::Left);
pub(super) const RIGHT: PadAction = PadAction::Move(NavDir::Right);

/// `count` mods of KOTOR with the names `Mod 1`, `Mod 2` and so on.
fn numbered(count: usize) -> Vec<Value> {
    let one = |n| mine(&format!("mod-{n}"), &format!("Mod {n}"), K1, &[]);
    (1..=count).map(one).collect()
}

/// A control: its name, and the other words that a screen reader says.
pub(super) type Named = (String, String);

impl Window {
    /// The controls of the page that work and that `wanted` picks, and where
    /// they are, in the order in which the launcher draws them. The words in
    /// a control and the tabs of the top bar are not among them.
    pub(super) fn placed(
        &self,
        wanted: impl Fn(&egui_kittest::kittest::AccessKitNode<'_>) -> bool,
    ) -> Vec<(Named, egui::Rect)> {
        (self.harness)
            .query_all(egui_kittest::kittest::by().recursive(true))
            .filter(|node| {
                let inner = node.accesskit_node();
                let clicks = inner.data().supports_action(egui::accesskit::Action::Click);
                let works = clicks && inner.role() != egui::Role::Label && !inner.is_disabled();
                works && node.rect().top() > theme::TOP_BAR
            })
            .filter(|node| wanted(&node.accesskit_node()))
            .map(|node| {
                let inner = node.accesskit_node();
                let about = inner.description().unwrap_or_default();
                ((inner.label().unwrap_or_default(), about), node.rect())
            })
            .collect()
    }

    /// The control that has the focus, or `None` without one.
    pub(super) fn focus(&self) -> Option<Named> {
        let mut found = self.placed(|node| node.is_focused());
        assert!(found.len() < 2, "{found:?}");
        found.pop().map(|(control, _)| control)
    }

    /// The control that has the focus.
    #[track_caller]
    pub(super) fn focused(&self) -> Named {
        let focus = self.focus();
        focus.unwrap_or_else(|| panic!("no focus in {:#?}", self.words()))
    }

    /// Presses the D-pad until the focus stays where it is, and returns every
    /// control on the way.
    pub(super) fn hold(&mut self, way: PadAction) -> Vec<Named> {
        let mut found = vec![self.focused()];
        loop {
            self.pad(way);
            // The page scrolls to a control above the window.
            self.wait_until("the focus", |window| window.focus().is_some());
            let next = self.focused();
            if found.last() == Some(&next) {
                return found;
            }
            found.push(next);
        }
    }
}

/// Every control that the D-pad reaches, one row after the other.
fn by_d_pad(window: &mut Window) -> Vec<Named> {
    let mut reached = Vec::new();
    window.hold(PadAction::Move(NavDir::Up));
    loop {
        window.hold(LEFT);
        reached.extend(window.hold(RIGHT));
        let last = window.focused();
        window.pad(DOWN);
        if window.focused() == last {
            return reached;
        }
    }
}

/// Every control of the page that the Tab key reaches before it starts again.
pub(super) fn by_tab(window: &mut Window) -> Vec<Named> {
    let mut reached = Vec::new();
    loop {
        window.key(egui::Key::Tab);
        // The tabs of the top bar have the focus in between.
        let Some(control) = window.focus() else {
            continue;
        };
        if reached.contains(&control) {
            return reached;
        }
        reached.push(control);
    }
}

/// How far down the page a control is. The controls below the page are after
/// all of it, also while the page scrolls.
fn height((name, _): &Named, rect: &egui::Rect) -> f32 {
    let below = match name.as_str() {
        "Dismiss" => 1.0,
        "Exit" => 2.0,
        _ => 0.0,
    };
    rect.center().y.round() + 10_000.0 * below
}

#[test]
fn a_controller_reaches_every_control_from_the_top_to_the_bottom() {
    // The page of twelve mods is higher than the window.
    let twelve = numbered(12);
    let four: Vec<Value> = twelve[..3].iter().cloned().chain([broken()]).collect();
    for (name, mods, gamescope, row) in [
        ("kinds", every_kind(), false, "broken-one"),
        ("twelve", twelve, false, "Mod 5"),
        // Steam Deck Game Mode has no guides below the mods, and the fourth
        // mod has no `Playtest` that works.
        ("four", four, true, "broken-one"),
    ] {
        let mut window = Window::my_mods(&format!("reach-{name}"), mods);
        window.ready().couch = true;
        window.ready().gamescope = gamescope;
        window.ready().notice = Some(Notice::Info("Copied.".into()));
        window.ready().open_tab(Tab::Create);
        window.settle();
        let reached = by_d_pad(&mut window);
        // The page scrolls back to its first line.
        window.hold(PadAction::Move(NavDir::Up));
        let mut all = window.placed(|_| true);
        all.sort_by(|(a, a_place), (b, b_place)| {
            (height(a, a_place).total_cmp(&height(b, b_place)))
                .then(a_place.left().total_cmp(&b_place.left()))
        });
        let rows_of: Vec<f32> = all.iter().map(|(of, rect)| height(of, rect)).collect();
        let mut rows = rows_of.clone();
        rows.dedup();
        let all: Vec<Named> = all.into_iter().map(|(control, _)| control).collect();
        assert_eq!(reached, all, "{name}");
        let end: Vec<&str> = (all.iter().rev().take(4))
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(end, ["Exit", "Dismiss", "Other tools", "Copy"], "{name}");
        // Down goes to the next row each time, also while the page scrolls. No
        // press goes back up or leaves out a row.
        focus_on(&mut window, row);
        let place = |control: &Named| all.iter().position(|other| other == control).unwrap();
        let down: Vec<usize> = window.hold(DOWN).iter().map(place).collect();
        assert!(down.is_sorted(), "{name}: {down:?} of {all:#?}");
        let below = rows.iter().filter(|row| **row >= rows_of[down[0]]);
        assert_eq!(down.len(), below.count(), "{name}: {down:?} of {all:#?}");
    }
}

/// The launcher draws only the rows near the screen.
#[test]
fn a_controller_and_the_tab_key_reach_each_of_many_mods() {
    let mods = numbered(60);
    let names: Vec<String> = (1..=60).map(|n| format!("Mod {n}")).collect();
    at_once(&["pad", "tab"], |way| {
        let mut window = Window::my_mods(&format!("reach-many-{way}"), mods.clone());
        window.ready().couch = *way == "pad";
        window.ready().open_tab(Tab::Create);
        window.settle();
        let reached = match *way {
            "pad" => by_d_pad(&mut window),
            _ => by_tab(&mut window),
        };
        let rows = reached.iter().map(|(name, _)| name);
        let rows: Vec<&String> = rows.filter(|name| names.contains(name)).collect();
        assert_eq!(rows, names.iter().collect::<Vec<_>>(), "{way}");
        for button in ["Playtest", "More"] {
            let of = reached.iter().filter(|(name, _)| name == button);
            assert_eq!(of.count(), names.len(), "{way}: {button}");
        }
    });
}

#[test]
fn the_tab_key_reaches_every_control_and_reads_each_line_from_the_left() {
    let mut window = Window::my_mods("reach-tab", every_kind());
    let mut reached = by_tab(&mut window);
    let all = window.placed(|_| true);
    let place = |control: &Named| {
        let found = all.iter().find(|(other, _)| other == control);
        found.unwrap_or_else(|| panic!("{control:?} is new")).1
    };
    for pair in reached.windows(2) {
        let (one, next) = (place(&pair[0]), place(&pair[1]));
        let one_line = (one.center().y - next.center().y).abs() < 1.0;
        // The row of a mod has its buttons in it.
        let after = one.right() <= next.left() || one.contains_rect(next);
        assert!(!one_line || after, "{pair:?}");
    }
    // The page has a row and up to two buttons for each mod.
    for wanted in ["Red Saber", "broken-one", "Sharing", "Copy", "Other tools"] {
        let there = reached.iter().any(|(name, _)| name == wanted);
        assert!(there, "{wanted}: {reached:#?}");
    }
    assert!(
        reached.iter().all(|(name, _)| !name.is_empty()),
        "{reached:#?}"
    );
    let tried = reached.iter().filter(|(name, _)| name == "Playtest");
    let of: Vec<&str> = tried.map(|(_, about)| about.as_str()).collect();
    assert_eq!(of, ["Red Saber", "Old Cantina"]);
    let mut all: Vec<Named> = all.into_iter().map(|(control, _)| control).collect();
    for list in [&mut reached, &mut all] {
        list.sort();
    }
    assert_eq!(reached, all);
}

#[test]
fn a_page_that_still_loads_does_not_get_the_focus_of_exit() {
    for (tab, words) in [(Tab::Mods, "Game setup"), (Tab::Create, "Red Saber")] {
        // The next service starts only after this one ended.
        let mut window = Window::create_with("landing-exit", "slow_end", every_kind());
        window.ready().couch = true;
        window.wait_for_my_mods();
        window.ready().open_tab(Tab::Settings);
        window.settle();
        focus_on(&mut window, "Exit");
        assert_eq!(window.focused().0, "Exit");
        window.ready().stop_service();
        window.ready().open_tab(tab);
        window.settle();
        assert!(window.shows("Starting mod service"), "{words}");
        // A press of A does nothing now. Before, it closed the launcher.
        assert_eq!(window.focus(), None, "{words}");
        window.wait_for(words);
        assert_ne!(window.focused().0, "Exit", "{words}");
    }
}

#[test]
fn create_opens_with_the_focus_on_the_first_mod() {
    let mut window = Window::create_with("landing", "slow_mods", every_kind());
    window.ready().couch = true;
    window.wait_for("Loading your mods");
    let (early, _) = window.focused();
    assert_ne!(early, "Exit");
    let mut ring = window.ready().nav.prev.iter();
    assert!(ring.any(|entry| entry.role == nav::Role::Exit));
    for again in [false, true] {
        if again {
            window.ready().open_tab(Tab::Mods);
            window.settle();
            window.ready().open_tab(Tab::Create);
        }
        window.wait_for_my_mods();
        assert_eq!(window.focused().0, "Red Saber", "again: {again}");
    }
}

#[test]
fn the_shoulder_buttons_go_through_create_in_couch_mode() {
    let mut window = Window::my_mods("shoulders", some_kinds());
    window.ready().couch = true;
    window.ready().open_tab(Tab::Mods);
    let presses = [
        (PadAction::NextTab, Tab::Create, "Guides"),
        (PadAction::NextTab, Tab::Settings, "General"),
        (PadAction::PrevTab, Tab::Create, "Guides"),
        (PadAction::PrevTab, Tab::Mods, "Game setup"),
    ];
    for (press, tab, words) in presses {
        window.pad(press);
        assert!(window.ready().tab == tab, "{:#?}", window.words());
        window.wait_for(words);
    }
}

#[test]
fn the_hint_bar_fits_the_control_with_the_focus() {
    let mut window = Window::my_mods("pad-hints", some_kinds());
    window.ready().couch = true;
    window.settle();
    for (control, press, menu) in [
        ("Red Saber", "Menu", false),
        ("Playtest", "Select", true),
        ("All", "Select", false),
    ] {
        focus_on(&mut window, control);
        let hints = hints(&window);
        assert_eq!(hints[0], press, "{control}: {hints:?}");
        let more = hints[1..].iter().any(|words| words == "Menu");
        assert_eq!(more, menu, "{control}: {hints:?}");
        assert!(
            hints.iter().any(|words| words == "Play"),
            "{control}: {hints:?}"
        );
    }
}

/// Bigger Blasters in the list of My mods, with the folder that it has in the
/// mode `mine`.
fn blasters() -> Value {
    let used_by = ["restored"];
    let mut own = mine("bigger-blasters", "Bigger Blasters", K1, &used_by);
    own["folder"] = json!("/kjk/studio/projects/bigger-blasters");
    own
}

/// Mods with the inspector of Bigger Blasters. It is one of the player's own
/// mods in the modes `mine` and `m4`.
fn inspected(name: &str, mode: &str) -> Window {
    let mut window = Window::open(name, mode, |_| {});
    window.list_mods(vec![blasters()]);
    window.shows_own_mods();
    window.click("Bigger Blasters");
    window.wait_for("Needs");
    window
}

#[test]
fn only_a_mod_that_create_lists_has_the_link_to_it() {
    for (mode, own, link) in [
        ("ok", false, false),
        ("mine", true, true),
        ("m4", true, false),
    ] {
        let mut window = inspected(&format!("link-{mode}"), mode);
        assert_eq!(
            window.words().iter().any(|words| words == "My mods"),
            own,
            "{mode}"
        );
        assert_eq!(window.shows("Show in Create"), link, "{mode}");
        window.click("Robes");
        assert!(!window.shows("Show in Create"), "{mode}");
    }
}

#[test]
fn show_in_create_puts_the_focus_on_the_row_of_the_mod() {
    // The row is below the end of the window.
    let mut mods = numbered(24);
    let old = mods.clone();
    mods.push(blasters());
    for (name, couch, seen, filter) in [
        ("first", false, None, "All"),
        ("first-pad", true, None, "All"),
        ("filter", true, Some(&mods), "KOTOR II"),
        ("new-mod", false, Some(&old), "All"),
    ] {
        let mut window = inspected(&format!("row-{name}"), "mine");
        window.ready().couch = couch;
        if let Some(seen) = seen {
            window.list_mods(seen.clone());
            window.ready().open_tab(Tab::Create);
            window.wait_for_my_mods();
            window.click(filter);
            window.ready().open_tab(Tab::Mods);
            window.settle();
        }
        window.list_mods(mods.clone());
        window.shows_own_mods();
        window.click("Show in Create");
        window.wait_until("the row", |window| {
            let focus = window.focus();
            focus.is_some_and(|(name, about)| name == "Bigger Blasters" && !about.is_empty())
        });
        run_for(&mut window.harness, QUIET);
        let row = window.rect_of("Bigger Blasters");
        assert!(row.top() > theme::TOP_BAR, "{name}: {row}");
        assert!(
            row.bottom() < theme::WINDOW[1] - 2.0 * theme::FOOTER_ROW,
            "{name}: {row}"
        );
        assert_eq!(window.focused().0, "Bigger Blasters", "{name}");
    }
}

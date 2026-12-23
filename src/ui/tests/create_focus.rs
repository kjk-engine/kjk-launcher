//! Create with the keyboard and with a controller, and the way from a mod in
//! Mods to its card.

use super::controller::{focus_on, DOWN};
use super::create::{every_kind, mine};
use super::leaving::hints;
use super::*;
use crate::pad::NavDir;
use serde_json::{json, Value};

pub(super) const LEFT: PadAction = PadAction::Move(NavDir::Left);
pub(super) const RIGHT: PadAction = PadAction::Move(NavDir::Right);

/// A control: its name, and the other words that a screen reader says.
pub(super) type Named = (String, String);

impl Window {
    /// The controls of the page that work and that `wanted` picks. The words
    /// in a control and the tabs of the top bar are not among them.
    fn named(
        &self,
        wanted: impl Fn(&egui_kittest::kittest::AccessKitNode<'_>) -> bool,
    ) -> Vec<Named> {
        (self.harness)
            .query_all(egui_kittest::kittest::by().recursive(true))
            .filter(|node| {
                let inner = node.accesskit_node();
                let clicks = inner.data().supports_action(egui::accesskit::Action::Click);
                let works = clicks && inner.role() != egui::Role::Label && !inner.is_disabled();
                works && node.rect().top() > theme::TOP_BAR
            })
            .map(|node| node.accesskit_node())
            .filter(|node| wanted(node))
            .map(|node| {
                let about = node.description().unwrap_or_default();
                (node.label().unwrap_or_default(), about)
            })
            .collect()
    }

    /// The control that has the focus.
    pub(super) fn focused(&self) -> Named {
        let mut found = self.named(|node| node.is_focused());
        assert_eq!(found.len(), 1, "{found:?} in {:#?}", self.words());
        found.remove(0)
    }

    /// Presses the D-pad until the focus stays where it is, and returns every
    /// control on the way.
    fn hold(&mut self, way: PadAction) -> Vec<Named> {
        let mut found = vec![self.focused()];
        loop {
            self.pad(way);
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
fn by_tab(window: &mut Window) -> Vec<Named> {
    let mut reached = Vec::new();
    loop {
        window.key(egui::Key::Tab);
        // The tabs of the top bar have the focus in between.
        for control in window.named(|node| node.is_focused()) {
            if reached.contains(&control) {
                return reached;
            }
            reached.push(control);
        }
    }
}

#[test]
fn the_keyboard_and_a_controller_reach_every_control() {
    for way in ["d-pad", "tab"] {
        let mut window = Window::cards(&format!("reach-{way}"), every_kind());
        let couch = way == "d-pad";
        window.ready().couch = couch;
        window.ready().open_tab(Tab::Create);
        window.settle();
        let mut all = window.named(|_| true);
        let mut reached = if couch {
            by_d_pad(&mut window)
        } else {
            by_tab(&mut window)
        };
        for list in [&mut reached, &mut all] {
            list.sort();
            list.dedup();
        }
        assert_eq!(reached, all, "{way}");
        // The page has a card and up to three buttons for each mod.
        for wanted in ["Red Saber", "broken-one", "Packing", "Copy", "Other tools"] {
            let there = all.iter().any(|(name, _)| name == wanted);
            assert!(there, "{way}: {wanted}: {all:#?}");
        }
        assert!(all.iter().all(|(name, _)| !name.is_empty()), "{all:#?}");
        let tried = all.iter().filter(|(name, _)| name == "Try");
        let of: Vec<&str> = tried.map(|(_, about)| about.as_str()).collect();
        assert_eq!(of, ["Old Cantina", "Red Saber"], "{way}");
    }
}

#[test]
fn create_opens_with_the_focus_on_the_first_card() {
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
        window.wait_for_cards();
        assert_eq!(window.focused().0, "Red Saber", "again: {again}");
    }
}

#[test]
fn the_shoulder_buttons_go_through_create_in_couch_mode() {
    let mut window = Window::cards("shoulders", every_kind());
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
    let mut window = Window::cards("pad-hints", every_kind());
    window.ready().couch = true;
    window.settle();
    for (control, press, menu) in [
        ("Red Saber", "Menu", false),
        ("Try", "Select", true),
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

/// Mods with the inspector of Bigger Blasters, which is one of the player's
/// own mods in the modes `mine` and `m4`.
fn blasters(name: &str, mode: &str) -> Window {
    let mut window = Window::mods(name, mode, K1);
    window.click("Bigger Blasters");
    window.wait_for("Needs");
    window
}

#[test]
fn only_a_mod_with_a_card_has_the_link_to_create() {
    for (mode, own, link) in [
        ("ok", false, false),
        ("mine", true, true),
        ("m4", true, false),
    ] {
        let mut window = blasters(&format!("link-{mode}"), mode);
        assert_eq!(
            window.shows("This is one of your mods in My mods."),
            own,
            "{mode}"
        );
        assert_eq!(window.shows("Show in Create"), link, "{mode}");
        window.click("Robes");
        assert!(!window.shows("Show in Create"), "{mode}");
    }
}

#[test]
fn show_in_create_puts_the_focus_on_the_card_of_the_mod() {
    // The card is below the end of the window.
    let mut mods: Vec<Value> = (1..9)
        .map(|n| mine(&format!("mod-{n}"), &format!("Mod {n}"), "You", K1, &[]))
        .collect();
    let old = mods.clone();
    let mut own = mine(
        "bigger-blasters",
        "Bigger Blasters",
        "You",
        K1,
        &["restored"],
    );
    own["folder"] = json!("/kjk/studio/projects/bigger-blasters");
    mods.push(own);
    for (name, couch, seen, filter) in [
        ("first", false, None, "All"),
        ("first-pad", true, None, "All"),
        ("filter", true, Some(&mods), "KOTOR II"),
        ("new-mod", false, Some(&old), "All"),
    ] {
        let mut window = blasters(&format!("card-{name}"), "mine");
        window.ready().couch = couch;
        if let Some(seen) = seen {
            window.list_mods(seen.clone());
            window.ready().open_tab(Tab::Create);
            window.wait_for_cards();
            window.click(filter);
            window.ready().open_tab(Tab::Mods);
            window.settle();
        }
        window.list_mods(mods.clone());
        window.click("Show in Create");
        window.wait_until("the card", |window| {
            let focus = window.named(|node| node.is_focused());
            focus
                .iter()
                .any(|(name, about)| name == "Bigger Blasters" && !about.is_empty())
        });
        run_for(&mut window.harness, QUIET);
        let card = window.rect_of("Bigger Blasters");
        assert!(card.top() > theme::TOP_BAR, "{name}: {card}");
        assert!(
            card.bottom() < theme::WINDOW[1] - 2.0 * theme::FOOTER_ROW,
            "{name}: {card}"
        );
        assert_eq!(window.focused().0, "Bigger Blasters", "{name}");
    }
}

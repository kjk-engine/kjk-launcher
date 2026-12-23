//! The Create tab: the states of the mod service, the cards of the player's
//! own mods, and what their buttons and menus do.

use super::*;

impl Window {
    /// The Create tab with the stand-in service in `mode`.
    fn create(name: &str, mode: &str) -> Window {
        let mut window = Window::open(name, mode, |_| {});
        window.ready().open_tab(Tab::Create);
        window.settle();
        window
    }

    /// Where the control or the words `words` start and end on the screen.
    fn rect_of(&self, words: &str) -> egui::Rect {
        let found = (self.harness)
            .query_all(egui_kittest::kittest::by().recursive(true))
            .find(|node| node.accesskit_node().label().as_deref() == Some(words));
        let node = found.unwrap_or_else(|| panic!("no {words}: {:#?}", self.words()));
        node.rect()
    }
}

#[test]
fn the_top_bar_has_four_tabs_in_order_that_fit_the_smallest_window() {
    let mut window = Window::create("tabs", "ok");
    window.harness.set_size(theme::WINDOW_MIN.into());
    // The badges of a controller take the most room beside the tabs.
    window.ready().input_mode = InputMode::Pad(PadKind::Xbox);
    window.settle();
    let tabs = ["Play", "Mods", "Create", "Settings"].map(|name| window.rect_of(name));
    for pair in tabs.windows(2) {
        assert!(pair[0].right() < pair[1].left(), "{tabs:?}");
    }
    // The three window buttons of Windows start here. The badge of the right
    // shoulder button and its gaps come before them.
    let buttons = theme::WINDOW_MIN[0] - 3.0 * theme::WINDOW_BUTTON.x;
    let badge = theme::SPACE_4 + theme::BUMPER_WIDTH + theme::SPACE_4;
    assert!(tabs[3].right() + badge < buttons, "{tabs:?}");
}

#[test]
fn create_shows_the_states_of_the_service_in_the_words_of_mods() {
    let cases = [
        ("old", "The mod manager needs a newer kjk", "Show versions"),
        ("newer", "The launcher needs an update", "Show versions"),
        ("crash", "The mod service stopped.", "Restart mod service"),
        ("refuse", "The mod service refused the launcher", ""),
        ("ok", "My mods", ""),
    ];
    at_once(&cases, |(mode, words, button)| {
        let mut window = Window::create(&format!("create-{mode}"), mode);
        window.wait_for(words);
        assert!(window.shows(button), "{mode}: {:#?}", window.words());
    });
}

#[test]
fn without_kjk_create_offers_to_install_it() {
    let mut window = Window::create("create-none", "ok");
    window.add_release("v0.99.0");
    window.ready().config.current = None;
    window.settle();
    assert!(window.shows("kjk is not installed yet"));
    assert!(window.shows("Install kjk"), "{:#?}", window.words());
}

#[test]
fn a_kjk_that_cannot_list_my_mods_has_mods_but_not_create() {
    let mut window = Window::create("create-m4", "m4");
    window.wait_for("Create needs a newer kjk");
    assert!(window.shows("Create needs kjk 0.26.0 or newer. You selected"));
    assert!(!window.shows("My mods"));
    window.add_release("v0.99.0");
    assert!(
        window.shows("Switch to kjk 0.99.0"),
        "{:#?}",
        window.words()
    );
    window.click("Show versions");
    assert!(window.ready().tab == Tab::Settings);
    window.ready().open_tab(Tab::Mods);
    window.wait_for("Game setup");
    assert!(!window.log().contains("my_mods"), "{}", window.log());
}

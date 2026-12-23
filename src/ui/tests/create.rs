//! The Create tab: the states of the mod service, the rows of the player's
//! own mods, and what their buttons and menus do.

use super::controller::{focus_on, Opens};
use super::turned_text::painted;
use super::*;
use crate::launch::tests::OPENED;
use crate::service::Query;
use crate::ui::create::MY_MODS;
use serde_json::{json, Value};

/// How the launcher asks for the player's own mods.
const ASK: &str = r#""op":"my_mods""#;

/// A mod as kjk lists it: its ID, its name, who made it, its game and the
/// profiles that have it.
pub(super) fn mine(id: &str, name: &str, maker: &str, game: &str, used_by: &[&str]) -> Value {
    json!({
        "id": id,
        "game": game,
        "version": "0.1.0",
        "studio": false,
        "used_by": used_by,
        "untrusted_metadata": {
            "untrusted": true,
            "name": name,
            "authors": [maker],
            "description": "",
        },
    })
}

/// A folder that kjk cannot read.
pub(super) fn broken() -> Value {
    let error = "mod.toml: invalid mod.toml syntax: TOML parse error at line 1, column 8   | 1 | id = \"x   |        ^ invalid basic string, expected `\"` ";
    json!({
        "id": "broken-one",
        "game": null,
        "version": null,
        "studio": false,
        "used_by": [],
        "untrusted_metadata": { "untrusted": true, "error": error },
    })
}

const REASON: &str = "Line 1 of mod.toml has a mistake (invalid basic string, expected `\"`).";

/// The first three mods of `every_kind`.
pub(super) fn some_kinds() -> Vec<Value> {
    every_kind().into_iter().take(3).collect()
}

/// One mod for each place that a mod can have, and a broken folder.
pub(super) fn every_kind() -> Vec<Value> {
    vec![
        mine("saber-one", "Red Saber", "Claude", K1, &["restored"]),
        mine(
            "area-one",
            "Old Cantina",
            "claude-code",
            K1,
            &["default-k1"],
        ),
        mine("rules-one", "Faster Force", "You", TSL, &[]),
        mine("duel-one", "Duel Hall", "Codex", "ja", &[]),
        broken(),
    ]
}

impl Window {
    /// The Create tab with the stand-in service in `mode`.
    fn create(name: &str, mode: &str) -> Window {
        Window::create_with(name, mode, Vec::new())
    }

    /// As `create`, for a player with `mods` in My mods.
    pub(super) fn create_with(name: &str, mode: &str, mods: Vec<Value>) -> Window {
        let mut window = Window::open(name, mode, |_| {});
        window.list_mods(mods);
        window.ready().open_tab(Tab::Create);
        window.settle();
        window
    }

    /// As `create_with`, once the rows are there.
    pub(super) fn my_mods(name: &str, mods: Vec<Value>) -> Window {
        let mut window = Window::create_with(name, "ok", mods);
        window.wait_for_my_mods();
        window
    }

    /// Waits for the first answer about the mods and for the names of the
    /// profiles, which are on the rows.
    pub(super) fn wait_for_my_mods(&mut self) {
        self.wait_until("the rows", |window| {
            let ready = window.ready();
            ready.create.mods().is_some() && !ready.service.view().profiles.is_empty()
        });
        self.settle();
    }

    /// Waits until Mods knows the last list of the player's own mods.
    pub(super) fn shows_own_mods(&mut self) {
        self.wait_for("Game setup");
        self.ready().create.due = true;
        self.wait_until("the list of My mods", |window| {
            let ready = window.ready();
            let has = ready.service.has(MY_MODS);
            !has || !ready.create.due && !ready.service.asking(Query::MyMods)
        });
        self.settle();
    }

    /// Lets the service answer with `mods` from now on. A mod that names no
    /// folder gets one on the disk.
    pub(super) fn list_mods(&self, mut mods: Vec<Value>) {
        for one in &mut mods {
            if one["folder"].is_null() {
                let folder = self.folder(one["id"].as_str().unwrap());
                fs::create_dir_all(&folder).unwrap();
                one["folder"] = json!(folder);
            }
        }
        // The service can read the file at any time, so it changes at once.
        let half = self.dir.join("my_mods.half");
        fs::write(&half, json!(mods).to_string()).unwrap();
        fs::rename(half, self.dir.join("my_mods.json")).unwrap();
    }

    /// The folder of the mod `id` in My mods.
    pub(super) fn folder(&self, id: &str) -> PathBuf {
        self.dir.join("kjk/studio/projects").join(id)
    }

    /// How often the launcher asked for the mods.
    fn asks(&self) -> usize {
        self.log().matches(ASK).count()
    }

    /// The label and the place of each control, from the top left.
    fn controls(&self) -> Vec<(String, egui::Rect)> {
        let mut found: Vec<_> = (self.harness)
            .query_all(egui_kittest::kittest::by().recursive(true))
            .filter_map(|node| {
                let inner = node.accesskit_node();
                let clicks = inner.data().supports_action(egui::accesskit::Action::Click);
                Some((inner.label().filter(|_| clicks)?, node.rect()))
            })
            .collect();
        let place = |rect: &egui::Rect| (rect.top(), rect.left());
        found.sort_by(|a, b| place(&a.1).partial_cmp(&place(&b.1)).unwrap());
        found
    }

    /// The names of the rows, from the top.
    fn names(&mut self) -> Vec<String> {
        let mods = self.ready().create.mods().unwrap_or_default();
        (self.controls().into_iter())
            .map(|(words, _)| words)
            .filter(|words| mods.iter().any(|one| one.name() == words))
            .collect()
    }

    /// The items of the open menu that work, and their places. The menu has
    /// the focus ring for itself.
    fn menu(&mut self) -> Vec<(String, egui::Rect)> {
        assert!(self.ready().create.menu.is_some(), "{:#?}", self.words());
        let ring: Vec<egui::Rect> = (self.ready().nav.prev.iter())
            .map(|entry| entry.rect)
            .collect();
        (self.controls().into_iter())
            .filter(|(_, rect)| ring.contains(rect))
            .collect()
    }

    /// The items of the open menu that work.
    pub(super) fn menu_items(&mut self) -> Vec<String> {
        self.menu().into_iter().map(|(words, _)| words).collect()
    }

    /// Whether `item` works in the menu of the row `name`.
    pub(super) fn offers(&mut self, name: &str, item: &str) -> bool {
        self.right_click(name);
        let there = self.menu_items().iter().any(|words| words == item);
        self.key(egui::Key::Escape);
        there
    }

    /// Picks `item` in the menu of the row `name`.
    pub(super) fn pick(&mut self, name: &str, item: &str) {
        self.right_click(name);
        let menu = self.menu();
        let found = menu.iter().find(|(words, _)| words == item);
        let (_, rect) = found.unwrap_or_else(|| panic!("no {item} for {name}: {menu:?}"));
        click(
            &mut self.harness,
            rect.center(),
            egui::PointerButton::Primary,
        );
        self.settle();
    }

    /// What a screen reader says about the row `name` after its name.
    pub(super) fn about(&self, name: &str) -> String {
        let nodes = (self.harness).query_all(egui_kittest::kittest::by().recursive(true));
        nodes
            .map(|node| node.accesskit_node())
            .filter(|node| node.label().as_deref() == Some(name))
            .find_map(|node| node.description())
            .unwrap_or_else(|| panic!("no row {name}: {:#?}", self.words()))
    }

    /// Whether the button `words` on the row `name` works.
    pub(super) fn works(&self, name: &str, words: &str) -> bool {
        let nodes = (self.harness).query_all(egui_kittest::kittest::by().recursive(true));
        nodes
            .map(|node| node.accesskit_node())
            .filter(|node| node.label().as_deref() == Some(words))
            .find(|node| node.description().as_deref() == Some(name))
            .map(|node| !node.is_disabled())
            .unwrap_or_else(|| panic!("no {words} on {name}: {:#?}", self.words()))
    }

    /// Where the control or the words `words` start and end on the screen.
    pub(super) fn rect_of(&self, words: &str) -> egui::Rect {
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

/// The player can keep their own mods in another folder than the one in kjk's
/// folder. In the mode `ok` the mod is not in that one.
#[test]
fn mods_knows_the_own_mods_of_the_player_from_the_list_of_my_mods() {
    let name = "Bigger Blasters";
    for (mode, listed, own) in [
        ("ok", true, true),
        ("ok", false, false),
        ("mine", false, false),
        // This kjk has no list of My mods.
        ("m4", false, true),
    ] {
        let mut window = Window::mods(&format!("own-{mode}-{listed}"), mode, K1);
        let mut one = mine("bigger-blasters", name, "You", K1, &["restored"]);
        one["folder"] = json!(window.dir.join("bigger-blasters"));
        window.list_mods(if listed { vec![one] } else { Vec::new() });
        window.shows_own_mods();
        window.click(name);
        assert_eq!(window.shows("My mod"), own, "{mode}, {listed}");
        let says = window.shows("This is one of your mods in My mods.");
        assert_eq!(says, own, "{mode}, {listed}");
        window.ready().set_inspector(false);
        window.ready().mods.filter.only = Some(crate::mod_list::Only::Mine);
        window.settle();
        assert_eq!(window.shows(name), own, "{mode}, {listed}");
    }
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

#[test]
fn a_row_says_who_made_the_mod_and_which_profiles_have_it() {
    let mut mods = every_kind();
    mods[0]["used_by"] = json!(["restored", "default-k1"]);
    let window = Window::my_mods("row-words", mods);
    let cannot = format!("kjk cannot read this mod. {REASON}");
    for (name, about) in [
        (
            "Red Saber",
            "KOTOR · By Claude · In Restored and fixed and Default",
        ),
        ("Old Cantina", "KOTOR · By Claude Code · In Default"),
        ("Faster Force", "KOTOR II · By you · In no profile"),
        ("Duel Hall", "Jedi Academy · By Codex · In no profile"),
        ("broken-one", &cannot),
    ] {
        assert_eq!(window.about(name), about);
    }
}

#[test]
fn the_pointer_shows_every_profile_and_why_kjk_cannot_read_a_mod() {
    let mut mods = every_kind();
    mods[0]["used_by"] = json!(["restored", "default-k1"]);
    let mut window = Window::my_mods("row-hover", mods);
    for (name, more) in [
        ("Red Saber", "By Claude · In Restored and fixed and Default"),
        ("broken-one", REASON),
    ] {
        let there = |window: &Window| window.words().iter().any(|words| words == more);
        assert!(!there(&window), "{name}");
        window.harness.hover_at(window.rect_of(name).center());
        window.wait_until(name, |window| there(window));
    }
}

#[test]
fn the_filter_shows_the_mods_of_one_game() {
    let mut window = Window::my_mods("filter", every_kind());
    let all = [
        "Red Saber",
        "Old Cantina",
        "Faster Force",
        "Duel Hall",
        "broken-one",
    ];
    for (filter, names) in [
        ("KOTOR", &all[..2]),
        ("KOTOR II", &all[2..3]),
        ("All", &all[..]),
    ] {
        window.click(filter);
        assert_eq!(window.names(), names, "{filter}");
    }
}

#[test]
fn an_empty_page_says_how_to_get_a_mod() {
    let mut window = Window::my_mods("empty", Vec::new());
    for words in [
        "You have no mods here yet.",
        "Ask your AI to make one, such as a new lightsaber.",
    ] {
        assert!(window.shows(words), "{words}: {:#?}", window.words());
    }
    // A filter without mods does not say that the player has no mods.
    window.list_mods(vec![mine("saber-one", "Red Saber", "You", K1, &[])]);
    window.wait_for("Red Saber");
    window.click("KOTOR II");
    assert!(window.shows("You have no mods for KOTOR II here yet."));
    assert!(!window.shows("You have no mods here yet."));
}

#[test]
fn a_service_that_cannot_list_the_mods_says_why() {
    let mut window = Window::create("no-list", "no_mods");
    window.wait_for("kjk could not read or write one of its files.");
}

#[test]
fn the_menu_of_a_row_fits_the_place_of_the_mod() {
    // The items of a menu follow the reason why kjk cannot read a mod.
    for (name, items) in [
        (
            "Red Saber",
            &["Try", "Open folder", "Pack", "Show in Mods"][..],
        ),
        (
            "Old Cantina",
            &["Try", "Open folder", "Pack", "Add to Restored and fixed"],
        ),
        // kjk cannot find KOTOR II here.
        ("Faster Force", &["Open folder", "Pack", "Add to Default"]),
        ("Duel Hall", &["Open folder", "Pack"]),
        ("broken-one", &["Open folder"]),
    ] {
        let mut window = Window::my_mods(&format!("menu-{name}"), every_kind());
        window.right_click(name);
        assert_eq!(window.menu_items(), items, "{name}");
        let reason = window.words().iter().any(|words| words == REASON);
        assert_eq!(reason, name == "broken-one", "{name}");
        window.key(egui::Key::Escape);
        assert!(window.ready().create.menu.is_none(), "{name}");
    }
}

#[test]
fn enter_a_and_x_open_the_menu_of_the_row_with_the_focus() {
    let opens: [(&str, Opens); 3] = [
        ("enter", |window| window.key(egui::Key::Enter)),
        ("a", |window| window.pad(PadAction::Confirm)),
        ("x", |window| window.pad(PadAction::Keyboard)),
    ];
    for (name, open) in opens {
        let mut window = Window::my_mods(&format!("menu-{name}"), every_kind());
        focus_on(&mut window, "Red Saber");
        let row = window.harness.ctx.memory(|m| m.focused());
        assert!(row.is_some(), "{name}");
        open(&mut window);
        let items = window.menu_items();
        let all = ["Try", "Open folder", "Pack", "Show in Mods"];
        assert_eq!(items, all, "{name}");
        window.key(egui::Key::Escape);
        let focus = window.harness.ctx.memory(|m| m.focused());
        assert_eq!(focus, row, "{name}: the row has the focus again");
    }
}

#[test]
fn a_click_on_a_row_opens_no_menu() {
    let mut window = Window::my_mods("row-click", every_kind());
    window.click("Red Saber");
    assert!(window.ready().create.menu.is_none());
}

#[test]
fn the_last_button_of_a_row_opens_and_closes_its_menu() {
    let mut window = Window::my_mods("row-more", every_kind());
    let saber = ["Try", "Open folder", "Pack", "Show in Mods"];
    for (button, items) in [
        ("More @4", &["Open folder", "Pack"][..]),
        // The button of another row closes the first menu and opens its own.
        ("More", &saber),
    ] {
        window.click(button);
        assert_eq!(window.menu_items(), items, "{button}");
    }
    window.click("More");
    assert!(window.ready().create.menu.is_none());

    // The focus comes back to the button.
    let more = ("More".to_string(), "Red Saber".to_string());
    for press in [PadAction::Confirm, PadAction::Keyboard] {
        focus_on(&mut window, "More");
        window.pad(press);
        assert_eq!(window.menu_items(), saber, "{press:?}");
        window.key(egui::Key::Escape);
        assert_eq!(window.focused(), more, "{press:?}");
    }
}

#[test]
fn show_in_mods_selects_the_mod_behind_a_filter_and_a_fold() {
    // The profile names the folder of a mod in My mods with `..` in it.
    let mut one = mine("patch-one", "My Patch", "You", K1, &["restored"]);
    one["folder"] = json!("/kjk/mods/other/../library/k1cp/1.10.0");
    for game in [K1, TSL] {
        let mut window = Window::mods(&format!("show-in-{game}"), "ok", game);
        window.list_mods(vec![one.clone()]);
        let ready = window.ready();
        ready.mods.filter.only = Some(crate::mod_list::Only::Off);
        (ready.config.mods_folded).insert("restored".into(), ["Fixes".to_string()].into());
        ready.open_tab(Tab::Create);
        window.wait_for("My Patch");
        window.pick("My Patch", "Show in Mods");
        window.wait_until("the row", |window| {
            window.shows("Game setup") && !window.ready().mods.selection.is_empty()
        });
        window.settle();
        assert_eq!(window.selected(), ["K1 Community Patch"], "{game}");
        // Only a row of the list has the check box of a mod.
        assert!(window.checked("K1 Community Patch").is_some(), "{game}");
    }
}

#[test]
fn a_link_in_the_name_of_a_folder_hides_no_mod() {
    let one = mine("one", "Bigger Blasters", "You", K1, &["restored"]);
    let mut window = Window::create_with("linked", "ok", vec![one]);
    // The list names the folder by a link to the mod in My mods.
    let link = window.dir.join("bigger-blasters");
    symlink(window.folder("one"), &link).unwrap();
    window.wait_for_my_mods();
    window.pick("Bigger Blasters", "Show in Mods");
    window.wait_until("the row", |window| {
        window.ready().mods.seen.is_some() && !window.ready().mods.selection.is_empty()
    });
    assert_eq!(window.selected(), ["Bigger Blasters"]);
    // When the launcher shows Create already, it does not ask for the mods, and
    // only the search through the links takes time.
    let second = window.dir.join("second");
    symlink(window.folder("one"), &second).unwrap();
    for link in [link, second] {
        if let Some(focus) = window.harness.ctx.memory(|m| m.focused()) {
            (window.harness.ctx).memory_mut(|m| m.surrender_focus(focus));
        }
        window.settle();
        window.ready().show_in_create(link);
        window.ready().create.due = false;
        window.wait_until("the row", |window| {
            let focus = window.focus();
            focus.is_some_and(|(name, about)| name == "Bigger Blasters" && !about.is_empty())
        });
        window.wait_until("the last answer", |window| {
            let ready = window.ready();
            !ready.create.due && !ready.service.asking(Query::MyMods)
        });
    }
}

#[test]
fn show_in_mods_shows_the_whole_row_and_nothing_covers_it() {
    let mut one = mine("patch-one", "My Patch", "You", K1, &["restored"]);
    one["folder"] = json!("/kjk/mods/other/../library/k1cp/1.10.0");
    let covers: [(&str, Opens); 3] = [
        // Mods opens for the first time.
        ("new", |_| {}),
        ("activity", |window| {
            window.ready().open_tab(Tab::Mods);
            window.wait_for("Game setup");
            window.click("Activity");
            assert!(window.ready().mods.side_over);
        }),
        ("alert", |window| {
            window.ready().open_tab(Tab::Mods);
            window.wait_for("Game setup");
            window.ready().mods.alert_open = true;
            window.settle();
            assert!(window.ready().mods.alert_open);
        }),
    ];
    for (name, cover) in covers {
        let mut window = Window::create(&format!("show-row-{name}"), "ok");
        window.list_mods(vec![one.clone()]);
        // The list has more rows than the window shows.
        window.harness.set_size(egui::vec2(800.0, 400.0));
        cover(&mut window);
        window.ready().open_tab(Tab::Create);
        window.wait_for("My Patch");
        window.pick("My Patch", "Show in Mods");
        window.wait_until("the row", |window| {
            !window.ready().mods.selection.is_empty()
        });
        window.settle();
        let row = window.rect_of("K1 Community Patch");
        let mods = &window.ready().mods;
        assert!(!mods.side_over && !mods.alert_open, "{name}");
        let (offset, height) = mods.scrolled;
        let top = mods.list_top + offset;
        let view = egui::Rangef::new(top, top + height);
        let whole = view.contains(row.top()) && view.contains(row.bottom());
        assert!(whole, "{name}: {row:?} is not in {view:?}");
    }
}

#[test]
fn add_to_adds_the_folder_and_offers_undo() {
    let mut window = Window::my_mods("add-to", every_kind());
    let folder = window.folder("rules-one").display().to_string();
    window.pick("Faster Force", "Add to Default");
    window.wait_for("Added \"Faster Force\" to \"Default\".");
    let log = window.log();
    let line = log.lines().find(|line| line.contains(r#""cmd":"add""#));
    let line = line.unwrap_or_else(|| panic!("{log}"));
    for part in [
        r#""profile":"default-tsl""#,
        &format!(r#""path":"{folder}""#),
        r#""at":"suggested""#,
    ] {
        assert!(line.contains(part), "{part}: {line}");
    }
    window.click("Undo");
    window.sent("undo");
    window.wait_until("no notice", |window| !window.shows("Added \"Faster"));
}

#[test]
fn undo_waits_for_the_history_and_asks_about_a_locked_profile() {
    let mut window = Window::create_with("undo-early", "locked", every_kind());
    window.wait_for("Old Cantina");
    window.pick("Old Cantina", "Add to Restored and fixed");
    window.wait_for("Change it");
    // The history with the change comes later than the answer to the add.
    window.hold_back(Some(ADD));
    window.click("Change it");
    window.sent(ADD);
    window.hold_back(Some(r#""op":"history""#));
    window.wait_for("Added \"Old Cantina\"");
    // The player locks the profile again in the meantime.
    window.ready().mods.unlocked.clear();
    assert!(!window.ready().service.can_undo());
    window.click("Undo");
    window.never_sent(UNDO);
    assert!(window.shows("Added \"Old Cantina\""));
    window.hold_back(None);
    window.wait_for("Change it");
    window.never_sent(UNDO);
    window.click("Change it");
    window.sent(UNDO);
    window.wait_until("no notice", |window| !window.shows("Added \"Old"));
    // Another program changed the mods after the change of the notice.
    window.wait_until("the history", |window| window.ready().service.can_undo());
    let newest = window.ready().service.view().rev;
    window.ready().mods.undo_made = Some(newest - 1);
    window.wait_for(crate::service::CONFLICT);
    assert_eq!(window.log().matches(UNDO).count(), 1);
}

#[test]
fn a_second_mod_waits_until_kjk_added_the_first_one() {
    let mut window = Window::my_mods("add-two", every_kind());
    window.hold_back(Some(ADD));
    window.pick("Old Cantina", "Add to Restored and fixed");
    window.right_click("Faster Force");
    assert_eq!(window.menu_items(), ["Open folder", "Pack"]);
    window.key(egui::Key::Escape);
    // The locked question can bring a second add too.
    let to = ask::Elsewhere {
        game: TSL.into(),
        undo: Some("Faster Force".into()),
    };
    let folder = json!(window.folder("rules-one"));
    window.ready().add_to_active(to, folder);
    window.wait_for(ask::ADDING);
    window.hold_back(None);
    window.wait_for("Added \"Old Cantina\" to \"Restored and fixed\".");
    assert_eq!(window.log().matches(ADD).count(), 1);
    window.pick("Faster Force", "Add to Default");
    window.wait_for("Added \"Faster Force\" to \"Default\".");
}

#[test]
fn add_to_a_locked_profile_asks_first() {
    let mut window = Window::create_with("add-locked", "locked", every_kind());
    window.wait_for("Old Cantina");
    window.pick("Old Cantina", "Add to Restored and fixed");
    window.wait_for("Change it");
    window.never_sent(r#""cmd":"add""#);
    window.click("Change it");
    window.sent(r#""cmd":"add""#);
}

#[test]
fn a_refused_add_says_why() {
    let mut window = Window::create_with("add-refused", "conflict", every_kind());
    window.wait_for("Old Cantina");
    window.pick("Old Cantina", "Add to Restored and fixed");
    window.wait_for("Another program changed the mods first");
    assert!(!window.shows("Undo"), "{:#?}", window.words());
}

/// How often the launcher opened the folder `path`.
pub(super) fn opened(path: &Path) -> usize {
    let opened = OPENED.lock().unwrap();
    opened.iter().filter(|folder| *folder == path).count()
}

#[test]
fn every_open_folder_opens_the_right_folder() {
    let mut window = Window::my_mods("open-folder", vec![broken()]);
    let folder = window.folder("broken-one");
    let home = folder.parent().unwrap().to_path_buf();
    window.click("Open folder");
    assert_eq!((opened(&home), opened(&folder)), (1, 0), "the header");
    window.pick("broken-one", "Open folder");
    window.wait_until("the menu", |_| (opened(&home), opened(&folder)) == (1, 1));
    // The launcher does not make the folder of a deleted mod again.
    fs::remove_dir(&folder).unwrap();
    window.pick("broken-one", "Open folder");
    window.wait_for("The folder of \"broken-one\" is not there any more.");
    assert_eq!(opened(&folder), 1);
}

#[test]
fn the_launcher_asks_for_the_mods_when_they_can_have_changed() {
    // Each mod of KOTOR II is from the library.
    let mut window = Window::mods("asks", "ok", TSL);
    window.never_sent(ASK);
    window.list_mods(every_kind());
    window.ready().open_tab(Tab::Create);
    window.wait_for("Red Saber");
    // Nothing changes, so nothing is asked, and the window rests.
    let asked = window.asks();
    run_for(&mut window.harness, QUIET);
    assert_eq!(window.asks(), asked);
    let output = &window.harness.output().viewport_output;
    let rests = output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(rests > Duration::from_millis(500), "{rests:?}");

    // Each of these asks at once. Without a reason to ask, the launcher asks
    // only some seconds later.
    let changes: [(&str, Opens); 3] = [
        ("the focus comes back", |window| {
            window.harness.input_mut().focused = false;
            window.settle();
            window.harness.input_mut().focused = true;
        }),
        ("a change of the profile", |window| {
            let before = window.ready().service.view().rev;
            window.pick("Faster Force", "Add to Default");
            window.wait_until("the change", |window| {
                window.ready().service.view().rev > before
            });
        }),
        ("the tab opens again", |window| {
            window.ready().open_tab(Tab::Mods);
            window.settle();
            window.ready().open_tab(Tab::Create);
        }),
    ];
    for (what, change) in changes {
        let before = window.ready().create.asked();
        change(&mut window);
        window.settle();
        assert!(window.ready().create.asked() > before, "{what}");
        window.wait_until("the answer", |window| {
            !window.ready().service.asking(Query::MyMods)
        });
    }
}

#[test]
fn the_launcher_asks_every_five_seconds_only_with_the_focus() {
    let six = Duration::from_secs(6);
    let mut window = Window::my_mods("asks-again", every_kind());
    let before = window.asks();
    // An AI changed a file, of which the service says nothing.
    let mut mods = every_kind();
    mods[0]["untrusted_metadata"]["name"] = json!("Blue Saber");
    window.list_mods(mods);
    run_for(&mut window.harness, six);
    let asked = window.asks() - before;
    assert!((1..=2).contains(&asked), "{asked}");
    assert!(window.shows("Blue Saber") && !window.shows("Red Saber"));
    for (what, change) in [("no focus", false), ("another tab", true)] {
        window.harness.input_mut().focused = change;
        if change {
            window.ready().open_tab(Tab::Settings);
        }
        run_for(&mut window.harness, QUIET);
        let before = window.asks();
        run_for(&mut window.harness, six);
        assert_eq!(window.asks(), before, "{what}");
    }
}

#[test]
fn the_launcher_waits_for_an_answer_before_it_asks_again() {
    let mut window = Window::create_with("one-ask", "slow_mods", every_kind());
    window.sent(ASK);
    // The focus goes and comes back while the first answer is on its way.
    for focused in [false, true, false, true] {
        window.harness.input_mut().focused = focused;
        window.settle();
    }
    assert_eq!(window.asks(), 1);
    window.wait_for("Red Saber");
    window.wait_until("the change in between", |window| window.asks() > 1);
    run_for(&mut window.harness, QUIET);
    assert_eq!(window.asks(), 2);
}

#[test]
fn the_rows_line_up_and_long_words_cover_nothing() {
    let mut mods: Vec<Value> = (1..7)
        .map(|n| mine(&format!("mod-{n}"), &format!("Mod {n}"), "You", K1, &[]))
        .collect();
    let long = "An extremely long name \u{1f5e1} کائنات ".repeat(40);
    mods.push(mine("mod-7", &long, &long, "ja", &["restored"]));
    let mut window = Window::create_with("columns", "ok", mods);
    offscreen::draw_every_script(&window.harness.ctx);
    window.wait_for("Mod 6");
    for width in [1600.0, theme::WINDOW[0], theme::WINDOW_MIN[0], 640.0] {
        window.harness.set_size(egui::vec2(width, 1600.0));
        window.settle();
        let mods = window.ready().create.mods().unwrap();
        let rows: Vec<egui::Rect> = mods.iter().map(|one| window.rect_of(one.name())).collect();
        for pair in rows.windows(2) {
            assert_eq!(pair[0].height(), theme::LIST_ROW, "{width}");
            assert_eq!(pair[0].left_bottom(), pair[1].left_top(), "{width}");
            assert_eq!(pair[0].right(), pair[1].right(), "{width}");
        }
        assert!(rows[0].left() >= 0.0 && rows[0].right() <= width, "{width}");
        // The painted words of each row, from the left.
        let painted = painted(&window.harness);
        let tries: Vec<f32> = (rows.iter())
            .map(|row| {
                let mut words: Vec<_> = (painted.iter())
                    .filter(|(_, rect)| row.contains(rect.center()))
                    .collect();
                words.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
                for pair in words.windows(2) {
                    assert!(pair[0].1.right() < pair[1].1.left(), "{width}: {pair:?}");
                }
                let found = words.iter().find(|(words, _)| words == "Try");
                found
                    .unwrap_or_else(|| panic!("{width}: {words:?}"))
                    .1
                    .left()
            })
            .collect();
        assert!(tries.iter().all(|left| *left == tries[0]), "{tries:?}");
    }
}

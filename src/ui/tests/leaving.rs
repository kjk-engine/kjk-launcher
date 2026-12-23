//! What a player with only a controller opens on Mods and in Settings, and
//! leaves again with B.

use super::controller::*;
use super::settings::Page;
use super::*;

/// One step of a player with a controller.
enum Step {
    /// Goes to the control with these words and presses A.
    A(&'static str),
    /// Goes to the control with these words and presses X.
    X(&'static str),
    /// Brings up something that needs typing or a longer story.
    Do(Opens),
}
use Step::{Do, A, X};

impl Step {
    /// Does the step, and returns the control on which the player pressed the
    /// button.
    fn play(&self, window: &mut Window) -> Option<egui::Id> {
        let (words, action) = match self {
            A(words) => (words, PadAction::Confirm),
            X(words) => (words, PadAction::Keyboard),
            Do(open) => {
                open(window);
                window.settle();
                return None;
            }
        };
        let (label, _) = words.split_once(" @").unwrap_or((words, ""));
        window.wait_for(label);
        focus_on(window, words);
        let pressed = focus(window);
        window.pad(action);
        pressed
    }
}

/// Makes the window in which a player opens something. It gets the name of
/// the test's folder.
type Start = fn(&str) -> Window;

/// Something that a player opens. `open` lists the things that are open
/// after `steps`, the innermost one first: words that are on screen only
/// while it is open, and what the hint bar says about B.
struct Opening {
    name: &'static str,
    start: Start,
    steps: &'static [Step],
    open: &'static [(&'static str, &'static str)],
}

/// The Mods tab in Couch Mode. The inspector beside the list is closed, so
/// nothing is open.
fn wide(name: &str) -> Window {
    let mut window = with_files(name);
    window.pad(PadAction::Back);
    window
}

/// As `wide`, in a window that has no room beside the list.
fn narrow(name: &str) -> Window {
    let mut window = wide(name);
    window.harness.set_size(egui::vec2(800.0, 600.0));
    window.settle();
    window
}

/// The Mods tab with the list of KOTOR II and its Steam Workshop items.
fn workshop(name: &str) -> Window {
    let mut window = wide(name);
    for step in [
        A("KOTOR II"),
        A("Game setup"),
        A("Steam Workshop items"),
        // The list scrolls until the items are on screen.
        Do(|window| {
            window.harness.set_size(egui::vec2(960.0, 900.0));
        }),
    ] {
        step.play(&mut window);
    }
    window
}

/// The Create tab with a row for each kind of mod.
fn my_mods(name: &str) -> Window {
    let mut window = wide(name);
    window.list_mods(create::every_kind());
    window.ready().open_tab(Tab::Create);
    window.wait_for("Red Saber");
    window
}

/// The Mods tab with a locked profile.
fn locked(name: &str) -> Window {
    let mut window = Window::mods(name, "locked", K1);
    window.ready().couch = true;
    window.pad(PadAction::Back);
    window
}

/// The Mods tab with two mods that set three fields to different values.
fn patch(name: &str) -> Window {
    let fields = patch_sheet::numbered(3);
    let mut window = patch_sheet::two_mods(name, "patch", fields);
    window.ready().couch = true;
    window.pad(PadAction::Back);
    window
}

/// The words of the hint bar, from the left.
pub(super) fn hints(window: &Window) -> Vec<String> {
    let bottom = window.harness.ctx.content_rect().bottom();
    let top = bottom - theme::HINT_ROW - 2.0 * theme::SPACE_2;
    (labels(&window.harness).into_iter())
        .filter(|(_, at, _)| at.y > top)
        .map(|(words, ..)| words)
        .collect()
}

fn hinted(window: &Window, words: &str) -> bool {
    hints(window).iter().any(|hint| hint == words)
}

/// The control that has the focus, when the D-pad can reach it.
fn focus(window: &mut Window) -> Option<egui::Id> {
    let ctx = window.harness.ctx.clone();
    window.ready().nav.focused(&ctx).map(|entry| entry.id)
}

/// The second of the three Steam Workshop items, and its handle.
const ITEM: &str = "Workshop item 1834631667";
const HANDLE: &str = "Menu of Workshop item 1834631667";

const OPENINGS: &[Opening] = &[
    Opening {
        name: "add-menu",
        start: wide,
        steps: &[A("Add")],
        open: &[("Choose folder", "Close")],
    },
    Opening {
        name: "profile-menu",
        start: wide,
        steps: &[A("Restored and fixed")],
        open: &[("New profile…", "Close")],
    },
    Opening {
        name: "filter-menu",
        start: wide,
        steps: &[A("Filter")],
        open: &[("My mods", "Close")],
    },
    Opening {
        name: "row-menu",
        start: wide,
        steps: &[X("Bigger Blasters")],
        open: &[("Move to top", "Close")],
    },
    Opening {
        name: "group-menu",
        start: wide,
        steps: &[X("Fixes")],
        open: &[("Fold all groups", "Close")],
    },
    Opening {
        name: "item-menu",
        start: workshop,
        steps: &[X(ITEM)],
        open: &[("Open Steam page", "Close")],
    },
    Opening {
        name: "handle-menu",
        start: workshop,
        steps: &[A(HANDLE)],
        open: &[("Open Steam page", "Close")],
    },
    Opening {
        name: "alert-card",
        start: wide,
        steps: &[A("1 of 2 · Show")],
        open: &[("Problem", "Hide")],
    },
    Opening {
        name: "more-menu",
        start: wide,
        steps: &[A("1 of 2 · Show"), A("›"), A("More")],
        open: &[("Ignore warning", "Close"), ("Warning", "Hide")],
    },
    Opening {
        name: "library",
        start: wide,
        steps: &[A("Add"), A("Open library")],
        open: &[("3 mods · 55 MB", "Back")],
    },
    Opening {
        name: "library-delete",
        start: wide,
        steps: &[A("Add"), A("Open library"), A("Delete from disk @1")],
        open: &[
            ("Undo cannot bring deleted files back.", "Cancel"),
            ("3 mods · 55 MB", "Back"),
        ],
    },
    Opening {
        name: "history",
        start: wide,
        steps: &[A("Restored and fixed"), A("Profile history")],
        open: &[("← Mod list", "Back")],
    },
    Opening {
        name: "inspector",
        start: wide,
        steps: &[A("Bigger Blasters")],
        open: &[("Overview", "Close")],
    },
    Opening {
        name: "inspector-narrow",
        start: narrow,
        steps: &[X("Bigger Blasters"), A("Show details")],
        open: &[("← Mod list", "Back")],
    },
    Opening {
        name: "activity",
        start: wide,
        steps: &[A("Activity")],
        open: &[("Pause AI", "Close")],
    },
    Opening {
        name: "activity-narrow",
        start: narrow,
        steps: &[A("Activity")],
        open: &[("Pause AI", "Back")],
    },
    Opening {
        name: "activity-over-alert",
        start: wide,
        steps: &[A("Activity"), A("1 of 2 · Show")],
        open: &[("Problem", "Hide"), ("Pause AI", "Close")],
    },
    Opening {
        name: "new-profile",
        start: wide,
        steps: &[A("Restored and fixed"), A("New profile…")],
        open: &[("Make profile", "Cancel")],
    },
    Opening {
        name: "copy-profile",
        start: wide,
        steps: &[A("Restored and fixed"), A("Copy profile…")],
        open: &[("The copy starts with the same mods", "Cancel")],
    },
    Opening {
        name: "rename-profile",
        start: wide,
        steps: &[A("Restored and fixed"), A("Rename profile…")],
        open: &[("Rename", "Cancel")],
    },
    Opening {
        name: "delete-profile",
        start: wide,
        steps: &[A("Restored and fixed"), A("Delete profile")],
        open: &[("Its mods stay in the library", "Cancel")],
    },
    Opening {
        name: "export-profile",
        start: wide,
        steps: &[A("Restored and fixed"), A("Export profile…")],
        open: &[("Export profile", "Cancel")],
    },
    Opening {
        name: "new-group",
        start: wide,
        steps: &[X("Bigger Blasters"), A("Move to new group")],
        open: &[("Make group", "Cancel")],
    },
    Opening {
        name: "rename-group",
        start: wide,
        steps: &[X("Fixes"), A("Rename group")],
        open: &[("Rename group", "Cancel")],
    },
    Opening {
        name: "typed-path",
        start: wide,
        steps: &[A("Add"), A("Choose file")],
        open: &[("Add mod", "Cancel")],
    },
    Opening {
        name: "add-sheet",
        start: wide,
        steps: &[
            A("Add"),
            A("Choose file"),
            Do(|window| {
                type_path(window, "mod.zip");
                window.wait_for("Load order in");
            }),
        ],
        open: &[("Load order in", "Cancel")],
    },
    Opening {
        name: "patch",
        start: patch,
        steps: &[A("1 of 2 · Show"), A("›"), A(patch_sheet::CHOOSE)],
        open: &[("Patch for", "Cancel"), ("Warning", "Hide")],
    },
    Opening {
        name: "locked-profile",
        start: locked,
        steps: &[X("Bigger Blasters"), A("Turn off")],
        open: &[("Change it", "Cancel")],
    },
    Opening {
        name: "create-menu",
        start: my_mods,
        steps: &[X("Red Saber")],
        open: &[("Show in Mods", "Close")],
    },
    Opening {
        name: "undo",
        start: workshop,
        steps: &[Do(|window| window.ready().undo_newest())],
        open: &[("Undo the change", "Cancel")],
    },
    Opening {
        name: "settings-library",
        start: wide,
        steps: &[
            Do(|window| window.ready().open_page(Page::Mods)),
            A("Change"),
        ],
        open: &[("Choose the new library folder", "Cancel")],
    },
    Opening {
        name: "settings-game",
        start: wide,
        steps: &[
            Do(|window| window.ready().open_page(Page::Games)),
            A("Change folder"),
        ],
        open: &[("Use this folder", "Cancel")],
    },
    Opening {
        name: "settings-add-build",
        start: wide,
        steps: &[
            Do(|window| window.ready().open_page(Page::Versions)),
            A("Add a build"),
        ],
        open: &[("It never copies, changes or deletes it.", "Cancel")],
    },
];

#[test]
fn b_closes_the_innermost_open_thing_and_then_goes_to_play() {
    at_once(OPENINGS, open_and_leave);
}

fn open_and_leave(case: &Opening) {
    let name = case.name;
    let mut window = (case.start)(&format!("leave-{name}"));
    let pressed: Vec<_> = (case.steps.iter())
        .filter_map(|step| step.play(&mut window))
        .collect();
    let tab = window.ready().tab;
    for (words, back) in case.open {
        let seen = || format!("{name}: {words}: {:#?}", window.words());
        assert!(window.shows(words), "{}", seen());
        assert!(hinted(&window, back), "{}", seen());
        assert!(focus(&mut window).is_some(), "{name}: {words}");
        window.pad(PadAction::Back);
        assert!(!window.shows(words), "{name}: {words} did not close");
        assert!(window.ready().tab == tab, "{name}: {words} left the tab");
    }
    assert!(hinted(&window, "Play"), "{name}: {:?}", hints(&window));
    // Of the controls that the player pressed, the last one that is still
    // there has the focus.
    let now = focus(&mut window);
    assert!(now.is_some(), "{name}: nothing has the focus");
    let ring = &window.ready().nav.prev;
    let there = |id: &&egui::Id| ring.iter().any(|entry| entry.id == **id);
    if let Some(last) = pressed.iter().rfind(there) {
        assert_eq!(now, Some(*last), "{name}: the focus went elsewhere");
    }
    window.pad(PadAction::Back);
    assert!(window.ready().tab == Tab::Play, "{name}");
}

#[test]
fn a_menu_closes_after_a_picks_one_of_its_items() {
    let cases: [(&str, Start, &[Step]); 6] = [
        ("filter", wide, &[A("Filter"), A("Off")]),
        (
            "profile",
            wide,
            &[A("Restored and fixed"), A("Lock profile")],
        ),
        ("row", wide, &[X("Bigger Blasters"), A("Pin")]),
        ("group", wide, &[X("Fixes"), A("Turn off group")]),
        ("item", workshop, &[X(ITEM), A("Turn off")]),
        ("handle", workshop, &[A(HANDLE), A("Move up")]),
    ];
    at_once(&cases, |(name, start, steps)| {
        let mut window = start(&format!("pick-{name}"));
        let button = steps[0].play(&mut window);
        assert!(hinted(&window, "Close"), "{name}");
        steps[1].play(&mut window);
        assert!(hinted(&window, "Play"), "{name}: {:?}", hints(&window));
        assert_eq!(focus(&mut window), button, "{name}");
    });
}

/// The opening `name`, after all its steps.
fn opened(test: &str, name: &str) -> (&'static Opening, Window) {
    let case = OPENINGS.iter().find(|case| case.name == name).unwrap();
    let mut window = (case.start)(&format!("{test}-{name}"));
    for step in case.steps {
        step.play(&mut window);
    }
    (case, window)
}

#[test]
fn a_view_and_a_dialog_close_with_their_own_button_too() {
    let buttons = [
        ("alert-card", "Hide"),
        ("library", "← Mod list"),
        ("history", "← Mod list"),
        ("inspector-narrow", "← Mod list"),
        ("activity-narrow", "← Mod list"),
        ("activity", "×"),
        ("new-profile", "Cancel"),
        ("library-delete", "Cancel"),
        ("add-sheet", "Cancel"),
        ("patch", "Cancel"),
        ("settings-add-build", "Cancel"),
    ];
    at_once(&buttons, |(name, button)| {
        let (case, mut window) = opened("button", name);
        A(button).play(&mut window);
        let words = case.open[0].0;
        assert!(!window.shows(words), "{name}: {words} did not close");
        assert!(focus(&mut window).is_some(), "{name}");
    });
}

#[test]
fn b_says_no_to_every_question_of_settings() {
    let to = PathBuf::from("/new");
    let from = PathBuf::from("/old");
    let questions = [
        Confirm::Restore(to.clone()),
        Confirm::Uninstall("v0.1.0".into()),
        Confirm::DeleteOlder,
        Confirm::UseOlder("v0.1.0".into()),
        Confirm::ChangeFolder(to.clone()),
        Confirm::MoveKjk(to.clone()),
        Confirm::UseKjk(to.clone()),
        Confirm::MoveMissingLibrary { from, to },
    ];
    let mut window = wide("leave-questions");
    window.ready().open_page(Page::Versions);
    window.settle();
    let before = window.words();
    for question in questions {
        window.ready().confirm = Some(question);
        window.settle();
        let title = window.words();
        assert!(hinted(&window, "Cancel") && title != before, "{title:#?}");
        assert!(reachable(&mut window).contains(&"Cancel".to_string()));
        window.pad(PadAction::Back);
        // The page is as before, without a notice of something done.
        assert_eq!(window.words(), before, "{title:#?}");
    }
    window.pad(PadAction::Back);
    assert!(window.ready().tab == Tab::Play);
}

#[test]
fn b_closes_the_profile_menu_of_play() {
    let mut window = wide("leave-play");
    window.ready().open_tab(Tab::Play);
    A("Restored and fixed").play(&mut window);
    assert!(window.shows("Manage mods") && hinted(&window, "Close"));
    window.pad(PadAction::Back);
    assert!(!window.shows("Manage mods") && !hinted(&window, "Close"));
}

#[test]
fn x_opens_the_keyboard_in_the_dialogs_with_a_text_field() {
    let dialogs = [
        ("new-profile", true),
        ("copy-profile", true),
        ("rename-profile", true),
        ("new-group", true),
        ("rename-group", true),
        ("typed-path", true),
        ("settings-add-build", true),
        ("delete-profile", false),
        ("library-delete", false),
        ("locked-profile", false),
        ("patch", false),
    ];
    at_once(&dialogs, |(name, keyboard)| {
        let (_, window) = opened("keyboard", name);
        assert_eq!(hinted(&window, "Keyboard"), *keyboard, "{name}");
    });
}

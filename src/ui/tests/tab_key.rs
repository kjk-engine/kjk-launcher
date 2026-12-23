//! The Tab key goes from the left to the right in each row, and `Add mod` has
//! the focus when the add sheet opens.

use super::create_focus::{Named, RIGHT};
use super::*;

/// The names of the controls that the Tab key reaches before it starts again.
/// The page must fit in the window, because a control is known by its place.
fn by_tab(window: &mut Window) -> Vec<String> {
    let mut reached: Vec<(Named, egui::Rect)> = Vec::new();
    loop {
        window.key(egui::Key::Tab);
        // The tabs of the top bar have the focus in between.
        let Some(control) = window.placed(|node| node.is_focused()).pop() else {
            continue;
        };
        if reached.contains(&control) {
            return reached.into_iter().map(|((name, _), _)| name).collect();
        }
        reached.push(control);
    }
}

/// Every test also checks the order in each frame (see
/// `nav::tests::reads_from_the_left`). This test shows rows that no other
/// test shows.
#[test]
fn the_tab_key_reads_the_rows_of_the_older_pages_from_the_left() {
    let mut window = Window::mods("tab-rows", "ok", K1);
    let old = window.ready().paths.versions.join("v0.18.0");
    fs::create_dir_all(&old).unwrap();
    fs::write(install::game_exe(&old), "").unwrap();
    window.ready().refresh();
    window.add_release("v0.20.0");
    window.harness.set_size(egui::vec2(1100.0, 1600.0));
    window.ready().notice = Some(Notice::Failed(Said {
        words: "Trying the mod did not work.".into(),
        show: Some(crate::mod_answers::Show {
            button: "Open log folder",
            folder: window.dir.clone(),
        }),
    }));
    type Opens = fn(&mut Ready);
    let pages: [(&str, Opens, &[&[&str]]); 6] = [
        ("play", |ready| ready.open_tab(Tab::Play), &[]),
        (
            "versions",
            |ready| ready.open_page(settings::Page::Versions),
            &[
                &["Select", "Uninstall"],
                &["Release notes", "Install"],
                &["Open log folder", "Dismiss"],
            ],
        ),
        (
            "general",
            |ready| ready.open_page(settings::Page::General),
            &[&["Open", "Move"]],
        ),
        (
            "settings-mods",
            |ready| ready.open_page(settings::Page::Mods),
            &[&["Open", "Change"]],
        ),
        (
            "library",
            |ready| {
                ready.open_tab(Tab::Mods);
                ready.open_pane(panes::Pane::Library);
                ready.mods.library.search = "o".into();
            },
            &[&["All", "Unused"]],
        ),
        (
            "mods",
            |ready| {
                ready.mods.pane = None;
                ready.open_tab(Tab::Mods);
            },
            &[&["Activity", "Add"]],
        ),
    ];
    for (page, open, rows) in pages {
        open(window.ready());
        // The launcher draws the new page before the test looks at it. Some
        // controls appear only after kjk has answered.
        run_for(&mut window.harness, QUIET);
        window.wait_until(page, |window| {
            let shown = window.placed(|_| true);
            (rows.iter().copied().flatten())
                .all(|name| shown.iter().any(|((label, _), _)| label == name))
        });
        // A page at rest draws each frame only once.
        window.wait_until(&format!("the rest of {page}"), |window| {
            let passes = window.harness.ctx.cumulative_pass_nr();
            window.settle();
            window.harness.ctx.cumulative_pass_nr() - passes == 4
        });
        // The first control again, because Tab can start inside a row.
        let mut reached = by_tab(&mut window);
        // Only Linux has this button, beside each button for a folder.
        reached.retain(|name| name != "Type a path");
        reached.push(reached[0].clone());
        for row in rows {
            let found = reached.windows(row.len()).any(|part| part == *row);
            assert!(found, "{page}: {row:?} in {reached:?}");
        }
    }
}

/// kjk answers before or after the sheet opens. `hold` is the request that it
/// answers late.
#[test]
fn the_add_sheet_opens_with_the_focus_on_add_mod() {
    let inspect = r#""op":"inspect""#;
    let dry_run = r#""dry_run":true"#;
    for (name, hold, couch) in [
        ("at-once", None, false),
        ("late", Some(inspect), false),
        ("late-check", Some(dry_run), false),
        ("at-once-pad", None, true),
        ("late-pad", Some(inspect), true),
    ] {
        let mut window = Window::mods(&format!("sheet-focus-{name}"), "ok", TSL);
        window.ready().couch = couch;
        if hold.is_some() {
            window.hold_back(hold);
        }
        window.ready().add_files(vec!["/mods/duel.zip".into()]);
        if hold == Some(inspect) {
            window.wait_for("kjk is reading");
            run_for(&mut window.harness, QUIET);
            // The button does not work yet, and a controller needs a control.
            let early = window.focus().map(|(name, _)| name);
            assert_eq!(early.as_deref(), couch.then_some("Cancel"), "{name}");
            window.hold_back(None);
        }
        window.wait_for("Load position in");
        assert_eq!(window.focused().0, "Add mod", "{name}");
        window.key(egui::Key::Escape);
        window.wait_until("the end of the sheet", |window| {
            window.ready().mods.sheet.is_none()
        });
    }
}

/// A player who goes to another control while kjk reads the file stays there.
#[test]
fn the_add_sheet_leaves_the_focus_where_the_player_put_it() {
    for couch in [false, true] {
        let mut window = Window::mods(&format!("sheet-stays-{couch}"), "ok", TSL);
        window.ready().couch = couch;
        window.hold_back(Some(r#""op":"inspect""#));
        let files = ["/mods/duel.zip", "/mods/other.zip"].map(PathBuf::from);
        window.ready().add_files(files.to_vec());
        window.wait_for("kjk is reading");
        run_for(&mut window.harness, QUIET);
        for _ in 0..2 {
            match couch {
                true => window.pad(RIGHT),
                false => window.key(egui::Key::Tab),
            }
        }
        assert_eq!(window.focused().0, "Skip", "couch: {couch}");
        window.hold_back(None);
        window.wait_for("Load position in");
        assert_eq!(window.focused().0, "Skip", "couch: {couch}");
    }
}

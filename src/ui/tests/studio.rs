//! kjk Studio in the window: its lines on the Versions page of Settings, and
//! installing and removing it.

use super::*;
use crate::studio::tests::{names, served, studio_in, version_in, Wrong};

const TAG: &str = "v0.27.0";
const BUTTON: &str = "kjk Studio for kjk 0.27.0";
const INSTALLED: &str = "Installed kjk Studio for kjk 0.27.0.";

impl Window {
    /// The Versions page of Settings. kjk 0.27.0 is installed and selected,
    /// and GitHub lists `releases`.
    fn versions(name: &str, releases: Vec<Release>) -> Window {
        let mut window = Window::open(name, "ok", |_| {});
        window.ready().releases = releases;
        window.ready().online = Some(true);
        window.install(TAG);
        window.choose(TAG);
        window.harness.set_size(egui::vec2(960.0, 1400.0));
        window.ready().open_page(settings::Page::Versions);
        window.settle();
        window
    }

    /// Puts a kjk `tag` without a real program in the install folder, and
    /// returns its folder.
    pub(super) fn install(&mut self, tag: &str) -> PathBuf {
        let ready = self.ready();
        let dir = version_in(&ready.paths, tag).dir;
        ready.refresh();
        dir
    }

    /// Lets Play start the version `tag`.
    pub(super) fn choose(&mut self, tag: &str) {
        self.ready().choose(tag.to_string());
        self.settle();
    }

    /// Presses the button `words` of the open question, which is in one row
    /// with its `Cancel`.
    pub(super) fn answer(&mut self, words: &str) {
        let row = find(&self.harness, "Cancel").y;
        let (_, at, _) = (labels(&self.harness).into_iter())
            .find(|(label, at, _)| label == words && (at.y - row).abs() < 1.0)
            .expect("the button of the question");
        click(&mut self.harness, at, egui::PointerButton::Primary);
        self.settle();
    }

    /// The words of the lines under `kjk Studio`, and of their buttons.
    fn studio_lines(&self) -> Vec<String> {
        let words = self.words();
        let place = |start: &str| words.iter().position(|w| w.starts_with(start)).unwrap();
        words[place("kjk Studio is the") + 1..place("Your builds")].to_vec()
    }
}

#[test]
fn the_page_versions_installs_and_removes_kjk_studio() {
    let release = served(Wrong::Nothing, false);
    let package = size(release.studio_package().unwrap().size);
    let mut window = Window::versions("studio-install", vec![release]);
    let dir = window.ready().current().unwrap().dir.clone();
    let before = names(&dir);
    let not_yet = [
        &format!("0.27.0, Not installed, {package}"),
        "Install",
        BUTTON,
    ];
    assert_eq!(window.studio_lines(), not_yet);
    run_for(&mut window.harness, QUIET);
    assert!(window.ready().job.is_none(), "it waits for the player");
    assert_eq!(names(&dir), before);

    window.click(BUTTON);
    window.wait_for(INSTALLED);
    let installed = ["0.27.0, Installed, 1 KB", "Remove", BUTTON];
    window.wait_for(installed[0]);
    assert_eq!(window.studio_lines(), installed);

    window.click(BUTTON);
    window.wait_for("kjk Studio for kjk 0.27.0 is deleted from this computer.");
    assert!(window.shows("This frees 1 KB."), "{:#?}", window.words());
    window.click("Cancel");
    assert_ne!(names(&dir), before);
    window.click(BUTTON);
    window.answer("Remove");
    window.wait_for("Removed kjk Studio for kjk 0.27.0. Your mods stay as they are.");
    assert_eq!(names(&dir), before);
    assert_eq!(window.studio_lines(), not_yet);
}

#[test]
fn an_install_that_does_not_end_well_says_so_and_leaves_nothing() {
    for (wrong, cancel, notice) in [
        (
            Wrong::Stops,
            true,
            "The download of kjk Studio was cancelled. Nothing was installed.",
        ),
        (
            Wrong::Checksum,
            false,
            "kjk Studio was not installed. The download does not match its checksum",
        ),
    ] {
        let mut window = Window::versions("studio-stops", vec![served(wrong, false)]);
        let (dir, downloads) = {
            let ready = window.ready();
            (
                ready.current().unwrap().dir.clone(),
                ready.paths.downloads.clone(),
            )
        };
        let before = names(&dir);
        window.click(BUTTON);
        if cancel {
            window.wait_for("Installing kjk Studio for kjk 0.27.0");
            window.wait_for("Downloading");
            // Nothing else of this kind starts meanwhile.
            window.click(BUTTON);
            window.click("Cancel");
        }
        window.wait_for(notice);
        assert_eq!(names(&dir), before);
        assert_eq!(names(&downloads), [""; 0]);
        assert_eq!(window.studio_lines()[1], "Install");
    }
}

#[test]
fn a_launcher_that_closes_leaves_nothing_of_a_download() {
    let mut window = Window::versions("studio-closes", vec![served(Wrong::Stops, false)]);
    let ready = window.ready();
    let (dir, downloads) = (
        ready.current().unwrap().dir.clone(),
        ready.paths.downloads.clone(),
    );
    let before = names(&dir);
    window.click(BUTTON);
    window.wait_until("the download", |_| !names(&downloads).is_empty());
    let start = Instant::now();
    eframe::App::on_exit(window.harness.state_mut());
    assert!(start.elapsed() < Duration::from_secs(4));
    assert_eq!(names(&downloads), [""; 0]);
    assert_eq!(names(&dir), before);
}

#[test]
fn a_version_without_kjk_studio_says_why_and_has_no_button() {
    let plain = crate::github::tests::release(TAG, "2027-01-10T10:00:00Z", false);
    for (list, online, words) in [
        (
            vec![plain],
            Some(true),
            "kjk Studio is not available for kjk 0.27.0 on this computer.",
        ),
        (
            vec![],
            Some(false),
            "The launcher cannot reach GitHub, so it cannot look for kjk Studio for kjk 0.27.0.",
        ),
        (
            vec![],
            Some(true),
            "GitHub does not list kjk 0.27.0, so the launcher cannot install kjk Studio for it.",
        ),
    ] {
        let mut window = Window::versions("studio-none", list);
        window.ready().online = online;
        window.settle();
        assert!(window.shows(words), "{:#?}", window.words());
        assert_eq!(window.studio_lines(), [words]);
        assert!(!window.words().iter().any(|label| label == BUTTON));
    }
}

#[test]
fn a_build_of_the_player_uses_the_kjk_studio_in_its_folder() {
    let mut window = Window::versions("studio-own", vec![served(Wrong::Nothing, false)]);
    let own = crate::own::tag("stub");
    window.choose(&own);
    window.wait_for("The build stub has no kjk Studio in its folder.");
    let dir = window.dir.clone();
    studio_in(&dir, "own");
    // The launcher looks again when the player comes back to the page.
    window.ready().refresh();
    window.wait_for("stub uses the kjk Studio in its own folder.");
    assert!(!window.shows("kjk Studio for"), "{:#?}", window.words());
}

#[test]
fn each_version_shows_the_size_of_its_own_files() {
    let mut window = Window::versions("studio-sizes", vec![]);
    let old = window.install("v0.26.0");
    window.wait_until("the size", |window| window.ready().sizes_of(&old).is_some());
    let bare = window.ready().sizes_of(&old).unwrap().all();
    studio_in(&old.join("studio"), &"x".repeat(5000));
    window.ready().refresh();
    window.wait_for("0.26.0, Installed, 5 KB");
    let own = format!("0.26.0, {}", size(bare));
    assert!(window.shows(&own), "{own}: {:#?}", window.words());

    // The questions count everything that goes. They say no number until the
    // launcher knows it, and only the page Versions looks for it.
    let frees = format!("This frees {}.", size(bare + 5000));
    for known in [true, false] {
        if !known {
            window.ready().open_tab(Tab::Play);
            window.ready().sizes = Default::default();
        }
        for (question, what, studio) in [
            (
                Confirm::Uninstall("v0.26.0".into()),
                "kjk 0.26.0 is",
                "kjk Studio for this version is deleted too. Your mods are not deleted.",
            ),
            (
                Confirm::DeleteOlder,
                "1 older version is",
                "kjk Studio for each deleted version is deleted too.",
            ),
        ] {
            window.ready().confirm = Some(question);
            window.settle();
            assert!(window.shows(&format!("{what} deleted from this computer.")));
            for words in [&frees, "This frees"] {
                assert_eq!(window.shows(words), known, "{:#?}", window.words());
            }
            assert!(window.shows(studio));
        }
        window.ready().confirm = None;
    }
}

#[test]
fn steam_deck_game_mode_says_where_kjk_studio_opens() {
    for gamescope in [false, true] {
        let mut window = Window::versions("studio-deck", vec![served(Wrong::Nothing, false)]);
        window.ready().gamescope = gamescope;
        window.settle();
        assert_eq!(window.shows("Open it in Desktop Mode."), gamescope);
        assert!(window.shows(BUTTON), "it can still be installed");
    }
}

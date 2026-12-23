//! The pictures on the cards of Create: files that the launcher loads, and
//! pictures that kjk makes for mods without one.

use super::create::{broken, mine};
use super::*;
use crate::ui::pictures::Shown;
use serde_json::{json, Value};

const RED: [u8; 3] = [200, 0, 0];
const BLUE: [u8; 3] = [0, 0, 200];
const MAKING: &str = "Making a picture";

impl Window {
    /// Create with cards for `mods`. `modes` says how the commands of kjk
    /// act.
    pub(super) fn making(name: &str, mods: Vec<Value>, modes: &[(&str, &str)]) -> Window {
        let mut window = Window::open(name, "ok", |_| {});
        for (command, mode) in modes {
            window.acts(command, mode);
        }
        window.list_mods(mods);
        window.ready().open_tab(Tab::Create);
        window.wait_for_cards();
        window
    }

    /// Lets the command `kjk mod <command>` act as in `mode` from now on.
    pub(super) fn acts(&self, command: &str, mode: &str) {
        fs::write(self.dir.join(command), mode).unwrap();
    }

    /// The command lines of `kjk mod <command>` so far.
    pub(super) fn commands(&self, command: &str) -> Vec<String> {
        let lines = fs::read_to_string(self.dir.join("commands")).unwrap_or_default();
        let start = format!("mod {command} ");
        (lines.lines().filter(|line| line.starts_with(&start)))
            .map(String::from)
            .collect()
    }

    /// The number of the program that a hanging `kjk mod <command>` started.
    pub(super) fn started_by(&mut self, command: &str) -> String {
        let file = self.dir.join(format!("{command}.pid"));
        self.wait_until("a command that hangs", |_| file.exists());
        let pid = fs::read_to_string(&file).unwrap();
        fs::remove_file(file).unwrap();
        pid.trim().to_string()
    }

    /// Writes a picture in one colour, and returns its file.
    fn paint(&self, name: &str, color: [u8; 3], size: [u32; 2]) -> PathBuf {
        let folder = self.dir.join("kjk/mods/trials/covers");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(name);
        let picture = image::RgbImage::from_pixel(size[0], size[1], image::Rgb(color));
        picture.save(&file).unwrap();
        file
    }

    /// What the card of the mod `id` shows: a colour, or words.
    fn shown(&mut self, id: &str) -> String {
        let create = &self.ready().create;
        let mods = create.mods().unwrap_or_default();
        let Some(one) = mods.iter().find(|one| one.id == id) else {
            return "no card".into();
        };
        match create.pictures.of(one) {
            Shown::Picture(picture) => {
                let [r, g, b, _] = picture.edges[0].to_array();
                let name = if r > g.max(b) { "red" } else { "blue" };
                format!("{name} {:?}", picture.texture.size())
            }
            Shown::Waiting => "waiting".into(),
            Shown::Making => "making".into(),
            Shown::None => "drawing".into(),
        }
    }

    #[track_caller]
    fn wait_shown(&mut self, id: &str, shown: &str) {
        self.wait_until(shown, |window| window.shown(id) == shown);
    }

    /// Lets the window run for long enough to see whether kjk makes a
    /// picture that it should not make.
    pub(super) fn some_time(&mut self) {
        run_for(&mut self.harness, Duration::from_millis(1800));
    }
}

/// Whether the program with this number runs.
pub(super) fn runs(pid: &str) -> bool {
    let ps = std::process::Command::new("ps").args(["-p", pid]).output();
    ps.unwrap().status.success()
}

/// A lightsaber of KOTOR without a picture.
fn saber(id: &str, name: &str) -> Value {
    mine(id, name, "Claude", K1, &[])
}

fn with_picture(mut one: Value, picture: &Path) -> Value {
    one["picture"] = json!(picture);
    one
}

#[test]
fn a_card_shows_the_picture_of_the_mod_and_loads_a_changed_one_again() {
    let mut window = Window::making("picture-file", Vec::new(), &[]);
    let file = window.paint("saber-one.jpg", RED, [360, 480]);
    window.list_mods(vec![with_picture(saber("saber-one", "Red Saber"), &file)]);
    window.wait_shown("saber-one", "red [168, 224]");
    // kjk writes a new picture into the same file, and lists the same mods.
    window.paint("saber-one.jpg", BLUE, [360, 480]);
    window.ready().create.due = true;
    window.wait_shown("saber-one", "blue [168, 224]");
    for what in ["damaged", "gone"] {
        window.paint("saber-one.jpg", RED, [90, 120]);
        window.ready().create.due = true;
        window.wait_shown("saber-one", "red [90, 120]");
        match what {
            "damaged" => fs::write(&file, "words").unwrap(),
            _ => fs::remove_file(&file).unwrap(),
        }
        window.ready().create.due = true;
        window.wait_until(what, |window| window.shown("saber-one") == "drawing");
    }
    assert!(window.commands("preview").is_empty(), "kjk made it already");
}

#[test]
fn the_picture_is_whole_in_the_middle_of_its_card() {
    let mut window = Window::making("picture-place", Vec::new(), &[]);
    let file = window.paint("saber-one.jpg", RED, [360, 480]);
    window.list_mods(vec![with_picture(saber("saber-one", "Red Saber"), &file)]);
    window.wait_shown("saber-one", "red [168, 224]");
    window.settle();
    let card = window.rect_of("Red Saber");
    let texture = {
        let create = &window.ready().create;
        let mods = create.mods().unwrap();
        match create.pictures.of(&mods[0]) {
            Shown::Picture(picture) => picture.texture.id(),
            _ => panic!("no picture"),
        }
    };
    let meshes: Vec<egui::Rect> = (window.harness.output().shapes.iter())
        .filter(|shape| shape.shape.texture_id() == texture)
        .map(|shape| shape.shape.visual_bounding_rect())
        .collect();
    let [place] = meshes[..] else {
        panic!("{meshes:?}")
    };
    let expected = egui::Rect::from_center_size(
        egui::pos2(card.center().x, card.top() + theme::CARD_PICTURE / 2.0),
        egui::vec2(84.0, 112.0),
    );
    assert!((place.min - expected.min).length() < 1.5, "{place:?}");
    assert!((place.max - expected.max).length() < 1.5, "{place:?}");
}

#[test]
fn kjk_makes_the_picture_of_a_mod_without_one() {
    let mut rules = saber("rules-one", "Faster Force");
    rules["template"] = json!("rules");
    let others = [rules, broken()];
    let mods = |first: Value| [&[first][..], &others[..]].concat();
    let one = saber("saber-one", "Red Saber");
    let mut window = Window::making("make", mods(one.clone()), &[("preview", "wait")]);
    window.wait_for(MAKING);
    assert!(window.about("Red Saber").ends_with(MAKING));
    assert_eq!(window.shown("rules-one"), "drawing");
    let file = window.paint("saber-one.jpg", RED, [360, 480]);
    let after = json!(mods(listed(&window, with_picture(one, &file))));
    fs::write(window.dir.join("my_mods.after.json"), after.to_string()).unwrap();
    // The player looks at another program, so the launcher asks for the mods
    // only because kjk made a picture.
    window.harness.input_mut().focused = false;
    window.settle();
    fs::write(window.dir.join("preview.go"), "").unwrap();
    window.wait_shown("saber-one", "red [168, 224]");
    window.settle();
    assert!(!window.shows(MAKING));
    window.some_time();
    // The rules have nothing to draw.
    let line = window.command_line("preview", "saber-one", "");
    assert_eq!(window.commands("preview"), [line]);
}

#[test]
fn kjk_draws_no_mod_for_jedi_academy_and_none_without_its_game() {
    let of_game = |game: &str| {
        let mut one = saber(&format!("saber-{game}"), game);
        one["game"] = json!(game);
        one
    };
    let mods: Vec<Value> = ["ja", TSL, K1].map(of_game).into();
    for (every_game, drawn) in [(false, &[K1][..]), (true, &[TSL, K1])] {
        let name = format!("make-games-{every_game}");
        let mut window = Window::making(&name, Vec::new(), &[("preview", "fail")]);
        if every_game {
            fs::write(window.dir.join("every_game"), "").unwrap();
            window.ready().games = Games::Stale;
            window.wait_until("Jedi Academy", |window| {
                window.ready().game_there(Game::Ja) == Some(true)
            });
        }
        window.list_mods(mods.clone());
        window.ready().create.due = true;
        window.wait_until("the pictures", |window| {
            window.commands("preview").len() == drawn.len()
        });
        window.some_time();
        let lines: Vec<String> = (drawn.iter())
            .map(|game| window.command_line("preview", &format!("saber-{game}"), ""))
            .collect();
        assert_eq!(window.commands("preview"), lines);
        // The launcher does not look at the files of the other mods.
        let folders: Vec<PathBuf> = (drawn.iter())
            .map(|game| window.folder(&format!("saber-{game}")))
            .collect();
        assert_eq!(window.ready().create.pictures.folders(), folders);
    }
}

/// How many pictures are in the memory of the window.
fn in_memory(window: &Window) -> usize {
    let textures = window.harness.ctx.tex_manager();
    let textures = textures.read();
    let covers = |name: &str| name.contains("covers");
    (textures.allocated())
        .filter(|(_, about)| covers(&about.name))
        .count()
}

#[test]
fn create_draws_and_loads_only_the_cards_near_the_screen() {
    const MANY: usize = 90;
    let mut window = Window::making("many", Vec::new(), &[]);
    // The first pictures take a moment each.
    let mods: Vec<Value> = (0..MANY)
        .map(|n| {
            let (id, side) = (format!("mod-{n}"), if n < 3 { 2400 } else { 100 });
            let file = window.paint(&format!("{id}.jpg"), RED, [side, side]);
            with_picture(saber(&id, &format!("Mod {n}")), &file)
        })
        .collect();
    window.list_mods(mods);
    window.ready().create.due = true;
    // Each picture shows as soon as the launcher loaded it.
    window.wait_shown("mod-0", "red [224, 224]");
    assert_eq!(window.shown("mod-2"), "waiting");
    let show = |window: &mut Window, n: usize| {
        let folder = window.folder(&format!("mod-{n}"));
        window.ready().show_in_create(folder);
        window.wait_shown(&format!("mod-{n}"), "red [100, 100]");
        window.settle();
        assert_eq!(window.focused().0, format!("Mod {n}"));
    };
    // The cards that the player goes to come before the ones above them.
    show(&mut window, 45);
    assert_eq!(window.shown("mod-2"), "waiting");

    // Also the cards above and below the window.
    let drawn = |window: &Window| -> Vec<String> {
        let all = egui_kittest::kittest::by().recursive(true);
        let all = window.harness.query_all(all);
        all.filter(|node| node.accesskit_node().description().is_some())
            .filter_map(|node| node.accesskit_node().label())
            .filter(|name| name.starts_with("Mod "))
            .collect()
    };
    for n in (3..MANY).step_by(3) {
        show(&mut window, n);
        let drawn = drawn(&window);
        assert!((3..=24).contains(&drawn.len()), "{n}: {drawn:?}");
        for end in ["Mod 0", "Mod 89"] {
            assert!(drawn.iter().any(|name| name == end), "{n}: {drawn:?}");
        }
        assert!(in_memory(&window) < 60, "{n}: {}", in_memory(&window));
    }
    assert_eq!(window.shown("mod-3"), "waiting");
    show(&mut window, 3);
}

/// `one` with the folder that `list_mods` made for it.
fn listed(window: &Window, mut one: Value) -> Value {
    one["folder"] = json!(window.folder(one["id"].as_str().unwrap()));
    one
}

#[test]
fn kjk_makes_one_picture_at_a_time() {
    let mods = vec![saber("one", "First Saber"), saber("two", "Second Saber")];
    let mut window = Window::making("make-two", mods, &[("preview", "wait")]);
    window.wait_for(MAKING);
    window.some_time();
    assert_eq!(window.commands("preview").len(), 1);
    fs::write(window.dir.join("preview.go"), "").unwrap();
    window.wait_until("the second picture", |window| {
        window.commands("preview").len() == 2
    });
}

#[test]
fn a_picture_that_kjk_cannot_make_is_no_error_and_waits_for_a_change() {
    let modes = ["fail", "words"];
    at_once(&modes, |mode| {
        let mods = vec![saber("saber-one", "Red Saber")];
        let name = format!("make-{mode}");
        let mut window = Window::making(&name, mods.clone(), &[("preview", mode)]);
        let tries = |window: &mut Window, count: usize| {
            window.wait_until("a try", |window| window.commands("preview").len() == count);
            window.wait_shown("saber-one", "drawing");
            window.ready().create.due = true;
            window.some_time();
            assert_eq!(window.commands("preview").len(), count, "{mode}");
            assert_eq!(window.shown("saber-one"), "drawing", "{mode}");
            assert!(window.ready().notice.is_none(), "{mode}");
        };
        tries(&mut window, 1);
        fs::write(window.folder("saber-one").join("mod.toml"), "new").unwrap();
        window.ready().create.due = true;
        tries(&mut window, 2);
        // A mod that was gone is a new one when it comes back.
        window.list_mods(Vec::new());
        window.ready().create.due = true;
        window.wait_for("You have no mods here yet");
        window.list_mods(mods);
        window.ready().create.due = true;
        tries(&mut window, 3);
    });
}

#[test]
fn kjk_makes_no_picture_while_someone_still_writes_the_mod() {
    let mods = vec![saber("saber-one", "Red Saber")];
    let mut window = Window::making("make-later", Vec::new(), &[]);
    let file = window.folder("saber-one").join("mod.toml");
    window.list_mods(mods);
    let end = Instant::now() + Duration::from_secs(3);
    let mut words = String::new();
    while Instant::now() < end {
        words.push('x');
        fs::write(&file, &words).unwrap();
        window.ready().create.due = true;
        run_for(&mut window.harness, Duration::from_millis(200));
        assert!(window.commands("preview").is_empty(), "too early");
    }
    // Without the focus the launcher does not ask for the mods, so it must
    // look at the files by itself.
    window.harness.input_mut().focused = false;
    window.wait_until("a picture", |window| !window.commands("preview").is_empty());
}

/// Something that ends the making of a picture, or that keeps kjk from
/// starting it, and what lets it go on.
struct Stops {
    name: &'static str,
    stop: fn(&mut Window),
    go_on: fn(&mut Window),
}

const STOPS: &[Stops] = &[
    Stops {
        name: "another-tab",
        stop: |window| window.ready().open_tab(Tab::Mods),
        go_on: |window| window.ready().open_tab(Tab::Create),
    },
    Stops {
        name: "a-game",
        stop: |window| window.ready().kjk_running = true,
        go_on: |window| window.ready().kjk_running = false,
    },
    Stops {
        name: "a-job",
        stop: Window::start_job,
        go_on: |window| window.ready().job = None,
    },
];

#[test]
fn kjk_makes_no_picture_away_from_create_and_none_beside_a_game_or_a_job() {
    at_once(STOPS, |stops| {
        let name = format!("make-stops-{}", stops.name);
        let mods = vec![saber("saber-one", "Red Saber")];
        let mut window = Window::making(&name, mods, &[("preview", "hang")]);
        let pid = window.started_by("preview");
        (stops.stop)(&mut window);
        window.wait_until("the end of kjk", |_| !runs(&pid));
        window.some_time();
        assert_eq!(window.commands("preview").len(), 1, "{}", stops.name);
        // The stopped picture does not count as tried.
        (stops.go_on)(&mut window);
        let pid = window.started_by("preview");
        window.ready().leave();
        window.wait_until("the end after the window", |_| !runs(&pid));
    });
}

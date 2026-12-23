//! The pictures on the cards of Create: what the launcher loaded, and the
//! picture that kjk makes now. `crate::pictures` reads the files.

use super::*;
use crate::command::{End, Running};
use crate::my_mods::MyMod;
use crate::pictures::{self, Files, Picture, Stamp};
use std::collections::BTreeMap;
use std::path::Path;

/// The templates of mods that kjk can draw without the player.
const DRAWN: [&str; 5] = ["item", "saber", "armor", "look", "texture"];

/// How long the files of a mod stay the same before kjk makes its picture.
/// An AI that writes a mod changes a file every few seconds.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

/// How long kjk may take for a picture. kjk ends by itself before that.
const LIMIT: Duration = Duration::from_secs(4 * 60);

/// The pictures of Create.
#[derive(Default)]
pub(super) struct Pictures {
    /// What the last look found in the file of each picture.
    files: BTreeMap<PathBuf, Seen>,
    /// The mods without a picture that kjk can draw, by their folder.
    without: BTreeMap<PathBuf, Unseen>,
    /// The look at the disk that runs.
    look: Option<mpsc::Receiver<Vec<Found>>>,
    /// When another look has to follow.
    next_look: Option<Instant>,
    /// The mods for which kjk made a picture or could not make one since the
    /// launcher started, with the print of their files at that time.
    tried: BTreeMap<PathBuf, u64>,
    making: Option<Making>,
}

/// The file of a picture at the last look.
struct Seen {
    /// `None` when there was no file.
    stamp: Option<Stamp>,
    /// `None` when the launcher could not read the file.
    loaded: Option<Loaded>,
}

/// A picture that the window can draw.
pub(super) struct Loaded {
    pub(super) texture: egui::TextureHandle,
    /// The colours for the room beside the picture, on the left and on the
    /// right.
    pub(super) edges: [egui::Color32; 2],
}

/// The files of a mod without a picture.
struct Unseen {
    files: Files,
    /// The first look that found the files as they are now.
    since: Instant,
    /// Whether nobody changed them for some time before the last look.
    quiet: bool,
}

impl Unseen {
    fn new(files: Files, before: Option<&Unseen>) -> Unseen {
        let since = before
            .filter(|before| before.files.print == files.print)
            .map_or_else(Instant::now, |before| before.since);
        let age = files.newest.and_then(|at| at.elapsed().ok());
        Unseen {
            files,
            since,
            quiet: since.elapsed() >= QUIET || age.is_some_and(|age| age >= QUIET),
        }
    }
}

/// The picture that kjk makes now, for the mod in `folder`.
struct Making {
    folder: PathBuf,
    command: Running,
}

/// What the top of a card shows.
pub(super) enum Shown<'a> {
    Picture(&'a Loaded),
    /// The launcher did not look at the file yet.
    Waiting,
    /// kjk makes the picture now.
    Making,
    /// The mod has no picture, or a damaged one.
    None,
}

/// One thing that a look at the disk is about.
enum Ask {
    /// The file of a picture, with its stamp at the last look. The outer
    /// `None` is for a file that the launcher did not look at yet.
    Picture(PathBuf, Option<Option<Stamp>>),
    /// The folder of a mod, with the print of the files that kjk drew.
    Mod(PathBuf, Option<u64>),
}

/// What a look at the disk found.
enum Found {
    /// The file has another stamp than at the last look.
    Picture(PathBuf, Option<Stamp>, Option<Picture>),
    Mod(PathBuf, Files),
}

impl Ask {
    /// Looks at the disk. Also returns whether the window has something to
    /// do now.
    fn look(self) -> (Option<Found>, bool) {
        match self {
            Ask::Picture(file, known) => {
                let stamp = pictures::stamp(&file);
                if known == Some(stamp) {
                    return (None, false);
                }
                let picture = stamp.and_then(|_| pictures::read(&file));
                (Some(Found::Picture(file, stamp, picture)), true)
            }
            Ask::Mod(folder, tried) => {
                let files = pictures::files(&folder);
                let to_do = tried != Some(files.print);
                (Some(Found::Mod(folder, files)), to_do)
            }
        }
    }
}

/// Whether the mod has no picture, and kjk can draw it without the player.
fn can_draw(one: &MyMod) -> bool {
    let drawn = (one.template.as_deref()).is_some_and(|template| DRAWN.contains(&template));
    drawn && one.picture.is_none() && one.error().is_none()
}

impl Pictures {
    /// What the top of the card of `one` shows.
    pub(super) fn of(&self, one: &MyMod) -> Shown<'_> {
        if self.making.as_ref().is_some_and(|m| m.folder == one.folder) {
            return Shown::Making;
        }
        match one.picture.as_ref().map(|file| self.files.get(file)) {
            Some(None) => Shown::Waiting,
            Some(Some(seen)) => seen.loaded.as_ref().map_or(Shown::None, Shown::Picture),
            None => Shown::None,
        }
    }

    /// Looks on another thread for new pictures and for changed files of
    /// `mods`. One look runs at a time.
    fn start_look(&mut self, ctx: &egui::Context, mods: &[MyMod]) {
        if self.look.is_some() {
            self.next_look = Some(Instant::now());
            return;
        }
        self.next_look = None;
        let files: Vec<&PathBuf> = mods.iter().filter_map(|one| one.picture.as_ref()).collect();
        let without: Vec<&PathBuf> = (mods.iter().filter(|one| can_draw(one)))
            .map(|one| &one.folder)
            .collect();
        self.files.retain(|file, _| files.contains(&file));
        self.without.retain(|folder, _| without.contains(&folder));
        let pictures = files.into_iter().map(|file| {
            let known = self.files.get(file).map(|seen| seen.stamp);
            Ask::Picture(file.clone(), known)
        });
        let folders = without.into_iter().map(|folder| {
            let tried = self.tried.get(folder).copied();
            Ask::Mod(folder.clone(), tried)
        });
        let asks: Vec<Ask> = pictures.chain(folders).collect();
        if asks.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let (found, to_do): (Vec<_>, Vec<_>) = asks.into_iter().map(Ask::look).unzip();
            let _ = tx.send(found.into_iter().flatten().collect());
            if to_do.contains(&true) {
                ctx.request_repaint();
            }
        });
        self.look = Some(rx);
    }

    /// Takes what a look found.
    fn take_look(&mut self, ctx: &egui::Context) {
        let found = match self.look.as_ref().map(mpsc::Receiver::try_recv) {
            None | Some(Err(mpsc::TryRecvError::Empty)) => return,
            Some(Err(mpsc::TryRecvError::Disconnected)) => Vec::new(),
            Some(Ok(found)) => found,
        };
        self.look = None;
        for one in found {
            match one {
                Found::Picture(file, stamp, picture) => {
                    let name = file.display().to_string();
                    let loaded = picture.map(|picture| Loaded::new(ctx, name, &picture));
                    self.files.insert(file, Seen { stamp, loaded });
                }
                Found::Mod(folder, files) => {
                    let unseen = Unseen::new(files, self.without.get(&folder));
                    let later = !unseen.quiet && self.untried(&folder, &unseen);
                    self.without.insert(folder, unseen);
                    if later && self.next_look.is_none() {
                        self.next_look = Some(Instant::now() + QUIET);
                    }
                }
            }
        }
    }

    /// Whether kjk did not try to draw the mod in `folder` with these files.
    fn untried(&self, folder: &Path, unseen: &Unseen) -> bool {
        self.tried.get(folder) != Some(&unseen.files.print)
    }

    /// The first of `mods` whose picture kjk can make now, and the print of
    /// its files.
    fn next<'a>(&self, mut mods: impl Iterator<Item = &'a MyMod>) -> Option<(&'a MyMod, u64)> {
        mods.find_map(|one| {
            let unseen = (self.without.get(&one.folder)).filter(|_| can_draw(one))?;
            let ready = unseen.quiet && self.untried(&one.folder, unseen);
            ready.then_some((one, unseen.files.print))
        })
    }

    /// Lets kjk stop making the picture. The launcher starts it again when
    /// it can.
    fn stop(&self) {
        if let Some(making) = &self.making {
            making.command.stop();
        }
    }

    /// As `stop`, and waits until kjk is gone.
    pub(super) fn stop_now(&mut self) {
        if let Some(making) = self.making.take() {
            making.command.stop_now();
            self.tried.remove(&making.folder);
        }
    }

    /// Notices that kjk made the picture, or that it did not. Returns
    /// whether kjk may have a new picture.
    fn take_made(&mut self) -> bool {
        let Some(end) = self.making.as_ref().and_then(|making| making.command.end()) else {
            return false;
        };
        let Some(Making { folder, .. }) = self.making.take() else {
            return false;
        };
        let made = matches!(&end, End::Answer(answer) if answer["ok"] == true);
        if end == End::Stopped {
            self.tried.remove(&folder);
        } else if !made {
            let place = folder.display();
            crate::log::line(format!("create: no picture of the mod in {place}: {end:?}"));
        }
        made
    }
}

impl Loaded {
    fn new(ctx: &egui::Context, name: String, picture: &Picture) -> Loaded {
        let image = egui::ColorImage::from_rgba_unmultiplied(picture.size, &picture.pixels);
        Loaded {
            texture: ctx.load_texture(name, image, egui::TextureOptions::LINEAR),
            edges: (picture.edges).map(|[r, g, b]| egui::Color32::from_rgb(r, g, b)),
        }
    }
}

impl Ready {
    /// Runs on every frame. Takes new pictures, and lets kjk make one for a
    /// mod that has none. kjk makes one picture at a time, only while Create
    /// is on the screen, and never while a game runs. `answered` is whether
    /// the service listed the mods since the last frame.
    pub(super) fn keep_pictures(&mut self, ctx: &egui::Context, answered: bool) {
        self.create.pictures.take_look(ctx);
        if self.create.pictures.take_made() {
            self.create.due = true;
        }
        let open = self.tab == Tab::Create;
        let mods = self.create.mods.clone().unwrap_or_default();
        let next_look = self.create.pictures.next_look.filter(|_| open);
        if answered || next_look.is_some_and(|at| at <= Instant::now()) {
            self.create.pictures.start_look(ctx, &mods);
        } else if let Some(at) = next_look {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
        if !open || self.game_running() || self.job.is_some() || !self.service.is_ready() {
            self.create.pictures.stop();
            return;
        }
        if self.create.pictures.making.is_some() {
            return;
        }
        let there = |one: &&MyMod| {
            let game = one.game.as_deref().and_then(Game::from_key);
            game.is_some_and(|game| self.game_there(game) == Some(true))
        };
        let next = self.create.pictures.next(mods.iter().filter(there));
        let (Some((one, print)), Some(version)) = (next, self.current()) else {
            return;
        };
        let env = config::kjk_env();
        let command = launch::mod_command(version, "preview", &one.folder, &[], &env);
        let folder = one.folder.clone();
        let wake = ctx.clone();
        self.create.pictures.tried.insert(folder.clone(), print);
        self.create.pictures.making = Some(Making {
            folder,
            command: Running::start(command, Some(LIMIT), move || wake.request_repaint()),
        });
    }
}

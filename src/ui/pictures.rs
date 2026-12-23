//! The pictures on the cards of Create: what the launcher loaded, and the
//! picture that kjk makes now. `crate::pictures` reads the files.

use super::*;
use crate::adding::has_profiles;
use crate::command::{End, Running};
use crate::helper::Signal;
use crate::mod_answers::no_picture;
use crate::my_mods::MyMod;
use crate::pictures::{self, Files, Picture, Stamp};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// The templates of mods that kjk can draw without the player.
const DRAWN: [&str; 5] = ["item", "saber", "armor", "look", "texture"];

/// How long the files of a mod stay the same before kjk makes its picture.
/// An AI that writes a mod changes a file every few seconds.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

/// How long kjk may take for a picture. kjk ends by itself before that.
const LIMIT: Duration = Duration::from_secs(4 * 60);

/// The most pictures that stay in memory, except when the cards on the screen
/// need more. A picture has up to 400,000 bytes there.
const KEPT: usize = 36;

/// The pictures of Create.
#[derive(Default)]
pub(super) struct Pictures {
    /// What the cards on the screen and beside it need.
    needs: Needs,
    /// What the last look at the disk was about.
    looked: Needs,
    /// How many looks there were.
    looks: u64,
    /// What the last look found in the file of each picture.
    files: BTreeMap<PathBuf, Seen>,
    /// The mods without a picture that kjk can draw, by their folder.
    without: BTreeMap<PathBuf, Unseen>,
    /// The look at the disk that runs.
    look: Option<Look>,
    /// When another look has to follow.
    next_look: Option<Instant>,
    /// The mods for which kjk made a picture or could not make one since the
    /// launcher started, with the print of their files at that time.
    tried: BTreeMap<PathBuf, u64>,
    making: Option<Making>,
}

/// What some cards need from the disk. What the first card needs comes first.
#[derive(Clone, Default, PartialEq)]
pub(super) struct Needs {
    /// The files of the pictures. Two mods can have the same one.
    pictures: Vec<PathBuf>,
    /// The folders of the mods that kjk can draw.
    folders: Vec<PathBuf>,
}

/// A look at the disk on another thread, which sends each thing that it finds
/// at once.
struct Look {
    found: mpsc::Receiver<Found>,
    /// Lets the look end after the file or the folder that it reads now.
    stop: Arc<AtomicBool>,
}

/// The file of a picture at the last look.
struct Seen {
    /// The last look for which a card needed the picture.
    needed: u64,
    /// `None` when there was no file, or no whole picture in it yet.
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
    /// The file is not the same as at the last look.
    Picture(PathBuf, pictures::Look),
    Mod(PathBuf, Files),
}

impl Ask {
    /// Looks at the disk. Also returns whether the window has something to
    /// do now.
    fn look(self) -> Option<(Found, bool)> {
        match self {
            Ask::Picture(file, known) => {
                let look = pictures::look(&file, known)?;
                Some((Found::Picture(file, look), true))
            }
            Ask::Mod(folder, tried) => {
                let files = pictures::files(&folder);
                let to_do = tried != Some(files.print);
                Some((Found::Mod(folder, files), to_do))
            }
        }
    }
}

impl Look {
    /// Looks at the disk for `asks`, one after the other.
    fn start(asks: Vec<Ask>, ctx: egui::Context) -> Look {
        let (tx, found) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            for ask in asks {
                if let Some((found, to_do)) = ask.look() {
                    if tx.send(found).is_err() {
                        return;
                    }
                    if to_do {
                        ctx.request_repaint();
                    }
                }
                if stopped.load(Ordering::Relaxed) {
                    break;
                }
            }
            // The window notices the end when the sender is gone.
            drop(tx);
            ctx.request_repaint();
        });
        Look { found, stop }
    }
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

    /// Tells what the cards on the screen need now.
    pub(super) fn need(&mut self, ctx: &egui::Context, needs: Needs) {
        if self.needs != needs {
            self.needs = needs;
            ctx.request_repaint();
        }
    }

    /// Looks on another thread at the files that the cards need. One look
    /// runs at a time. A look for other cards ends early.
    fn start_look(&mut self, ctx: &egui::Context, mods: &[MyMod]) {
        if let Some(look) = &self.look {
            if self.needs != self.looked {
                look.stop.store(true, Ordering::Relaxed);
            }
            self.next_look = Some(Instant::now());
            return;
        }
        self.next_look = None;
        self.looked = self.needs.clone();
        self.looks += 1;
        self.forget(mods);
        let pictures = self.needs.pictures.iter().map(|file| {
            let known = self.files.get(file).map(|seen| seen.stamp);
            Ask::Picture(file.clone(), known)
        });
        let folders = self.needs.folders.iter().map(|folder| {
            let tried = self.tried.get(folder).copied();
            Ask::Mod(folder.clone(), tried)
        });
        let asks: Vec<Ask> = pictures.chain(folders).collect();
        if !asks.is_empty() {
            self.look = Some(Look::start(asks, ctx.clone()));
        }
    }

    /// Forgets the mods that are gone, and the pictures that no card needed
    /// for the longest time.
    fn forget(&mut self, mods: &[MyMod]) {
        let folders: HashSet<&PathBuf> = mods.iter().map(|one| &one.folder).collect();
        self.tried.retain(|folder, _| folders.contains(folder));
        self.without.retain(|folder, _| folders.contains(folder));
        for file in &self.needs.pictures {
            if let Some(seen) = self.files.get_mut(file) {
                seen.needed = self.looks;
            }
        }
        let mut others: Vec<(u64, PathBuf)> = (self.files.iter())
            .filter(|(_, seen)| seen.needed < self.looks)
            .map(|(file, seen)| (seen.needed, file.clone()))
            .collect();
        others.sort();
        let too_many = self.files.len().saturating_sub(KEPT);
        for (_, file) in others.into_iter().take(too_many) {
            self.files.remove(&file);
        }
    }

    /// Takes what the look found so far.
    fn take_look(&mut self, ctx: &egui::Context) {
        let Some(look) = &self.look else {
            return;
        };
        let mut all = Vec::new();
        let ended = loop {
            match look.found.try_recv() {
                Ok(found) => all.push(found),
                Err(why) => break why == mpsc::TryRecvError::Disconnected,
            }
        };
        if ended {
            self.look = None;
        }
        for found in all {
            let later = match found {
                Found::Picture(file, pictures::Look { stamp, picture }) => {
                    let name = file.display().to_string();
                    let loaded = picture.map(|picture| Loaded::new(ctx, name, &picture));
                    let seen = Seen {
                        needed: self.looks,
                        stamp,
                        loaded,
                    };
                    self.files.insert(file, seen);
                    // There is no picture yet, but one can come soon.
                    stamp.is_none()
                }
                Found::Mod(folder, files) => {
                    let unseen = Unseen::new(files, self.without.get(&folder));
                    let later = !unseen.quiet && self.untried(&folder, &unseen);
                    self.without.insert(folder, unseen);
                    later
                }
            };
            if later && self.next_look.is_none() {
                self.next_look = Some(Instant::now() + QUIET);
            }
        }
    }

    /// Whether kjk did not try to draw the mod in `folder` with these files.
    fn untried(&self, folder: &Path, unseen: &Unseen) -> bool {
        self.tried.get(folder) != Some(&unseen.files.print)
    }

    /// The folder of the first mod on the screen whose picture kjk can make
    /// now, and the print of its files.
    fn next(&self) -> Option<(PathBuf, u64)> {
        self.needs.folders.iter().find_map(|folder| {
            let unseen = self.without.get(folder)?;
            let ready = unseen.quiet && self.untried(folder, unseen);
            ready.then(|| (folder.clone(), unseen.files.print))
        })
    }

    /// Lets kjk stop making the picture. The launcher starts it again when
    /// it can.
    pub(super) fn stop(&self) {
        if let Some(making) = &self.making {
            making.command.stop();
        }
    }

    /// The signal that the kjk which makes a picture now is gone.
    pub(super) fn gone(&self) -> Option<Signal> {
        self.making.as_ref().map(|making| making.command.gone())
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
        let made = matches!(&end, End::Answer { said, worked: true } if said["ok"] == true);
        if end == End::Stopped {
            self.tried.remove(&folder);
        } else if let Some(line) = no_picture(&end, &folder).filter(|_| !made) {
            crate::log::line(line);
        }
        made
    }
}

#[cfg(test)]
impl Pictures {
    /// The folders of the mods that the launcher looks at for kjk.
    pub(super) fn folders(&self) -> &[PathBuf] {
        &self.needs.folders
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
    /// What the cards of `mods` need from the disk.
    pub(super) fn needs_of<'a>(&self, mods: impl Iterator<Item = &'a MyMod>) -> Needs {
        let mut needs = Needs::default();
        for one in mods {
            match &one.picture {
                Some(file) if !needs.pictures.contains(file) => needs.pictures.push(file.clone()),
                None if self.can_draw(one) => needs.folders.push(one.folder.clone()),
                _ => {}
            }
        }
        needs
    }

    /// Whether kjk can draw the mod without the player. It draws mods only
    /// for KOTOR and KOTOR II, and needs the files of the game.
    fn can_draw(&self, one: &MyMod) -> bool {
        let drawn = (one.template.as_deref()).is_some_and(|template| DRAWN.contains(&template));
        let game = one.game.as_deref().filter(|game| has_profiles(game));
        let game = game.and_then(Game::from_key);
        drawn
            && one.error().is_none()
            && game.is_some_and(|game| self.game_there(game) == Some(true))
    }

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
        let pictures = &mut self.create.pictures;
        let next_look = pictures.next_look.filter(|_| open);
        let other_cards = open && pictures.needs != pictures.looked;
        if answered || other_cards || next_look.is_some_and(|at| at <= Instant::now()) {
            pictures.start_look(ctx, self.create.mods.as_deref().map_or(&[], Vec::as_slice));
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
        let (Some((folder, print)), Some(version)) = (self.create.pictures.next(), self.current())
        else {
            return;
        };
        let env = config::kjk_env();
        let command = launch::mod_command(version, "preview", &folder, &[], &env);
        let wake = ctx.clone();
        self.create.pictures.tried.insert(folder.clone(), print);
        self.create.pictures.making = Some(Making {
            folder,
            command: Running::start(command, Some(LIMIT), move || wake.request_repaint()),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without a new frame, the look at the files would wait for a move of
    /// the mouse.
    #[test]
    fn cards_that_come_on_the_screen_wake_the_window() {
        let ctx = egui::Context::default();
        let frame = || {
            let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
            output.textures_delta.clear();
        };
        let mut pictures = Pictures::default();
        for (folder, wakes) in [("a", true), ("a", false), ("b", true)] {
            for _ in 0..4 {
                frame();
            }
            assert!(!ctx.has_requested_repaint());
            let needs = Needs {
                folders: vec![folder.into()],
                ..Needs::default()
            };
            pictures.need(&ctx, needs);
            assert_eq!(ctx.has_requested_repaint(), wakes, "{folder}");
        }
    }
}

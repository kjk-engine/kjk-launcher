//! The files and folders that the player chooses, such as a game's folder or
//! a mod to add. The system's dialog asks for them. A controller cannot use
//! that dialog, so in Couch Mode the launcher asks for a typed path instead.

use super::add_sheet::KINDS;
use super::mods::{export_path, PROFILE_FILE};
use super::*;
use crate::folders::Takes;

/// A system dialog that closes faster than this opened nothing: no dialog
/// program is there, as in the Steam Deck's Gaming Mode. Nobody presses
/// Cancel this fast.
const NO_DIALOG: Duration = Duration::from_millis(300);

/// What a path is being chosen for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum PathFor {
    Game(Game),
    InstallDir,
    KjkFolder,
    /// The library of the mods.
    Library,
    /// Mod files to add.
    ModFiles,
    /// A mod folder to add.
    ModFolder,
    /// The unpacked folder of the mod that the add sheet shows.
    Unpacked,
    /// A profile to import for this game.
    Import(Game),
    /// The new file for the profile with this slug.
    Export(String),
}

/// Which of the `folder_buttons` the player pressed.
#[derive(Clone, Copy)]
pub(super) enum Ask {
    /// The main button, which opens the system's dialog where it can.
    Choose,
    /// "Type a path".
    Type,
}

/// The words of the dialog for a typed path, and what the path must name.
struct Asks {
    title: String,
    hint: &'static str,
    /// The words of the main button.
    yes: &'static str,
    takes: Takes,
}

/// The open dialog for a typed path.
pub(super) struct TypedPath {
    pub(super) path_for: PathFor,
    text: String,
    /// Why the typed path cannot be used.
    problem: Option<String>,
}

impl TypedPath {
    pub(super) fn new(path_for: PathFor, text: String) -> TypedPath {
        TypedPath {
            path_for,
            text,
            problem: None,
        }
    }

    /// Empties the field, for a test that types another path.
    #[cfg(all(test, unix))]
    pub(super) fn clear(&mut self) {
        self.text.clear();
    }
}

impl PathFor {
    fn asks(&self) -> Asks {
        let asks = |title: &str, hint, yes, takes| Asks {
            title: title.into(),
            hint,
            yes,
            takes,
        };
        let folder = |title: &str| {
            let hint = "Type or paste the folder's full path.";
            asks(title, hint, "Use this folder", Takes::Folder)
        };
        match self {
            PathFor::Game(game) => folder(&format!("Choose the {} folder", game.name())),
            PathFor::InstallDir => folder("Choose the folder for kjk's versions"),
            PathFor::KjkFolder => folder("Choose the new place for the kjk folder"),
            PathFor::Library => folder("Choose the new library folder"),
            PathFor::Unpacked => folder("Choose the unpacked mod folder"),
            PathFor::ModFiles | PathFor::ModFolder => asks(
                "Add mod",
                "Type or paste the full path of a mod file or a mod folder.",
                "Add",
                Takes::FileOrFolder,
            ),
            PathFor::Import(_) => asks(
                "Import profile",
                "Type or paste the full path of a .kjkprofile file.",
                "Import",
                Takes::File,
            ),
            PathFor::Export(_) => asks(
                "Export profile",
                "Type or paste the full path for the new .kjkprofile file.",
                "Export",
                Takes::NewFile,
            ),
        }
    }

    /// The path that the launcher goes on with when the player chose `path`,
    /// or why the player has to choose another one. `typed` is whether the
    /// player typed the path. The system's dialog asks before it replaces a
    /// file, and it offers only the right kind of file.
    fn check(&self, path: PathBuf, typed: bool) -> Result<PathBuf, String> {
        match self {
            PathFor::Export(_) => export_path(path, typed),
            PathFor::Import(_) if !super::mods::is_profile_file(&path) => Err(format!(
                "The name of a profile file ends in .{PROFILE_FILE}. Choose such a file."
            )),
            _ => Ok(path),
        }
    }
}

impl Ready {
    /// Whether the player types every path in the launcher's own dialog: in
    /// Couch Mode, under gamescope, which shows no dialog of the system, and
    /// with `KJK_LAUNCHER_TYPE_PATHS=1`.
    pub(super) fn types_paths(&self) -> bool {
        self.couch || self.gamescope || folders::type_paths()
    }

    /// Asks for a path in the system's dialog and goes on with it. When the
    /// player types every path, or when no system dialog opened, the
    /// launcher's own dialog asks for a typed path.
    pub(super) fn choose_path(&mut self, ctx: &egui::Context, path_for: PathFor) {
        let system = !self.types_paths();
        match system.then(|| self.system_dialog(&path_for)).flatten() {
            Some(picked) => {
                let checked: Result<Vec<PathBuf>, String> = (picked.into_iter())
                    .map(|path| path_for.check(path, false))
                    .collect();
                match checked {
                    Ok(paths) => self.paths_chosen(ctx, path_for, paths),
                    Err(why) => self.notice = Some(Notice::Error(why)),
                }
            }
            None => self.type_path(path_for),
        }
    }

    /// Goes on after a press on one of the `folder_buttons`.
    pub(super) fn ask_folder(&mut self, ctx: &egui::Context, path_for: PathFor, ask: Ask) {
        match ask {
            Ask::Choose => self.choose_path(ctx, path_for),
            Ask::Type => self.type_path(path_for),
        }
    }

    /// What the player picked in the system's dialog. The answer is empty
    /// after Cancel, and `None` when no dialog opened.
    fn system_dialog(&mut self, path_for: &PathFor) -> Option<Vec<PathBuf>> {
        if cfg!(test) {
            panic!("a test must not open a window of the system");
        }
        let start = match path_for {
            PathFor::InstallDir => Some(self.paths.versions.clone()),
            PathFor::KjkFolder => (self.paths.kjk_data.as_deref())
                .and_then(std::path::Path::parent)
                .map(std::path::Path::to_path_buf),
            _ => None,
        };
        let mut dialog = rfd::FileDialog::new().set_title(path_for.asks().title);
        if let Some(start) = start {
            dialog = dialog.set_directory(start);
        }
        let profiles = |dialog: rfd::FileDialog| dialog.add_filter("kjk profile", &[PROFILE_FILE]);
        let opened = Instant::now();
        let picked = match path_for {
            PathFor::ModFiles => dialog.add_filter("Mod archives", &KINDS).pick_files(),
            PathFor::Import(_) => profiles(dialog).pick_file().map(|file| vec![file]),
            PathFor::Export(slug) => profiles(dialog)
                .set_file_name(format!("{slug}.{PROFILE_FILE}"))
                .save_file()
                .map(|file| vec![file]),
            _ => dialog.pick_folder().map(|folder| vec![folder]),
        };
        self.drain_stale_pad();
        let shown = picked.is_some() || opened.elapsed() >= NO_DIALOG;
        shown.then(|| picked.unwrap_or_default())
    }

    /// Opens the launcher's dialog for a typed path. For an export it starts
    /// with a name in the player's Downloads folder.
    pub(super) fn type_path(&mut self, path_for: PathFor) {
        let text = match &path_for {
            PathFor::Export(slug) => (dirs::download_dir().or_else(dirs::home_dir))
                .map(|folder| folder.join(format!("{slug}.{PROFILE_FILE}")))
                .map_or_else(String::new, |file| file.display().to_string()),
            _ => String::new(),
        };
        self.typed = Some(TypedPath::new(path_for, text));
    }

    /// Goes on with the paths that the player picked or typed, with the
    /// same checks for both. Without a path, nothing happens.
    fn paths_chosen(&mut self, ctx: &egui::Context, path_for: PathFor, paths: Vec<PathBuf>) {
        let Some(path) = paths.first().cloned() else {
            return;
        };
        match path_for {
            PathFor::Game(game) => self.game_folder_chosen(ctx, game, path),
            PathFor::InstallDir => self.install_dir_chosen(path),
            PathFor::KjkFolder => self.kjk_folder_chosen(path),
            PathFor::Library => self.move_library_to(path, false),
            PathFor::ModFiles | PathFor::ModFolder => self.add_files(paths),
            PathFor::Unpacked => self.unpacked_chosen(path),
            PathFor::Import(game) => self.import_profile(game, &path),
            PathFor::Export(slug) => self.export_profile(&slug, &path),
        }
    }

    /// The dialog for a typed path: for a system without file dialogs, such
    /// as the Steam Deck's Gaming Mode, and always in Couch Mode.
    pub(super) fn typed_window(&mut self, ctx: &egui::Context) {
        let pad_ui = self.show_pad_ui();
        let Some(typed) = &mut self.typed else { return };
        let asks = typed.path_for.asks();
        let (mut submit, mut cancel) = (false, false);
        // The field, when the player pressed Enter in it.
        let mut entered = None;
        let escape = dialogs::dialog(ctx, &asks.title, |ui, first| {
            let field = egui::TextEdit::singleline(&mut typed.text)
                .font(theme::font(Text::Mono))
                .desired_width(f32::INFINITY);
            let field = widgets::add_text_edit(ui, field);
            if first {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
                entered = Some(field);
            }
            let keyboard = if pad_ui {
                " Press X (or STEAM + X) for the on-screen keyboard, or Down to reach the buttons."
            } else {
                ""
            };
            widgets::muted(ui, format!("{}{keyboard}", asks.hint));
            if let Some(problem) = &typed.problem {
                ui.label(widgets::text(problem, Text::Body, theme::ERROR));
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                submit |= widgets::primary_button(ui, asks.yes).clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.typed = None;
            return;
        }
        if !submit {
            return;
        }
        let checked = folders::typed_path(&typed.text, dirs::home_dir().as_deref(), asks.takes)
            .and_then(|path| typed.path_for.check(path, true));
        match checked {
            Ok(path) => {
                if let Some(typed) = self.typed.take() {
                    self.paths_chosen(ctx, typed.path_for, vec![path]);
                }
            }
            Err(why) => {
                typed.problem = Some(why);
                // Enter took the focus away. The player corrects the path.
                if let Some(field) = entered {
                    field.request_focus();
                }
            }
        }
    }
}

/// A button that opens the system's folder dialog and, on Linux, a "Type a
/// path" text button beside it. When the player `types` every path, the main
/// button already opens the dialog for a typed path directly. The response is
/// the main button's. Call it in a right-to-left layout.
pub(super) fn folder_buttons(
    ui: &mut egui::Ui,
    label: &str,
    enabled: bool,
    types: bool,
) -> egui::InnerResponse<Option<Ask>> {
    ui.add_enabled_ui(enabled, |ui| {
        let typed = !types
            && cfg!(target_os = "linux")
            && widgets::text_button(ui, "Type a path").clicked();
        let main = widgets::compact_button(ui, label);
        let ask = if main.clicked() {
            Some(Ask::Choose)
        } else {
            typed.then_some(Ask::Type)
        };
        egui::InnerResponse::new(ask, main)
    })
    .inner
}

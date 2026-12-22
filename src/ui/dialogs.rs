//! The dialogs: questions before a change, a typed folder path, and adding
//! a build of the player's own.

use super::*;

/// A line of a question's text.
enum Line {
    /// A sentence in the body style.
    Say(String),
    /// A section label, such as "From".
    Label(&'static str),
    /// A path in the mono style, wrapped at its separators.
    Path(String),
}

type Question = (&'static str, Vec<Line>, &'static str, Option<&'static str>);

fn say(words: impl Into<String>) -> Line {
    Line::Say(words.into())
}

fn path(at: &std::path::Path) -> Line {
    Line::Path(at.display().to_string())
}

impl Ready {
    /// The question before a change: its title, its lines, the words of
    /// its main button and, when there is one, of the other answer.
    fn question(&self, confirm: &Confirm) -> Question {
        match confirm {
            Confirm::Restore(backup) => (
                "Restore a backup",
                vec![
                    say("The saves and settings of kjk are replaced with those in this backup."),
                    Line::Path(backup.file_name().unwrap_or_default().to_string_lossy().into()),
                    say("The launcher backs up the present ones first."),
                    say("Close kjk before you restore."),
                ],
                "Restore",
                None,
            ),
            Confirm::Uninstall(tag) => {
                let freed = self
                    .installed
                    .iter()
                    .find(|i| &i.tag == tag)
                    .and_then(|i| self.sizes.get(&i.dir))
                    .copied()
                    .unwrap_or(0);
                let mut text = vec![
                    say(format!(
                        "{} is deleted from this computer. It frees {}.",
                        release_menu::title(tag),
                        size(freed)
                    )),
                    say("Your saves are not touched."),
                ];
                if self.config.current.as_deref() == Some(tag.as_str()) {
                    text.push(match self.installed.iter().find(|i| &i.tag != tag) {
                        Some(next) => say(format!("Play then starts {}.", release_menu::title(&next.tag))),
                        None => say("No other version is installed."),
                    });
                }
                ("Uninstall a version", text, "Uninstall", None)
            }
            Confirm::DeleteOlder => {
                let older = install::older(&self.installed, &self.config);
                let freed: u64 = older.iter().filter_map(|i| self.sizes.get(&i.dir)).sum();
                let mut text = vec![say(format!(
                    "{} older {} deleted from this computer. This frees {}.",
                    older.len(),
                    if older.len() == 1 { "version is" } else { "versions are" },
                    size(freed)
                ))];
                if let Some(current) = &self.config.current {
                    text.push(say(format!("{} stays installed.", release_menu::title(current))));
                }
                text.push(say("Your saves are not touched."));
                ("Delete older versions", text, "Delete", None)
            }
            Confirm::UseOlder(tag) => (
                "Go back to an older version",
                vec![
                    say(format!(
                        "A save made or opened by a newer version may not load in {}.",
                        release_menu::title(tag)
                    )),
                    say("If a save does not load, restore the backup from before the update in Settings."),
                ],
                "Select it",
                None,
            ),
            Confirm::ChangeFolder(dir) => (
                "Change the install folder",
                vec![
                    say("New versions are installed in this folder."),
                    path(dir),
                    say(format!(
                        "The {} installed versions can move there too. If they stay where they are, the launcher no longer lists them.",
                        self.installed.len()
                    )),
                ],
                "Move them",
                Some("Leave them"),
            ),
            Confirm::MoveKjk(to) => {
                let from = self.paths.kjk_data.clone().unwrap_or_default();
                (
                    "Move the kjk folder",
                    vec![
                        say("Everything in the kjk folder moves to the new folder."),
                        Line::Label("From"),
                        path(&from),
                        Line::Label("To"),
                        path(to),
                        say("Saves, settings, logs, backups and installed versions move with it."),
                        say("Close kjk before you move its folder."),
                    ],
                    "Move",
                    None,
                )
            }
            Confirm::UseKjk(to) => (
                "Use this folder",
                vec![
                    path(to),
                    say("This folder already has kjk files. Use it without moving anything?"),
                ],
                "Use this folder",
                None,
            ),
            Confirm::MoveMissingLibrary { from, to } => (
                "The library is missing",
                vec![
                    say("kjk cannot find the files of your mods in the library folder, so the library did not move. If the folder is on another disk, choose Cancel, connect the disk and move the library again."),
                    Line::Label("Library folder"),
                    path(from),
                    Line::Label("New folder"),
                    path(to),
                    say("If you go on without the files, kjk uses the new folder. The mods in your profiles then miss their files, and kjk pauses them until you add them again."),
                ],
                "Go on without the files",
                None,
            ),
        }
    }

    pub(super) fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm else { return };
        let (title, text, yes, alternative) = self.question(confirm);
        let problem = self.confirm_problem.clone();
        let mut answer = None;
        let escape = dialog(ctx, title, |ui, first| {
            for line in text {
                match line {
                    Line::Say(words) => {
                        ui.label(widgets::text(words, Text::Body, theme::INK));
                    }
                    Line::Label(words) => widgets::section_label(ui, words),
                    Line::Path(words) => widgets::wrapped_mono(ui, &words, theme::INK),
                }
            }
            if let Some(problem) = problem {
                ui.label(widgets::text(problem, Text::Body, theme::ERROR));
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                if main_button(ui, yes, first).clicked() {
                    answer = Some(Some(true));
                }
                if let Some(alternative) = alternative {
                    if widgets::secondary_button(ui, alternative).clicked() {
                        answer = Some(Some(false));
                    }
                }
                if widgets::secondary_button(ui, "Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
        if escape {
            answer = Some(None);
        }
        let Some(answer) = answer else { return };
        let Some(yes) = answer else {
            self.confirm = None;
            self.confirm_problem = None;
            return;
        };
        // While kjk runs, the move waits in its dialog until the player
        // closes kjk and presses Move again.
        if let Some(Confirm::MoveKjk(to)) = &self.confirm {
            if let Err(why) = self.start_kjk_move(ctx, to.clone()) {
                self.confirm_problem = Some(why);
                return;
            }
        }
        let confirm = self.confirm.take().unwrap();
        self.confirm_problem = None;
        match confirm {
            Confirm::Restore(path) => {
                self.notice = Some(match backup::restore(&self.paths, &path) {
                    Ok(_) => {
                        Notice::Info("Restored. The saves from before are in a new backup.".into())
                    }
                    Err(e) => Notice::Error(e),
                });
            }
            Confirm::Uninstall(tag) => {
                // The service of the selected version runs from its folder.
                if self.config.current.as_deref() == Some(tag.as_str()) {
                    self.service.shut_down();
                }
                self.service.wait_for_the_end();
                self.notice = Some(match install::remove(&self.paths, &mut self.config, &tag) {
                    Ok(()) => Notice::Info(format!("Uninstalled {}.", release_menu::title(&tag))),
                    Err(e) => Notice::Error(e),
                });
                self.save();
            }
            Confirm::DeleteOlder => {
                self.service.wait_for_the_end();
                let removed = install::delete_older(&self.paths, &self.config);
                self.notice = Some(Notice::Info(match removed.len() {
                    0 => "No version was deleted. Close kjk and try again.".to_string(),
                    1 => "Deleted 1 older version.".to_string(),
                    n => format!("Deleted {n} older versions."),
                }));
                self.save();
            }
            Confirm::UseOlder(tag) => {
                self.config.current = Some(tag);
                self.save();
            }
            // Started above.
            Confirm::MoveKjk(_) => {}
            Confirm::UseKjk(to) => self.use_kjk_folder(to),
            Confirm::MoveMissingLibrary { to, .. } => self.move_library_to(to, true),
            Confirm::ChangeFolder(dir) => {
                if yes {
                    self.start_move(ctx, dir);
                } else {
                    self.set_install_dir(dir);
                }
            }
        }
        self.refresh();
    }

    /// The dialog for a typed folder path: for a system without a folder
    /// dialog, such as the Steam Deck's Gaming Mode, and always in Couch Mode.
    pub(super) fn typed_window(&mut self, ctx: &egui::Context) {
        let pad_ui = self.show_pad_ui();
        let Some(typed) = &mut self.typed else { return };
        let (mut submit, mut cancel) = (false, false);
        let escape = dialog(ctx, &typed.folder_for.title(), |ui, first| {
            let field = egui::TextEdit::singleline(&mut typed.text)
                .font(theme::font(Text::Mono))
                .desired_width(f32::INFINITY);
            let field = widgets::add_text_edit(ui, field);
            if first {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
            }
            if pad_ui {
                widgets::muted(
                    ui,
                    "Type or paste the folder's full path. Press X (or STEAM + X) for the on-screen keyboard, or Down to reach the buttons.",
                );
            } else {
                widgets::muted(ui, "Type or paste the folder's full path.");
            }
            if let Some(problem) = &typed.problem {
                ui.label(widgets::text(problem, Text::Body, theme::ERROR));
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                submit |= widgets::primary_button(ui, "Use this folder").clicked();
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
        match folders::typed_folder(&typed.text, dirs::home_dir().as_deref()) {
            Ok(folder) => {
                let folder_for = typed.folder_for;
                self.typed = None;
                self.folder_chosen(ctx, folder_for, folder);
            }
            Err(why) => typed.problem = Some(why),
        }
    }
}

impl Ready {
    /// Opens the dialog that adds a build of the player's own.
    pub(super) fn add_build(&mut self) {
        self.clear_error();
        self.adding = Some(AddBuild::new(None));
    }

    /// The dialog that adds a build of the player's own: its program and
    /// the name it is listed by.
    pub(super) fn add_build_window(&mut self, ctx: &egui::Context) {
        let couch = self.couch;
        let pad_ui = self.show_pad_ui();
        let Some(add) = &mut self.adding else { return };
        let (mut submit, mut cancel, mut choose) = (false, false, false);
        let escape = dialog(ctx, "Add your own build", |ui, first| {
            widgets::muted(
                ui,
                "Add a build of kjk that you made yourself or got from someone else. \
                 The launcher starts it where it is. It never copies, changes or deletes it.",
            );
            ui.add_space(theme::SPACE_3);
            widgets::section_label(ui, "Program");
            if couch || folders::type_paths() {
                let field = egui::TextEdit::singleline(&mut add.program)
                    .font(theme::font(Text::Mono))
                    .hint_text(PROGRAM_HINT)
                    .desired_width(f32::INFINITY);
                let field = widgets::add_text_edit(ui, field);
                if first && add.program.is_empty() {
                    field.request_focus();
                }
                if field.changed() {
                    add.suggest();
                }
            } else {
                ui.horizontal(|ui| {
                    let button = widgets::width(ui, CHOOSE, Text::Label) + 2.0 * theme::SPACE_4;
                    let field = egui::TextEdit::singleline(&mut add.program)
                        .font(theme::font(Text::Mono))
                        .hint_text(PROGRAM_HINT)
                        .desired_width(ui.available_width() - button - theme::SPACE_2);
                    if widgets::add_text_edit(ui, field).changed() {
                        add.suggest();
                    }
                    let chooser = widgets::secondary_button(ui, CHOOSE);
                    if first && add.program.is_empty() {
                        chooser.request_focus();
                    }
                    choose = chooser.clicked();
                });
            }
            ui.add_space(theme::SPACE_3);
            widgets::section_label(ui, "Name");
            let name = egui::TextEdit::singleline(&mut add.name)
                .char_limit(crate::own::NAME_MAX)
                .desired_width(f32::INFINITY);
            let name = widgets::add_text_edit(ui, name);
            if name.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit = true;
            }
            if pad_ui {
                widgets::muted(
                    ui,
                    "The Play page and the version menu show the build by this name. Press X for the on-screen keyboard.",
                );
            } else {
                widgets::muted(
                    ui,
                    "The Play page and the version menu show the build by this name.",
                );
            }
            if let Some(problem) = &add.problem {
                ui.label(widgets::text(problem, Text::Body, theme::ERROR));
            }
            ui.add_space(theme::SPACE_3);
            ui.horizontal(|ui| {
                submit |= main_button(ui, "Add", first && !add.program.is_empty()).clicked();
                cancel = widgets::secondary_button(ui, "Cancel").clicked();
            });
        });
        if cancel || escape {
            self.adding = None;
            return;
        }
        if choose {
            let picked = rfd::FileDialog::new()
                .set_title("Choose the kjk program")
                .pick_file();
            self.drain_stale_pad();
            if let (Some(program), Some(add)) = (picked, &mut self.adding) {
                add.set_program(&program);
            }
            return;
        }
        if !submit {
            return;
        }
        let program = PathBuf::from(add.program.trim());
        match crate::own::add(&self.paths, &add.name, &program) {
            Ok(tag) => {
                self.adding = None;
                self.refresh();
                self.choose(tag.clone());
                self.notice = Some(Notice::Info(format!(
                    "Added {}. Play now starts it.",
                    release_menu::title(&tag)
                )));
            }
            Err(why) => add.problem = Some(why),
        }
    }

    /// Takes a build of the player's own off the list. Its files stay.
    pub(super) fn remove_build(&mut self, tag: &str) {
        self.notice = Some(match install::remove(&self.paths, &mut self.config, tag) {
            Ok(()) => Notice::Info(format!(
                "Removed {} from the list. Its files are where they were.",
                release_menu::title(tag)
            )),
            Err(e) => Notice::Error(e),
        });
        self.games = Games::Stale;
        self.save();
        self.refresh();
    }
}

/// The button that opens the system's file dialog for the program.
const CHOOSE: &str = "Choose";

/// What the program's field shows while it is empty.
const PROGRAM_HINT: &str = if cfg!(windows) {
    "The path of kjk.exe"
} else if cfg!(target_os = "macos") {
    "The path of kjk.app or the kjk program"
} else {
    "The path of the kjk program"
};

/// A dialog in the middle of the window: `SURFACE_RAISED`, `RADIUS_LG`
/// corners and a title in the title style, over a `SCRIM`. While it is
/// open, the page behind it takes no clicks, and Tab and the arrow keys
/// move only between the dialog's controls. `add` gets `first`, which is
/// true on the frame the dialog opens (keyed on `title`, so a dialog that
/// replaces another immediately still gets `first == true`). Returns true
/// when Escape closes the dialog.
pub(super) fn dialog(
    ctx: &egui::Context,
    title: &str,
    add: impl FnOnce(&mut egui::Ui, bool),
) -> bool {
    dialog_sized(ctx, title, title, theme::DIALOG_WIDTH, add)
}

/// A dialog `width` wide, such as the 560-pixel add sheet. `kind` names the
/// dialog for egui, so that a dialog that opens over another one, or in its
/// place, puts the focus on its own main control. It stays the same while
/// the dialog is open, also when the title changes.
pub(super) fn dialog_sized(
    ctx: &egui::Context,
    kind: &str,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut egui::Ui, bool),
) -> bool {
    let id = egui::Id::unique("dialog").with(kind);
    let shown_at = id.with("shown at");
    let now = ctx.cumulative_pass_nr();
    let first = ctx.data_mut(|data| {
        let last = data.get_temp::<u64>(shown_at);
        data.insert_temp(shown_at, now);
        last.is_none_or(|last| last + 1 < now)
    });
    let shown = egui::Modal::new(id)
        .backdrop_color(theme::SCRIM)
        .frame(widgets::raised_frame().inner_margin(egui::Margin::same(theme::SPACE_6 as i8)))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.add(egui::Label::new(widgets::text(title, Text::Title, theme::INK)).wrap());
            ui.add_space(theme::SPACE_3);
            add(ui, first);
        });
    nav::set_active_layer(ctx, shown.response.layer_id);
    shown.is_top_modal
        && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// A dialog's main button, which has the focus when the dialog opens.
pub(super) fn main_button(ui: &mut egui::Ui, label: &str, first: bool) -> egui::Response {
    let button = widgets::primary_button(ui, label);
    nav::register(ui, &button, nav::Role::Landing, false);
    if first {
        button.request_focus();
    }
    button
}

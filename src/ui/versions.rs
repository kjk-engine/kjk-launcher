//! The Versions page of Settings: the installed versions, the builds the
//! player added, and the releases on GitHub, one line each.

use super::*;
use std::path::Path;

impl Ready {
    /// Finds the sizes of the installed versions on another thread, once after
    /// each change of them. That walks through all of their files.
    fn measure(&mut self, ctx: &egui::Context) {
        let folders = self.installed.iter().map(|one| one.dir.clone()).collect();
        let key: (Vec<PathBuf>, u64) = (folders, self.refreshed);
        self.sizes.get(ctx, key, |(folders, _)| {
            let sizes = |dir: &PathBuf| (dir.clone(), crate::studio::sizes(dir));
            folders.iter().map(sizes).collect()
        });
    }

    /// The sizes of the version in `dir`, or `None` until the launcher knows
    /// them.
    pub(super) fn sizes_of(&self, dir: &Path) -> Option<Sizes> {
        self.sizes.last()?.get(dir).copied()
    }

    pub(super) fn versions_page(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.label(widgets::text("Versions", Text::Heading, theme::INK_BRIGHT));
            widgets::at_end(ui, egui::Align::Center, |ui| {
                let check = ui.add_enabled_ui(self.checking.is_none(), |ui| {
                    widgets::compact_button(ui, "Check for updates")
                });
                nav::register(ui, &check.inner, nav::Role::Landing, false);
                if check.inner.clicked() {
                    self.check(ctx);
                }
            });
        });
        ui.add_space(theme::SPACE_3);

        self.measure(ctx);
        let installed = self.installed.clone();
        let releases: Vec<Release> = github::installable(&self.releases, self.config.prereleases)
            .into_iter()
            .filter(|r| !installed.iter().any(|i| i.tag == r.tag_name))
            .cloned()
            .collect();
        // The words of each line: tag, date and, when installed, size.
        let words: Vec<Vec<String>> = installed
            .iter()
            .map(|i| {
                // kjk Studio has a line of its own.
                let bytes = self.sizes_of(&i.dir).map(|sizes| sizes.kjk);
                vec![
                    release_menu::shown_tag(&i.tag).to_string(),
                    github::long_date(i.published_at.as_deref()),
                    bytes.map(size).unwrap_or_default(),
                ]
            })
            .chain(releases.iter().map(|r| {
                vec![
                    release_menu::shown_tag(&r.tag_name).to_string(),
                    github::long_date(r.published_at.as_deref()),
                ]
            }))
            .collect();
        let cells: Vec<Vec<widgets::Cell>> = words
            .iter()
            .map(|line| {
                line.iter()
                    .enumerate()
                    .map(|(column, words)| match column {
                        0 => widgets::Cell::new(words, Text::Mono, theme::INK),
                        _ => widgets::Cell::new(words, Text::Body, theme::INK_MUTED),
                    })
                    .collect()
            })
            .collect();
        let starts = widgets::columns(ui, &cells);

        widgets::section_label(ui, "Installed");
        if installed.is_empty() {
            widgets::muted(ui, "No version is installed yet.");
        }
        let current = self.config.current.clone();
        for (version, line) in installed.iter().zip(&cells) {
            widgets::hairline(ui);
            let selected = current.as_deref() == Some(version.tag.as_str());
            let idle = self.job.is_none();
            ui.push_id(("installed", &version.tag), |ui| {
                let line = widgets::list_line(ui, &starts, line, |ui| {
                    if selected {
                        widgets::state_word(ui, "Selected", theme::INK);
                    } else if widgets::compact_button(ui, "Select").clicked() {
                        self.choose(version.tag.clone());
                    }
                    let uninstall =
                        ui.add_enabled_ui(idle, |ui| widgets::compact_button(ui, "Uninstall"));
                    if uninstall.inner.clicked() {
                        self.confirm = Some(Confirm::Uninstall(version.tag.clone()));
                    }
                });
                if version.adopted {
                    line.tip(
                        "This version was unzipped by hand. The launcher never removes it by itself.",
                    );
                }
            });
        }
        widgets::hairline(ui);
        ui.add_space(theme::SPACE_2);
        let older = !install::older(&self.installed, &self.config).is_empty();
        let delete = ui
            .add_enabled_ui(older && self.job.is_none(), |ui| {
                widgets::compact_button(ui, "Delete older versions")
            })
            .inner;
        if delete.clicked() {
            self.confirm = Some(Confirm::DeleteOlder);
        }
        ui.add_space(theme::SPACE_6);
        self.studio_section(ui, ctx);
        ui.add_space(theme::SPACE_6);
        self.own_builds(ui);
        ui.add_space(theme::SPACE_6);

        widgets::section_label(ui, "Available");
        if releases.is_empty() {
            widgets::muted(ui, "GitHub has no other release for this computer.");
        }
        for (release, line) in releases.iter().zip(&cells[installed.len()..]) {
            widgets::hairline(ui);
            let skipped = self.config.skipped.as_deref() == Some(release.tag_name.as_str());
            ui.push_id(("available", &release.tag_name), |ui| {
                widgets::list_line(ui, &starts, line, |ui| {
                    if skipped {
                        widgets::state_word(ui, "Skipped", theme::INK_MUTED);
                    } else if release.prerelease {
                        widgets::state_word(ui, "Pre-release", theme::INK_MUTED);
                    }
                    if !self.gamescope
                        && !release.html_url.is_empty()
                        && widgets::compact_button(ui, "Release notes").clicked()
                    {
                        ctx.open_url(egui::OpenUrl::new_tab(&release.html_url));
                    }
                    let install = ui.add_enabled_ui(self.job.is_none(), |ui| {
                        widgets::compact_button(ui, "Install")
                    });
                    if install.inner.clicked() {
                        let first = self.config.current.is_none();
                        self.start_install(ctx, release.clone(), first);
                    }
                });
            });
        }
        widgets::hairline(ui);
    }
}

impl Ready {
    /// The builds the player added by hand: each one's name and program,
    /// with Remove and Select.
    fn own_builds(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            widgets::section_label(ui, "Your builds");
            widgets::at_end(ui, egui::Align::Center, |ui| {
                if widgets::compact_button(ui, "Add a build").clicked() {
                    self.add_build();
                }
            });
        });
        if self.own.is_empty() {
            widgets::muted(
                ui,
                "Add a build of kjk that you made yourself or got from someone else, \
                 such as a fork. The launcher starts it where it is.",
            );
            return;
        }
        let current = self.config.current.clone();
        let mut removed = None;
        let mut chosen = None;
        let programs = self.own.iter().map(Installed::exe).collect();
        let look = |(programs, _): &(Vec<PathBuf>, u64)| folders::missing(programs);
        let gone = (self.looked.own_gone).get(ui.ctx(), (programs, self.visit), look);
        for build in &self.own {
            widgets::hairline(ui);
            let program = build.exe();
            let selected = current.as_deref() == Some(build.tag.as_str());
            ui.push_id(("own", &build.tag), |ui| {
                widgets::row(
                    ui,
                    |ui| {
                        ui.label(widgets::text(
                            release_menu::title(&build.tag),
                            Text::Mono,
                            theme::INK,
                        ));
                        let gone = gone.is_some_and(|(_, gone)| gone.contains(&program));
                        let color = if gone { theme::ERROR } else { theme::INK_MUTED };
                        widgets::wrapped_mono(ui, &program.display().to_string(), color);
                        if gone {
                            ui.label(widgets::text(
                                "There is no program at this path any more.",
                                Text::Body,
                                theme::ERROR,
                            ));
                        }
                    },
                    |ui| {
                        if selected {
                            widgets::state_word(ui, "Selected", theme::INK);
                        } else if widgets::compact_button(ui, "Select").clicked() {
                            chosen = Some(build.tag.clone());
                        }
                        if widgets::compact_button(ui, "Remove").clicked() {
                            removed = Some(build.tag.clone());
                        }
                    },
                );
            });
        }
        widgets::hairline(ui);
        if let Some(tag) = removed {
            self.remove_build(&tag);
        }
        if let Some(tag) = chosen {
            self.choose(tag);
        }
    }
}

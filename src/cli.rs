//! `kjk-launcher-cli`: the same actions as the window, for scripts and tests.

use crate::backup;
use crate::config::{Config, Paths};
use crate::github::{self, Release};
use crate::install::{self, Progress};
use crate::launch;
use crate::sdk::{self, Offer};
use crate::size::size;
use crate::versions::title;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

const HELP: &str = "\
kjk-launcher-cli <command>

  status              installed versions, and whether an update is offered
  list                releases this computer can install
  install [tag]       install a release (the newest by default) and play it from now on
  use <tag>           play an installed version from now on
  uninstall <tag>     delete an installed version
  folder [path]       show the install folder, or move the installs to another one
  play [-- args]      start the current version, passing args to kjk
  sdk                 whether the current version has the level editor, and whether it is installed
  sdk install [tag]   download and install the level editor of an installed version (the current one by default)
  sdk remove [tag]    delete the level editor of an installed version (the current one by default)
  sdk start           start the level editor of the current version
  backup              back up kjk's saves and settings now
  backups             list backups
  restore <file>      put a backup's saves and settings back
  skip <tag>          do not offer this release again
  unskip              offer the skipped release again
  pin | unpin         stay on the current version, or offer updates again
  prereleases on|off  offer and list pre-releases too
  lighting            the new lighting for KOTOR and KOTOR II, as the current version sees it
  lighting download <k1|tsl>  download and install the new lighting for a game
  lighting remove <k1|tsl>    remove the new lighting of a game
";

pub fn run(args: Vec<String>) -> Result<(), String> {
    let (mut paths, mut config) = crate::config::open()?;
    install::clean_leftovers(&paths);
    let command = args.first().map(String::as_str).unwrap_or("help");
    let arg = args.get(1).map(String::as_str);
    match command {
        "status" | "check" => status(&paths, &config),
        "list" => list(&paths, &config),
        "install" => {
            let releases = releases_noting(&paths);
            let installable = github::installable(&releases, true);
            let release = match arg {
                Some(tag) => installable.into_iter().find(|r| r.tag_name == tag),
                None => github::newest(&github::installable(&releases, config.prereleases)),
            }
            .ok_or("no such release for this computer")?
            .clone();
            if install::find(&paths, &release.tag_name).is_some() {
                config.current = Some(release.tag_name.clone());
                config.save(&paths)?;
                println!(
                    "{} is already installed; Play starts it from now on",
                    release.tag_name
                );
                return Ok(());
            }
            let installed = {
                let paths = paths.clone();
                with_progress(move |progress| install::install(&paths, &release, progress))?
            };
            config.current = Some(installed.tag.clone());
            config.save(&paths)?;
            println!("installed {} in {}", installed.tag, installed.dir.display());
            let has_sdk = releases
                .iter()
                .any(|r| r.tag_name == installed.tag && r.sdk_package().is_some());
            if config.level_editor && has_sdk {
                println!("The level editor for this version is not installed. Run kjk-launcher-cli sdk install to add it.");
            }
            Ok(())
        }
        "use" => {
            let tag = arg.ok_or("which version?")?;
            install::find(&paths, tag).ok_or_else(|| format!("{tag} is not installed"))?;
            config.current = Some(tag.into());
            config.save(&paths)?;
            println!("Play starts {tag} from now on");
            Ok(())
        }
        "remove" | "uninstall" => {
            let tag = arg.ok_or("which version?")?;
            install::remove(&paths, &mut config, tag)?;
            config.save(&paths)?;
            println!(
                "uninstalled {tag}; Play starts {}",
                config.current.as_deref().unwrap_or("nothing")
            );
            Ok(())
        }
        "folder" => {
            let Some(to) = arg else {
                println!("{}", paths.versions.display());
                return Ok(());
            };
            let to = std::path::PathBuf::from(to);
            let versions = install::installed(&paths);
            if let Some(inside) = versions.iter().find(|v| to.starts_with(&v.dir)) {
                return Err(format!(
                    "that folder is inside the install of {}",
                    inside.tag
                ));
            }
            let moved = install::move_installs(&versions, &to, &Progress::default());
            for problem in &moved.problems {
                eprintln!("note: {problem}");
            }
            config.install_dir = Some(to);
            config.save(&paths)?;
            paths.use_install_dir(&config)?;
            println!(
                "moved {} version(s); installing into {} from now on",
                moved.moved,
                paths.versions.display()
            );
            Ok(())
        }
        "play" => {
            let passed: Vec<String> = match args.iter().position(|a| a == "--") {
                Some(at) => args[at + 1..].to_vec(),
                None => args[1..].to_vec(),
            };
            let started = launch::play(&paths, &mut config, &passed)?;
            if let Some(backup) = started.backup {
                println!("backed up the saves to {}", backup.display());
            }
            println!("started kjk {}", started.tag);
            Ok(())
        }
        "backup" => {
            match backup::create(&paths, "manual")? {
                Some(path) => println!("backed up to {}", path.display()),
                None => println!("kjk has no saves or settings yet"),
            }
            Ok(())
        }
        "backups" => {
            for b in backup::list(&paths) {
                println!("{:>8}  {}", size(b.size), b.name);
            }
            Ok(())
        }
        "restore" => {
            let name = arg.ok_or("which backup?")?;
            let path = backup::list(&paths)
                .into_iter()
                .find(|b| b.name == name || b.path.to_string_lossy() == name)
                .ok_or("no such backup")?
                .path;
            let safety = backup::restore(&paths, &path)?;
            println!("restored {name}");
            if let Some(safety) = safety {
                println!("the saves from before are in {}", safety.display());
            }
            Ok(())
        }
        "skip" => {
            config.skipped = Some(arg.ok_or("which release?")?.into());
            config.save(&paths)
        }
        "unskip" => {
            config.skipped = None;
            config.save(&paths)
        }
        "pin" | "unpin" => {
            config.pinned = command == "pin";
            config.save(&paths)
        }
        "prereleases" => {
            config.prereleases = match arg {
                Some("on") => true,
                Some("off") => false,
                _ => return Err("prereleases on|off".into()),
            };
            config.save(&paths)
        }
        "lighting" => lighting(&paths, &config, arg, args.get(2).map(String::as_str)),
        "sdk" => level_editor(&paths, &mut config, arg, args.get(2).map(String::as_str)),
        _ => {
            print!("{HELP}");
            Ok(())
        }
    }
}

fn status(paths: &Paths, config: &Config) -> Result<(), String> {
    let installed = install::installed(paths);
    println!("launcher folder: {}", paths.root.display());
    println!("install folder:  {}", paths.versions.display());
    match &paths.kjk_data {
        Some(dir) => println!("kjk's folder:    {}", dir.display()),
        None => println!("kjk's folder:    (unknown)"),
    }
    println!(
        "current:         {}",
        config.current.as_deref().unwrap_or("(none)")
    );
    println!("pinned:          {}", config.pinned);
    println!("pre-releases:    {}", config.prereleases);
    for version in &installed {
        let note = if version.adopted {
            "found in the folder"
        } else {
            version.date()
        };
        println!(
            "  installed {} ({note}) in {}",
            version.tag,
            version.dir.display()
        );
        if version.sdk().is_some() {
            println!(
                "    with the level editor in {}",
                sdk::folder(&version.dir).display()
            );
        }
    }
    let releases = github::fetch(paths);
    if let Some(problem) = &releases.problem {
        println!("could not check for updates: {problem}");
    }
    let current = config
        .current
        .as_deref()
        .and_then(|tag| installed.iter().find(|i| i.tag == tag))
        .map(|i| i.key());
    if current.is_none() {
        let installable = github::installable(&releases.list, config.prereleases);
        match github::newest(&installable) {
            Some(newest) => println!(
                "no version is installed; the newest is {} ({})",
                crate::versions::number(&newest.tag_name),
                newest.date()
            ),
            None => println!("no version is installed, and no release was found"),
        }
        return Ok(());
    }
    match github::offer(&releases.list, config, current) {
        Some(release) => println!(
            "update offered:  {} ({})",
            crate::versions::number(&release.tag_name),
            release.date()
        ),
        None => println!("no update offered"),
    }
    Ok(())
}

fn list(paths: &Paths, config: &Config) -> Result<(), String> {
    let releases = releases_noting(paths);
    let installed = install::installed(paths);
    for release in github::installable(&releases, config.prereleases) {
        let mut marks = Vec::new();
        if release.prerelease {
            marks.push("pre-release");
        }
        if installed.iter().any(|i| i.tag == release.tag_name) {
            marks.push("installed");
        }
        if config.current.as_deref() == Some(release.tag_name.as_str()) {
            marks.push("current");
        }
        if release.sdk_package().is_some() {
            marks.push("level editor");
        }
        println!(
            "{:<45} {}  {}",
            release.tag_name,
            release.date(),
            marks.join(", ")
        );
    }
    Ok(())
}

/// `lighting [download|remove <game>]`, with the current version's kjk.
fn lighting(
    paths: &Paths,
    config: &Config,
    verb: Option<&str>,
    game: Option<&str>,
) -> Result<(), String> {
    use crate::kjk_report::Game;
    use crate::lighting::{self, Outcome, State, Status};
    let current = config
        .current
        .as_deref()
        .and_then(|tag| install::find(paths, tag))
        .ok_or("no version is installed")?;
    let kjk = current.binary();
    let game = || {
        game.and_then(Game::from_key)
            .filter(|g| lighting::GAMES.contains(g))
            .ok_or("which game? k1 or tsl")
    };
    let releases = || {
        if lighting::source().is_some() {
            return Vec::new();
        }
        releases_noting(paths)
    };
    match verb {
        None | Some("status") => {
            let status = lighting::status(&kjk);
            if status == Status::TooOld {
                println!("{} has no lighting command", current.tag);
                return Ok(());
            }
            let list = releases();
            for game in lighting::GAMES {
                let offers = lighting::available(&list, game);
                let state = status.state(game).cloned().unwrap_or(State::Missing);
                let words = match &state {
                    State::Missing => "not installed".to_string(),
                    State::Installed {
                        areas,
                        archive,
                        exact,
                    } => format!(
                        "installed, {areas} areas, from {archive}{}",
                        if *exact {
                            ", with the second manifest"
                        } else {
                            ""
                        }
                    ),
                    State::Broken(why) => format!("installed but broken: {why}"),
                    State::Failed(why) => format!("unknown: {why}"),
                };
                println!("{}: {words}", game.key());
                match offers.first() {
                    Some(offer) => println!(
                        "  offered: {} from {} ({}){}",
                        offer.zip.name,
                        offer.tag,
                        size(offer.zip.size),
                        if lighting::newer(&state, offer) {
                            ", newer than the installed one"
                        } else {
                            ""
                        }
                    ),
                    None => println!("  no download offered"),
                }
            }
            Ok(())
        }
        Some("download") => {
            let game = game()?;
            let offers = lighting::available(&releases(), game);
            let state = lighting::status(&kjk)
                .state(game)
                .cloned()
                .unwrap_or(State::Missing);
            if let (Some(offer), State::Installed { areas, .. }) = (offers.first(), &state) {
                if lighting::wants_refresh(&state, offer) {
                    match lighting::refresh(&kjk, offer, &paths.downloads) {
                        Ok(true) => {
                            println!(
                                "The new lighting for {} is updated without a new download. kjk now checks each area one lightmap at a time.",
                                game.name()
                            );
                            return Ok(());
                        }
                        Ok(false) => {}
                        Err(e) => eprintln!("note: {e}"),
                    }
                }
                if !lighting::newer(&state, offer) {
                    println!(
                        "The new lighting for {} is already installed, with {areas} areas. There is no newer download.",
                        game.name()
                    );
                    return Ok(());
                }
            }
            let outcome = {
                let (kjk, downloads) = (kjk.clone(), paths.downloads.clone());
                with_progress(move |progress| {
                    lighting::download(&kjk, &offers, &downloads, progress)
                })
            }
            .map_err(|e| {
                format!(
                    "The new lighting for {} was not installed. {e}",
                    game.name()
                )
            })?;
            match outcome {
                Outcome::Installed { areas, check } => {
                    println!(
                        "The new lighting for {} is installed, with {areas} areas. {}",
                        game.name(),
                        lighting::matching_words(&check)
                    );
                    for line in lighting::area_sentences(&check) {
                        println!("  {line}");
                    }
                    for part in check.partial.iter().flatten() {
                        println!(
                            "  {}: {} of its {} lightmaps match",
                            part.area, part.matching, part.lightmaps
                        );
                    }
                    for fall in &check.fall_back {
                        println!("  {}: {}", fall.area, fall.why);
                    }
                    Ok(())
                }
                Outcome::Refused { why } => Err(why),
                Outcome::NeedsNewerKjk => Err("This download of the new lighting needs a newer version of kjk. Update kjk, then try again.".into()),
                Outcome::NeedsNewerDownload => Err(format!(
                    "This version of kjk needs a newer download of the new lighting for {}. There is none yet.",
                    game.name()
                )),
            }
        }
        Some("remove") => {
            let game = game()?;
            if lighting::remove(&kjk, game)? {
                println!("The new lighting for {} is removed.", game.name());
            } else {
                println!(
                    "The new lighting for {} was not installed, so there was nothing to remove.",
                    game.name()
                );
            }
            Ok(())
        }
        Some(other) => Err(format!("lighting {other}? Use download or remove.")),
    }
}

/// Prints `progress` on one line until `finished`.
fn watch(progress: &Progress, finished: impl Fn() -> bool) {
    use std::sync::atomic::Ordering;
    while !finished() {
        let (stage, done, total) = progress.snapshot();
        if stage.is_empty() {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        if progress.items.load(Ordering::Relaxed) {
            eprint!("\r{stage}: {done} / {total}            ");
        } else {
            let percent = (done * 100).checked_div(total).unwrap_or(0);
            eprint!(
                "\r{stage}: {} / {} ({percent}%)   ",
                size(done),
                size(total)
            );
        }
        let _ = std::io::stderr().flush();
        std::thread::sleep(Duration::from_millis(250));
    }
    eprintln!();
}

/// Runs `work` on a thread and prints its progress until it ends.
fn with_progress<T: Send + 'static>(
    work: impl FnOnce(&Progress) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let progress = Arc::new(Progress::default());
    let worker = {
        let progress = progress.clone();
        std::thread::spawn(move || work(&progress))
    };
    watch(&progress, || worker.is_finished());
    worker
        .join()
        .map_err(|_| "the download stopped unexpectedly".to_string())?
}

/// kjk's releases from GitHub, or the last list seen when GitHub cannot be
/// asked (with a note that says why).
fn releases_noting(paths: &Paths) -> Vec<Release> {
    let releases = github::fetch(paths);
    if let Some(problem) = &releases.problem {
        eprintln!("note: {problem}; using the last list seen");
    }
    releases.list
}

/// What `sdk` was asked to do.
enum SdkVerb {
    Status,
    Install,
    Remove,
    Start,
}

/// `sdk [install|remove|start] [tag]`: the level editor of an installed
/// version, the current one when no tag is given.
fn level_editor(
    paths: &Paths,
    config: &mut Config,
    verb: Option<&str>,
    tag: Option<&str>,
) -> Result<(), String> {
    let verb = match verb {
        None | Some("status") => SdkVerb::Status,
        Some("install") => SdkVerb::Install,
        Some("remove") => SdkVerb::Remove,
        Some("start") => SdkVerb::Start,
        Some(other) => return Err(format!("sdk {other}? Use install, remove or start.")),
    };
    if matches!(verb, SdkVerb::Start) && tag.is_some() {
        return Err("sdk start starts the level editor of the current version. Choose the version with use <tag> first.".into());
    }
    let tag = tag
        .or(config.current.as_deref())
        .ok_or("no version is installed")?
        .to_string();
    let version = install::find(paths, &tag).ok_or_else(|| format!("{tag} is not installed"))?;
    let name = title(&tag);
    let installed_in = |folder: &std::path::Path| {
        format!(
            "The level editor for {name} is installed in {}.",
            folder.display()
        )
    };
    let unlisted = || {
        format!("GitHub does not list {name}, so the launcher cannot tell whether it has a level editor.")
    };
    match verb {
        SdkVerb::Status => {
            let releases = releases_noting(paths);
            match sdk::offer(&version, &releases, config.prereleases) {
                Offer::Installed => println!("{}", installed_in(&sdk::folder(&version.dir))),
                Offer::Download(_, asset) => println!(
                    "The level editor for {name} is not installed. It is {} ({}).",
                    sdk::download(asset),
                    asset.name
                ),
                Offer::None { newer } => {
                    let newer = newer
                        .map(|r| format!(" {} has one.", title(&r.tag_name)))
                        .unwrap_or_default();
                    println!("{name} has no level editor for this computer.{newer}");
                }
                Offer::Unlisted => println!("{}", unlisted()),
                Offer::OwnBuild => println!(
                    "{name} is a build you added yourself. {}",
                    sdk::ONLY_RELEASES
                ),
            }
        }
        SdkVerb::Install => {
            if version.is_own() {
                return Err(sdk::ONLY_RELEASES.into());
            }
            if version.sdk().is_some() {
                println!("The level editor for {name} is already installed.");
                return Ok(());
            }
            let releases = releases_noting(paths);
            let release = sdk::release_of(&version, &releases)
                .ok_or_else(unlisted)?
                .clone();
            let downloads = paths.downloads.clone();
            let folder = with_progress(move |progress| {
                sdk::install(&version, &release, &downloads, progress)
            })
            .map_err(|e| sdk::not_installed(&tag, &e))?;
            config.level_editor = true;
            config.save(paths)?;
            println!("{}", installed_in(&folder));
        }
        SdkVerb::Remove => {
            if sdk::remove(&version)? {
                if !sdk::any_installed(paths) {
                    config.level_editor = false;
                    config.save(paths)?;
                }
                println!("{}", sdk::removed(&tag));
            } else {
                println!("{}", sdk::nothing_to_remove(&tag));
            }
        }
        SdkVerb::Start => {
            if let Some(backup) = launch::level_editor(paths, config)? {
                println!("backed up the saves to {}", backup.display());
            }
            println!("Started the level editor of {name}.");
        }
    }
    Ok(())
}

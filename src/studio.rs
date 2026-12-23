//! kjk Studio, the 3D editor of kjk: where the one of a version is, what a
//! release has for this computer, and installing and removing it. It is in
//! the folder `studio` of its version, which older launchers do not look at.
//! The player's projects are in kjk's folder, so nothing here touches them.

use crate::config::Paths;
use crate::github::{self, compare, Release};
use crate::install::{self, Installed, Progress, PARTIAL, REMOVING};
use crate::launch::Programs;
use crate::lock::lock;
use crate::log;
use crate::versions::title;
use std::cmp::Ordering;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const NAME: &str = "kjk Studio";

/// The folder of kjk Studio in the folder of its version.
const FOLDER: &str = "studio";
/// The kjk Studio of before, until the new one is in its place.
const OLD: &str = "studio.old";
/// The file that a launcher locks while it changes the kjk Studio of a
/// version.
const LOCK: &str = "studio.lock";
/// How long the launcher waits for that lock. A program that a launcher
/// starts at that moment keeps the lock for some milliseconds.
const LOCKED: Duration = Duration::from_millis(500);

fn folder(version: &Installed) -> PathBuf {
    version.dir.join(FOLDER)
}

fn staging(version: &Installed) -> PathBuf {
    version.dir.join(format!("{FOLDER}{PARTIAL}"))
}

/// kjk Studio of one version, as it is on the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The program that can be run with arguments. On macOS it is inside
    /// `kjk Studio.app`.
    pub program: PathBuf,
    /// Whether it is the one that the launcher installed, which it can remove.
    /// A Studio that the player put beside a kjk is not.
    pub installed: bool,
}

/// How many bytes the files of a version have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    /// The kjk Studio that the launcher installed.
    pub studio: u64,
    /// All other files.
    pub kjk: u64,
}

impl Sizes {
    pub fn all(self) -> u64 {
        self.kjk + self.studio
    }
}

/// The sizes of the version in `dir`, from one walk through its files.
pub fn sizes(dir: &Path) -> Sizes {
    let mut sizes = Sizes::default();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let part = if entry.file_name() == FOLDER {
            &mut sizes.studio
        } else {
            &mut sizes.kjk
        };
        *part += install::entry_size(&entry);
    }
    sizes
}

/// The program of kjk Studio in `dir`. A developer's own build has no app on
/// macOS.
fn program_in(dir: &Path) -> Option<PathBuf> {
    let app = dir.join("kjk Studio.app/Contents/MacOS/kjk-studio");
    let plain = dir
        .join("kjk-studio")
        .with_extension(std::env::consts::EXE_EXTENSION);
    let app = cfg!(target_os = "macos").then_some(app);
    app.into_iter()
        .chain([plain])
        .find(|program| program.is_file())
}

/// kjk Studio of `version`, when there is one. A build that the player added
/// has it beside its kjk or in a folder `studio` there.
pub fn find(version: &Installed) -> Option<Found> {
    let beside = || program_in(&version.dir);
    let in_folder = || program_in(&folder(version));
    let found = |installed| move |program| Found { program, installed };
    if version.is_own() {
        return beside().or_else(in_folder).map(found(false));
    }
    (in_folder().map(found(true))).or_else(|| beside().map(found(false)))
}

/// What the launcher knows of the releases on GitHub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    /// It asks GitHub now.
    Asking,
    /// GitHub did not answer.
    Offline,
    /// GitHub answered.
    Listed,
}

/// Where a version without kjk Studio can get one.
#[derive(Debug)]
pub enum Offer<'a> {
    /// The release of the version has it for this computer.
    Download(&'a Release),
    /// The launcher cannot install it, for the reason in this sentence.
    None(String),
}

impl<'a> Offer<'a> {
    /// The offer for `version`, which has no kjk Studio, from the releases in
    /// `list`. `prereleases` is whether the player wants to see those.
    pub fn of(
        version: &Installed,
        list: &'a [Release],
        prereleases: bool,
        known: Known,
    ) -> Offer<'a> {
        let name = title(&version.tag);
        if version.is_own() {
            return Offer::None(format!("The build {name} has no {NAME} in its folder."));
        }
        let published = (list.iter()).find(|r| r.tag_name == version.tag && !r.draft);
        let Some(release) = published else {
            return Offer::None(match known {
                Known::Asking => format!("The launcher is looking for {NAME} on GitHub."),
                Known::Offline => format!(
                    "The launcher cannot reach GitHub, so it cannot look for the {NAME} of {name}."
                ),
                Known::Listed => format!(
                    "GitHub does not list {name}, so the launcher cannot install {NAME} for it."
                ),
            });
        };
        if has_studio(release) {
            return Offer::Download(release);
        }
        let mut newer = github::installable(list, prereleases);
        newer.retain(|other| {
            let (tag, published) = (&release.tag_name, release.published_at.as_deref());
            let date = other.published_at.as_deref();
            has_studio(other) && compare(&other.tag_name, date, tag, published) == Ordering::Greater
        });
        let mut words = format!("{name} has no {NAME} for this computer.");
        if let Some(newest) = github::newest(&newer) {
            words.push_str(&format!(" {} has one.", title(&newest.tag_name)));
        }
        Offer::None(words)
    }
}

/// Whether the launcher can install kjk Studio from `release` on this
/// computer. It installs nothing that it cannot check.
fn has_studio(release: &Release) -> bool {
    release.studio_package().is_some() && release.sums().is_some()
}

/// Downloads the kjk Studio of `release`, checks it, unpacks it beside the
/// folder `studio` of `version`, and gives it that name. An install that
/// fails leaves nothing behind. An error is a sentence for the player, or
/// `CANCELLED`.
pub fn install(
    version: &Installed,
    release: &Release,
    downloads: &Path,
    progress: &Progress,
) -> Result<(), String> {
    there(version)?;
    let package = release.studio_package().ok_or(install::NO_PACKAGE)?;
    let _alone = alone(version)?;
    not_open(version)?;
    let staged = staging(version);
    let done = install::fetch_package(release, package, downloads, &staged, progress)
        .and_then(|()| place(version, &staged, progress));
    if done.is_err() {
        let _ = fs::remove_dir_all(&staged);
        // The download made the folder of a version again that the player
        // uninstalled meanwhile. A folder with files in it stays.
        let _ = fs::remove_dir(&version.dir);
    }
    done
}

/// Moves the unpacked kjk Studio in `staged` to its folder.
fn place(version: &Installed, staged: &Path, progress: &Progress) -> Result<(), String> {
    there(version)?;
    if program_in(staged).is_none() {
        return Err(format!("The package has no {NAME} in it."));
    }
    progress.lock()?;
    // The player can have opened it during the download.
    not_open(version)?;
    replace(&version.dir, staged).map_err(|e| {
        let folder = folder(version);
        format!("The launcher could not replace {}: {e}.", folder.display())
    })
}

/// Lets the folder `staged` take the place of the kjk Studio in `dir`. The
/// old one is deleted only after that. It comes back when the new one cannot
/// take its place.
fn replace(dir: &Path, staged: &Path) -> io::Result<()> {
    settle(dir);
    let (folder, old) = (dir.join(FOLDER), dir.join(OLD));
    if folder.exists() {
        fs::rename(&folder, &old)?;
    }
    let replaced = fs::rename(staged, &folder);
    settle(dir);
    replaced
}

/// Deletes the old kjk Studio in `dir` when there is a new one, and puts it
/// back when there is none.
fn settle(dir: &Path) {
    let (folder, old) = (dir.join(FOLDER), dir.join(OLD));
    if !old.exists() {
        return;
    }
    let settled = if folder.exists() {
        install::delete_folder(&old)
    } else {
        fs::rename(&old, &folder)
    };
    if let Err(e) = settled {
        log::line(format!("studio: {}: {e}", old.display()));
    }
}

/// The lock on the kjk Studio of `version`, or the sentence that another
/// launcher has it. On a disk without locks there is none, and the launcher
/// goes on.
fn alone(version: &Installed) -> Result<Option<File>, String> {
    match lock(&version.dir.join(LOCK), LOCKED) {
        Ok(file) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Err(format!(
            "Another launcher installs or removes the {NAME} of {} now. Wait until it is done, then try again.",
            title(&version.tag)
        )),
        Err(TryLockError::Error(e)) => {
            log::line(format!("studio: no lock in {}: {e}", version.dir.display()));
            Ok(None)
        }
    }
}

/// Removes the kjk Studio that the launcher installed for `version`.
pub fn remove(version: &Installed) -> Result<(), String> {
    if version.is_own() || !folder(version).exists() {
        return Err(format!(
            "The launcher did not install {NAME} for {}.",
            title(&version.tag)
        ));
    }
    let _alone = alone(version)?;
    not_open(version)?;
    let folder = folder(version);
    install::delete_folder(&folder)
        .map_err(|e| format!("The launcher could not delete {}: {e}.", folder.display()))
}

/// An error while a program in the folder of kjk Studio runs. It uses the
/// files there.
fn not_open(version: &Installed) -> Result<(), String> {
    if Programs::now().any_in(&folder(version)) {
        return Err(format!(
            "The {NAME} of {} is open. Close it and the game that it started, then try again.",
            title(&version.tag)
        ));
    }
    Ok(())
}

/// An error when the player uninstalled `version`.
fn there(version: &Installed) -> Result<(), String> {
    if !version.is_own() && install::game_exe(&version.dir).exists() {
        Ok(())
    } else {
        Err(format!("{} is not installed.", title(&version.tag)))
    }
}

/// How old a download is that never ended. Another launcher can still write
/// a newer one.
const LEFT: Duration = Duration::from_secs(60 * 60);

/// Deletes what an install or a removal left that did not end, as when the
/// computer went off. An old kjk Studio comes back when the new one did not
/// take its place.
pub fn clean_leftovers(paths: &Paths) {
    let entries = |dir: &Path| fs::read_dir(dir).into_iter().flatten().flatten();
    let named = |entry: &fs::DirEntry| entry.file_name().to_string_lossy().into_owned();
    let old = |entry: &fs::DirEntry| {
        let changed = entry.metadata().and_then(|about| about.modified()).ok();
        changed.is_some_and(|at| at.elapsed().is_ok_and(|age| age > LEFT))
    };
    for version in entries(&paths.versions) {
        let dir = version.path();
        for entry in entries(&dir) {
            let name = named(&entry);
            if name.starts_with(FOLDER) && name.ends_with(REMOVING) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let partial = dir.join(format!("{FOLDER}{PARTIAL}"));
        if !partial.exists() && !dir.join(OLD).exists() {
            continue;
        }
        // Another launcher that installs kjk Studio now has the lock.
        if let Ok(_alone) = lock(&dir.join(LOCK), LOCKED) {
            settle(&dir);
            let _ = fs::remove_dir_all(partial);
        }
    }
    for entry in entries(&paths.downloads) {
        if named(&entry).starts_with(github::STUDIO) && old(&entry) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::github::tests::{release, with_studio};
    use crate::github::Asset;
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::Ordering as Atomic;
    use std::sync::{mpsc, Arc};

    const TAG: &str = "v0.27.0";

    /// The launcher's folders in a fresh temporary folder, with an installed
    /// version `TAG`.
    fn scratch(name: &str) -> (Paths, Installed) {
        let root =
            std::env::temp_dir().join(format!("kjk-launcher-studio-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let paths = Paths::at(root);
        let version = version_in(&paths, TAG);
        (paths, version)
    }

    /// Installs a kjk with the version `tag`, which has no real program.
    pub(crate) fn version_in(paths: &Paths, tag: &str) -> Installed {
        let dir = paths.versions.join(install::folder_for(tag));
        write(&install::game_binary(&dir), "kjk");
        write(
            &dir.join("kjk-launcher.json"),
            &format!(r#"{{"tag":"{tag}"}}"#),
        );
        install::find(paths, tag).unwrap()
    }

    fn write(file: &Path, words: &str) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, words).unwrap();
    }

    /// Where the package has the program of kjk Studio.
    pub(crate) fn packed_program() -> &'static str {
        if cfg!(windows) {
            "kjk-studio.exe"
        } else if cfg!(target_os = "macos") {
            "kjk Studio.app/Contents/MacOS/kjk-studio"
        } else {
            "kjk-studio"
        }
    }

    /// Puts a kjk Studio in `dir`, whose program has the words `words`.
    pub(crate) fn studio_in(dir: &Path, words: &str) -> PathBuf {
        let program = dir.join(packed_program());
        write(&program, words);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        }
        program
    }

    /// A package with `files` in the folder that a real one has, as a zip or
    /// as a compressed tar.
    fn package(zipped: bool, files: &[(&str, &[u8])]) -> Vec<u8> {
        let inside = |name: &str| format!("kjk-studio-x-{TAG}/{name}");
        if zipped {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, bytes) in files {
                let options = zip::write::SimpleFileOptions::default().unix_permissions(0o755);
                zip.start_file(inside(name), options).unwrap();
                zip.write_all(bytes).unwrap();
            }
            return zip.finish().unwrap().into_inner();
        }
        let fast = flate2::Compression::fast();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), fast));
        for (name, bytes) in files {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_mode(0o755);
            tar.append_data(&mut header, inside(name), *bytes).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    /// The package of kjk Studio with the words `words` in its program.
    fn studio_package(zipped: bool, words: &str) -> Vec<u8> {
        let files = [
            (packed_program(), words.as_bytes()),
            ("data/lights/fittings.toml", b""),
        ];
        package(zipped, &files)
    }

    /// Answers the requests of the launcher as GitHub does, on this computer
    /// only: `sums` for the checksums and `package` for every other file. A
    /// server that stops says so through the channel, and once more when the
    /// launcher closed the connection.
    fn serve(sums: String, package: Vec<u8>, wrong: Wrong) -> (String, mpsc::Receiver<()>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", server.local_addr().unwrap());
        let (tell, stopped) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let wants_sums = request[..n].starts_with(b"GET /SHA256SUMS");
                let body = if wants_sums {
                    sums.as_bytes()
                } else {
                    &package
                };
                let length = body.len();
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body[..length / 2]);
                match wrong {
                    Wrong::NoSums | Wrong::Stops if wants_sums == (wrong == Wrong::NoSums) => {
                        let _ = tell.send(());
                        // This waits until the launcher closes the connection.
                        let _ = stream.read(&mut request);
                        let _ = tell.send(());
                        continue;
                    }
                    Wrong::Slow => std::thread::sleep(Duration::from_millis(700)),
                    _ => {}
                }
                let _ = stream.write_all(&body[length / 2..]);
            }
        });
        (address, stopped)
    }

    /// What is wrong with the download of a release.
    #[derive(Clone, Copy, PartialEq)]
    pub(crate) enum Wrong {
        Nothing,
        /// The checksums are those of other files.
        Checksum,
        /// The checksums do not name the package.
        Unlisted,
        /// The server stops in the middle of the package.
        Stops,
        /// The server stops in the middle of the checksums.
        NoSums,
        /// The server needs a long time for each file, and sends all of it.
        Slow,
        /// The package has no kjk Studio.
        Empty,
    }

    /// The release `TAG` with a kjk Studio that a server on this computer
    /// sends.
    pub(crate) fn served(wrong: Wrong, zipped: bool) -> Release {
        served_by(wrong, zipped).0
    }

    /// As `served`, with the channel of `serve`.
    fn served_by(wrong: Wrong, zipped: bool) -> (Release, mpsc::Receiver<()>) {
        let mut release = with_studio(release(TAG, "2027-01-10T10:00:00Z", false));
        let asset = release.assets.last_mut().unwrap();
        // The launcher tells the two kinds of package apart by their names.
        let mut endings = [".zip", ".tar.gz"];
        if zipped {
            endings.reverse();
        }
        asset.name = asset.name.replace(endings[0], endings[1]);
        let bytes = match wrong {
            Wrong::Empty => package(zipped, &[("README.txt", b"no program")]),
            _ => studio_package(zipped, "new"),
        };
        let hash: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let sums = match wrong {
            Wrong::Checksum => format!("{}  {}\n", "0".repeat(64), asset.name),
            Wrong::Unlisted => format!("{hash}  another-file.zip\n"),
            _ => format!("{hash}  {}\n", asset.name),
        };
        asset.size = bytes.len() as u64;
        let (address, stopped) = serve(sums, bytes, wrong);
        asset.browser_download_url = format!("{address}/package");
        release.assets.push(Asset {
            name: "SHA256SUMS".into(),
            browser_download_url: format!("{address}/SHA256SUMS"),
            size: 0,
        });
        (release, stopped)
    }

    /// The names in `dir`, sorted. The empty file `LOCK` stays for good, so
    /// it is left out.
    pub(crate) fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name != LOCK)
            .collect();
        names.sort();
        names
    }

    #[test]
    fn installs_beside_the_kjk_of_the_same_version_and_removes_it() {
        for zipped in [false, true] {
            let (paths, version) = scratch(&format!("install-{zipped}"));
            assert_eq!(find(&version), None);
            let before = names(&version.dir);
            // The second install puts a new Studio in the place of the first.
            // A slow server is no reason to stop.
            for wrong in [Wrong::Nothing, Wrong::Slow] {
                let release = served(wrong, zipped);
                install(&version, &release, &paths.downloads, &Progress::default()).unwrap();
                let found = find(&version).unwrap();
                assert!(found.program.starts_with(version.dir.join("studio")));
                assert_eq!(fs::read(&found.program).unwrap(), b"new");
                assert!(found.installed);
                let sizes = sizes(&version.dir);
                assert_eq!(sizes.studio, 3);
                assert_eq!(sizes.all(), install::dir_size(&version.dir));
                assert_eq!(names(&version.dir).len(), before.len() + 1);
                assert_eq!(names(&paths.downloads), [""; 0], "the download is deleted");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = fs::metadata(&found.program).unwrap().permissions().mode();
                    assert_eq!(mode & 0o111, 0o111, "the program can start");
                }
            }
            // The launcher lists the same versions as before.
            let versions = install::installed(&paths);
            assert_eq!(versions.len(), 1);
            assert_eq!(versions[0].tag, TAG);

            remove(&version).unwrap();
            assert_eq!(find(&version), None);
            assert_eq!(names(&version.dir), before);
            assert!(remove(&version).is_err());
            let _ = fs::remove_dir_all(&paths.root);
        }
    }

    #[test]
    fn an_install_that_fails_leaves_nothing_and_says_why() {
        for (wrong, why) in [
            (Wrong::Checksum, "does not match its checksum"),
            (Wrong::Unlisted, "cannot check it"),
            (Wrong::Empty, "The package has no kjk Studio in it."),
        ] {
            for before in [None, Some("old")] {
                let (paths, version) = scratch("fails");
                if let Some(words) = before {
                    studio_in(&folder(&version), words);
                }
                let files = names(&version.dir);
                let release = served(wrong, false);
                let failed = install(&version, &release, &paths.downloads, &Progress::default());
                let failed = failed.unwrap_err();
                assert!(failed.contains(why), "{failed}");
                assert_eq!(names(&version.dir), files);
                assert_eq!(names(&paths.downloads), [""; 0]);
                let kept = find(&version).map(|found| fs::read_to_string(found.program).unwrap());
                assert_eq!(kept.as_deref(), before);
                let _ = fs::remove_dir_all(&paths.root);
            }
        }
    }

    #[test]
    fn cancel_ends_a_download_that_the_server_stopped() {
        for wrong in [Wrong::Stops, Wrong::NoSums] {
            let (paths, version) = scratch("cancel");
            let files = names(&version.dir);
            let (release, stopped) = served_by(wrong, false);
            let progress = Arc::new(Progress::default());
            let job = {
                let (version, downloads) = (version.clone(), paths.downloads.clone());
                let progress = progress.clone();
                std::thread::spawn(move || install(&version, &release, &downloads, &progress))
            };
            stopped.recv_timeout(Duration::from_secs(20)).unwrap();
            assert!(!job.is_finished());
            progress.cancel.store(true, Atomic::Relaxed);
            let closed = stopped.recv_timeout(Duration::from_secs(2));
            assert!(closed.is_ok(), "the connection is still open");
            assert_eq!(job.join().unwrap(), Err(install::CANCELLED.to_string()));
            assert_eq!(names(&version.dir), files);
            assert_eq!(names(&paths.downloads), [""; 0]);

            // Cancel right before the last step stops it too.
            let staged = staging(&version);
            studio_in(&staged, "new");
            let stopped = place(&version, &staged, &progress);
            assert_eq!(stopped, Err(install::CANCELLED.to_string()));
            assert_eq!(find(&version), None);
            let _ = fs::remove_dir_all(&paths.root);
        }
    }

    #[test]
    fn only_one_launcher_at_a_time_changes_the_studio_of_a_version() {
        let (paths, version) = scratch("two");
        let program = studio_in(&folder(&version), "old");
        let release = served(Wrong::Nothing, false);
        let again = || install(&version, &release, &paths.downloads, &Progress::default());
        let other = alone(&version).unwrap().unwrap();
        let words = "Another launcher installs or removes the kjk Studio of kjk 0.27.0 now.";
        for refused in [again(), remove(&version)] {
            let refused = refused.unwrap_err();
            assert!(refused.starts_with(words), "{refused}");
        }
        assert_eq!(fs::read(&program).unwrap(), b"old");
        drop(other);
        again().unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"new");
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn the_old_studio_comes_back_when_the_new_one_cannot_take_its_place() {
        let (paths, version) = scratch("back");
        studio_in(&folder(&version), "old");
        let files = names(&version.dir);
        let of = |version| fs::read_to_string(find(version).unwrap().program).unwrap();
        // The new one is not there.
        assert!(replace(&version.dir, &staging(&version)).is_err());
        assert_eq!(
            (of(&version), names(&version.dir)),
            ("old".into(), files.clone())
        );

        // The computer went off before the new one had its place, and then
        // after it had it.
        for (new, stays) in [(None, "old"), (Some("new"), "new")] {
            fs::rename(folder(&version), version.dir.join(OLD)).unwrap();
            if let Some(words) = new {
                studio_in(&folder(&version), words);
            }
            clean_leftovers(&paths);
            assert_eq!(
                (of(&version), names(&version.dir)),
                (stays.into(), files.clone())
            );
        }
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn a_version_that_goes_away_during_the_download_does_not_come_back() {
        let (paths, version) = scratch("gone");
        let staged = staging(&version);
        fs::remove_dir_all(&version.dir).unwrap();
        let release = served(Wrong::Nothing, false);
        let refused = install(&version, &release, &paths.downloads, &Progress::default());
        let why = "kjk 0.27.0 is not installed.";
        assert_eq!(refused.unwrap_err(), why);
        assert!(!version.dir.exists());

        studio_in(&staged, "new");
        let refused = place(&version, &staged, &Progress::default());
        assert_eq!(refused.unwrap_err(), why);
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn a_kjk_that_the_player_added_uses_the_studio_in_its_folder() {
        let (paths, version) = scratch("own");
        let own = Installed {
            program: Some(install::game_exe(&version.dir)),
            ..version.clone()
        };
        assert_eq!(find(&own), None);
        for dir in [folder(&version), version.dir.clone()] {
            let program = studio_in(&dir, "own");
            let found = find(&own).unwrap();
            assert_eq!((found.program, found.installed), (program, false));
            assert!(remove(&own).is_err(), "it is the player's own");
        }
        // The one that the launcher installed comes first for a version.
        assert!(find(&version).unwrap().installed);
        fs::remove_dir_all(folder(&version)).unwrap();
        assert!(!find(&version).unwrap().installed);
        let release = served(Wrong::Nothing, false);
        let refused = install(&own, &release, &paths.downloads, &Progress::default());
        assert!(refused.is_err(), "a build of the player stays as it is");
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn says_which_versions_have_kjk_studio() {
        let (paths, version) = scratch("offers");
        let own = Installed {
            tag: crate::own::tag("my fork"),
            program: Some("/fork/kjk".into()),
            ..version.clone()
        };
        let sums = |mut release: Release| {
            release.assets.push(Asset {
                name: "SHA256SUMS".into(),
                browser_download_url: String::new(),
                size: 0,
            });
            release
        };
        let plain = sums(release(TAG, "2027-01-10T10:00:00Z", false));
        let full = with_studio(plain.clone());
        let unchecked = with_studio(release(TAG, "2027-01-10T10:00:00Z", false));
        let older = with_studio(sums(release("v0.26.9", "2027-02-01T10:00:00Z", false)));
        let newer = with_studio(sums(release("v0.28.0", "2027-02-10T10:00:00Z", false)));
        let next = with_studio(sums(release("v0.29.0-rc.1", "2027-03-01T10:00:00Z", true)));
        let none = "kjk 0.27.0 has no kjk Studio for this computer.";
        let listed = Known::Listed;
        for (version, list, prereleases, known, expected) in [
            (&version, vec![full.clone()], false, listed, None),
            // The list of the last visit is enough.
            (&version, vec![full.clone()], false, Known::Offline, None),
            (&version, vec![plain.clone(), older], false, listed, Some(none.to_string())),
            (&version, vec![unchecked], false, listed, Some(none.to_string())),
            (
                &version,
                vec![next.clone(), newer.clone(), plain.clone()],
                false,
                listed,
                Some(format!("{none} kjk 0.28.0 has one.")),
            ),
            (
                &version,
                vec![next, newer.clone(), plain],
                true,
                listed,
                Some(format!("{none} kjk 0.29.0-rc.1 has one.")),
            ),
            (
                &version,
                vec![newer.clone()],
                false,
                listed,
                Some("GitHub does not list kjk 0.27.0, so the launcher cannot install kjk Studio for it.".into()),
            ),
            (
                &version,
                vec![],
                false,
                Known::Offline,
                Some("The launcher cannot reach GitHub, so it cannot look for the kjk Studio of kjk 0.27.0.".into()),
            ),
            (
                &version,
                vec![],
                false,
                Known::Asking,
                Some("The launcher is looking for kjk Studio on GitHub.".into()),
            ),
            (
                &own,
                vec![full],
                false,
                listed,
                Some("The build my fork has no kjk Studio in its folder.".into()),
            ),
        ] {
            let offered = match Offer::of(version, &list, prereleases, known) {
                Offer::Download(release) => {
                    assert_eq!(release.tag_name, TAG);
                    None
                }
                Offer::None(why) => Some(why),
            };
            assert_eq!(offered, expected);
        }
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[cfg(unix)]
    #[test]
    fn files_of_a_program_that_runs_stay() {
        use crate::launch::tests::game_at;
        let (paths, version) = scratch("runs");
        let other = version_in(&paths, "v0.26.0");
        studio_in(&folder(&version), "old");
        // The launcher says so before the download, which would fail here.
        let release = served(Wrong::Checksum, false);
        let config = crate::config::Config {
            current: Some(other.tag.clone()),
            ..Default::default()
        };
        // A kjk that Studio started has its files there too.
        let mut running = game_at(&folder(&version));
        let open = "The kjk Studio of kjk 0.27.0 is open.";
        let again = install(&version, &release, &paths.downloads, &Progress::default());
        // This one opened during the download.
        let staged = staging(&version);
        studio_in(&staged, "new");
        let placed = place(&version, &staged, &Progress::default());
        fs::remove_dir_all(&staged).unwrap();
        for refused in [remove(&version), again, placed] {
            let refused = refused.unwrap_err();
            assert!(refused.contains(open), "{refused}");
        }
        let refused = install::uninstall(&paths, TAG).unwrap_err();
        assert!(refused.contains("A program of kjk 0.27.0 is open."));
        assert_eq!(install::delete_older(&paths, &config), (0, 1));
        let to = paths.root.join("moved");
        let versions = install::installed(&paths);
        let moved = install::move_installs(&versions, &to, &Progress::default());
        assert_eq!((moved.moved, moved.problems.len()), (1, 1));
        assert!(moved.problems[0].contains("kjk 0.27.0 is open"));
        assert_eq!(fs::read(find(&version).unwrap().program).unwrap(), b"old");
        let mut left = names(&version.dir);
        left.retain(|name| name.starts_with(FOLDER));
        assert_eq!(left, [FOLDER], "nothing of the refused installs stays");

        running.end();
        install::uninstall(&paths, TAG).unwrap();
        assert!(!version.dir.exists(), "its kjk Studio goes with it");
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn cleans_what_an_earlier_run_left() {
        let (paths, version) = scratch("left");
        studio_in(&folder(&version), "stays");
        let old = std::time::SystemTime::now() - 2 * LEFT;
        let (now, before) = (None, Some(old));
        // Another launcher installs kjk Studio.
        let other = alone(&version).unwrap();
        let mut cases = Vec::new();
        for (place, name, changed, stays) in [
            (&version.dir, "studio.removing", now, false),
            (&version.dir, "studio.2.removing", now, false),
            (&version.dir, "studio.partial", now, true),
            (&version.dir, "saved.removing", now, true),
            (&paths.downloads, "kjk-studio-x.zip.part", now, true),
            (&paths.downloads, "kjk-studio-y.zip.part", before, false),
            (&paths.downloads, "kjk-v0.27.0.zip.part", before, true),
        ] {
            let path = place.join(name);
            if place == &version.dir {
                write(&path.join("file"), "");
            } else {
                write(&path, "");
            }
            if let Some(time) = changed {
                // Windows wants a file that is open for writing.
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(time).unwrap();
            }
            cases.push((path, stays));
        }
        clean_leftovers(&paths);
        for (path, stays) in &cases {
            assert_eq!(path.exists(), *stays, "{}", path.display());
        }
        drop(other);
        clean_leftovers(&paths);
        assert!(!staging(&version).exists());
        assert!(find(&version).is_some());
        let _ = fs::remove_dir_all(&paths.root);
    }
}

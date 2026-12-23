//! Installed versions, each in its own folder under `versions/`, and
//! installing one: download, check against `SHA256SUMS`, unpack into a folder
//! beside the old one, then let it take the place (`place.rs`).

use crate::config::{file_safe, Config, Paths};
use crate::folders::not_while_drawing;
use crate::github::{self, compare, Asset, Release};
use crate::launch::Programs;
use crate::place::{self, Place};
use crate::unpack;
use crate::versions::title;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const META: &str = "kjk-launcher.json";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Installed {
    pub tag: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub installed_at: String,
    #[serde(skip)]
    pub dir: PathBuf,
    /// Found in the install folder without the launcher's file (unzipped
    /// by hand); never removed by itself.
    #[serde(skip)]
    pub adopted: bool,
    /// The program of a build the player added by hand (`own.rs`), which
    /// stays where it is. `None` for a version in the install folder.
    #[serde(skip)]
    pub program: Option<PathBuf>,
}

impl Installed {
    pub fn date(&self) -> &str {
        github::date(self.published_at.as_deref())
    }

    pub fn key(&self) -> (&str, Option<&str>) {
        (&self.tag, self.published_at.as_deref())
    }

    /// Whether the player added this build by hand.
    pub fn is_own(&self) -> bool {
        self.program.is_some()
    }

    /// The game to start: `game_exe` of the folder, or the program of a
    /// build the player added.
    pub fn exe(&self) -> PathBuf {
        self.program.clone().unwrap_or_else(|| game_exe(&self.dir))
    }

    /// The program that can be run with arguments: `game_binary` of the
    /// folder, or the program of a build the player added (inside it, when
    /// it is an app bundle).
    pub fn binary(&self) -> PathBuf {
        match &self.program {
            Some(program) if is_app(program) => program.join("Contents").join("MacOS").join("kjk"),
            Some(program) => program.clone(),
            None => game_binary(&self.dir),
        }
    }

    /// The save editor beside the game, when there is one.
    pub fn editor(&self) -> Option<PathBuf> {
        editor_exe(&self.dir)
    }
}

/// Whether `program` is a macOS app bundle, which is started with `open`.
pub fn is_app(program: &Path) -> bool {
    program.extension().is_some_and(|ext| ext == "app")
}

/// A version's folder name: `0.19.0` for `v0.19.0`; other tags as they are.
pub fn folder_for(tag: &str) -> String {
    let bare = tag
        .strip_prefix('v')
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    file_safe(bare.unwrap_or(tag))
}

/// The tag a hand-made folder stands for: `0.18.0`, `v0.18.0` and
/// `kjk-v0.18.0-windows-x86_64` are all `v0.18.0`.
fn tag_from_folder(name: &str) -> String {
    let name = name.strip_prefix("kjk-").unwrap_or(name);
    let platform = github::package_suffix().split('.').next().unwrap_or("");
    let name = name.strip_suffix(platform).unwrap_or(name);
    if name.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{name}")
    } else {
        name.to_string()
    }
}

/// Installed versions in the install folder, newest first.
pub fn installed(paths: &Paths) -> Vec<Installed> {
    let mut found: Vec<Installed> = fs::read_dir(&paths.versions)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| !place::is_helper(&entry.file_name().to_string_lossy()))
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|entry| {
            let dir = entry.path();
            match fs::read_to_string(dir.join(META)) {
                Ok(text) => {
                    let mut meta: Installed = serde_json::from_str(&text).ok()?;
                    meta.dir = dir;
                    Some(meta)
                }
                Err(_) if game_exe(&dir).exists() => Some(Installed {
                    tag: tag_from_folder(&entry.file_name().to_string_lossy()),
                    published_at: None,
                    prerelease: false,
                    installed_at: String::new(),
                    dir,
                    adopted: true,
                    program: None,
                }),
                Err(_) => None,
            }
        })
        .collect();
    found.sort_by(|a, b| {
        compare(
            &b.tag,
            b.published_at.as_deref(),
            &a.tag,
            a.published_at.as_deref(),
        )
    });
    found.dedup_by(|a, b| a.tag == b.tag);
    found
}

/// Bytes in a folder and everything under it.
pub fn dir_size(dir: &Path) -> u64 {
    not_while_drawing();
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    entries.map(|entry| entry_size(&entry)).sum()
}

/// Bytes in a file, or in a folder and everything under it.
pub fn entry_size(entry: &fs::DirEntry) -> u64 {
    match entry.file_type() {
        Ok(kind) if kind.is_dir() => dir_size(&entry.path()),
        _ => entry.metadata().map_or(0, |about| about.len()),
    }
}

/// Deletes what is left of installs, uninstalls and downloads that never
/// ended. A version comes back when the new one did not take its place.
pub fn clean_leftovers(paths: &Paths) {
    crate::lighting::clean_downloads(&paths.downloads);
    let version = |name: &str| Place::of_version(&paths.versions.join(name));
    place::clean(&paths.versions, "", version);
    crate::studio::clean_leftovers(paths);
}

/// The installed version or the build the player added with this tag.
pub fn find(paths: &Paths, tag: &str) -> Option<Installed> {
    if crate::own::is_own(tag) {
        return crate::own::installed(paths)
            .into_iter()
            .find(|i| i.tag == tag);
    }
    installed(paths).into_iter().find(|i| i.tag == tag)
}

/// The game in a version's folder (on macOS, the app bundle).
pub fn game_exe(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("kjk.exe")
    } else if cfg!(target_os = "macos") {
        dir.join("kjk.app")
    } else {
        dir.join("kjk")
    }
}

/// The program in a version's folder that can be run with arguments:
/// `kjk.exe`, the program inside `kjk.app` on macOS, or `kjk`.
pub fn game_binary(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        dir.join("kjk.exe")
    } else if cfg!(target_os = "macos") {
        dir.join("kjk.app")
            .join("Contents")
            .join("MacOS")
            .join("kjk")
    } else {
        dir.join("kjk")
    }
}

/// The save editor packed beside the game, when there is one.
pub fn editor_exe(dir: &Path) -> Option<PathBuf> {
    let path = if cfg!(windows) {
        dir.join("kjk-save-editor.exe")
    } else if cfg!(target_os = "macos") {
        dir.join("kjk Save Editor.app")
    } else {
        dir.join("kjk-save-editor")
    };
    path.exists().then_some(path)
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
    /// While set, the progress counts areas or files, not bytes.
    pub items: AtomicBool,
    /// While set, the step cannot be stopped, so Cancel is hidden.
    pub locked: AtomicBool,
    stage: Mutex<String>,
}

impl Progress {
    pub fn stage(&self, text: impl Into<String>) {
        *self.stage.lock().unwrap() = text.into();
    }

    /// An error once the player pressed Cancel.
    pub(crate) fn go_on(&self) -> Result<(), Failure> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(Failure::Cancelled)
        } else {
            Ok(())
        }
    }

    /// Begins the step that cannot be stopped any more, unless the player
    /// pressed Cancel before it.
    pub(crate) fn lock(&self) -> Result<(), String> {
        self.locked.store(true, Ordering::Relaxed);
        self.go_on().map_err(|cancelled| cancelled.to_string())
    }

    pub fn snapshot(&self) -> (String, u64, u64) {
        (
            self.stage.lock().unwrap().clone(),
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }
}

/// Why a release without a package of kjk for this computer is not installed.
pub const NO_PACKAGE: &str = "This release has no package for this computer.";

/// Why a package is not installed that the launcher cannot check.
const CANNOT_CHECK: &str =
    "The release has no checksum for this download, so the launcher cannot check it.";

/// Why a package is not installed whose name leads to another folder.
const BAD_NAME: &str = "The launcher does not accept the name of this download.";

/// Writes `detail` to the log, and answers `player`, what the player reads.
fn failed(player: impl Into<String>, detail: impl std::fmt::Display) -> String {
    let player = player.into();
    crate::log::line(format!("install: {detail}\nthe player reads: {player}"));
    player
}

impl Failure {
    /// What the player reads about a download that failed. It needs `bytes` of
    /// free space.
    pub(crate) fn sentence(&self, bytes: u64) -> String {
        let player = match self {
            Failure::Cancelled => return CANCELLED.into(),
            Failure::Unreachable(_) => {
                "GitHub did not send the download. Check your internet connection, then try again."
                    .into()
            }
            Failure::Interrupted(_) => {
                "The download stopped before it was complete. Check your internet connection, then try again."
                    .into()
            }
            Failure::Write(path, error) if crate::lighting::no_space(error) => format!(
                "There is not enough free space for the download in {}. It needs about {}.",
                path.parent().unwrap_or(path).display(),
                crate::size::size(bytes)
            ),
            Failure::Write(path, error) => {
                format!("The launcher could not write {}: {error}.", path.display())
            }
            Failure::Package(_) => "The launcher cannot unpack this download.".into(),
        };
        failed(player, self)
    }
}

/// Downloads `package` of `release` into `downloads`, checks it against the
/// release's `SHA256SUMS`, and unpacks it into `into`, a fresh folder. The
/// download is deleted afterwards. An error is a sentence for the player, or
/// `CANCELLED`.
pub fn fetch_package(
    release: &Release,
    package: &Asset,
    downloads: &Path,
    into: &Path,
    progress: &Progress,
) -> Result<(), String> {
    if !github::is_file_name(&package.name) {
        return Err(failed(BAD_NAME, format!("refuses {:?}", package.name)));
    }
    let sums = release.sums().ok_or(CANNOT_CHECK)?;

    progress.stage("Reading checksums");
    let (tell, text) = mpsc::sync_channel(1);
    let url = sums.browser_download_url.clone();
    let requests = Requests::new(Some(TEXT));
    let agent = requests.0.clone();
    std::thread::spawn(move || tell.send(text_from(&agent, &url).map_err(Failure::Unreachable)));
    let sums_text = (next_from(&text, progress).and_then(|text| text))
        .map_err(|failure| failure.sentence(package.size))?;
    let expected = expected_hash(&sums_text, &package.name)
        .ok_or_else(|| failed(CANNOT_CHECK, format!("no {} in SHA256SUMS", package.name)))?;

    progress.stage(format!("Downloading {}", package.name));
    fs::create_dir_all(downloads).map_err(|e| format!("{}: {e}", downloads.display()))?;
    let archive = downloads.join(&package.name);
    let part = downloads.join(format!("{}.part", package.name));
    let actual = download(&package.browser_download_url, &part, package.size, progress);
    let actual = match actual {
        Ok(hash) => hash,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(e.sentence(package.size));
        }
    };
    if actual != expected {
        let _ = fs::remove_file(&part);
        return Err(failed(
            "The download does not match its checksum, so the launcher deleted it. Try again later.",
            format!("{}: expected {expected}, got {actual}", package.name),
        ));
    }
    fs::rename(&part, &archive).map_err(|e| format!("{}: {e}", archive.display()))?;

    progress.stage("Unpacking");
    let unpacked = unpack::unpack(&archive, into, progress);
    let _ = fs::remove_file(&archive);
    unpacked.map_err(|failure| failure.sentence(progress.total.load(Ordering::Relaxed)))
}

/// An error while a program from `folder`, which has the version `tag` or
/// its kjk Studio, is open. A program that runs keeps its files.
pub(crate) fn not_open(programs: &Programs, folder: &Path, tag: &str) -> Result<(), String> {
    if programs.game_or_editor_in(folder) {
        Err(format!(
            "A program of {} is open. Close kjk, the save editor and kjk Studio, then try again.",
            title(tag)
        ))
    } else {
        Ok(())
    }
}

/// Installs the kjk of `release`. A version with its name stays until the new
/// one is complete.
pub fn install(paths: &Paths, release: &Release, progress: &Progress) -> Result<Installed, String> {
    let package = release.package().ok_or(NO_PACKAGE)?;
    install_from(paths, release, progress, |new| {
        fetch_package(release, package, &paths.downloads, new, progress)
    })
}

/// As `install`, with the files that `fetch` puts into a new folder.
fn install_from(
    paths: &Paths,
    release: &Release,
    progress: &Progress,
    fetch: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Installed, String> {
    let tag = &release.tag_name;
    let version = Installed {
        tag: tag.clone(),
        published_at: release.published_at.clone(),
        prerelease: release.prerelease,
        installed_at: chrono::Local::now().to_rfc3339(),
        dir: paths.versions.join(folder_for(tag)),
        adopted: false,
        program: None,
    };
    let free = || not_open(&Programs::now(), &version.dir, tag);
    let installed = Place::of_version(&version.dir).install(tag, progress, free, |new| {
        fetch(new)?;
        if !game_exe(new).exists() {
            return Err("The package has no kjk in it.".to_string());
        }
        let about = serde_json::to_vec_pretty(&version).map_err(|e| e.to_string())?;
        let meta = new.join(META);
        write_to_disk(&meta, &about).map_err(|e| format!("{}: {e}", meta.display()))
    });
    progress.stage("Installed");
    installed.map(|()| version)
}

/// Writes the new file `file`, and waits until the disk has it. Without that,
/// the file can be empty when the computer goes off soon after.
fn write_to_disk(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(file)?;
    file.write_all(bytes)?;
    file.sync_all()
}

pub(crate) fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let hash = words.next()?;
        let name = words.next()?.trim_start_matches('*');
        (name == file).then(|| hash.to_ascii_lowercase())
    })
}

/// How long the launcher waits for a short text, such as the checksums.
const TEXT: Duration = Duration::from_secs(30);

pub(crate) fn get_text(url: &str) -> Result<String, String> {
    text_from(&github::agent(Some(TEXT)), url)
}

fn text_from(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| format!("could not download {url} ({e})"))?;
    if response.status().as_u16() != 200 {
        return Err(format!("{url} answered {}", response.status()));
    }
    response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("{url}: {e}"))
}

/// The error of a download that the player stopped.
pub const CANCELLED: &str = "cancelled";

/// Why a download failed.
#[derive(Debug)]
pub enum Failure {
    Cancelled,
    /// Nothing came: the server could not be reached, or it answered with
    /// an error.
    Unreachable(String),
    /// The download stopped part way.
    Interrupted(String),
    /// The file at this path could not be written.
    Write(PathBuf, io::Error),
    /// The package is damaged, or something is in it that the launcher does
    /// not accept.
    Package(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Cancelled => write!(f, "{CANCELLED}"),
            Failure::Unreachable(why) | Failure::Interrupted(why) | Failure::Package(why) => {
                write!(f, "{why}")
            }
            Failure::Write(path, e) => write!(f, "{}: {e}", path.display()),
        }
    }
}

/// The requests of one download. Their connections close as soon as the
/// download is over. A thread that waits for a server that stopped sending
/// ends then too.
struct Requests(ureq::Agent);

impl Requests {
    fn new(limit: Option<Duration>) -> Requests {
        Requests(github::agent(limit))
    }
}

impl Drop for Requests {
    fn drop(&mut self) {
        self.0.clone().shutdown();
    }
}

/// A piece of a file that comes from a server.
enum Piece {
    /// How long the file is, when the server says it.
    Length(Option<u64>),
    Bytes(Vec<u8>),
    End,
}

/// Reads the file at `url` and sends its pieces until nobody takes them.
fn send_pieces(
    agent: &ureq::Agent,
    url: &str,
    to: &mpsc::SyncSender<Result<Piece, Failure>>,
) -> Result<(), Failure> {
    // The other side is gone once the player pressed Cancel.
    let send = |piece| to.send(Ok(piece)).map_err(|_| Failure::Cancelled);
    let mut response = agent
        .get(url)
        .call()
        .map_err(|e| Failure::Unreachable(format!("could not download {url} ({e})")))?;
    if response.status().as_u16() != 200 {
        return Err(Failure::Unreachable(format!(
            "{url} answered {}",
            response.status()
        )));
    }
    let length = response.headers().get("content-length");
    send(Piece::Length(
        length.and_then(|v| v.to_str().ok()?.parse().ok()),
    ))?;
    let mut reader = response.body_mut().as_reader();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let n = reader
            .read(&mut buffer)
            .map_err(|e| Failure::Interrupted(format!("download interrupted ({e})")))?;
        if n == 0 {
            return send(Piece::End);
        }
        send(Piece::Bytes(buffer[..n].to_vec()))?;
    }
}

/// What another thread sends next. A server can stop sending without an
/// end, so this does not wait any more once the player pressed Cancel.
fn next_from<T>(from: &mpsc::Receiver<T>, progress: &Progress) -> Result<T, Failure> {
    loop {
        progress.go_on()?;
        match from.recv_timeout(Duration::from_millis(50)) {
            Ok(value) => return Ok(value),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(Failure::Interrupted("the download ended early".into()))
            }
        }
    }
}

/// Downloads `url` to `to` and returns the file's SHA-256 in hex.
pub(crate) fn download(
    url: &str,
    to: &Path,
    size: u64,
    progress: &Progress,
) -> Result<String, Failure> {
    let (tell, pieces) = mpsc::sync_channel(8);
    // A slow server can need hours, so this has no time limit.
    let requests = Requests::new(None);
    let (agent, from) = (requests.0.clone(), url.to_string());
    std::thread::spawn(move || {
        if let Err(failure) = send_pieces(&agent, &from, &tell) {
            let _ = tell.send(Err(failure));
        }
    });
    let mut file = None;
    let mut hasher = Sha256::new();
    let written = |e| Failure::Write(to.to_path_buf(), e);
    loop {
        match next_from(&pieces, progress)?? {
            Piece::Length(length) => {
                progress
                    .total
                    .store(length.unwrap_or(size), Ordering::Relaxed);
                progress.done.store(0, Ordering::Relaxed);
                file = Some(BufWriter::new(File::create(to).map_err(written)?));
            }
            Piece::Bytes(bytes) => {
                hasher.update(&bytes);
                if let Some(file) = &mut file {
                    file.write_all(&bytes).map_err(written)?;
                }
                progress
                    .done
                    .fetch_add(bytes.len() as u64, Ordering::Relaxed);
            }
            Piece::End => break,
        }
    }
    let mut file = file.ok_or_else(|| Failure::Interrupted("nothing came".into()))?;
    file.flush()
        .map_err(|e| Failure::Write(to.to_path_buf(), e))?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Uninstalls a version and its kjk Studio. It stays while one of its
/// programs is open. The folder is renamed first, which Windows refuses for
/// a program that runs, so a running kjk is never half deleted.
/// A build the player added is only taken off the list; its files stay.
pub fn uninstall(paths: &Paths, tag: &str) -> Result<(), String> {
    if crate::own::is_own(tag) {
        return crate::own::remove(paths, tag);
    }
    let version = find(paths, tag).ok_or_else(|| format!("{} is not installed.", title(tag)))?;
    delete(&Programs::now(), &version)
}

/// Deletes the folder of `version`, unless one of its `programs` is open or
/// another launcher changes its files now.
fn delete(programs: &Programs, version: &Installed) -> Result<(), String> {
    let _alone = Place::of_version(&version.dir).alone(&version.tag)?;
    not_open(programs, &version.dir, &version.tag)?;
    place::delete_folder(&version.dir)
        .map_err(|e| {
            let title = title(&version.tag);
            format!("The launcher could not uninstall {title}: {e}. Close {title} if it is running, then try again.")
        })
}

/// As `uninstall`. When it was the current version, the newest one left
/// becomes current.
pub fn remove(paths: &Paths, config: &mut Config, tag: &str) -> Result<(), String> {
    uninstall(paths, tag)?;
    if config.current.as_deref() == Some(tag) {
        config.current = installed(paths).first().map(|i| i.tag.clone());
    }
    Ok(())
}

/// The installed versions other than the selected one, which "Delete older
/// versions" removes. A version unzipped by hand is never one of them.
pub fn older<'a>(installed: &'a [Installed], config: &Config) -> Vec<&'a Installed> {
    let current = config.current.as_deref();
    (installed.iter())
        .filter(|version| !version.adopted && current != Some(version.tag.as_str()))
        .collect()
}

/// Uninstalls every version `older` lists. Answers how many it deleted, and
/// how many stay because one of their programs is open, or because another
/// launcher changes their files.
pub fn delete_older(paths: &Paths, config: &Config) -> (usize, usize) {
    let programs = Programs::now();
    let installed = installed(paths);
    let older = older(&installed, config);
    let deleted = (older.iter())
        .filter(|version| delete(&programs, version).is_ok())
        .count();
    (deleted, older.len() - deleted)
}

/// What moving the installs to another folder did.
pub struct Moved {
    pub moved: usize,
    pub problems: Vec<String>,
}

/// Moves each installed version's folder into `to` (renamed when on the
/// same drive, else copied and then deleted). A version already in `to`
/// is left where it is, and so is one while its programs are open or another
/// launcher changes its files.
pub fn move_installs(versions: &[Installed], to: &Path, progress: &Progress) -> Moved {
    let mut result = Moved {
        moved: 0,
        problems: Vec::new(),
    };
    if let Err(e) = fs::create_dir_all(to) {
        result.problems.push(format!("{}: {e}", to.display()));
        return result;
    }
    let programs = Programs::now();
    let sizes: Vec<u64> = versions.iter().map(|v| dir_size(&v.dir)).collect();
    progress.total.store(sizes.iter().sum(), Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    for (i, (version, size)) in versions.iter().zip(&sizes).enumerate() {
        progress.stage(format!(
            "Moving {} ({} of {})",
            title(&version.tag),
            i + 1,
            versions.len()
        ));
        let Some(name) = version.dir.file_name() else {
            continue;
        };
        let target = to.join(name);
        let title = title(&version.tag);
        let places = [&version.dir, &target].map(|folder| Place::of_version(folder));
        let locks: Result<Vec<_>, _> =
            (places.iter().map(|place| place.alone(&version.tag))).collect();
        let stays = if locks.is_err() {
            Some(format!(
                "Another launcher changes the files of {title} now, so {title} stays in the old folder"
            ))
        } else if target.exists() {
            Some(format!(
                "{title} is already in the new folder, so the old copy stays where it was"
            ))
        } else if not_open(&programs, &version.dir, &version.tag).is_err() {
            Some(format!(
                "One of the programs of {title} is open, so {title} stays in the old folder"
            ))
        } else {
            None
        };
        if let Some(why) = stays {
            result.problems.push(why);
            progress.done.fetch_add(*size, Ordering::Relaxed);
            continue;
        }
        let moved = fs::rename(&version.dir, &target).or_else(|_| {
            let staging = Place::of_version(&target).partial();
            copy_dir(&version.dir, &staging, progress)
                .and_then(|()| fs::rename(&staging, &target))
                .inspect_err(|_| {
                    let _ = fs::remove_dir_all(&staging);
                })?;
            place::delete_folder(&version.dir)
        });
        match moved {
            Ok(()) => result.moved += 1,
            Err(e) => result.problems.push(format!(
                "The launcher could not move {title}: {e}. Close {title} if it is running, then try again"
            )),
        }
        progress
            .done
            .store(sizes[..=i].iter().sum(), Ordering::Relaxed);
    }
    result
}

fn copy_dir(from: &Path, to: &Path, progress: &Progress) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target, progress)?;
        } else {
            let bytes = fs::copy(entry.path(), &target)?;
            progress.done.fetch_add(bytes, Ordering::Relaxed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::tests::{names, serve_last, version_in, Wrong};
    use std::slice;

    #[test]
    fn reads_sha256sums() {
        let sums = "10d6  kjk-v0.19.0-linux-x86_64.tar.gz\nA4C5  kjk-v0.19.0-windows-x86_64.zip\n";
        assert_eq!(
            expected_hash(sums, "kjk-v0.19.0-windows-x86_64.zip").as_deref(),
            Some("a4c5")
        );
        assert_eq!(expected_hash(sums, "other.zip"), None);
    }

    #[test]
    fn a_package_whose_name_leads_to_another_folder_is_refused() {
        let root = std::env::temp_dir().join(format!("kjk-launcher-name-{}", std::process::id()));
        let release = github::tests::release("v0.27.0", "2027-01-10T10:00:00Z", false);
        let mut package = release.package().unwrap().clone();
        for name in ["../kjk.zip", "in/kjk.zip", r"in\kjk.zip", "C:kjk.zip", ""] {
            package.name = name.into();
            let (downloads, into) = (root.join("downloads"), root.join("into"));
            let progress = Progress::default();
            let refused = fetch_package(&release, &package, &downloads, &into, &progress);
            assert_eq!(refused.unwrap_err(), BAD_NAME, "{name}");
            assert!(!root.exists(), "{name}");
        }
    }

    const TAG: &str = "v0.27.0";

    /// The launcher's folders in a fresh temporary folder, with a version
    /// `TAG` whose program has the words "kjk".
    fn scratch(name: &str) -> (Paths, Installed) {
        let root = std::env::temp_dir().join(format!(
            "kjk-launcher-install-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let paths = Paths::at(root);
        let version = version_in(&paths, TAG);
        (paths, version)
    }

    /// What a server on this computer sends as the kjk of `TAG`.
    fn served(wrong: Wrong) -> Release {
        let mut release = github::tests::release(TAG, "2027-01-10T10:00:00Z", false);
        let program = game_binary(Path::new(""));
        serve_last(&mut release, program.to_str().unwrap(), wrong);
        release
    }

    #[test]
    fn a_new_kjk_takes_the_place_of_the_old_one_only_when_it_is_complete() {
        for (wrong, why) in [
            (Wrong::Checksum, Some("does not match its checksum")),
            (Wrong::Empty, Some("The package has no kjk in it.")),
            (Wrong::Nothing, None),
        ] {
            let (paths, version) = scratch("complete");
            let installed = install(&paths, &served(wrong), &Progress::default());
            assert_eq!(names(&paths.versions), ["0.27.0"]);
            assert_eq!(names(&paths.downloads), [""; 0]);
            let words = fs::read_to_string(version.binary()).unwrap();
            let Some(why) = why else {
                assert_eq!(installed.unwrap().dir, version.dir);
                assert_eq!(words, "new");
                let found = find(&paths, TAG).unwrap();
                assert_eq!(found.date(), "2027-01-10");
                continue;
            };
            let failed = installed.unwrap_err();
            assert!(failed.contains(why), "{failed}");
            assert_eq!(words, "kjk", "the old one stays");
            let _ = fs::remove_dir_all(&paths.root);
        }
    }

    #[test]
    fn only_one_launcher_at_a_time_changes_the_files_of_a_version() {
        let (paths, version) = scratch("two");
        let other = Place::of_version(&version.dir).alone(TAG).unwrap().unwrap();
        let to = paths.root.join("moved");
        let studio = crate::studio::tests::served(Wrong::Nothing, false);
        let (now, downloads) = (Progress::default(), &paths.downloads);
        let words = "Another launcher changes the files of kjk 0.27.0 now";
        let moved = move_installs(slice::from_ref(&version), &to, &now);
        for refused in [
            install(&paths, &served(Wrong::Nothing), &now).unwrap_err(),
            uninstall(&paths, TAG).unwrap_err(),
            crate::studio::install(&version, &studio, downloads, &now).unwrap_err(),
            moved.problems[0].clone(),
        ] {
            assert!(refused.starts_with(words), "{refused}");
        }
        assert_eq!(delete_older(&paths, &Config::default()), (0, 1));
        assert_eq!(fs::read(version.binary()).unwrap(), b"kjk");

        // Another version has a lock of its own.
        version_in(&paths, "v0.26.0");
        uninstall(&paths, "v0.26.0").unwrap();
        drop(other);
        install(&paths, &served(Wrong::Nothing), &now).unwrap();
        assert_eq!(fs::read(version.binary()).unwrap(), b"new");
        let moved = move_installs(slice::from_ref(&version), &to, &now);
        assert_eq!(moved.moved, 1);
        let _ = fs::remove_dir_all(&paths.root);
    }

    /// The program opens during the download.
    #[cfg(unix)]
    #[test]
    fn a_kjk_that_runs_keeps_its_files() {
        let (paths, version) = scratch("runs");
        let release = github::tests::release(TAG, "2027-01-10T10:00:00Z", false);
        let mut running = None;
        let mut again = || {
            install_from(&paths, &release, &Progress::default(), |new| {
                assert!(
                    running.is_none(),
                    "the launcher says so before the download"
                );
                running = Some(crate::launch::tests::game_at(&version.dir));
                fs::create_dir_all(game_binary(new).parent().unwrap()).unwrap();
                fs::write(game_binary(new), "new").map_err(|e| e.to_string())
            })
        };
        for refused in [again(), again()] {
            let refused = refused.unwrap_err();
            assert!(
                refused.contains("A program of kjk 0.27.0 is open."),
                "{refused}"
            );
        }
        assert_eq!(names(&paths.versions), ["0.27.0"]);
        running.unwrap().end();
        let _ = fs::remove_dir_all(&paths.root);
    }

    #[test]
    fn version_folders() {
        assert_eq!(folder_for("v0.19.0"), "0.19.0");
        assert_eq!(folder_for("v0.15.0-md-rc.1"), "0.15.0-md-rc.1");
        assert_eq!(
            folder_for("pre-feat-x-v0.17.0-40-g6d6b576"),
            "pre-feat-x-v0.17.0-40-g6d6b576"
        );
        assert_eq!(tag_from_folder("0.18.0"), "v0.18.0");
        assert_eq!(tag_from_folder("v0.18.0"), "v0.18.0");
        let platform = github::package_suffix().split('.').next().unwrap();
        assert_eq!(
            tag_from_folder(&format!("kjk-v0.18.0{platform}")),
            "v0.18.0"
        );
    }
}

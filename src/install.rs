//! Installed versions, each in its own folder under `versions/`, and
//! installing one: download, check against `SHA256SUMS`, unpack into a
//! `.partial` folder, then rename it into place.

use crate::config::{file_safe, write_atomic, Config, Paths};
use crate::github::{self, compare, Asset, Release};
use crate::launch::Programs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const META: &str = "kjk-launcher.json";
pub(crate) const PARTIAL: &str = ".partial";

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

pub(crate) const REMOVING: &str = ".removing";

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
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            !name.ends_with(PARTIAL) && !name.ends_with(REMOVING)
        })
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
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(t) if t.is_dir() => dir_size(&entry.path()),
            _ => entry.metadata().map_or(0, |m| m.len()),
        })
        .sum()
}

/// Deletes what is left of earlier uninstalls that could not finish, of
/// installs of kjk Studio, and of downloads of the new lighting that never
/// ended.
pub fn clean_leftovers(paths: &Paths) {
    crate::lighting::clean_downloads(&paths.downloads);
    crate::studio::clean_leftovers(paths);
    for entry in fs::read_dir(&paths.versions)
        .into_iter()
        .flatten()
        .flatten()
    {
        if entry.file_name().to_string_lossy().ends_with(REMOVING) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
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
    fn go_on(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }

    /// Begins the step that cannot be stopped any more, unless the player
    /// pressed Cancel before it.
    pub(crate) fn lock(&self) -> Result<(), String> {
        self.locked.store(true, Ordering::Relaxed);
        self.go_on()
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

/// Writes `detail` to the log, and answers `player`, what the player reads.
fn failed(player: impl Into<String>, detail: impl std::fmt::Display) -> String {
    let player = player.into();
    crate::log::line(format!("install: {detail}\nthe player reads: {player}"));
    player
}

impl Failure {
    /// What the player reads about a package of `bytes` that did not come.
    fn sentence(&self, bytes: u64) -> String {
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
    let sums = release.sums().ok_or(CANNOT_CHECK)?;

    progress.stage("Reading checksums");
    let (tell, text) = mpsc::sync_channel(1);
    let url = sums.browser_download_url.clone();
    std::thread::spawn(move || tell.send(get_text(&url).map_err(Failure::Unreachable)));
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
    let unpacked = (|| {
        if into.exists() {
            fs::remove_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
        }
        fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
        if package.name.ends_with(".zip") {
            unzip(&archive, into, progress)
        } else {
            untar_gz(&archive, into, progress)
        }
    })();
    let _ = fs::remove_file(&archive);
    unpacked
}

/// An error while a program from `folder`, which has the version `tag` or
/// its kjk Studio, is open. A program that runs keeps its files.
pub(crate) fn not_open(programs: &Programs, folder: &Path, tag: &str) -> Result<(), String> {
    if programs.game_or_editor_in(folder) {
        Err(format!(
            "A program of {} is open. Close kjk, the save editor and kjk Studio, then try again.",
            crate::versions::title(tag)
        ))
    } else {
        Ok(())
    }
}

pub fn install(paths: &Paths, release: &Release, progress: &Progress) -> Result<Installed, String> {
    let name = folder_for(&release.tag_name);
    let staging = paths.versions.join(format!("{name}{PARTIAL}"));
    let target = paths.versions.join(&name);
    let package = release.package().ok_or(NO_PACKAGE)?;
    let fetched = fetch_package(release, package, &paths.downloads, &staging, progress);
    let unpacked = fetched.and_then(|()| {
        if !game_exe(&staging).exists() {
            return Err("The package has no kjk in it.".to_string());
        }
        progress.lock()?;
        let meta = Installed {
            tag: release.tag_name.clone(),
            published_at: release.published_at.clone(),
            prerelease: release.prerelease,
            installed_at: chrono::Local::now().to_rfc3339(),
            dir: target.clone(),
            adopted: false,
            program: None,
        };
        let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
        write_atomic(&staging.join(META), &json)?;
        if target.exists() {
            not_open(&Programs::now(), &target, &release.tag_name)?;
            delete_folder(&target).map_err(|e| {
                format!("The launcher could not replace {}: {e}.", target.display())
            })?;
        }
        fs::rename(&staging, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        Ok(meta)
    });
    if unpacked.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    progress.stage("Installed");
    unpacked
}

pub(crate) fn expected_hash(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let hash = words.next()?;
        let name = words.next()?.trim_start_matches('*');
        (name == file).then(|| hash.to_ascii_lowercase())
    })
}

pub(crate) fn get_text(url: &str) -> Result<String, String> {
    let mut response = github::agent(Some(std::time::Duration::from_secs(30)))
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
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Cancelled => write!(f, "{CANCELLED}"),
            Failure::Unreachable(why) | Failure::Interrupted(why) => write!(f, "{why}"),
            Failure::Write(path, e) => write!(f, "{}: {e}", path.display()),
        }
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
fn send_pieces(url: &str, to: &mpsc::SyncSender<Result<Piece, Failure>>) -> Result<(), Failure> {
    // The other side is gone once the player pressed Cancel.
    let send = |piece| to.send(Ok(piece)).map_err(|_| Failure::Cancelled);
    let mut response = github::agent(None)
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
        if progress.cancel.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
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
    let from = url.to_string();
    std::thread::spawn(move || {
        if let Err(failure) = send_pieces(&from, &tell) {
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

/// Whether every path sits in one top folder (kjk's packages do:
/// `kjk-v0.19.0-windows-x86_64/kjk.exe`), which is then left out.
fn single_top(paths: &[PathBuf]) -> bool {
    let mut tops = paths.iter().filter_map(|p| p.components().next());
    let Some(first) = tops.next() else {
        return false;
    };
    tops.all(|top| top == first) && paths.iter().any(|p| p.components().count() > 1)
}

fn strip_top(path: &Path) -> Option<PathBuf> {
    let mut components = path.components();
    components.next()?;
    let rest: PathBuf = components.collect();
    (!rest.as_os_str().is_empty()).then_some(rest)
}

/// A relative path with no `..`, root or drive in it.
fn safe(path: &Path) -> bool {
    path.components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn unzip(archive: &Path, dest: &Path, progress: &Progress) -> Result<(), String> {
    let open = || -> Result<zip::ZipArchive<File>, String> {
        let file = File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
        zip::ZipArchive::new(file).map_err(|e| format!("{}: {e}", archive.display()))
    };
    let mut zip = open()?;
    let names: Vec<PathBuf> = (0..zip.len())
        .filter_map(|i| zip.by_index(i).ok()?.enclosed_name())
        .collect();
    let strip = single_top(&names);
    for i in 0..zip.len() {
        progress.go_on()?;
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.enclosed_name().ok_or_else(|| {
            format!(
                "the package has an unsafe path: {}",
                entry.name().unwrap_or_default()
            )
        })?;
        let relative = if strip { strip_top(&name) } else { Some(name) };
        let Some(relative) = relative else { continue };
        let out = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut file = File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        io::copy(&mut entry, &mut file).map_err(|e| format!("{}: {e}", out.display()))?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&out, fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

fn untar_gz(archive: &Path, dest: &Path, progress: &Progress) -> Result<(), String> {
    let open = || -> Result<tar::Archive<flate2::read::GzDecoder<File>>, String> {
        let file = File::open(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
        Ok(tar::Archive::new(flate2::read::GzDecoder::new(file)))
    };
    let names: Vec<PathBuf> = open()?
        .entries()
        .map_err(|e| e.to_string())?
        .filter_map(|entry| Some(entry.ok()?.path().ok()?.into_owned()))
        .collect();
    let strip = single_top(&names);
    let mut tar = open()?;
    for entry in tar.entries().map_err(|e| e.to_string())? {
        progress.go_on()?;
        let mut entry = entry.map_err(|e| e.to_string())?;
        let name = entry.path().map_err(|e| e.to_string())?.into_owned();
        if !safe(&name) {
            return Err(format!(
                "the package has an unsafe path: {}",
                name.display()
            ));
        }
        let relative = if strip { strip_top(&name) } else { Some(name) };
        let Some(relative) = relative else { continue };
        let out = dest.join(relative);
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        entry
            .unpack(&out)
            .map_err(|e| format!("{}: {e}", out.display()))?;
    }
    Ok(())
}

/// Uninstalls a version and its kjk Studio. It stays while one of its
/// programs is open. The folder is renamed first, which Windows refuses for
/// a program that runs, so a running kjk is never half deleted.
/// A build the player added is only taken off the list; its files stay.
pub fn uninstall(paths: &Paths, tag: &str) -> Result<(), String> {
    if crate::own::is_own(tag) {
        return crate::own::remove(paths, tag);
    }
    let version = find(paths, tag).ok_or_else(|| format!("{tag} is not installed"))?;
    not_open(&Programs::now(), &version.dir, tag)?;
    delete_folder(&version.dir)
        .map_err(|e| format!("could not uninstall {tag} (is it running?): {e}"))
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

/// Renames `dir` to a name that ends in `.removing`, and then deletes it.
/// What cannot be deleted now goes when the launcher starts again.
pub(crate) fn delete_folder(dir: &Path) -> io::Result<()> {
    let doomed = removing_name(dir);
    fs::rename(dir, &doomed)?;
    let _ = fs::remove_dir_all(&doomed);
    Ok(())
}

/// `<dir>.removing`, or `<dir>.<n>.removing` while an earlier folder with
/// that name cannot be deleted. Windows keeps the files that a program has
/// open.
fn removing_name(dir: &Path) -> PathBuf {
    let named = |more: String| {
        let mut name = dir.as_os_str().to_owned();
        name.push(more + REMOVING);
        PathBuf::from(name)
    };
    let mut names = std::iter::once(String::new())
        .chain((1..).map(|n| format!(".{n}")))
        .map(named);
    names
        .find(|name| !name.exists() || fs::remove_dir_all(name).is_ok())
        .expect("there is always one more name")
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
/// how many stay because one of their programs is open.
pub fn delete_older(paths: &Paths, config: &Config) -> (usize, usize) {
    let programs = Programs::now();
    let installed = installed(paths);
    let older = older(&installed, config);
    let deleted = (older.iter())
        .filter(|version| not_open(&programs, &version.dir, &version.tag).is_ok())
        .filter(|version| delete_folder(&version.dir).is_ok())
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
/// is left where it is, and so is one while its programs are open.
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
            crate::versions::title(&version.tag),
            i + 1,
            versions.len()
        ));
        let Some(name) = version.dir.file_name() else {
            continue;
        };
        let target = to.join(name);
        let title = crate::versions::title(&version.tag);
        let stays = if target.exists() {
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
            let mut staging = target.as_os_str().to_owned();
            staging.push(PARTIAL);
            let staging = PathBuf::from(staging);
            copy_dir(&version.dir, &staging, progress)
                .and_then(|()| fs::rename(&staging, &target))
                .inspect_err(|_| {
                    let _ = fs::remove_dir_all(&staging);
                })?;
            delete_folder(&version.dir)
        });
        match moved {
            Ok(()) => result.moved += 1,
            Err(e) => result.problems.push(format!(
                "could not move {} (is it running?): {e}",
                version.tag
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
    fn strips_one_top_folder() {
        let names = vec![PathBuf::from("kjk-v1/"), PathBuf::from("kjk-v1/kjk.exe")];
        assert!(single_top(&names));
        assert!(!single_top(&[
            PathBuf::from("kjk.exe"),
            PathBuf::from("README.txt")
        ]));
        assert_eq!(
            strip_top(Path::new("kjk-v1/kjk.exe")),
            Some(PathBuf::from("kjk.exe"))
        );
        assert!(!safe(Path::new("../evil")));
    }

    /// Windows keeps a file that a program has open, and then the folder of
    /// the first removal is still there.
    #[cfg(unix)]
    #[test]
    fn a_removal_that_did_not_end_does_not_stop_the_next_one() {
        use std::os::unix::fs::PermissionsExt;
        let root =
            std::env::temp_dir().join(format!("kjk-launcher-removing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (dir, stuck) = (root.join("studio"), root.join("studio.removing/locked"));
        for folder in [&dir, &stuck] {
            fs::create_dir_all(folder).unwrap();
            fs::write(folder.join("file"), "").unwrap();
        }
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o555)).unwrap();
        let deleted = delete_folder(&dir);
        fs::set_permissions(&stuck, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(deleted.is_ok(), "{deleted:?}");
        assert!(!dir.exists() && stuck.exists());
        let _ = fs::remove_dir_all(&root);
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

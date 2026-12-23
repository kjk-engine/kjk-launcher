//! Where this launcher is, as a path that still starts it later. kjk Studio
//! and Steam start the launcher by this path.
//!
//! Two systems run a program from a place that is gone or closed afterwards:
//! - An AppImage mounts itself in a temporary folder. The file of the
//!   AppImage is the path that works later.
//! - macOS runs an app that came from the internet, and that the player did
//!   not move yet, from a hidden read-only folder with a random name (App
//!   Translocation). The app's own folder is the path that works later.

use crate::config::write_atomic;
use crate::folders::{comparable, same_on_disk};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The file in kjk's folder that names this launcher.
const FILE: &str = "launcher.json";

/// The full path of this launcher, or `None` when the launcher cannot tell
/// which path works later.
pub fn path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let whole = |name: &str| std::env::var_os(name).map(PathBuf::from);
    if let Some(image) = app_image(&exe, whole("APPIMAGE"), whole("APPDIR")) {
        return Some(image);
    }
    if !hidden(&exe) {
        return Some(exe);
    }
    let (shown, from) = mounted(&exe)?;
    original(&exe, &shown, &from).filter(|path| path.is_file())
}

/// Writes into kjk's folder `kjk` where this launcher is, and the program of
/// the selected kjk Studio when there is one. kjk Studio and kjk find both by
/// this file. It stays as it is when it says so already.
///
/// The launcher's own settings `settings` have the same name. They are in the
/// folder `kjk` itself when `KJK_LAUNCHER_HOME` names that folder, also with
/// `..` or a link in the name. Nothing is written then.
pub fn note(kjk: &Path, settings: &Path, studio: Option<&Path>) -> Result<(), String> {
    match path() {
        Some(launcher) => note_as(&launcher, kjk, settings, studio),
        None => Ok(()),
    }
}

fn note_as(
    launcher: &Path,
    kjk: &Path,
    settings: &Path,
    studio: Option<&Path>,
) -> Result<(), String> {
    let file = kjk.join(FILE);
    let same_name = settings.file_name() == file.file_name();
    if same_name && settings.parent().is_some_and(|folder| same(folder, kjk)) {
        return Ok(());
    }
    let known: Option<Map<String, Value>> =
        (fs::read(&file).ok()).and_then(|text| serde_json::from_slice(&text).ok());
    let mut words = known.clone().unwrap_or_default();
    words.insert("path".into(), json!(launcher));
    match studio {
        Some(studio) => words.insert("studio".into(), json!(studio)),
        None => words.remove("studio"),
    };
    if known.as_ref() == Some(&words) {
        return Ok(());
    }
    fs::create_dir_all(kjk).map_err(|e| format!("{}: {e}", kjk.display()))?;
    let text = serde_json::to_vec_pretty(&words).map_err(|e| e.to_string())?;
    write_atomic(&file, &text)
}

/// Whether `a` and `b` are one folder. A folder that does not exist yet has
/// only its name.
fn same(a: &Path, b: &Path) -> bool {
    comparable(a) == comparable(b) || same_on_disk(a, &[b.to_path_buf()]).is_some()
}

/// The file of the AppImage that runs as `exe`. Its start program names the
/// file in `APPIMAGE` and the folder with the mounted files in `APPDIR`. A
/// program that another AppImage started has these variables too, but it is
/// not in that folder.
fn app_image(exe: &Path, image: Option<PathBuf>, dir: Option<PathBuf>) -> Option<PathBuf> {
    let inside = |dir: PathBuf| {
        let real = dir.canonicalize().unwrap_or_else(|_| dir.clone());
        exe.starts_with(dir) || exe.starts_with(real)
    };
    image.filter(|image| image.is_absolute() && dir.is_some_and(inside))
}

/// Whether macOS runs the app of `exe` from its hidden folder.
fn hidden(exe: &Path) -> bool {
    let mut parts = exe.components();
    cfg!(target_os = "macos") && parts.any(|part| part.as_os_str() == "AppTranslocation")
}

/// The path of `exe` in the app's own folder. macOS shows the app `from` in
/// the folder `d` of the hidden folder `shown`.
fn original(exe: &Path, shown: &Path, from: &Path) -> Option<PathBuf> {
    let mut inside = exe.strip_prefix(shown.join("d")).ok()?.components();
    let app = inside.next()?;
    (from.file_name() == Some(app.as_os_str())).then(|| from.join(inside.as_path()))
}

/// The folder in which the system shows the disk of `path`, and what it
/// shows there.
#[cfg(target_os = "macos")]
fn mounted(path: &Path) -> Option<(PathBuf, PathBuf)> {
    use std::ffi::{CStr, CString, OsStr};
    use std::os::unix::ffi::OsStrExt;
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statfs` is a struct of numbers and letters, for which zeros are
    // a value. The call fills it in, and both names end with a zero.
    unsafe {
        let mut about: libc::statfs = std::mem::zeroed();
        if libc::statfs(path.as_ptr(), &mut about) != 0 {
            return None;
        }
        let name = |letters: &[libc::c_char]| {
            let name = CStr::from_ptr(letters.as_ptr());
            PathBuf::from(OsStr::from_bytes(name.to_bytes()))
        };
        Some((name(&about.f_mntonname), name(&about.f_mntfromname)))
    }
}

#[cfg(not(target_os = "macos"))]
fn mounted(_path: &Path) -> Option<(PathBuf, PathBuf)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_image_is_named_by_its_file() {
        let image = "/home/p/Apps/kjk launcher.AppImage";
        let mount = "/tmp/.mount_kjkAb1";
        let exe = "/tmp/.mount_kjkAb1/usr/bin/kjk-launcher";
        for (exe, image, dir, found) in [
            (exe, Some(image), Some(mount), true),
            // Another AppImage, such as a game library, started the launcher.
            ("/opt/kjk/kjk-launcher", Some(image), Some(mount), false),
            (exe, Some(image), None, false),
            (exe, None, Some(mount), false),
        ] {
            let path = |name: &str| std::env::current_dir().unwrap().join(name);
            let known = app_image(&path(exe), image.map(path), dir.map(path));
            assert_eq!(known, image.filter(|_| found).map(path), "{exe}");
        }
    }

    #[test]
    fn a_hidden_app_is_named_by_its_own_folder() {
        let shown = Path::new("/private/var/folders/xy/T/AppTranslocation/0B1C-22");
        let inside = "Contents/MacOS/kjk-launcher";
        let exe = shown.join("d/kjk launcher.app").join(inside);
        let own = Path::new("/Users/p/Downloads/kjk launcher.app");
        assert_eq!(hidden(&exe), cfg!(target_os = "macos"));
        assert!(!hidden(&own.join(inside)));
        assert_eq!(original(&exe, shown, own), Some(own.join(inside)));
        // The system names something else than the app.
        assert_eq!(original(&exe, shown, Path::new("/dev/disk3s5")), None);
        assert_eq!(original(&exe, Path::new("/"), own), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_says_where_a_disk_is_shown() {
        let (shown, _) = mounted(&std::env::current_exe().unwrap()).unwrap();
        assert!(shown.is_dir(), "{shown:?}");
        assert_eq!(mounted(Path::new("/no/such/file")), None);
    }

    #[test]
    fn this_program_is_named_by_its_own_file() {
        assert_eq!(path(), std::env::current_exe().ok());
    }

    #[test]
    fn the_file_names_the_launcher_and_changes_only_with_it() {
        let kjk = std::env::temp_dir().join(format!("kjk-note-{}", std::process::id()));
        let _ = fs::remove_dir_all(&kjk);
        let (file, settings) = (kjk.join(FILE), kjk.join("launcher").join(FILE));
        let (one, two) = (Path::new("/a/kjk-launcher"), Path::new("/b/kjk-launcher"));
        let studio = Path::new("/k/kjk-studio");
        let said = || -> Value { serde_json::from_slice(&fs::read(&file).unwrap()).unwrap() };
        for (launcher, studio, wanted) in [
            (one, None, json!({ "path": one })),
            (two, None, json!({ "path": two })),
            (two, Some(studio), json!({ "path": two, "studio": studio })),
            (two, None, json!({ "path": two })),
        ] {
            note_as(launcher, &kjk, &settings, studio).unwrap();
            assert_eq!(said(), wanted);
            // The same words write nothing.
            let old = fs::File::options().write(true).open(&file).unwrap();
            old.set_modified(std::time::UNIX_EPOCH).unwrap();
            note_as(launcher, &kjk, &settings, studio).unwrap();
            let modified = fs::metadata(&file).unwrap().modified().unwrap();
            assert_eq!(modified, std::time::UNIX_EPOCH);
        }
        // A newer kjk can keep more in the file.
        fs::write(&file, r#"{"path":"/old","more":1}"#).unwrap();
        note_as(one, &kjk, &settings, None).unwrap();
        assert_eq!(said(), json!({ "path": one, "more": 1 }));
        // A damaged file is written again.
        fs::write(&file, "{").unwrap();
        note_as(one, &kjk, &settings, None).unwrap();
        assert_eq!(said(), json!({ "path": one }));
    }

    #[cfg(unix)]
    #[test]
    fn the_settings_of_the_launcher_stay_whatever_name_their_folder_has() {
        let dir = std::env::temp_dir().join(format!("kjk-note-same-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (kjk, link) = (dir.join("kjk"), dir.join("link"));
        fs::create_dir_all(&kjk).unwrap();
        std::os::unix::fs::symlink(&kjk, &link).unwrap();
        let file = kjk.join(FILE);
        for folder in [kjk.clone(), dir.join("other/../kjk"), link] {
            // The launcher writes its settings only after a change of them, so
            // the file does not always exist.
            for settings in [None, Some("{")] {
                let _ = fs::remove_file(&file);
                if let Some(text) = settings {
                    fs::write(&file, text).unwrap();
                }
                let launcher = Path::new("/a/kjk-launcher");
                note_as(launcher, &kjk, &folder.join(FILE), None).unwrap();
                let left = fs::read_to_string(&file).ok();
                assert_eq!(left.as_deref(), settings, "{folder:?}");
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}

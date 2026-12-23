//! Where this launcher is, as a path that still starts it later. kjk Studio
//! and Steam start the launcher by this path.
//!
//! Two systems run a program from a place that is gone or closed afterwards:
//! - An AppImage mounts itself in a temporary folder. The file of the
//!   AppImage is the path that works later.
//! - macOS runs an app that came from the internet, and that the player did
//!   not move yet, from a hidden read-only folder with a random name (App
//!   Translocation). The app's own folder is the path that works later.

use std::path::{Path, PathBuf};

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
}

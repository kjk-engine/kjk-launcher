//! The place of a folder that the launcher installs, which is a version of kjk
//! or the kjk Studio of one. The new files go into a folder beside it. The old
//! folder is deleted only when the new one is in its place. So a player who
//! closes the launcher or loses the power during an install still has the
//! version that worked before.

use crate::install::Progress;
use crate::lock::lock;
use crate::log;
use crate::versions::title;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The end of the name of a folder that gets its files now.
const PARTIAL: &str = ".partial";
/// The end of the name of an old folder, until the new one is in its place.
const REPLACED: &str = ".replaced";
/// The end of the name of a folder that the launcher deletes.
const REMOVING: &str = ".removing";
/// The end of the name of the file that a launcher locks while it changes the
/// files of a version.
const LOCK: &str = ".lock";
/// How long the launcher waits for that lock. A program that a launcher
/// starts at that moment keeps the lock for some milliseconds.
const LOCKED: Duration = Duration::from_millis(500);

/// Whether a folder with this `name` is one that an install or a removal uses,
/// and not a version.
pub(crate) fn is_helper(name: &str) -> bool {
    [PARTIAL, REPLACED, REMOVING]
        .iter()
        .any(|end| name.ends_with(end))
}

/// `path` with `end` after its name.
fn with_end(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    PathBuf::from(name)
}

/// The place of a folder that the launcher installs.
pub(crate) struct Place {
    folder: PathBuf,
    /// The folder of its version. kjk and the kjk Studio of one version have
    /// one lock, because the folder of kjk Studio is in the one of kjk.
    version: PathBuf,
}

impl Place {
    /// The place of the version of kjk in `folder`.
    pub(crate) fn of_version(folder: &Path) -> Place {
        Place {
            folder: folder.to_path_buf(),
            version: folder.to_path_buf(),
        }
    }

    /// The place of the folder `name` in the folder of a version.
    pub(crate) fn inside(version: &Path, name: &str) -> Place {
        Place {
            folder: version.join(name),
            version: version.to_path_buf(),
        }
    }

    /// The folder that has the new files until they are complete.
    pub(crate) fn partial(&self) -> PathBuf {
        with_end(&self.folder, PARTIAL)
    }

    fn replaced(&self) -> PathBuf {
        with_end(&self.folder, REPLACED)
    }

    /// The lock on the files of the version `tag`, or the sentence that
    /// another launcher has it. On a disk without locks there is none, and the
    /// launcher goes on.
    pub(crate) fn alone(&self, tag: &str) -> Result<Option<File>, String> {
        match self.lock() {
            Ok(file) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Err(format!(
                "Another launcher changes the files of {} now. Wait until it is done, then try again.",
                title(tag)
            )),
            Err(TryLockError::Error(e)) => {
                log::line(format!("no lock for {}: {e}", self.version.display()));
                Ok(None)
            }
        }
    }

    fn lock(&self) -> Result<File, TryLockError> {
        if let Some(folder) = self.version.parent() {
            fs::create_dir_all(folder).map_err(TryLockError::Error)?;
        }
        lock(&with_end(&self.version, LOCK), LOCKED)
    }

    /// Installs a new folder here for the version `tag`. `bring` puts its files
    /// into the folder that it gets, and checks them. `free` is an error while
    /// a program in the place is open. An install that fails leaves nothing
    /// behind, and the old folder stays. The error is a sentence for the
    /// player, or `CANCELLED`.
    pub(crate) fn install(
        &self,
        tag: &str,
        progress: &Progress,
        free: impl Fn() -> Result<(), String>,
        bring: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let _alone = self.alone(tag)?;
        free()?;
        let new = self.partial();
        let done = bring(&new).and_then(|()| {
            progress.lock()?;
            // The player can have opened a program during the download.
            free()?;
            self.fill().map_err(|e| {
                let folder = self.folder.display();
                format!("The launcher could not replace {folder}: {e}.")
            })
        });
        if done.is_err() {
            let _ = fs::remove_dir_all(&new);
        }
        done
    }

    /// Lets the folder with the new files take the place. The old one is
    /// deleted only after that. It comes back when the new one cannot take the
    /// place.
    fn fill(&self) -> io::Result<()> {
        self.settle();
        if self.folder.exists() {
            fs::rename(&self.folder, self.replaced())?;
        }
        let filled = fs::rename(self.partial(), &self.folder);
        self.settle();
        filled
    }

    /// Deletes the old folder when there is a new one, and puts it back when
    /// there is none.
    fn settle(&self) {
        let old = self.replaced();
        if !old.exists() {
            return;
        }
        let settled = if self.folder.exists() {
            delete_folder(&old)
        } else {
            fs::rename(&old, &self.folder)
        };
        if let Err(e) = settled {
            log::line(format!("install: {}: {e}", old.display()));
        }
    }
}

/// Deletes what installs and removals in `dir` left that did not end, as when
/// the computer went off. An old folder comes back when the new one did not
/// take its place. `named` is the start of the names of the folders that the
/// launcher installs there, and `place` makes the place of one from its name.
pub(crate) fn clean(dir: &Path, named: &str, place: impl Fn(&str) -> Place) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(named) || !entry.path().is_dir() {
            continue;
        }
        if name.ends_with(REMOVING) {
            let _ = fs::remove_dir_all(entry.path());
        }
        let ends = [PARTIAL, REPLACED];
        let Some(folder) = ends.iter().find_map(|end| name.strip_suffix(end)) else {
            continue;
        };
        let place = place(folder);
        // Another launcher that installs it now has the lock.
        if let Ok(_alone) = place.lock() {
            place.settle();
            let _ = fs::remove_dir_all(place.partial());
        }
    }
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
    let mut names = std::iter::once(String::new())
        .chain((1..).map(|n| format!(".{n}")))
        .map(|number| with_end(dir, &(number + REMOVING)));
    names
        .find(|name| !name.exists() || fs::remove_dir_all(name).is_ok())
        .expect("there is always one more name")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::tests::names;

    /// Puts a folder with one file at `dir`, which has the words `words`.
    fn folder(dir: &Path, words: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("file"), words).unwrap();
    }

    #[test]
    fn the_old_folder_comes_back_when_the_new_one_cannot_take_its_place() {
        let root = std::env::temp_dir().join(format!("kjk-launcher-place-{}", std::process::id()));
        for (dir, name) in [(root.clone(), "0.27.0"), (root.join("0.27.0"), "studio")] {
            let _ = fs::remove_dir_all(&root);
            let place_of = |name: &str| match name {
                "studio" => Place::inside(&dir, name),
                _ => Place::of_version(&dir.join(name)),
            };
            let place = place_of(name);
            let now = || {
                let words = fs::read_to_string(place.folder.join("file")).unwrap();
                (words, names(&dir))
            };
            folder(&place.folder, "old");
            // The new one is not there.
            assert!(place.fill().is_err());
            assert_eq!(now(), ("old".into(), vec![name.to_string()]));

            // The computer went off during the download, before the new folder
            // had the place, and after it had it.
            for (moved, new, stays) in [
                (false, place.partial(), "old"),
                (true, place.partial(), "old"),
                (true, place.folder.clone(), "new"),
            ] {
                folder(&place.folder, "old");
                if moved {
                    fs::rename(&place.folder, place.replaced()).unwrap();
                }
                folder(&new, "new");
                clean(&dir, name, place_of);
                assert_eq!(now(), (stays.into(), vec![name.to_string()]));
            }

            // The launcher that installs it now does all of that itself.
            let other = place.alone("v0.27.0").unwrap();
            folder(&place.partial(), "new");
            clean(&dir, name, place_of);
            assert!(place.partial().exists());
            drop(other);
        }
        let _ = fs::remove_dir_all(&root);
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
}

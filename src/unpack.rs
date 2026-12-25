//! Unpacking the package of a program. A package has only files and folders.
//! The launcher refuses a package with anything else in it, because a
//! symbolic link can lead to a file outside of the package.

use crate::install::{Failure, Progress};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;

/// A file or a folder in a package.
struct Entry {
    path: PathBuf,
    folder: bool,
    /// How many bytes the file has after the unpacking.
    size: u64,
    /// Who can read, write and start the file, on macOS and Linux.
    #[cfg_attr(windows, expect(dead_code))]
    mode: Option<u32>,
}

/// Unpacks `archive` into `into`, a fresh folder. The folder that has
/// everything in a package of kjk, such as `kjk-v0.19.0-windows-x86_64`, is
/// left out. While it writes, `progress` counts the bytes of the files.
pub(crate) fn unpack(archive: &Path, into: &Path, progress: &Progress) -> Result<(), Failure> {
    // The first look writes nothing. It refuses a package that is not safe.
    let (mut paths, mut size) = (Vec::new(), 0);
    each_entry(archive, |entry, _| {
        size += entry.size;
        paths.push(entry.path);
        progress.go_on()
    })?;
    progress.total.store(size, Ordering::Relaxed);
    progress.done.store(0, Ordering::Relaxed);
    let strip = single_top(&paths);

    let written = |e| Failure::Write(into.to_path_buf(), e);
    if into.exists() {
        fs::remove_dir_all(into).map_err(written)?;
    }
    fs::create_dir_all(into).map_err(written)?;
    each_entry(archive, |entry, bytes| {
        let inside = if strip {
            strip_top(&entry.path)
        } else {
            Some(entry.path)
        };
        let Some(inside) = inside else {
            return progress.go_on();
        };
        let out = into.join(inside);
        if entry.folder {
            return fs::create_dir_all(&out).map_err(written);
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(written)?;
        }
        // No file of the package takes the place of another one.
        let mut file = File::create_new(&out).map_err(written)?;
        copy(bytes, &mut file, into, progress)?;
        #[cfg(unix)]
        if let Some(mode) = entry.mode {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(fs::Permissions::from_mode(mode & 0o777));
        }
        // Without this, files can be empty when the computer goes off after
        // the old version is deleted.
        file.sync_all().map_err(written)
    })
}

/// Copies the bytes of one file. A package that cannot be read and a disk
/// that cannot be written are two different failures.
fn copy(
    from: &mut dyn Read,
    to: &mut dyn Write,
    into: &Path,
    progress: &Progress,
) -> Result<(), Failure> {
    let mut buffer = vec![0; 256 * 1024];
    loop {
        progress.go_on()?;
        let n = from.read(&mut buffer).map_err(damaged)?;
        if n == 0 {
            return Ok(());
        }
        to.write_all(&buffer[..n])
            .map_err(|e| Failure::Write(into.to_path_buf(), e))?;
        progress.done.fetch_add(n as u64, Ordering::Relaxed);
    }
}

fn damaged(why: impl std::fmt::Display) -> Failure {
    Failure::Package(format!("the package cannot be read: {why}"))
}

fn refused(what: &str, name: impl std::fmt::Display) -> Failure {
    Failure::Package(format!("the package has {what}: {name}"))
}

/// Calls `each` for everything in `archive`, in its order. It ends with a
/// failure at an entry that is not a file or a folder, and at a path that
/// leads out of the package.
fn each_entry(
    archive: &Path,
    mut each: impl FnMut(Entry, &mut dyn Read) -> Result<(), Failure>,
) -> Result<(), Failure> {
    let file = File::open(archive).map_err(damaged)?;
    let mut each = |entry: Entry, bytes: &mut dyn Read| {
        if safe(&entry.path) {
            each(entry, bytes)
        } else {
            Err(refused("an unsafe path", entry.path.display()))
        }
    };
    if archive.extension().is_some_and(|ext| ext == "zip") {
        let mut zip = zip::ZipArchive::new(file).map_err(damaged)?;
        for i in 0..zip.len() {
            let mut file = zip.by_index(i).map_err(damaged)?;
            let name = file.name().map_err(damaged)?.into_owned();
            let mode = file.unix_mode();
            // A zip has the kind of an entry in the mode. 0 is no kind.
            let kind = mode.map_or(0, |mode| mode & 0o170000);
            if ![0, 0o100000, 0o040000].contains(&kind) {
                return Err(refused("something other than files and folders", name));
            }
            let entry = Entry {
                path: name.into(),
                folder: file.is_dir(),
                size: file.size(),
                mode,
            };
            each(entry, &mut file)?;
        }
        return Ok(());
    }
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in tar.entries().map_err(damaged)? {
        let mut entry = entry.map_err(damaged)?;
        let path = entry.path().map_err(damaged)?.into_owned();
        let kind = entry.header().entry_type();
        // This one is about the whole archive, and names no file.
        if kind.is_pax_global_extensions() {
            continue;
        }
        let file = kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse();
        if !file && !kind.is_dir() {
            return Err(refused(
                "something other than files and folders",
                path.display(),
            ));
        }
        let about = Entry {
            path,
            folder: kind.is_dir(),
            size: entry.size(),
            mode: entry.header().mode().ok(),
        };
        each(about, &mut entry)?;
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;
    use tar::EntryType;
    use zip::write::SimpleFileOptions;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kjk-unpack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    /// A compressed tar with an entry of each of `kinds`. Its name and the
    /// place that it links to are as they are here, also when they are not
    /// safe. A file has the word `new`.
    fn tarred(entries: &[(EntryType, &str, &str)]) -> Vec<u8> {
        let fast = flate2::Compression::fast();
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), fast));
        for (kind, name, link) in entries {
            let bytes: &[u8] = if kind.is_file() { b"new" } else { b"" };
            let mut header = tar::Header::new_gnu();
            let old = header.as_old_mut();
            old.name[..name.len()].copy_from_slice(name.as_bytes());
            old.linkname[..link.len()].copy_from_slice(link.as_bytes());
            header.set_entry_type(*kind);
            header.set_size(bytes.len() as u64);
            header.set_mode(0o4755);
            header.set_cksum();
            tar.append(&header, bytes).unwrap();
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    /// A zip with a file, and with an entry `name` that has the kind of
    /// `mode`.
    fn zipped(name: &str, mode: u32) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default();
        zip.start_file("top/first", options).unwrap();
        zip.write_all(b"new").unwrap();
        if mode == 0o120000 {
            zip.add_symlink(name, "/outside", options).unwrap();
        } else {
            zip.start_file(name, options).unwrap();
            zip.write_all(b"new").unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    /// Unpacks `package` in the folder `root`, which has a folder `outside`.
    fn unpacked(root: &Path, kind: &str, package: &[u8]) -> Result<(), String> {
        let archive = root.join(format!("package.{kind}"));
        fs::write(&archive, package).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("outside/file"), "old").unwrap();
        unpack(&archive, &root.join("into"), &Progress::default()).map_err(|e| e.to_string())
    }

    #[test]
    fn a_package_with_anything_but_files_and_folders_is_refused() {
        let root = scratch("refused");
        let outside = root.join("outside").display().to_string();
        let file = |name| (EntryType::file(), name, "");
        let first = file("top/first");
        let other = "something other than files and folders";
        let path = "an unsafe path";
        for (kind, package, why) in [
            (
                "tar.gz",
                tarred(&[
                    first,
                    (EntryType::symlink(), "top/link", &outside),
                    file("top/link/file"),
                ]),
                other,
            ),
            (
                "tar.gz",
                tarred(&[first, (EntryType::hard_link(), "top/link", "top/first")]),
                other,
            ),
            (
                "tar.gz",
                tarred(&[first, (EntryType::fifo(), "top/pipe", "")]),
                other,
            ),
            (
                "tar.gz",
                tarred(&[first, file("top/../../outside/file")]),
                path,
            ),
            ("tar.gz", tarred(&[first, file("/outside/file")]), path),
            ("zip", zipped("top/link", 0o120000), other),
            ("zip", zipped("top/../../outside/file", 0), path),
        ] {
            let refused = unpacked(&root, kind, &package).unwrap_err();
            assert!(refused.contains(why), "{kind}: {refused}");
            assert!(!root.join("into").exists(), "nothing is unpacked");
            assert_eq!(fs::read(root.join("outside/file")).unwrap(), b"old");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn files_and_folders_are_unpacked_without_the_top_folder() {
        let root = scratch("unpacks");
        let package = tarred(&[
            // This entry is about the archive, and it is no top folder.
            (EntryType::XGlobalHeader, "pax_global_header", ""),
            (EntryType::dir(), "top/", ""),
            (EntryType::dir(), "top/empty/", ""),
            (EntryType::file(), "top/in/file", ""),
        ]);
        unpacked(&root, "tar.gz", &package).unwrap();
        let into = root.join("into");
        assert!(into.join("empty").is_dir());
        assert_eq!(fs::read(into.join("in/file")).unwrap(), b"new");
        assert_eq!(fs::read_dir(&into).unwrap().count(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let about = fs::metadata(into.join("in/file")).unwrap();
            // The file does not run as another user.
            assert_eq!(about.permissions().mode() & 0o7777, 0o755);
        }
        // The second file with the same name does not take the place of the
        // first one.
        let twice = tarred(&[(EntryType::file(), "top/a", ""); 2]);
        assert!(unpacked(&root, "tar.gz", &twice).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_full_disk_has_the_same_words_as_in_a_download() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let into = Path::new("kjk/studio.partial");
        let failure = copy(&mut &b"new"[..], &mut Full, into, &Progress::default());
        assert_eq!(
            failure.unwrap_err().sentence(5_000_000),
            "There is not enough free space for the download in kjk. It needs about 5 MB."
        );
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
    }
}

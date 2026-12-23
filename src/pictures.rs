//! The files behind the cards of Create: the picture of a mod, and whether
//! the files of a mod changed. A picture can be of a stranger's mod, so the
//! launcher reads no large file and no large picture. Every function here
//! reads the disk, so the window calls them on another thread.

use image::{ImageFormat, ImageReader, Limits};
use std::collections::hash_map::DefaultHasher;
use std::fs::File;
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Read};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// The most bytes of a picture's file. The pictures that kjk makes for a card
/// have about 20,000 bytes.
const LARGEST_FILE: u64 = 8 * 1024 * 1024;

/// The most pixels on each side of a picture that the launcher opens.
const LARGEST_SIDE: u32 = 4096;

/// The most pixels of a picture in memory. A card shows it at half of this
/// size, and a screen with two pixels for each point needs all of it.
const KEPT: [u32; 2] = [448, 224];

/// How long after its last change a file that is no picture can still become
/// one, because a program writes it.
const WRITING: Duration = Duration::from_secs(10);

/// The most files and folders of one mod that the launcher looks at, and how
/// deep it goes into the mod's folders.
const MOST_FILES: usize = if cfg!(test) { 40 } else { 4000 };
const DEEPEST: usize = 12;

/// What tells one version of a file from another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    bytes: u64,
    changed: Option<SystemTime>,
}

impl Stamp {
    fn of(file: &File) -> Option<Stamp> {
        let about = file.metadata().ok().filter(|about| about.is_file())?;
        Some(Stamp {
            bytes: about.len(),
            changed: about.modified().ok(),
        })
    }

    /// Whether the last change of the file was a moment ago.
    fn is_new(&self) -> bool {
        let age = self.changed.and_then(|changed| changed.elapsed().ok());
        age.is_none_or(|age| age < WRITING)
    }
}

/// What a look at the file of a picture found.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// `None` when there is no file, or no whole picture in it yet.
    pub stamp: Option<Stamp>,
    /// `None` when the launcher cannot read the file.
    pub picture: Option<Picture>,
}

/// Looks at the picture in `file`. `known` is the stamp that the last look
/// found. Returns `None` when the file is the same as at that look.
pub fn look(file: &Path, known: Option<Option<Stamp>>) -> Option<Look> {
    let opened = open(file).and_then(|file| Some((Stamp::of(&file)?, file)));
    let stamp = opened.as_ref().map(|(stamp, _)| *stamp);
    if known == Some(stamp) {
        return None;
    }
    let picture = opened.and_then(|(_, file)| read(file));
    // The next look reads a file again that a program still writes. The file
    // can have the same size and time then.
    let whole = |stamp: &Stamp| picture.is_some() || !stamp.is_new();
    Some(Look {
        stamp: stamp.filter(whole),
        picture,
    })
}

/// Opens the real file at `path`. A link can lead to a file outside the
/// folders of kjk, and a pipe has no end, so the launcher opens neither.
fn open(path: &Path) -> Option<File> {
    let about = std::fs::symlink_metadata(path).ok()?;
    if !about.is_file() {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    // Another program can put a link or a pipe there after the check.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    options.open(path).ok()
}

/// A picture that fits on a card.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub size: [usize; 2],
    /// Red, green, blue and how solid each pixel is.
    pub pixels: Vec<u8>,
    /// The middle colour of the left and of the right edge. A card is wider
    /// than most pictures, and these colours fill the rest of it.
    pub edges: [[u8; 3]; 2],
}

/// Reads the picture in `file`, or `None` when it is too large or damaged.
fn read(file: File) -> Option<Picture> {
    let mut bytes = Vec::new();
    file.take(LARGEST_FILE + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LARGEST_FILE {
        return None;
    }
    // A mistake in the code that opens a damaged file must not end the
    // thread, because the thread also looks at the other pictures.
    std::panic::catch_unwind(|| decode(&bytes)).ok().flatten()
}

fn decode(bytes: &[u8]) -> Option<Picture> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(reader.format(), Some(ImageFormat::Jpeg | ImageFormat::Png)) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(LARGEST_SIDE);
    limits.max_image_height = Some(LARGEST_SIDE);
    limits.max_alloc = Some(4 * u64::from(LARGEST_SIDE).pow(2));
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width() > KEPT[0] || picture.height() > KEPT[1] {
        picture = picture.resize(KEPT[0], KEPT[1], image::imageops::FilterType::Triangle);
    }
    let picture = picture.into_rgba8();
    let (width, height) = picture.dimensions();
    let middle = |x: u32| {
        let mut sum = [0u32; 3];
        for y in 0..height {
            let pixel = picture.get_pixel(x, y);
            for (sum, part) in sum.iter_mut().zip(pixel.0) {
                *sum += u32::from(part);
            }
        }
        sum.map(|sum| (sum / height.max(1)) as u8)
    };
    Some(Picture {
        size: [width as usize, height as usize],
        edges: [middle(0), middle(width.saturating_sub(1))],
        pixels: picture.into_raw(),
    })
}

/// The files of a mod at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Files {
    /// A number that is another one after a change of any file.
    pub print: u64,
    /// When the last change was.
    pub newest: Option<SystemTime>,
}

/// Looks at the files in `folder`. It follows no links, so it stays in the
/// folder. A `folder` that is a link itself has no files here.
pub fn files(folder: &Path) -> Files {
    let mut found = Vec::new();
    let mut looked = 0;
    let mut open = Vec::new();
    if std::fs::symlink_metadata(folder).is_ok_and(|about| about.is_dir()) {
        open.push((folder.to_path_buf(), 0));
    }
    'all: while let Some((next, depth)) = open.pop() {
        let entries = std::fs::read_dir(&next).into_iter().flatten().flatten();
        for entry in entries {
            if looked == MOST_FILES {
                break 'all;
            }
            looked += 1;
            let (path, Ok(about)) = (entry.path(), entry.metadata()) else {
                continue;
            };
            if !about.is_dir() {
                found.push((path, about.len(), about.modified().ok()));
            } else if depth < DEEPEST {
                open.push((path, depth + 1));
            }
        }
    }
    found.sort();
    let mut print = DefaultHasher::new();
    found.hash(&mut print);
    Files {
        print: print.finish(),
        newest: found.iter().filter_map(|(.., changed)| *changed).max(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use std::path::PathBuf;

    fn scratch(name: &str) -> PathBuf {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("kjk-launcher-pictures-{name}-{id}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn stamp(file: &Path) -> Option<Stamp> {
        open(file).and_then(|file| Stamp::of(&file))
    }

    fn picture(file: &Path) -> Option<Picture> {
        look(file, None).and_then(|look| look.picture)
    }

    /// Lets the last change of `file` be long ago.
    fn make_old(file: &Path) {
        let then = SystemTime::now() - 2 * WRITING;
        let file = File::options().write(true).open(file).unwrap();
        file.set_modified(then).unwrap();
    }

    #[test]
    fn a_picture_is_small_in_memory_and_has_the_colours_of_its_edges() {
        let folder = scratch("small");
        // Each picture has a red left half and a blue right half.
        let cases = [
            ("a.jpg", [360, 480], [168, 224]),
            ("b.png", [1600, 400], [448, 112]),
            ("c.png", [20, 10], [20, 10]),
        ];
        for (name, [width, height], size) in cases {
            let file = folder.join(name);
            RgbImage::from_fn(width, height, |x, _| {
                Rgb(if x < width / 2 {
                    [200, 0, 0]
                } else {
                    [0, 0, 200]
                })
            })
            .save(&file)
            .unwrap();
            let picture = picture(&file).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(picture.size, size, "{name}");
            assert_eq!(picture.pixels.len(), size[0] * size[1] * 4, "{name}");
            let near = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 12);
            assert!(near(picture.edges[0], [200, 0, 0]), "{:?}", picture.edges);
            assert!(near(picture.edges[1], [0, 0, 200]), "{:?}", picture.edges);
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_is_no_small_picture_is_not_read() {
        let folder = scratch("broken");
        let whole = folder.join("whole.png");
        RgbImage::new(64, 64).save(&whole).unwrap();
        let png = std::fs::read(&whole).unwrap();
        let wide = folder.join("wide.png");
        RgbImage::new(LARGEST_SIDE + 1, 1).save(&wide).unwrap();
        // A real picture with more bytes after it than the launcher reads.
        let mut long = png.clone();
        long.resize(LARGEST_FILE as usize + 1, 0);
        let cases = [
            ("half.png", &png[..png.len() / 2]),
            ("empty.png", &[][..]),
            ("words.jpg", b"not a picture"),
            // This starts as a GIF file.
            ("moving.jpg", b"GIF89a\x01\x00\x01\x00"),
            ("long.png", &long),
        ];
        for (name, bytes) in cases {
            let file = folder.join(name);
            std::fs::write(&file, bytes).unwrap();
            assert_eq!(picture(&file), None, "{name}");
        }
        for file in [&wide, &folder.join("none.png"), &folder] {
            assert_eq!(picture(file), None, "{}", file.display());
        }
        assert!(picture(&whole).is_some());
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A program can write a picture with the size and the time that the file
    /// had before.
    #[test]
    fn a_file_that_a_program_still_writes_is_read_again() {
        let folder = scratch("writing");
        let file = folder.join("saber.png");
        RgbImage::new(64, 64).save(&file).unwrap();
        let whole = std::fs::read(&file).unwrap();
        std::fs::write(&file, &whole[..whole.len() / 2]).unwrap();
        let nothing = Some(Look {
            stamp: None,
            picture: None,
        });
        assert_eq!(look(&file, None), nothing);
        assert_eq!(look(&file, Some(None)), nothing, "the second look");
        // A file that is damaged for some time stays damaged.
        make_old(&file);
        let damaged = look(&file, Some(None)).unwrap();
        assert!(damaged.stamp.is_some() && damaged.picture.is_none());
        assert_eq!(look(&file, Some(damaged.stamp)), None);
        std::fs::write(&file, &whole).unwrap();
        let read = look(&file, Some(damaged.stamp)).unwrap();
        assert!(read.stamp.is_some() && read.picture.is_some());
        assert_eq!(look(&file, Some(read.stamp)), None);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(look(&file, Some(read.stamp)), nothing);
        assert_eq!(look(&file, Some(None)), None);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_and_a_pipe_are_no_pictures_and_no_folders() {
        let folder = scratch("links");
        let mods = folder.join("mod");
        std::fs::create_dir_all(&mods).unwrap();
        RgbImage::new(64, 64).save(mods.join("a.png")).unwrap();
        let [link, linked_folder, pipe] =
            ["link.png", "linked", "pipe.png"].map(|name| folder.join(name));
        std::os::unix::fs::symlink(mods.join("a.png"), &link).unwrap();
        std::os::unix::fs::symlink(&mods, &linked_folder).unwrap();
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.unwrap().success());
        assert!(files(&mods).newest.is_some() && picture(&mods.join("a.png")).is_some());
        assert_eq!(files(&linked_folder).newest, None);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send([link, pipe].map(|file| look(&file, Some(None))));
        });
        let looks = rx.recv_timeout(Duration::from_secs(5));
        assert_eq!(
            looks.expect("the launcher waits for the pipe"),
            [None, None]
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A folder with more folders than the launcher looks at.
    #[test]
    fn a_look_at_a_mod_ends_after_the_most_files_and_folders() {
        for (folders, found) in [(MOST_FILES / 2, true), (MOST_FILES + 1, false)] {
            let folder = scratch(&format!("many-{folders}"));
            for at in 0..folders {
                let inner = folder.join(at.to_string());
                std::fs::create_dir(&inner).unwrap();
                std::fs::write(inner.join("a.toml"), "").unwrap();
            }
            assert_eq!(files(&folder).newest.is_some(), found, "{folders}");
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    /// What a player or an AI does with a file.
    type Change = fn(&Path);

    #[test]
    fn a_change_of_a_file_changes_its_stamp_and_the_print_of_its_folder() {
        let folder = scratch("files");
        std::fs::create_dir_all(folder.join("models")).unwrap();
        let file = folder.join("models/saber.toml");
        assert_eq!(stamp(&file), None);
        assert_eq!(stamp(&folder), None, "a folder is no picture");
        assert_eq!(files(&folder).newest, None);
        std::fs::write(&file, "one").unwrap();
        let (first, print) = (stamp(&file), files(&folder));
        assert!(first.is_some() && print.newest.is_some());
        assert_eq!((stamp(&file), files(&folder)), (first, print));

        let changes: [(&str, Change); 4] = [
            ("another size", |file| {
                std::fs::write(file, "three").unwrap()
            }),
            ("another time", make_old),
            ("another name", |file| {
                std::fs::rename(file, file.with_extension("txt")).unwrap();
            }),
            ("another file", |file| {
                std::fs::write(file.with_extension("new"), "").unwrap();
            }),
        ];
        for (what, change) in changes {
            let before = files(&folder);
            change(&file);
            assert_ne!(files(&folder).print, before.print, "{what}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}

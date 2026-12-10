//! KJK-SDK, kjk's level editor, for an installed version: its folder
//! (`sdk` inside the version's folder), what a release offers for this
//! computer, and installing and removing it. The level editor keeps its
//! projects in kjk's folder, never in here, so removing it never touches them.

use crate::config::Paths;
use crate::github::{self, Asset, Kind, Release};
use crate::install::{self, Installed, Progress, PARTIAL, REMOVING};
use crate::versions::title;
use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};

/// The level editor's folder inside a version's folder.
pub const FOLDER: &str = "sdk";

/// Why the launcher does not install a level editor for a build the player
/// added.
pub const ONLY_RELEASES: &str = "The launcher installs the level editor only for a release of kjk.";

/// `<version dir>/sdk`.
pub fn folder(version_dir: &Path) -> PathBuf {
    version_dir.join(FOLDER)
}

/// The level editor's program inside an SDK folder: `kjk-sdk.exe`,
/// `KJK-SDK.app` on macOS, or `kjk-sdk`.
pub fn program_in(sdk_dir: &Path) -> PathBuf {
    if cfg!(windows) {
        sdk_dir.join("kjk-sdk.exe")
    } else if cfg!(target_os = "macos") {
        sdk_dir.join("KJK-SDK.app")
    } else {
        sdk_dir.join("kjk-sdk")
    }
}

/// The file that runs inside `program_in`: on macOS the program inside
/// `KJK-SDK.app`, elsewhere `program_in` itself.
fn binary_in(sdk_dir: &Path) -> PathBuf {
    let program = program_in(sdk_dir);
    if cfg!(target_os = "macos") {
        program.join("Contents").join("MacOS").join("kjk-sdk")
    } else {
        program
    }
}

/// The level editor installed in a version's folder, when there is one.
pub fn program(version_dir: &Path) -> Option<PathBuf> {
    let program = program_in(&folder(version_dir));
    program.exists().then_some(program)
}

/// Whether any version in the install folder has the level editor.
pub fn any_installed(paths: &Paths) -> bool {
    install::installed(paths).iter().any(|v| v.sdk().is_some())
}

/// What a version offers of the level editor.
#[derive(Debug)]
pub enum Offer<'a> {
    /// A build the player added by hand. The launcher installs nothing for it.
    OwnBuild,
    /// The level editor is installed in the version's folder.
    Installed,
    /// The version's release has a level editor package for this computer.
    Download(&'a Release, &'a Asset),
    /// The version's release has none for this computer. `newer` is the
    /// newest installable release, newer than this version, that has one.
    None { newer: Option<&'a Release> },
    /// The release list has no release with this version's tag.
    Unlisted,
}

/// What `version` offers of the level editor, by the releases in `releases`.
/// `prereleases` is the player's channel, for the newer release to name.
pub fn offer<'a>(version: &Installed, releases: &'a [Release], prereleases: bool) -> Offer<'a> {
    if version.is_own() {
        return Offer::OwnBuild;
    }
    if program(&version.dir).is_some() {
        return Offer::Installed;
    }
    let Some(release) = release_of(version, releases) else {
        return Offer::Unlisted;
    };
    if let Some(asset) = release.sdk_package() {
        return Offer::Download(release, asset);
    }
    let (tag, published) = version.key();
    let with_sdk: Vec<&Release> = github::installable(releases, prereleases)
        .into_iter()
        .filter(|r| r.sdk_package().is_some())
        .filter(|r| {
            github::compare(&r.tag_name, r.published_at.as_deref(), tag, published)
                == Ordering::Greater
        })
        .collect();
    Offer::None {
        newer: github::newest(&with_sdk),
    }
}

/// The published release that `version` was installed from.
pub fn release_of<'a>(version: &Installed, releases: &'a [Release]) -> Option<&'a Release> {
    releases
        .iter()
        .find(|r| r.tag_name == version.tag && !r.draft)
}

/// Downloads `release`'s level editor for this computer, checks it against
/// `SHA256SUMS`, unpacks it into `sdk.partial` in the version's folder and
/// renames that to `sdk`. On any failure `sdk.partial` is deleted, and the
/// version's own files are never touched. Returns the SDK folder.
pub fn install(
    version: &Installed,
    release: &Release,
    downloads: &Path,
    progress: &Progress,
) -> Result<PathBuf, String> {
    if version.is_own() {
        return Err(ONLY_RELEASES.into());
    }
    if release.tag_name != version.tag {
        return Err("This release is not the one this version was installed from.".into());
    }
    if !install::game_exe(&version.dir).exists() {
        return Err(gone(version));
    }
    let sdk_dir = folder(&version.dir);
    if sdk_dir.exists() && crate::launch::kjk_running(&sdk_dir) {
        return Err(running(version));
    }
    let staging = version.dir.join(format!("{FOLDER}{PARTIAL}"));
    let placed = install::fetch_package(release, Kind::Sdk, downloads, &staging, progress)
        .and_then(|()| place(version, &staging));
    if placed.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    progress.stage("Installed");
    placed
}

/// Moves an unpacked SDK from `staged` to the version's `sdk` folder, after
/// checking that the version is still installed and that the SDK has the
/// editor and its kjk in it.
fn place(version: &Installed, staged: &Path) -> Result<PathBuf, String> {
    if !install::game_exe(&version.dir).exists() {
        // The download made the version's folder again when it was deleted
        // meanwhile. `remove_dir` deletes it only when it is empty.
        let _ = fs::remove_dir_all(staged);
        let _ = fs::remove_dir(&version.dir);
        return Err(gone(version));
    }
    if !binary_in(staged).exists() {
        let name = program_in(staged);
        let name = name.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!("The level editor's package has no {name} in it."));
    }
    if !install::game_binary(staged).exists() {
        return Err("The level editor's package has no kjk program in it.".into());
    }
    let sdk_dir = folder(&version.dir);
    if sdk_dir.exists() {
        install::delete_folder(&sdk_dir).map_err(|e| not_deleted(&sdk_dir, &e))?;
    }
    fs::rename(staged, &sdk_dir).map_err(|e| format!("{}: {e}", sdk_dir.display()))?;
    Ok(sdk_dir)
}

/// Deletes the level editor of `version`. `Ok(false)` when it was not
/// installed. Refused while the editor, or the kjk beside it, runs.
pub fn remove(version: &Installed) -> Result<bool, String> {
    let sdk_dir = folder(&version.dir);
    if !sdk_dir.exists() {
        return Ok(false);
    }
    if crate::launch::kjk_running(&sdk_dir) {
        return Err(running(version));
    }
    install::delete_folder(&sdk_dir).map_err(|e| not_deleted(&sdk_dir, &e))?;
    Ok(true)
}

/// Deletes the `sdk.removing` folders (and the numbered ones such as
/// `sdk.1.removing`) in each version folder. A removal that could not
/// finish leaves them. A `sdk.partial` folder stays. The next install of
/// that level editor replaces it, and a second launcher could be writing it
/// now.
pub fn clean_leftovers(versions: &Path) {
    let version_dirs = fs::read_dir(versions).into_iter().flatten().flatten();
    for version_dir in version_dirs {
        let entries = fs::read_dir(version_dir.path())
            .into_iter()
            .flatten()
            .flatten();
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(FOLDER) && name.ends_with(REMOVING) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Why an install stops when the version's game is gone.
fn gone(version: &Installed) -> String {
    format!("{} is not installed any more.", title(&version.tag))
}

/// Why an install or a removal stops while the level editor, or the kjk
/// beside it, runs.
fn running(version: &Installed) -> String {
    format!(
        "The level editor of {} is running. Close it and the kjk it started, then try again.",
        title(&version.tag)
    )
}

fn not_deleted(dir: &Path, error: &std::io::Error) -> String {
    format!(
        "The launcher could not delete {}. {}",
        dir.display(),
        sentence(&error.to_string())
    )
}

/// The level editor's package as a sentence names it: "a download of 3 KB",
/// or "an optional download" when GitHub did not report its size.
pub fn download(asset: &Asset) -> String {
    match asset.size {
        0 => "an optional download".into(),
        bytes => format!("a download of {}", crate::size::size(bytes)),
    }
}

/// The window's notice and the command line's message when the level editor
/// for `tag` was not installed, with the reason.
pub fn not_installed(tag: &str, reason: &str) -> String {
    format!(
        "The level editor for {} was not installed. The game itself is not changed. {}",
        title(tag),
        sentence(reason)
    )
}

/// The window's notice and the command line's message when the level editor
/// for `tag` was removed.
pub fn removed(tag: &str) -> String {
    format!(
        "The level editor for {} is removed. Your projects are not touched.",
        title(tag)
    )
}

/// The window's notice and the command line's message when there was no
/// level editor for `tag` to remove.
pub fn nothing_to_remove(tag: &str) -> String {
    format!(
        "The level editor for {} was not installed, so there was nothing to remove.",
        title(tag)
    )
}

/// A reason as the player reads it: with a capital letter first and a full
/// stop at the end. Reasons from a download are fragments in lower case,
/// such as "could not download …". A web address keeps its lower case.
pub fn sentence(text: &str) -> String {
    let text = text.trim();
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = if text.starts_with("http://") || text.starts_with("https://") {
        text.to_string()
    } else {
        first.to_uppercase().chain(chars).collect()
    };
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::fixtures::{asset, release};
    use std::io::Write;

    /// A fresh scratch folder, and in it a version folder of `tag` with
    /// `kjk-launcher.json` and this computer's game program in it.
    fn scratch(name: &str, tag: &str) -> (PathBuf, Installed) {
        let root =
            std::env::temp_dir().join(format!("kjk-launcher-sdk-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("versions").join(install::folder_for(tag));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("kjk-launcher.json"),
            format!(r#"{{"tag":"{tag}"}}"#),
        )
        .unwrap();
        write_programs(&dir, false);
        let version = Installed {
            tag: tag.into(),
            published_at: None,
            prerelease: false,
            installed_at: String::new(),
            dir,
            adopted: false,
            program: None,
        };
        (root, version)
    }

    /// Writes this computer's kjk into `dir`, and with `editor` the level
    /// editor too, as executable files (inside their `.app` on macOS).
    fn write_programs(dir: &Path, editor: bool) {
        let mut binaries = vec![install::game_binary(dir)];
        if editor {
            binaries.push(binary_in(dir));
        }
        for binary in binaries {
            fs::create_dir_all(binary.parent().unwrap()).unwrap();
            fs::write(&binary, b"#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&binary, fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
    }

    /// Packs `dir` into `archive` with `dir`'s name as the top folder: a
    /// `.zip` on Windows and a `.tar.gz` elsewhere, as kjk's packages are.
    fn pack(dir: &Path, archive: &Path) {
        let top = dir.file_name().unwrap().to_string_lossy().into_owned();
        if archive.extension().is_some_and(|ext| ext == "zip") {
            let mut zip = zip::ZipWriter::new(fs::File::create(archive).unwrap());
            for file in walk(dir) {
                let name = format!("{top}/{}", file.strip_prefix(dir).unwrap().display());
                zip.start_file(
                    name.replace('\\', "/"),
                    zip::write::SimpleFileOptions::default(),
                )
                .unwrap();
                zip.write_all(&fs::read(&file).unwrap()).unwrap();
            }
            zip.finish().unwrap();
        } else {
            let gz = flate2::write::GzEncoder::new(
                fs::File::create(archive).unwrap(),
                flate2::Compression::fast(),
            );
            let mut tar = tar::Builder::new(gz);
            tar.append_dir_all(&top, dir).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        }
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .flat_map(|entry| {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path)
                } else {
                    vec![path]
                }
            })
            .collect()
    }

    #[test]
    fn offers() {
        let (root, version) = scratch("offers", "v0.25.0");
        let sdk_asset = asset(&format!(
            "kjk-sdk-{}-v0.26.0{}",
            github::platform(),
            github::archive()
        ));
        let plain = release("v0.25.0", "2026-12-01T10:00:00Z", false);
        let mut with_sdk = release("v0.26.0", "2026-12-12T10:00:00Z", false);
        with_sdk.assets.push(sdk_asset.clone());
        let mut own = version.clone();
        own.program = Some(root.join("fork").join("kjk"));
        let mut same_with_sdk = plain.clone();
        same_with_sdk.assets.push(sdk_asset);

        let name = |offer: Offer| match offer {
            Offer::OwnBuild => "own build".to_string(),
            Offer::Installed => "installed".to_string(),
            Offer::Download(r, _) => format!("download {}", r.tag_name),
            Offer::None { newer } => format!("none, newer {:?}", newer.map(|r| &r.tag_name)),
            Offer::Unlisted => "unlisted".to_string(),
        };
        let cases: [(&Installed, Vec<Release>, &str); 5] = [
            (&own, vec![same_with_sdk.clone()], "own build"),
            (&version, vec![same_with_sdk], "download v0.25.0"),
            (&version, vec![plain.clone()], "none, newer None"),
            (
                &version,
                vec![plain, with_sdk.clone()],
                "none, newer Some(\"v0.26.0\")",
            ),
            (&version, vec![with_sdk], "unlisted"),
        ];
        for (installed, releases, expected) in cases {
            assert_eq!(name(offer(installed, &releases, false)), expected);
        }
        write_programs(&folder(&version.dir), true);
        assert_eq!(name(offer(&version, &[], false)), "installed");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn unpacks_a_package_into_the_sdk_folder() {
        let (root, version) = scratch("unpack", "v0.26.0");
        let top = format!("kjk-sdk-{}-v0.26.0", github::platform());
        let package_dir = root.join("serve").join(&top);
        write_programs(&package_dir, true);
        fs::create_dir_all(package_dir.join("data/lights")).unwrap();
        fs::write(package_dir.join("data/lights/fittings.toml"), "").unwrap();
        let archive = root.join(format!("{top}{}", github::archive()));
        pack(&package_dir, &archive);

        let staging = version.dir.join(format!("{FOLDER}{PARTIAL}"));
        install::unpack(&archive, &staging).unwrap();
        let sdk_dir = place(&version, &staging).unwrap();

        assert_eq!(sdk_dir, folder(&version.dir));
        assert!(sdk_dir.join("data/lights/fittings.toml").is_file());
        assert!(!sdk_dir.join(&top).exists());
        assert!(!staging.exists());
        assert!(install::game_binary(&version.dir).is_file());
        assert!(version.sdk().is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(binary_in(&sdk_dir))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111, "the editor stays executable");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_a_package_without_the_editor_or_its_kjk() {
        let (root, version) = scratch("refuse", "v0.26.0");
        let staging = version.dir.join(format!("{FOLDER}{PARTIAL}"));
        let no_editor = format!(
            "The level editor's package has no {} in it.",
            program_in(Path::new("")).display()
        );
        for (editor, kjk, expected) in [
            (false, true, no_editor.as_str()),
            (
                true,
                false,
                "The level editor's package has no kjk program in it.",
            ),
        ] {
            let _ = fs::remove_dir_all(&staging);
            write_programs(&staging, editor);
            if !kjk {
                fs::remove_file(install::game_binary(&staging)).unwrap();
            }
            assert_eq!(place(&version, &staging).unwrap_err(), expected);
            assert!(!folder(&version.dir).exists());
            assert!(install::game_binary(&version.dir).is_file());
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn install_refuses_before_any_download() {
        let (root, version) = scratch("install-refuses", "v0.26.0");
        let mut own = version.clone();
        own.program = Some(root.join("fork").join("kjk"));
        let mut gone_version = version.clone();
        gone_version.dir = root.join("versions").join("0.20.0");
        let this = release("v0.26.0", "2026-12-12T10:00:00Z", false);
        let other = release("v0.25.0", "2026-12-01T10:00:00Z", false);
        let cases = [
            (&own, &this, ONLY_RELEASES),
            (
                &version,
                &other,
                "This release is not the one this version was installed from.",
            ),
            (
                &gone_version,
                &this,
                "kjk 0.26.0 is not installed any more.",
            ),
        ];
        let downloads = root.join("downloads");
        for (installed, from, expected) in cases {
            let refused = install(installed, from, &downloads, &Progress::default());
            assert_eq!(refused.unwrap_err(), expected);
        }
        assert!(!downloads.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn place_refuses_a_version_deleted_during_the_download() {
        let (root, version) = scratch("deleted", "v0.26.0");
        fs::remove_dir_all(&version.dir).unwrap();
        let staging = version.dir.join(format!("{FOLDER}{PARTIAL}"));
        write_programs(&staging, true);
        let refused = place(&version, &staging).unwrap_err();
        assert_eq!(refused, "kjk 0.26.0 is not installed any more.");
        assert!(!version.dir.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn removes_only_the_sdk_folder() {
        let (root, version) = scratch("remove", "v0.26.0");
        write_programs(&folder(&version.dir), true);
        assert_eq!(remove(&version), Ok(true));
        assert!(!folder(&version.dir).exists());
        assert!(install::game_binary(&version.dir).is_file());
        assert_eq!(remove(&version), Ok(false));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn uninstalling_a_version_removes_its_sdk() {
        let (root, version) = scratch("uninstall", "v0.26.0");
        write_programs(&folder(&version.dir), true);
        let paths = crate::config::Paths {
            versions: root.join("versions"),
            ..crate::config::Paths::at(root.join("launcher"))
        };
        let mut config = crate::config::Config::default();
        install::remove(&paths, &mut config, "v0.26.0").unwrap();
        assert!(!version.dir.exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cleans_half_removed_sdks() {
        let (root, version) = scratch("leftovers", "v0.26.0");
        let removing = version.dir.join(format!("{FOLDER}{REMOVING}"));
        let partial = version.dir.join(format!("{FOLDER}{PARTIAL}"));
        for dir in [&removing, &partial] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("x"), "").unwrap();
        }
        clean_leftovers(&root.join("versions"));
        assert!(!removing.exists());
        assert!(partial.exists());
        assert!(install::game_binary(&version.dir).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reasons_as_sentences() {
        for (reason, expected) in [
            (
                "could not download x (refused)",
                "Could not download x (refused).",
            ),
            (
                "The level editor is running.",
                "The level editor is running.",
            ),
            ("is it running?", "Is it running?"),
            (
                "https://example.org/a answered 404",
                "https://example.org/a answered 404.",
            ),
            ("", ""),
            ("  ", ""),
        ] {
            assert_eq!(sentence(reason), expected, "{reason}");
        }
    }
}

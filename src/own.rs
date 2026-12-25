//! Builds of kjk that the player added by hand, such as their own build or
//! a fork, the way Steam lists a game that is not from Steam. The launcher
//! starts each one where it is and never copies, changes or deletes it.
//! The list is `own-builds.json` in the launcher's folder.

use crate::config::{write_atomic, Paths};
use crate::install::Installed;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const FILE: &str = "own-builds.json";

/// What a build's tag starts with, so it can never be taken for a release.
const PREFIX: &str = "own:";

/// The longest name a build can have, in characters.
pub const NAME_MAX: usize = 60;

/// Folder names a build tool makes, which say nothing about the build.
const GENERIC_FOLDERS: [&str; 9] = [
    "release", "debug", "bin", "target", "build", "dist", "macos", "contents", "out",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OwnBuild {
    pub name: String,
    /// `kjk.exe`, `kjk`, or `kjk.app` on macOS.
    pub program: PathBuf,
    #[serde(default)]
    pub added_at: String,
}

impl OwnBuild {
    fn installed(&self) -> Installed {
        let dir = folder_of(&self.program);
        Installed {
            tag: tag(&self.name),
            published_at: None,
            prerelease: false,
            installed_at: self.added_at.clone(),
            dir,
            adopted: false,
            program: Some(self.program.clone()),
        }
    }
}

/// The tag the launcher keeps for a build named `name`.
pub fn tag(name: &str) -> String {
    format!("{PREFIX}{name}")
}

/// The name of the build a tag stands for, or `None` for a release's tag.
pub fn name(tag: &str) -> Option<&str> {
    tag.strip_prefix(PREFIX)
}

pub fn is_own(tag: &str) -> bool {
    name(tag).is_some()
}

/// The folder kjk starts in: the one holding the program (on macOS, the
/// one holding `kjk.app`).
pub fn folder_of(program: &Path) -> PathBuf {
    program
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn file(paths: &Paths) -> PathBuf {
    paths.root.join(FILE)
}

/// The builds in the order they were added.
pub fn list(paths: &Paths) -> Vec<OwnBuild> {
    fs::read_to_string(file(paths))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The builds as versions the rest of the launcher can select and start.
pub fn installed(paths: &Paths) -> Vec<Installed> {
    list(paths).iter().map(OwnBuild::installed).collect()
}

fn write(paths: &Paths, builds: &[OwnBuild]) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(builds).map_err(|e| e.to_string())?;
    write_atomic(&file(paths), &json)
}

/// A name for the build at `program`: the first folder above it whose name
/// is not one a build tool makes. `~/code/kjk-dlss/target/release/kjk` is
/// "kjk-dlss".
pub fn suggested_name(program: &Path) -> String {
    program
        .ancestors()
        .skip(1)
        .filter_map(|folder| folder.file_name()?.to_str())
        .find(|name| !GENERIC_FOLDERS.contains(&name.to_ascii_lowercase().as_str()))
        .unwrap_or("My build")
        .chars()
        .take(NAME_MAX)
        .collect()
}

/// Whether `program` looks like kjk: a file, or an app bundle on macOS.
fn is_program(program: &Path) -> bool {
    let bundle = program.extension().is_some_and(|ext| ext == "app") && program.is_dir();
    program.is_file() || (cfg!(target_os = "macos") && bundle)
}

/// Adds the build at `program` named `name` and returns its tag.
pub fn add(paths: &Paths, name: &str, program: &Path) -> Result<String, String> {
    let mut builds = list(paths);
    let name = check(&builds, name, program)?;
    builds.push(OwnBuild {
        name: name.clone(),
        program: program.to_path_buf(),
        added_at: chrono::Local::now().to_rfc3339(),
    });
    write(paths, &builds)?;
    Ok(tag(&name))
}

/// The trimmed name, or the sentence that says why the build cannot be
/// added.
fn check(builds: &[OwnBuild], name: &str, program: &Path) -> Result<String, String> {
    if program.as_os_str().is_empty() {
        return Err("Choose the kjk program of the build.".into());
    }
    if !is_program(program) {
        return Err("There is no program at this path.".into());
    }
    if let Some(same) = builds.iter().find(|b| b.program == program) {
        return Err(format!(
            "This program is already in the list as {}.",
            same.name
        ));
    }
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the build a name.".into());
    }
    if name.chars().count() > NAME_MAX {
        return Err(format!("A name can be at most {NAME_MAX} characters long."));
    }
    if builds.iter().any(|b| b.name.eq_ignore_ascii_case(name)) {
        return Err(format!("Another build is already named {name}."));
    }
    Ok(name.to_string())
}

/// Takes the build with this tag off the list. Its files stay.
pub fn remove(paths: &Paths, tag: &str) -> Result<(), String> {
    let mut builds = list(paths);
    let before = builds.len();
    builds.retain(|b| Some(b.name.as_str()) != name(tag));
    if builds.len() == before {
        return Err(format!(
            "{} is not in the list of builds.",
            name(tag).unwrap_or(tag)
        ));
    }
    write(paths, &builds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> Paths {
        let dir = std::env::temp_dir().join(format!("kjk-launcher-own-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Paths::at(dir)
    }

    fn program_in(paths: &Paths, folder: &str) -> PathBuf {
        let dir = paths.root.join(folder);
        fs::create_dir_all(&dir).unwrap();
        let program = dir.join("kjk");
        fs::write(&program, "").unwrap();
        program
    }

    #[test]
    fn names_skip_build_tool_folders() {
        for (program, expected) in [
            ("/code/kjk-dlss/target/release/kjk", "kjk-dlss"),
            ("/code/kjk-fork/kjk.exe", "kjk-fork"),
            ("/code/My Fork/target/debug/kjk.app", "My Fork"),
            ("/target/release/kjk", "My build"),
        ] {
            assert_eq!(suggested_name(Path::new(program)), expected, "{program}");
        }
    }

    #[test]
    fn tags_never_look_like_releases() {
        assert_eq!(tag("v0.19.0"), "own:v0.19.0");
        assert_eq!(name("own:v0.19.0"), Some("v0.19.0"));
        assert_eq!(name("v0.19.0"), None);
    }

    #[test]
    fn adds_lists_and_removes() {
        let paths = scratch("add");
        let program = program_in(&paths, "fork/target/release");
        let tag = add(&paths, "  DLSS fork ", &program).unwrap();
        assert_eq!(tag, "own:DLSS fork");
        let listed = installed(&paths);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].program.as_deref(), Some(program.as_path()));
        assert_eq!(listed[0].dir, program.parent().unwrap());
        remove(&paths, &tag).unwrap();
        assert!(list(&paths).is_empty());
        assert!(program.exists(), "removing never deletes the build");
    }

    #[test]
    fn refuses_what_cannot_be_added() {
        let paths = scratch("refuse");
        let program = program_in(&paths, "a");
        let other = program_in(&paths, "b");
        add(&paths, "Mine", &program).unwrap();
        let cases: [(&str, &Path, &str); 5] = [
            ("Other", Path::new(""), "Choose the kjk program"),
            ("Other", &paths.root.join("missing"), "no program"),
            ("Other", &program, "already in the list as Mine"),
            ("  ", &other, "Give the build a name"),
            ("mine", &other, "already named mine"),
        ];
        for (name, program, why) in cases {
            let error = add(&paths, name, program).unwrap_err();
            assert!(error.contains(why), "{name}: {error}");
        }
        assert_eq!(list(&paths).len(), 1);
    }
}

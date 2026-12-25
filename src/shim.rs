//! The stable `kjk` command for AI tools: `<kjk>/bin/kjk`, or
//! `<kjk>\bin\kjk.exe` on Windows (section 9.6 of `docs/mod-manager-plan.md`
//! in kjk).
//!
//! An AI tool's setup names this command once. The launcher points it at the
//! kjk version selected for Play, and points it again whenever the player
//! picks another version, so the setup keeps working after an update.
//!
//! On macOS and Linux the command is a short shell script that `exec`s the
//! selected kjk with every argument. `exec` replaces the shell with kjk, so
//! kjk reads the tool's standard input and writes its standard output
//! itself, and kjk's exit code is the command's. A switch rewrites the
//! script.
//!
//! An MCP app on Windows cannot start a script as its server, so on Windows
//! the command is a copy of `kjk-launcher-cli.exe`, the console program that
//! comes with the launcher. When that program's file is named `kjk.exe`, it
//! reads the selected kjk's path from `kjk.target` beside it, runs that kjk
//! with every argument and the same standard input and output, and exits
//! with kjk's exit code. A switch rewrites only `kjk.target`.

use crate::config::write_atomic;
use crate::folders::not_while_drawing;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The folder of the command in the kjk folder.
const BIN: &str = "bin";

/// The command's name without an extension.
const NAME: &str = "kjk";

/// The extension of the file that names the selected kjk on Windows.
const TARGET: &str = "target";

/// What the command says when the launcher has not pointed it at a kjk.
const NO_TARGET: &str = "The kjk launcher has not chosen a kjk version for this command yet. Open the launcher and select a version of kjk.";

/// The command in the kjk folder `kjk`.
pub fn path(kjk: &Path) -> PathBuf {
    let file = if cfg!(windows) { "kjk.exe" } else { NAME };
    kjk.join(BIN).join(file)
}

/// Points the command in the kjk folder `kjk` at the kjk `program`, and
/// returns the command's path. It writes nothing when the command already
/// points there.
pub fn point(kjk: &Path, program: &Path) -> Result<PathBuf, String> {
    let env = env();
    if cfg!(windows) {
        let cli = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("kjk-launcher-cli.exe")))
            .filter(|cli| cli.is_file())
            .ok_or("The launcher cannot find kjk-launcher-cli.exe beside itself, so it cannot make the kjk command for AI tools.")?;
        point_copy(kjk, program, &env, &cli)
    } else {
        point_script(kjk, program, &env)
    }
}

/// The variables that tell kjk where its folder is. The command sets the
/// ones the launcher uses, so that an AI app started outside the player's
/// shell finds the same folder.
fn env() -> Vec<(&'static str, PathBuf)> {
    let mut env = crate::config::kjk_env();
    for name in ["KJK_HOME", "KJK_SAVES", "KJK_SETTINGS"] {
        if let Some(value) = std::env::var_os(name).filter(|value| !value.is_empty()) {
            env.push((name, PathBuf::from(value)));
        }
    }
    env
}

/// The command as a shell script that runs `program` with `env`.
fn point_script(kjk: &Path, program: &Path, env: &[(&str, PathBuf)]) -> Result<PathBuf, String> {
    let shim = kjk.join(BIN).join(NAME);
    let mut script = String::from(
        "#!/bin/sh\n\
         # The kjk launcher wrote this file. It runs the kjk version selected\n\
         # for Play. The launcher rewrites it when you select another version.\n",
    );
    for (name, value) in env {
        script.push_str(&format!(
            "export {name}={}\n",
            quoted(&value.to_string_lossy())
        ));
    }
    script.push_str(&format!(
        "exec {} \"$@\"\n",
        quoted(&program.to_string_lossy())
    ));
    write_if_changed(&shim, script.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("{}: {e}", shim.display()))?;
    }
    Ok(shim)
}

/// The command as a copy of the console program `cli` named `kjk.exe`,
/// and `kjk.target` beside it naming `program` and `env`.
fn point_copy(
    kjk: &Path,
    program: &Path,
    env: &[(&str, PathBuf)],
    cli: &Path,
) -> Result<PathBuf, String> {
    let bin = kjk.join(BIN);
    let shim = bin.join("kjk.exe");
    let mut target = format!("{}\n", program.display());
    for (name, value) in env {
        target.push_str(&format!("{name}={}\n", value.display()));
    }
    write_if_changed(&shim.with_extension(TARGET), target.as_bytes())?;
    place_copy(cli, &shim)?;
    Ok(shim)
}

/// Copies `from` to `to` unless `to` has the same bytes already. A running
/// program cannot be replaced on Windows, but it can be renamed, so an old
/// copy moves aside to `<to>.old` first.
fn place_copy(from: &Path, to: &Path) -> Result<(), String> {
    let wanted = fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if fs::read(to).is_ok_and(|bytes| bytes == wanted) {
        return Ok(());
    }
    if to.exists() {
        let mut old = to.as_os_str().to_owned();
        old.push(".old");
        let old = PathBuf::from(old);
        let _ = fs::remove_file(&old);
        let _ = fs::rename(to, &old);
    }
    write_atomic(to, &wanted)
}

fn write_if_changed(file: &Path, bytes: &[u8]) -> Result<(), String> {
    if fs::read(file).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    write_atomic(file, bytes)
}

/// `text` in single quotes for the shell.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Runs as the command when this program's file is named `kjk`, and then
/// returns the exit code to end with. Returns `None` for any other name, so
/// that `kjk-launcher-cli` goes on as itself.
pub fn run_if_shim() -> Option<i32> {
    let exe = std::env::current_exe().ok()?;
    let stem = exe.file_stem()?.to_str()?;
    if !stem.eq_ignore_ascii_case(NAME) {
        return None;
    }
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    Some(forward(&exe.with_extension(TARGET), &args))
}

/// Runs the kjk that the file `target` names, with `args` and the same
/// standard input and output, and returns its exit code.
pub fn forward(target: &Path, args: &[OsString]) -> i32 {
    let mut command = match command(target, args) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}");
            return 1;
        }
    };
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!(
                "The kjk command could not start {}: {e}",
                command.get_program().to_string_lossy()
            );
            1
        }
    }
}

/// The start of the kjk that the file `target` names, with `args`.
fn command(target: &Path, args: &[OsString]) -> Result<Command, String> {
    let text = fs::read_to_string(target).unwrap_or_default();
    let mut lines = text.lines();
    let program = lines.next().unwrap_or_default().trim();
    if program.is_empty() {
        return Err(NO_TARGET.into());
    }
    let mut command = Command::new(program);
    command.args(args);
    for (name, value) in lines.filter_map(|line| line.split_once('=')) {
        command.env(name, value);
    }
    Ok(command)
}

/// The instructions for AIs that come with the kjk version in `dir`:
/// `skills/kjk-mods/SKILL.md` in that folder or one of the three above it,
/// where a build of the player's own finds its repository's copy.
pub fn skill(dir: &Path) -> Option<PathBuf> {
    not_while_drawing();
    dir.ancestors()
        .take(4)
        .map(|folder| folder.join("skills").join("kjk-mods").join("SKILL.md"))
        .find(|file| file.is_file())
}

/// The line that connects Claude Code to kjk.
pub fn claude_code(shim: &Path) -> String {
    format!("claude mcp add kjk -- \"{}\" mod mcp", shim.display())
}

/// The entry for the configuration file of Claude Desktop and other MCP
/// apps.
pub fn mcp_json(shim: &Path) -> String {
    let config = serde_json::json!({
        "mcpServers": {
            "kjk": { "command": shim.display().to_string(), "args": ["mod", "mcp"] }
        }
    });
    serde_json::to_string_pretty(&config).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kjk-launcher-shim-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn setup_lines_name_the_command() {
        let shim = Path::new("/home/p/.config/kjk/bin/kjk");
        assert_eq!(
            claude_code(shim),
            r#"claude mcp add kjk -- "/home/p/.config/kjk/bin/kjk" mod mcp"#
        );
        let json: serde_json::Value = serde_json::from_str(&mcp_json(shim)).unwrap();
        assert_eq!(
            json["mcpServers"]["kjk"]["command"],
            "/home/p/.config/kjk/bin/kjk"
        );
        assert_eq!(
            json["mcpServers"]["kjk"]["args"],
            serde_json::json!(["mod", "mcp"])
        );
    }

    #[test]
    fn quotes_survive_the_shell() {
        assert_eq!(quoted("/a b/kjk"), "'/a b/kjk'");
        assert_eq!(quoted("/it's/kjk"), r"'/it'\''s/kjk'");
    }

    #[test]
    fn finds_the_instructions_in_the_version_or_above_it() {
        let dir = scratch("skill");
        let build = dir.join("repo/target/release");
        fs::create_dir_all(&build).unwrap();
        assert_eq!(skill(&build), None);
        let file = dir.join("repo/skills/kjk-mods/SKILL.md");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "x").unwrap();
        assert_eq!(skill(&build), Some(file));
    }

    #[test]
    fn a_copy_is_placed_once_and_replaced_when_it_changes() {
        let dir = scratch("copy");
        let (cli, to) = (dir.join("cli"), dir.join("bin/kjk.exe"));
        fs::create_dir_all(dir.join("bin")).unwrap();
        for bytes in [&b"one"[..], b"one", b"two"] {
            fs::write(&cli, bytes).unwrap();
            place_copy(&cli, &to).unwrap();
            assert_eq!(fs::read(&to).unwrap(), bytes);
        }
        assert_eq!(fs::read(dir.join("bin/kjk.exe.old")).unwrap(), b"one");
    }

    /// A kjk in `dir` that prints its name, its arguments, its folder and
    /// its input, and exits with code 3.
    #[cfg(unix)]
    fn fake_kjk(dir: &Path, name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let program = dir.join(name);
        let script = format!("#!/bin/sh\necho \"{name} $* $KJK_HOME\"\ncat\nexit 3\n");
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    /// Points the script in the kjk folder `kjk` at `program`, and returns
    /// a start of the script.
    #[cfg(unix)]
    fn through_script(kjk: &Path, program: &Path) -> Command {
        let shim = point_script(kjk, program, &[("KJK_HOME", kjk.into())]).unwrap();
        assert_eq!(shim, kjk.join("bin/kjk"));
        Command::new(shim)
    }

    /// Points the Windows copy in the kjk folder `kjk` at `program`, and
    /// returns the start that the copy makes from its `kjk.target`.
    #[cfg(unix)]
    fn through_copy(kjk: &Path, program: &Path) -> Command {
        let cli = kjk.with_extension("cli");
        fs::write(&cli, "cli").unwrap();
        let shim = point_copy(kjk, program, &[("KJK_HOME", kjk.into())], &cli).unwrap();
        assert_eq!(fs::read(&shim).unwrap(), b"cli");
        command(&shim.with_extension(TARGET), &[]).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn the_command_follows_each_switch_and_passes_everything_through() {
        use std::io::Write;
        use std::process::Stdio;
        type Through = fn(&Path, &Path) -> Command;
        for (case, through) in [
            ("script", through_script as Through),
            ("copy", through_copy as Through),
        ] {
            let dir = scratch(case);
            let kjk = dir.join("kjk-folder");
            for name in ["kjk-0.27.0", "kjk-0.28.0"] {
                let program = fake_kjk(&dir, name);
                let mut child = through(&kjk, &program)
                    .args(["mod", "status", "--json"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap();
                let mut stdin = child.stdin.take().unwrap();
                stdin.write_all(b"line in\n").unwrap();
                drop(stdin);
                let out = child.wait_with_output().unwrap();
                let expected = format!("{name} mod status --json {}\nline in\n", kjk.display());
                assert_eq!(String::from_utf8_lossy(&out.stdout), expected, "{case}");
                assert_eq!(out.status.code(), Some(3), "{case}");
            }
        }
    }

    #[test]
    fn the_copy_without_a_target_says_so() {
        let dir = scratch("no-target");
        let error = command(&dir.join("kjk.target"), &[]).err();
        assert_eq!(error.as_deref(), Some(NO_TARGET));
    }
}

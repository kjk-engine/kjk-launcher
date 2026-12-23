// No console window behind the launcher on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

use kjk_launcher::args::{self, Mode};

/// `kjk-launcher [--couch|--desktop] [--mods ...] [-- args]` opens the window,
/// and the args after `--` (or non-launcher args) go to kjk when it starts.
/// A launcher that runs already gets the request in place of a new window.
/// `kjk-launcher --play ...` starts kjk at once for Steam's launch options,
/// and opens the window only when the player is needed.
fn main() -> eframe::Result {
    kjk_launcher::couch::prepare_linux_env();
    kjk_launcher::launch::vulkan_alone_under_reshade();
    kjk_launcher::helper::end_on_signals();
    if let Some(home) = kjk_launcher::selfupdate::home() {
        kjk_launcher::selfupdate::clean(&home);
    }
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = args::parse(&raw_args);
    match parsed.mode {
        Mode::Window => kjk_launcher::ui::run(parsed.start, None),
        Mode::Play => match kjk_launcher::launch::from_steam() {
            Ok(code) => {
                if code != 0 {
                    std::process::exit(code);
                }
                Ok(())
            }
            Err(reason) => kjk_launcher::ui::run(parsed.start, Some(reason)),
        },
    }
}

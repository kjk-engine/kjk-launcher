fn main() {
    // A copy of this program named `kjk` is the kjk command for AI tools on
    // Windows. It runs the kjk version selected for Play instead.
    if let Some(code) = kjk_launcher::shim::run_if_shim() {
        std::process::exit(code);
    }
    kjk_launcher::helper::end_on_signals();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = kjk_launcher::cli::run(args) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

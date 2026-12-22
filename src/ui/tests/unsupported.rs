//! The Mods tab with a kjk that has no mod service.

use super::*;

#[test]
fn an_old_kjk_names_the_first_version_with_the_mod_manager() {
    let mut window = Window::open("old-kjk", "old", |_| {});
    window.wait_for("The mod manager needs a newer kjk");
    assert!(window.shows("The mod manager needs kjk 0.26.0 or newer. You selected"));
    assert!(window.shows("Show versions"));
    assert!(!window.shows("Switch to"), "no release has the mod manager");
}

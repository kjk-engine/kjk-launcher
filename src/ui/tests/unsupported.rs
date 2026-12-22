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

#[test]
fn the_launcher_offers_a_newer_kjk_only_when_kjk_is_too_old() {
    for (mode, title, offers) in [
        ("old", "The mod manager needs a newer kjk", true),
        ("newer", "The launcher needs an update", false),
    ] {
        let mut window = Window::open(&format!("switch-{mode}"), mode, |_| {});
        window.wait_for(title);
        window.add_release("v0.99.0");
        assert_eq!(window.shows("Switch to"), offers, "{mode}");
        assert!(window.shows("Show versions"), "{mode}");
        // No second install starts while a job runs. A version that is
        // installed already needs no install.
        let (_sender, done) = mpsc::channel();
        window.ready().job = Some(Job {
            title: "Installing".into(),
            progress: Arc::default(),
            cancellable: false,
            items: false,
            stops_service: false,
            done,
        });
        window.settle();
        assert!(!window.shows("Switch to"), "{mode}, during a job");
        let installed = serde_json::json!({ "tag": "v0.99.0" });
        let installed = serde_json::from_value(installed).unwrap();
        window.ready().installed.push(installed);
        window.settle();
        assert_eq!(window.shows("Switch to"), offers, "{mode}, installed");
    }
}

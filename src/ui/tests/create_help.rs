//! The links to the guides and the bar for AI tools, below the player's own
//! mods.

use super::create::every_kind;
use super::settings::Page;
use super::*;
use crate::guides::{address, GUIDES};

/// The words of the bar with the command that connects Claude Code.
const COMMAND: &str = "claude mcp add kjk -- ";

#[test]
fn each_guide_opens_its_page_for_the_selected_kjk() {
    // Below two rows of cards the links are not in the window at first.
    let mut window = Window::cards("guides", Vec::new());
    for (words, page) in GUIDES {
        assert_eq!(window.page_of(words), address(page, "main"), "{words}");
    }
    window.ready().own[0].tag = "v0.26.0".into();
    window.ready().config.current = Some("v0.26.0".into());
    // The service starts again for the other version.
    window.settle();
    window.wait_for("First mod");
    let page = "https://github.com/kjk-engine/kjk/blob/v0.26.0/docs/modding-sdk/making-a-mod.md";
    assert_eq!(window.page_of("First mod"), page);
}

#[test]
fn the_bar_copies_the_command_that_settings_shows() {
    // The bar is there for a player without mods too.
    let mut window = Window::cards("ai-bar", Vec::new());
    window.wait_for(COMMAND);
    let copied = window.asks_for("Copy");
    assert!(
        matches!(&copied[..], [egui::OutputCommand::CopyText(line)] if line.starts_with(COMMAND)),
        "{copied:?}"
    );
    window.wait_for("Copied.");

    // All of the page of Settings fits in a high window.
    window.harness.set_size(egui::vec2(960.0, 1200.0));
    window.click("Other tools");
    assert!(window.ready().tab == Tab::Settings && window.ready().page == Page::Ai);
    assert!(window.shows("Claude Desktop and other MCP apps"));
    // The first Copy there is for the path of the command itself.
    assert_eq!(window.asks_for("Copy @2"), copied);
}

#[test]
fn the_bar_says_when_there_is_no_command() {
    let mut window = Window::cards("ai-bar-none", every_kind());
    window.ready().shim = Some(Err("no".into()));
    window.settle();
    assert!(window.shows(super::super::ai::NO_COMMAND));
    assert!(!window.shows("Copy") && !window.shows(COMMAND));
    assert!(window.shows("Other tools"));
}

#[test]
fn three_mods_and_the_help_fit_in_the_window() {
    let mods = every_kind().into_iter().take(3).collect();
    let window = Window::cards("help-fits", mods);
    let bar = find(&window.harness, "Other tools").y;
    let footer = find(&window.harness, "Launcher ").y;
    assert!(bar + 2.0 * theme::COMPACT < footer, "{bar} {footer}");
}

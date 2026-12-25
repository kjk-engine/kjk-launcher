//! What the launcher says about AIs on the AI page of Settings, in Activity
//! and on Create, for each choice of the player.

use super::*;

/// A click on the AI page, the sentence that it shows then, and why an AI
/// cannot make a mod.
type Choice = (&'static str, &'static str, Option<&'static str>);

const CHOICES: [Choice; 8] = [
    ("Ask first", "Your AI asks before changing mods.", None),
    (
        "Off",
        "Your AI only reads and checks mods.",
        Some("Your AI cannot make one, because AI access is off."),
    ),
    ("Allow", "Your AI changes mods and tells you.", None),
    (
        "Pause AI",
        "AI is paused. Your AI only reads and checks mods.",
        Some("Your AI cannot make one, because AI is paused."),
    ),
    (
        "Ask first",
        "AI is paused. Your AI only reads and checks mods.",
        Some("Your AI cannot make one, because AI is paused."),
    ),
    (
        "Off",
        "Your AI only reads and checks mods.",
        Some("Your AI cannot make one, because AI access is off."),
    ),
    // Off stays the reason after a second click ends the pause.
    (
        "Pause AI",
        "Your AI only reads and checks mods.",
        Some("Your AI cannot make one, because AI access is off."),
    ),
    ("Allow", "Your AI changes mods and tells you.", None),
];

#[test]
fn every_page_says_what_an_ai_may_do_now() {
    let mut window = Window::create_with("ai-words", "ok", Vec::new());
    window.wait_for("Ask your AI to make one, such as a new lightsaber.");
    for (choice, sentence, stopped) in CHOICES {
        window.ready().open_page(settings::Page::Ai);
        window.wait_for("Pause AI");
        window.click(choice);
        window.wait_until(sentence, |window| {
            window.words().iter().any(|words| words == sentence)
        });
        window.settle();

        window.ready().open_tab(Tab::Mods);
        window.ready().show_side(inspector::Side::Activity);
        window.settle();
        let said = window.words().iter().any(|words| words == sentence);
        assert!(said, "{choice}: {:#?}", window.words());

        window.ready().open_tab(Tab::Create);
        window.settle();
        let words = stopped.unwrap_or("Ask your AI to make one, such as a new lightsaber.");
        assert!(window.shows(words), "{choice}: {:#?}", window.words());
    }
}

#[test]
fn the_ai_page_names_the_rule_and_the_switch_of_kjk_studio() {
    let mut window = Window::open("ai-rule", "ok", |_| {});
    window.ready().open_page(settings::Page::Ai);
    window.wait_for("Pause AI");
    for words in [
        "With Off, and while AI is paused, an AI can only read and check your mods.",
        "It cannot change, make, build, try or pack a mod, or make pictures of one.",
        "An AI with access can also work in kjk Studio, but only while the switch \"AI access\" in kjk Studio is on.",
    ] {
        assert!(window.shows(words), "{words}");
    }
}

#[test]
fn the_pointer_on_activity_says_what_a_click_does() {
    let mut window = Window::mods("activity-hover", "ok", K1);
    let button = find(&window.harness, "Activity");
    for words in [
        "Show recent changes and AI access.",
        "Hide the Activity panel.",
        "Show recent changes and AI access.",
    ] {
        window.harness.hover_at(button);
        window.wait_for(words);
        click(&mut window.harness, button, egui::PointerButton::Primary);
        window.settle();
    }
}

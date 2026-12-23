//! The client against `tests/stub_serve.sh`, a stand-in for `kjk mod serve`.

use super::*;
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;

/// A kjk program in a fresh folder that runs the stand-in service in
/// `mode`, with `kjk` as its version.
fn stub(name: &str, mode: &str, kjk: &str) -> Target {
    let dir =
        std::env::temp_dir().join(format!("kjk-launcher-serve-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let serve = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stub_serve.sh");
    let script = format!(
        "#!/bin/sh\nSTUB_SERVE_MODE={mode} STUB_SERVE_KJK={kjk} STUB_SERVE_LOG='{log}' STUB_SERVE_RUNS='{runs}' exec '{serve}' \"$@\"\n",
        log = dir.join("log").display(),
        runs = dir.join("runs").display(),
        serve = serve.display(),
    );
    let program = dir.join("kjk");
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    Target {
        program,
        title: format!("kjk {kjk}"),
        dir,
        may_start: true,
    }
}

/// What the stand-in service of `target` received, one request a line.
fn received(target: &Target) -> String {
    fs::read_to_string(target.dir.join("log")).unwrap_or_default()
}

fn client() -> Client {
    Client::new(Arc::new(|| {}))
}

/// How many of the requests that the stand-in service of `target` received
/// have `part` in them.
fn sent(target: &Target, part: &str) -> usize {
    (received(target).lines())
        .filter(|line| line.contains(part))
        .count()
}

/// How long a test waits for the service.
const PATIENCE: Duration = Duration::from_secs(20);

/// Reads the service until `done`, and fails after [`PATIENCE`].
fn wait_until(client: &mut Client, what: &str, done: impl Fn(&Client) -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done(client) {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {what}; the state is {:?}",
            client.state()
        );
        client.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn loaded(client: &Client) -> bool {
    client.is_ready() && client.view().loaded
}

#[test]
fn the_handshake_names_the_launcher_and_loads_the_state() {
    let target = stub("handshake", "ok", "0.27.0");
    let mut client = client();
    client.want(Some(target.clone()));
    assert_eq!(client.state(), &State::Starting);
    wait_until(&mut client, "the first refresh", loaded);
    assert_eq!(client.hello().unwrap().kjk, "0.27.0");
    let first = received(&target)
        .lines()
        .next()
        .unwrap_or_default()
        .to_string();
    for part in [
        r#""op":"hello""#,
        r#""client":"launcher""#,
        r#""actor":"You""#,
    ] {
        assert!(first.contains(part), "{first}");
    }
    let view = client.view();
    assert_eq!(view.rev, 3);
    assert_eq!(
        view.game("k1").unwrap().name.as_deref(),
        Some("Restored and fixed")
    );
    assert_eq!(view.profiles_of("k1").count(), 2);
    assert_eq!(view.access.unwrap().mode, Mode::Allow);
    assert_eq!(view.history[0].actor, "Claude Code");
    assert_eq!(client.starts(), 1);
}

#[test]
fn a_service_the_launcher_cannot_use_says_why_and_is_not_restarted() {
    let cases = [
        ("old", State::Unsupported(Unsupported::NoService)),
        ("newer", State::Unsupported(Unsupported::Protocol(2))),
    ];
    for (mode, expected) in cases {
        let mut client = client();
        client.want(Some(stub(&format!("unusable-{mode}"), mode, "0.26.0")));
        wait_until(&mut client, mode, |c| c.state() == &expected);
        // Nothing starts it again.
        std::thread::sleep(Duration::from_millis(200));
        client.poll();
        assert_eq!(client.state(), &expected, "{mode}");
        assert_eq!(client.starts(), 1, "{mode}");
    }
}

#[test]
fn a_refused_hello_shows_the_service_sentence() {
    let mut client = client();
    client.want(Some(stub("refuse", "refuse", "0.27.0")));
    wait_until(&mut client, "the refusal", |c| {
        matches!(c.state(), State::Refused(_))
    });
    let State::Refused(sentence) = client.state() else {
        unreachable!()
    };
    assert!(sentence.contains("AI coding tool"), "{sentence}");
    assert_eq!(client.starts(), 1);
}

#[test]
fn a_version_too_old_to_report_is_never_started() {
    let mut client = client();
    let target = Target {
        may_start: false,
        ..stub("never", "ok", "0.18.0")
    };
    client.want(Some(target.clone()));
    assert_eq!(client.state(), &State::Unsupported(Unsupported::NoService));
    assert_eq!(client.starts(), 0);
    assert_eq!(received(&target), "");
}

#[test]
fn a_service_that_exits_is_started_again() {
    let mut client = client();
    client.want(Some(stub("crash-once", "crash_once", "0.27.0")));
    wait_until(&mut client, "the second run", loaded);
    assert_eq!(client.starts(), 2);
    assert!(client.take_restarted());
    assert!(!client.take_restarted(), "the notice shows once");
}

#[test]
fn three_restarts_within_a_minute_stop_the_client_until_the_player_restarts() {
    let mut client = client();
    client.want(Some(stub("crash", "crash", "0.27.0")));
    wait_until(&mut client, "the stop", |c| c.state() == &State::Stopped);
    assert_eq!(client.starts(), 1 + RESTARTS);
    // The last line of the service names a mod with U+202E in its name.
    for words in ["exited with code 1", "The mod Red Saber is damaged."] {
        assert!(client.report().contains(words), "{}", client.report());
    }
    // Restart service tries again, with three more restarts.
    client.restart();
    wait_until(&mut client, "the second stop", |c| {
        c.state() == &State::Stopped
    });
    assert_eq!(client.starts(), 2 * (1 + RESTARTS));
}

#[test]
fn another_version_stops_the_old_service_and_starts_the_new_one() {
    let (old, new) = (
        stub("switch-old", "ok", "0.27.0"),
        stub("switch-new", "ok", "0.28.0"),
    );
    let mut client = client();
    client.want(Some(old.clone()));
    wait_until(&mut client, "the old service", loaded);
    // The same version again changes nothing.
    client.want(Some(old.clone()));
    assert_eq!(client.starts(), 1);
    client.want(Some(new.clone()));
    assert_eq!(client.state(), &State::Starting);
    wait_until(&mut client, "the new service", loaded);
    assert_eq!(client.hello().unwrap().kjk, "0.28.0");
    let deadline = Instant::now() + Duration::from_secs(5);
    while !received(&old).ends_with("stopped\n") {
        assert!(Instant::now() < deadline, "the old service still runs");
        std::thread::sleep(Duration::from_millis(10));
    }
    client.want(None);
    assert_eq!(client.state(), &State::Idle);
}

#[test]
fn a_change_from_another_program_arrives_and_refreshes() {
    let target = stub("change", "change", "0.27.0");
    let mut client = client();
    client.want(Some(target.clone()));
    wait_until(&mut client, "the change", |c| {
        !c.changes.is_empty() && loaded(c)
    });
    let changes = client.take_changes();
    assert_eq!(changes[0].actor, "Claude Code");
    assert_eq!(changes[0].profiles, ["restored"]);
    // The change made the client ask for the state again.
    wait_until(&mut client, "a second refresh", |c| {
        sent(&target, r#""op":"status""#) >= 2 && settled(c) && c.view().rev == 4
    });
}

#[test]
fn the_launcher_changes_profiles_and_access_as_the_player() {
    let target = stub("requests", "ok", "0.27.0");
    let mut client = client();
    client.want(Some(target.clone()));
    wait_until(&mut client, "the first refresh", loaded);
    client.use_profile("default-k1");
    client.set_mode(Mode::Off);
    client.set_paused(true);
    wait_received(
        &mut client,
        &target,
        &[
            r#""commands":[{"cmd":"profile_use","slug":"default-k1"}]"#,
            r#""expect_rev":3"#,
            r#""change":"off""#,
            r#""change":"pause""#,
        ],
    );
    assert!(!received(&target).contains(r#""actor":"Claude"#));
}

/// Reads the service until the stand-in service of `target` received every
/// one of `parts`, and fails after five seconds.
fn wait_received(client: &mut Client, target: &Target, parts: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        client.poll();
        let log = received(target);
        if parts.iter().all(|part| log.contains(part)) {
            return;
        }
        assert!(Instant::now() < deadline, "{log}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A client that lists the mods of K1 from the stand-in service in `mode`,
/// once the list arrived.
fn listing(name: &str, mode: &str) -> (Target, Client) {
    let target = stub(name, mode, "0.27.0");
    let mut client = client();
    client.want(Some(target.clone()));
    client.show("k1", None);
    wait_until(&mut client, "the list", |c| c.view().listing.is_some());
    (target, client)
}

/// As `listing`, once the service answered every request. On a busy
/// computer it could not stop in time with requests left to answer.
fn quiet(name: &str, mode: &str) -> (Target, Client) {
    let (target, mut client) = listing(name, mode);
    wait_until(&mut client, "every answer", |c| c.asked.is_empty());
    (target, client)
}

/// Turns `name` off, as the player, in the list and in the service.
fn turn_off(client: &mut Client, name: &str) {
    let command = json!({ "cmd": "disable", "name": name });
    client.edit(Edit::Commands(vec![command]), |listing| {
        if let Some(row) = listing.mods.iter_mut().find(|row| row.name == name) {
            row.enabled = false;
        }
    });
}

fn enabled(client: &Client, name: &str) -> bool {
    let listing = client.view().listing.as_ref().unwrap();
    listing.find(name).unwrap().enabled
}

/// Whether the client has no edit out and a refresh brought the list of
/// the newest revision.
fn settled(client: &Client) -> bool {
    !client.editing() && client.refreshing == 0 && loaded(client)
}

#[test]
fn the_list_of_the_game_that_mods_shows_loads_with_every_refresh() {
    let (target, mut client) = listing("list", "ok");
    let list = r#""game":"k1","id""#;
    wait_until(&mut client, "the first refresh", settled);
    let first = sent(&target, list);
    let shown = client.view().listing.clone().unwrap();
    assert_eq!(shown.profile, "restored");
    assert_eq!(shown.mods().count(), 4, "two foundations are left out");
    assert!(shown.find("k1cp").unwrap().pinned);
    assert_eq!(
        shown.find("hk-voice").unwrap().paused.as_deref(),
        Some("M109")
    );
    assert_eq!(shown.issues.len(), 2);
    assert_eq!(shown.group_names().get("k1cp"), Some(&"Fixes"));
    assert_eq!(client.view().shown, 3);
    client.refresh();
    wait_until(&mut client, "the second refresh", |c| {
        let again = c.view().listing.as_ref();
        settled(c) && again.is_some_and(|again| !Arc::ptr_eq(again, &shown))
    });
    assert_eq!(sent(&target, list), first + 1);
}

#[test]
fn a_profile_that_kjk_cannot_read_has_no_list_and_a_name_that_says_so() {
    let mut client = client();
    client.want(Some(stub("damaged", "damaged", "0.27.0")));
    client.show("k1", None);
    wait_until(&mut client, "the refusal", |c| {
        loaded(c) && c.view().list_refused
    });
    let view = client.view();
    let line = view.game("k1").unwrap();
    assert_eq!(line.profile_words(), "Damaged profile");
    assert!(client.take_errors().is_empty(), "Mods says it by itself");
    client.show("tsl", None);
    assert!(!client.view().list_refused, "the other list is on its way");
    wait_until(&mut client, "the other list", |c| {
        c.view().listing.is_some()
    });
    assert!(!client.view().list_refused);
    let line = client.view().game("tsl").unwrap();
    assert_eq!(line.profile_words(), "Default");
}

#[test]
fn an_answer_about_what_mods_showed_before_is_left_out() {
    // In the first mode the service lists the mods of KOTOR's active profile,
    // and in the second one it refuses that list.
    let to = [
        ("tsl", None, "default-tsl"),
        ("k1", Some("default-k1"), "default-k1"),
    ];
    for (mode, (game, opened, shows)) in to.map(|to| [("ok", to), ("damaged", to)]).concat() {
        let case = format!("{mode}-{shows}");
        let target = stub(&format!("switch-{case}"), mode, "0.27.0");
        let mut client = client();
        client.want(Some(target.clone()));
        client.show("k1", None);
        wait_until(&mut client, "the first refresh", settled);
        let list = r#""game":"k1","id""#;
        let before = sent(&target, list);
        client.refresh();
        client.show(game, opened);
        assert_eq!(client.view().shown_in(game).as_deref(), Some(shows));
        wait_until(&mut client, shows, |c| {
            let listing = c.view().listing.as_ref();
            let profile = listing.map(|listing| listing.profile.as_str());
            let right = profile.is_none_or(|profile| profile == shows);
            assert!(right, "{case}: {profile:?}");
            assert!(!c.view().list_refused, "{case}");
            profile.is_some() && settled(c)
        });
        assert_eq!(sent(&target, list), before + 1, "{case}");
    }
}

#[test]
fn the_texts_about_mods_have_their_names_and_the_commands_their_ids() {
    let (_, mut client) = listing("names", "ok");
    wait_until(&mut client, "the first refresh", settled);
    let view = client.view();
    let issues = &view.listing.as_ref().unwrap().issues;
    let texts = [
        (issues[0].title(), "Files of \"HK Voice\" are missing"),
        (
            issues[0].body().unwrap(),
            "kjk pauses \"HK Voice\", because its folder is gone.",
        ),
        (issues[0].fixes[0].label.as_str(), "Remove \"HK Voice\""),
        (
            issues[1].title(),
            "\"Bigger Blasters\" replaces files of \"K1 Community Patch\"",
        ),
        (
            view.history[0].summary(),
            "Turned on \"K1 Community Patch\".",
        ),
    ];
    for (text, expected) in texts {
        assert_eq!(text, expected);
    }
    assert_eq!(issues[0].fixes[0].commands, ["remove hk-voice"]);
}

#[test]
fn edits_go_one_at_a_time_each_with_the_revision_the_last_answer_named() {
    let (target, mut client) = listing("edits", "ok");
    turn_off(&mut client, "bigger-blasters");
    turn_off(&mut client, "k1cp");
    // The window shows both edits at once.
    assert!(!enabled(&client, "bigger-blasters"));
    assert!(!enabled(&client, "k1cp"));
    wait_until(&mut client, "both edits", settled);
    let applies: Vec<String> = received(&target)
        .lines()
        .filter(|line| line.contains(r#""op":"apply""#))
        .map(str::to_string)
        .collect();
    assert_eq!(applies.len(), 2);
    assert!(applies[0].contains(r#""expect_rev":3"#), "{}", applies[0]);
    assert!(
        applies[0].contains(r#""profile":"restored""#),
        "{}",
        applies[0]
    );
    assert!(applies[1].contains(r#""expect_rev":4"#), "{}", applies[1]);
    assert_eq!(client.view().shown, 5);
    assert!(client.take_errors().is_empty());
    assert!(!client.take_conflict());
}

#[test]
fn an_edit_that_waits_keeps_its_profile_when_the_player_switches_the_game() {
    let (target, mut client) = listing("edit-switch", "ok");
    turn_off(&mut client, "bigger-blasters");
    turn_off(&mut client, "k1cp");
    client.show("tsl", None);
    wait_until(&mut client, "both edits", settled);
    let applies = sent(&target, r#""op":"apply""#);
    let right = sent(&target, r#""op":"apply","profile":"restored""#);
    assert_eq!((applies, right), (2, 2), "{}", received(&target));
}

#[test]
fn an_undo_waits_until_the_newest_change_is_in_the_history() {
    let (_, mut client) = listing("undo", "ok");
    wait_until(&mut client, "the first refresh", settled);
    assert!(client.can_undo());
    turn_off(&mut client, "k1cp");
    // A second press of Undo in the same moment must not go.
    assert!(!client.can_undo());
    wait_until(&mut client, "the history", |c| {
        let shows_it = c.view().history[0].rev == 4;
        assert!(shows_it || !c.can_undo(), "the history lacks the change");
        shows_it && c.can_undo()
    });
}

#[test]
fn a_rev_conflict_drops_the_waiting_edits_reloads_the_list_and_tells_once() {
    let (target, mut client) = listing("conflict", "conflict");
    turn_off(&mut client, "bigger-blasters");
    turn_off(&mut client, "k1cp");
    wait_until(&mut client, "the reload", |c| {
        settled(c) && received(&target).matches(r#""op":"list""#).count() >= 2
    });
    assert_eq!(received(&target).matches(r#""op":"apply""#).count(), 1);
    // The list is the service's again, without the refused edits.
    assert!(enabled(&client, "bigger-blasters"));
    assert!(enabled(&client, "k1cp"));
    assert!(client.take_conflict());
    assert!(!client.take_conflict(), "the player is told once");
    assert!(client.take_errors().is_empty(), "a conflict is no error");
}

#[test]
fn a_rev_conflict_of_an_add_or_an_import_reloads_and_the_same_button_works_again() {
    for (query, command) in [
        (Query::Add, r#""cmd":"add""#),
        (Query::ProfileImport, r#""cmd":"profile_import""#),
    ] {
        let (target, mut client) = listing(&format!("conflict-{query:?}"), "conflict");
        wait_until(&mut client, "the first refresh", settled);
        let lists = sent(&target, r#""op":"list""#);
        for press in 1..=2 {
            let cmd = if query == Query::Add {
                "add"
            } else {
                "profile_import"
            };
            let commands = vec![json!({ "cmd": cmd, "path": "/mods/new.zip" })];
            client.apply_query(query, json!({ "profile": "restored" }), commands);
            let refusal = answer(&mut client, query).unwrap_err();
            assert!(refusal.conflict(), "{refusal:?}");
            assert_eq!(refusal.sentence(), CONFLICT);
            wait_until(&mut client, "the reload", |c| {
                settled(c) && sent(&target, r#""op":"list""#) >= lists + press
            });
            assert_eq!(sent(&target, command), press, "{query:?}");
        }
    }
}

/// The edit shows in the list at once, and two more requests wait behind it.
/// kjk refuses all three. The list that loads after the first refusal comes
/// while the third request is out, so the list loads again after that one.
#[test]
fn the_list_loads_again_after_a_refused_edit_and_refused_queries() {
    let (_, mut client) = listing("refused-both", "gone");
    client.show("tsl", None);
    wait_until(&mut client, "the list of KOTOR II", |c| {
        settled(c) && c.view().listing.is_some()
    });
    let on = |client: &Client| {
        let setup = client.view().listing.as_ref().unwrap().setup.clone();
        setup.unwrap().workshop.items[0].on
    };
    let command = json!({ "cmd": "workshop_item", "item": "485537937", "on": false });
    client.edit(Edit::Commands(vec![command]), |listing| {
        listing.setup.as_mut().unwrap().workshop.items[0].on = false;
    });
    let approve = json!({ "op": "approve", "plan_id": "plan-1" });
    client.query(Query::Decide, approve);
    let import = json!({ "cmd": "profile_import", "path": "/old.kjkprofile" });
    client.apply_query(Query::ProfileImport, json!({ "game": "tsl" }), vec![import]);
    assert!(!on(&client), "the window shows the edit at once");
    for query in [Query::Decide, Query::ProfileImport] {
        assert!(answer(&mut client, query).is_err(), "{query:?}");
    }
    wait_until(&mut client, "every answer", |c| c.asked.is_empty());
    assert!(on(&client), "kjk refused the edit");
    assert_eq!(
        client.take_errors(),
        ["Steam has no item 485537937 on this computer."]
    );
}

#[test]
fn a_second_press_before_the_answer_adds_a_mod_only_once() {
    let (target, mut client) = listing("double-add", "ok");
    let add = || vec![json!({ "cmd": "add", "path": "/mods/new.zip" })];
    for _ in 0..2 {
        client.apply_query(Query::Add, json!({ "profile": "restored" }), add());
    }
    answer(&mut client, Query::Add).unwrap();
    wait_until(&mut client, "the refresh", settled);
    assert_eq!(sent(&target, r#""op":"apply""#), 1);
    assert!(client.take_answer(Query::Add).is_none());
}

#[test]
fn a_refusal_shows_the_words_of_kjk_but_no_file_system_error() {
    let cases = [
        (
            "BAD_REQUEST",
            "the profile has no mod robes",
            "The profile has no mod robes.",
        ),
        (
            "REV_CONFLICT",
            "The mods changed since revision 3.",
            CONFLICT,
        ),
        (
            "IO",
            "/Users/revan/Library/mods.lock: Permission denied (os error 13)",
            "This computer did not allow kjk to read or change one of its files.",
        ),
        (
            "IO",
            "the copy of robes failed: No space left on device (os error 28)",
            "The disk is full.",
        ),
        (
            "BAD_REQUEST",
            "cannot open mods.toml: The device is not ready. (os error 21)",
            "kjk could not read or write one of its files.",
        ),
        (
            "PATH_DENIED",
            "/kjk/mods/a.kjkprofile is in a folder that only kjk writes to, so choose another folder.",
            "/kjk/mods/a.kjkprofile is in a folder that only kjk writes to, so choose another folder.",
        ),
        (
            "BAD_REQUEST",
            "The folder D:\\Mods has files in it, so kjk cannot move the library there.",
            "The folder D:\\Mods has files in it, so kjk cannot move the library there.",
        ),
        (
            "BAD_REQUEST",
            "kjk is moving the library already, so a second move cannot start.",
            "kjk is moving the library already, so a second move cannot start.",
        ),
        (
            "BAD_REQUEST",
            "the profile file has 2001 mods, and kjk imports at most 2000",
            "The profile file has 2001 mods, and kjk imports at most 2000.",
        ),
        (
            "BAD_REQUEST",
            "the profile file is for Jedi Academy, and kjk imports only profiles for KOTOR and KOTOR II",
            "The profile file is for Jedi Academy, and kjk imports only profiles for KOTOR and KOTOR II.",
        ),
    ];
    for (code, message, expected) in cases {
        let reply = json!({ "error_code": code, "message": message });
        assert_eq!(Refusal::read(&reply).sentence(), expected, "{message}");
    }
}

#[test]
fn a_fix_goes_as_one_batch_and_a_failed_batch_says_why() {
    let cases: [(&str, &[&str]); 2] = [
        ("remove hk-voice", &[]),
        ("broken thing", &["Broken is not a command."]),
    ];
    for (line, errors) in cases {
        let (target, mut client) = listing(&format!("batch-{}", line.len()), "ok");
        client.edit(Edit::Lines(vec![line.to_string()]), |_| {});
        wait_until(&mut client, line, settled);
        let log = received(&target);
        for part in [
            r#""expect_rev":3,"id""#,
            r#""op":"begin","profile":"restored""#,
            &format!(r#""line":"{line}""#),
            r#""op":"end""#,
        ] {
            assert!(log.contains(part), "{line}: {part} in {log}");
        }
        assert_eq!(client.take_errors(), errors, "{line}");
    }
}

#[test]
fn a_state_message_updates_kjk_the_access_and_the_waiting_plans() {
    let mut client = client();
    client.want(Some(stub("live", "live", "0.27.0")));
    wait_until(&mut client, "the plan", |c| {
        settled(c) && !c.view().plans.is_empty()
    });
    assert!(client.has("state") && client.has("play_game"));
    assert!(!client.has("export"));
    let view = client.view();
    let live = view.live.as_ref().unwrap();
    assert!(view.running);
    assert_eq!(view.playing[0].name.as_deref(), Some("Restored and fixed"));
    assert_eq!(view.access.unwrap().mode, Mode::Ask);
    assert_eq!(
        live.ais().map(|ai| ai.name.as_str()).collect::<Vec<_>>(),
        ["Claude Code"]
    );
    assert_eq!(view.plans[0].plan_id, "plan-1");
    assert_eq!(view.plans[0].commands()[0]["cmd"], "disable");
    assert_eq!(view.plans[0].predicted.health.as_ref().unwrap().warnings, 1);
    assert_eq!(view.library.len(), 3);
    assert_eq!(view.library[0].key(), "k1cp@1.10.0");
    assert_eq!(view.library[0].options().len(), 2);
    assert!(view.library[1].used_by.is_empty());
}

/// Settings shows the folders of the last `state` message, and the next
/// message comes only a moment after the reply.
#[test]
fn the_reply_to_folders_changes_the_folders_of_the_last_state_message() {
    let (_, mut client) = listing("live-folders", "live");
    let cases = [
        (json!({ "keep_downloads": true }), "/kjk/mods/library"),
        (json!({ "library": "/mods" }), "/mods"),
    ];
    for (change, library) in cases {
        let mut request = change;
        request["op"] = json!("folders");
        client.query(Query::Folders, request);
        answer(&mut client, Query::Folders).unwrap();
        let live = client.view().live.as_ref().unwrap();
        assert_eq!(live.folders.library, Path::new(library));
        assert!(live.folders.keep_downloads, "{library}");
    }
}

/// Only the list of KOTOR II has the titles of the Steam Workshop items.
#[test]
fn a_steam_workshop_item_keeps_its_title_while_mods_shows_kotor() {
    let mut client = client();
    client.want(Some(stub("item-titles", "ok", "0.27.0")));
    let tslrcm = "\"The Sith Lords Restored Content Mod (TSLRCM)\"";
    for (game, title) in [("k1", "485537937"), ("tsl", tslrcm), ("k1", tslrcm)] {
        client.show(game, None);
        wait_until(&mut client, game, |c| {
            settled(c) && c.view().listing.is_some()
        });
        assert_eq!(client.view().item_in_words("485537937"), title, "{game}");
        let summary = &client.view().history[1];
        let expected = format!("Turned off the Steam Workshop item {title}.");
        assert_eq!(summary.summary(), expected, "{game}");
    }
}

/// The answer to `query`, once the service sent it.
fn answer(client: &mut Client, query: Query) -> Answer {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        client.poll();
        if let Some(answer) = client.take_answer(query) {
            return answer;
        }
        assert!(Instant::now() < deadline, "no answer to {query:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn inspect_answers_what_an_archive_holds_or_why_it_cannot_be_read() {
    let (_, mut client) = listing("inspect", "ok");
    let cases = [
        ("/mods/new.zip", Ok("New Mod")),
        ("/mods/broken.zip", Err("ARCHIVE_INVALID")),
        ("/mods/old.rar", Err("ARCHIVE_INVALID")),
    ];
    for (path, expected) in cases {
        client.query(Query::Inspect, json!({ "op": "inspect", "path": path }));
        assert!(client.asking(Query::Inspect));
        let answer = answer(&mut client, Query::Inspect);
        match (answer, expected) {
            (Ok(value), Ok(name)) => {
                let found: view::Inspection = serde_json::from_value(value).unwrap();
                assert_eq!(found.name(), name);
                assert_eq!(found.options().len(), 2);
            }
            (Err(refusal), Err(code)) => assert_eq!(refusal.code, code, "{path}"),
            (other, _) => panic!("{path}: {other:?}"),
        }
    }
}

#[test]
fn a_newer_query_or_a_cancel_drops_the_older_answer() {
    let (target, mut client) = listing("replace", "ok");
    for path in ["/mods/first.zip", "/mods/tsl.zip"] {
        client.query(Query::Inspect, json!({ "op": "inspect", "path": path }));
    }
    let value = answer(&mut client, Query::Inspect).unwrap();
    assert_eq!(value["id"], "tsl-mod");
    client.query(
        Query::Inspect,
        json!({ "op": "inspect", "path": "/mods/x.zip" }),
    );
    client.cancel(Query::Inspect);
    wait_until(&mut client, "the third reply", |_| {
        received(&target).matches(r#""op":"inspect""#).count() == 3
    });
    std::thread::sleep(Duration::from_millis(100));
    client.poll();
    assert!(client.take_answer(Query::Inspect).is_none());
}

#[test]
fn a_dry_run_changes_nothing_and_an_add_makes_a_revision() {
    let (target, mut client) = listing("adds", "ok");
    let add = json!({ "cmd": "add", "path": "/mods/new.zip", "at": "end" });
    let to = json!({ "profile": "restored" });
    client.apply_query(Query::DryRun, to.clone(), vec![add.clone()]);
    let dry = answer(&mut client, Query::DryRun).unwrap();
    let issues = client.issues_in(&dry, "issues_added", ("new-mod", "New Mod"));
    let titles: Vec<&str> = issues.iter().map(view::Issue::title).collect();
    assert_eq!(
        titles,
        ["\"New Mod\" replaces a conversation of \"K1 Community Patch\""]
    );
    assert_eq!(client.view().rev, 3);
    client.apply_query(Query::Add, to, vec![add]);
    answer(&mut client, Query::Add).unwrap();
    wait_until(&mut client, "the refresh", settled);
    assert_eq!(client.view().shown, 4);
    let applies = sent(&target, r#""op":"apply""#);
    assert_eq!((applies, sent(&target, r#""dry_run":true"#)), (2, 1));
}

#[test]
fn a_library_move_reports_its_progress_and_what_moved() {
    let (_, mut client) = listing("folders", "ok");
    client.query(
        Query::Folders,
        json!({ "op": "folders", "library": "/new/library" }),
    );
    let mut seen = BTreeSet::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let answer = loop {
        client.poll();
        if let Some(progress) = client.progress_of(Query::Folders) {
            seen.insert((progress.stage.clone(), progress.done, progress.total));
        }
        if let Some(answer) = client.take_answer(Query::Folders) {
            break answer;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    };
    let value = answer.unwrap();
    assert_eq!(value["moved"]["files"], 2);
    assert!(client.progress_of(Query::Folders).is_none());
    // The first message may come in the same poll as the second one.
    assert!(seen.contains(&("copy".to_string(), 2, 2)), "{seen:?}");
}

/// Plays the frames of the window for `time`: it reads the service and asks
/// for the full check when that is due at the time `now` tells. On a busy
/// computer it goes on until the service answered everything, but for
/// [`PATIENCE`] at most.
fn frames(client: &mut Client, time: Duration, now: impl Fn() -> Instant) {
    let start = Instant::now();
    let waits = |client: &Client| !client.asked.is_empty() && start.elapsed() < PATIENCE;
    while start.elapsed() < time || waits(client) {
        client.poll();
        client.check_shown(now());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_full_check_of_a_revision_runs_once_also_when_it_fails() {
    // A kjk without the feature is never asked.
    let cases = [
        ("ok", 1, true),
        ("no_check", 1, false),
        ("no_game", 1, false),
        ("plain", 0, false),
    ];
    for (mode, checks, current) in cases {
        let (target, mut client) = listing(&format!("check-{mode}"), mode);
        frames(&mut client, Duration::from_millis(400), Instant::now);
        let asked = r#""game":"k1","id":"#;
        let log = received(&target);
        let lines: Vec<&str> = (log.lines())
            .filter(|line| line.contains(r#""op":"check""#))
            .collect();
        assert_eq!(lines.len(), checks, "{mode}: {log}");
        assert!(lines.iter().all(|line| line.contains(asked)), "{lines:?}");
        let health = &client.view().listing.as_ref().unwrap().health;
        assert_eq!(!health.check_needed(), current, "{mode}");
        assert!(client.take_errors().is_empty(), "{mode}");
    }
}

#[test]
fn a_library_move_asks_for_the_full_check_of_the_same_revision_again() {
    for (mode, checks) in [("ok", 2), ("no_check", 1)] {
        let (target, mut client) = listing(&format!("check-moved-{mode}"), mode);
        let move_to = |client: &mut Client, folder: &str| {
            let request = json!({ "op": "folders", "library": folder });
            client.query(Query::Folders, request);
            answer(client, Query::Folders).unwrap();
            frames(client, Duration::from_millis(400), Instant::now);
        };
        // The launcher learns the folder first, and this moves nothing.
        move_to(&mut client, "/kjk/mods/library");
        assert_eq!(sent(&target, r#""op":"check""#), 1, "{mode}");
        move_to(&mut client, "/mods");
        assert_eq!(sent(&target, r#""op":"check""#), checks, "{mode}");
    }
}

/// The service says that the check is missing after the player chose a new
/// folder. That makes no revision.
#[test]
fn a_new_game_folder_asks_for_the_full_check_of_the_same_revision_again() {
    for (mode, missing, checks) in [("ok", true, 2), ("ok", false, 1), ("no_check", true, 2)] {
        let (target, mut client) = listing(&format!("check-folder-{mode}-{missing}"), mode);
        frames(&mut client, Duration::from_millis(400), Instant::now);
        assert_eq!(sent(&target, r#""op":"check""#), 1, "{mode}");
        if missing {
            fs::write(target.dir.join("log.new_folder"), "").unwrap();
        }
        client.game_folder_changed();
        frames(&mut client, Duration::from_millis(400), Instant::now);
        let all = sent(&target, r#""op":"check""#);
        assert_eq!(all, checks, "{mode}, missing: {missing}");
    }
}

#[test]
fn the_reply_to_a_full_check_can_come_after_later_replies() {
    let (_, mut client) = listing("check-late", "slow_check");
    client.check_shown(Instant::now());
    assert!(client.checking());
    let path = json!({ "op": "inspect", "path": "/mods/new.zip" });
    client.query(Query::Inspect, path);
    let mod_file = answer(&mut client, Query::Inspect).unwrap();
    assert_eq!(mod_file["id"], "new-mod");
    assert!(client.checking(), "the check is still out");
    wait_until(&mut client, "the check", |c| !c.checking() && settled(c));
    let health = &client.view().listing.as_ref().unwrap().health;
    assert!(!health.check_needed());
}

#[test]
fn a_full_check_ends_with_the_service() {
    let (target, mut client) = quiet("check-stopped", "slow_check");
    client.check_shown(Instant::now());
    assert!(client.checking());
    let check = r#""op":"check""#;
    wait_until(&mut client, "the request", |_| sent(&target, check) == 1);
    client.restart();
    wait_until(&mut client, "the second run", |c| {
        settled(c) && c.view().listing.is_some()
    });
    assert!(!client.checking());
    // It counts as a check that failed, so the launcher does not ask again.
    frames(&mut client, Duration::from_millis(200), Instant::now);
    assert_eq!(sent(&target, check), 1);
}

#[test]
fn a_change_gets_its_full_check_two_seconds_later() {
    let (target, mut client) = listing("check-later", "ok");
    let check = r#""op":"check""#;
    frames(&mut client, Duration::from_millis(400), Instant::now);
    assert_eq!(sent(&target, check), 1);
    turn_off(&mut client, "k1cp");
    wait_until(&mut client, "the edit", settled);
    let wait = client.check_shown(Instant::now()).unwrap();
    assert!(wait <= check::AFTER_CHANGE && wait > Duration::from_secs(1));
    assert_eq!(sent(&target, check), 1);
    let later = || Instant::now() + check::AFTER_CHANGE;
    frames(&mut client, Duration::from_millis(400), later);
    assert_eq!(sent(&target, check), 2);
}

#[test]
fn a_service_that_does_not_stop_in_time_is_killed() {
    let (target, mut client) = quiet("stuck", "stuck_end");
    let started = Instant::now();
    client.shut_down();
    assert!(started.elapsed() < STOP_GRACE + Duration::from_secs(3));
    let log = received(&target);
    let pid = log.lines().last().unwrap().strip_prefix("stuck ").unwrap();
    let alive = std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "the process {pid} still runs");
}

#[test]
fn no_service_stays_behind_when_the_launcher_ends() {
    type End = fn(Client);
    let ways: [(&str, End); 2] = [
        ("shut-down", |mut client| {
            client.shut_down();
            // The launcher may be killed now, so nothing else stops it.
            std::mem::forget(client);
        }),
        ("drop", drop),
    ];
    for (way, end) in ways {
        let (target, client) = quiet(way, "slow_end");
        end(client);
        assert!(received(&target).ends_with("stopped\n"), "{way}");
    }
}

#[test]
fn a_question_that_the_service_did_not_answer_can_be_asked_again() {
    let (_, mut client) = listing("crash-read", "crash_read");
    let inspect = json!({ "op": "inspect", "path": "/mods/new.zip" });
    client.query(Query::Inspect, inspect.clone());
    let refusal = answer(&mut client, Query::Inspect).unwrap_err();
    assert!(refusal.stopped(), "{refusal:?}");
    wait_until(&mut client, "the second run", loaded);
    client.query(Query::Inspect, inspect);
    let found = answer(&mut client, Query::Inspect).unwrap();
    assert_eq!(found["id"], "new-mod");
}

#[test]
fn a_query_without_a_service_fails_at_once() {
    let mut client = client();
    client.query(Query::Inspect, json!({ "op": "inspect", "path": "/x" }));
    let refusal = client.take_answer(Query::Inspect).unwrap().unwrap_err();
    assert!(refusal.message.contains("not running"));
    assert!(!client.asking(Query::Inspect));
}

#[test]
fn files_export_and_import_talk_to_the_service() {
    let (target, mut client) = listing("mod-list-features", "ok");
    assert!(client.has("file_search"));
    assert!(client.has("ignore_warnings"));
    assert!(client.has("touched_mods"));
    assert!(client.has("profile_export_import"));

    client.query(
        Query::Files,
        json!({ "op": "files", "profile": "restored", "query": "vandar" }),
    );
    let found = answer(&mut client, Query::Files).unwrap();
    assert_eq!(found["matches"][0]["mod"], "k1cp");

    client.query(
        Query::ProfileExport,
        json!({ "op": "profile_export", "profile": "restored", "path": "/tmp/restored.kjkprofile" }),
    );
    let exported = answer(&mut client, Query::ProfileExport).unwrap();
    assert_eq!(exported["mods"], 2);
    assert_eq!(exported["local_mods"], 1);

    client.apply_query(
        Query::ProfileImport,
        json!({ "game": "k1" }),
        vec![json!({ "cmd": "profile_import", "path": "/tmp/restored.kjkprofile" })],
    );
    let imported = answer(&mut client, Query::ProfileImport).unwrap();
    assert_eq!(imported["results"][0]["name"], "Imported");
    assert_eq!(
        imported["results"][0]["matched"].as_array().unwrap().len(),
        1
    );
    wait_until(&mut client, "the import refresh", settled);
    assert_eq!(client.view().shown, 4);
    for request in [
        r#""op":"files","profile":"restored","query":"vandar""#,
        r#""op":"profile_export","path":"/tmp/restored.kjkprofile","profile":"restored""#,
        r#""commands":[{"cmd":"profile_import","path":"/tmp/restored.kjkprofile"}]"#,
    ] {
        assert_eq!(sent(&target, request), 1, "{request}");
    }
}

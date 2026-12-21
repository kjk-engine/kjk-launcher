//! The client against `tests/stub_serve.sh`, a stand-in for `kjk mod serve`.

use super::*;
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

/// Reads the service until `done`, and fails after twenty seconds.
fn wait_until(client: &mut Client, what: &str, done: impl Fn(&Client) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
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
    assert!(
        client.report().contains("exited with code 1"),
        "{}",
        client.report()
    );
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
    let deadline = Instant::now() + Duration::from_secs(5);
    while received(&target).matches(r#""op":"status""#).count() < 2 {
        assert!(Instant::now() < deadline, "no second status request");
        client.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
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
    client.show_game(Some("k1"));
    wait_until(&mut client, "the list", |c| c.view().listing.is_some());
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
    let (target, client) = listing("list", "ok");
    assert!(received(&target).contains(r#""game":"k1","id""#));
    let listing = client.view().listing.as_ref().unwrap();
    assert_eq!(listing.profile, "restored");
    assert_eq!(listing.mods().count(), 4, "two foundations are left out");
    assert!(listing.find("k1cp").unwrap().pinned);
    assert_eq!(
        listing.find("hk-voice").unwrap().paused.as_deref(),
        Some("M109")
    );
    assert_eq!(listing.issues.len(), 2);
    assert_eq!(listing.group_of("k1cp"), Some("Fixes"));
    assert_eq!(client.view().shown, 3);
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
fn a_fix_goes_as_one_batch_and_a_failed_batch_says_why() {
    let cases: [(&str, &[&str]); 2] = [
        ("remove hk-voice", &[]),
        ("broken thing", &["broken is not a command."]),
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
    assert!(client.has("state") && client.has("groups"));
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
    assert_eq!(view.library.len(), 2);
    assert_eq!(view.library[0].key(), "k1cp@1.10.0");
    assert_eq!(view.library[0].options().len(), 2);
    assert!(view.library[1].used_by.is_empty());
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
    client.apply_query(Query::DryRun, to.clone(), vec![add.clone()], true);
    let dry = answer(&mut client, Query::DryRun).unwrap();
    assert_eq!(dry["issues_added"].as_array().unwrap().len(), 1);
    assert_eq!(client.view().rev, 3);
    client.apply_query(Query::Add, to, vec![add], false);
    answer(&mut client, Query::Add).unwrap();
    wait_until(&mut client, "the refresh", settled);
    assert_eq!(client.view().shown, 4);
    assert!(received(&target).contains(r#""dry_run":true"#));
}

#[test]
fn a_library_move_reports_its_progress_and_what_moved() {
    let (_, mut client) = listing("folders", "ok");
    client.query(
        Query::Folders,
        json!({ "op": "folders", "library": "/new/library" }),
    );
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    let answer = loop {
        client.poll();
        if let Some(progress) = client.progress_of(Query::Folders) {
            seen.push(progress.done);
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
    // The progress may arrive in the same poll as the reply.
    assert!(seen.iter().all(|done| *done <= 2), "{seen:?}");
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
        false,
    );
    let imported = answer(&mut client, Query::ProfileImport).unwrap();
    assert_eq!(imported["results"][0]["name"], "Imported");
    assert_eq!(
        imported["results"][0]["matched"].as_array().unwrap().len(),
        1
    );
    wait_until(&mut client, "the import refresh", settled);
    assert_eq!(client.view().shown, 4);
    assert!(received(&target).contains(r#""op":"profile_export""#));
}

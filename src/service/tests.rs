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

/// Reads the service until `done`, and fails after ten seconds.
fn wait_until(client: &mut Client, what: &str, done: impl Fn(&Client) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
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
    let expected = [
        r#""commands":[{"cmd":"profile_use","slug":"default-k1"}]"#,
        r#""expect_rev":3"#,
        r#""change":"off""#,
        r#""change":"pause""#,
    ];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        client.poll();
        let log = received(&target);
        if expected.iter().all(|part| log.contains(part)) {
            break;
        }
        assert!(Instant::now() < deadline, "{log}");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!received(&target).contains(r#""actor":"Claude"#));
}

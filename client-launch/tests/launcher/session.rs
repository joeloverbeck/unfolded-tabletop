//! Seam: a session that [`Launcher::start`] gives a game that may start one: what its
//! client is given, what stays apart beside another session, and what still refuses it.
//! Expected values are written out here, from what Campaign Unfolded's launcher did at
//! `3081fcd` for its own seats.

use crate::support::{BELL_TOWER, LEAVES_ITS_ENVIRONMENT, TestMachine, given_environment};
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use unfolded_client_launch::{
    Client, Example, Game, Launcher, Refusal, Seat, Session, SignIn, Start, Supplied,
    admission_path, started_path,
};

use Client::{ClaudeCode, Codex};
use Start::{Continued, Fresh};

#[track_caller]
fn start(machine: &TestMachine, client: Client, seat: &Seat, how: Start) -> Session {
    machine
        .launcher
        .start(client, seat, how)
        .unwrap_or_else(|refused| panic!("{refused:?}"))
}

/// The one cause for which `client` starts no session of `seat`.
#[track_caller]
fn cause(launcher: &Launcher, client: Client, seat: &Seat) -> Refusal {
    let mut refused = launcher.start(client, seat, Fresh).unwrap_err().refused;
    assert_eq!(refused.len(), 1, "{refused:?}");
    refused.remove(0)
}

/// Run `session`'s stand-in client to its end, and give the environment it was given.
fn environment(machine: &TestMachine, session: &Session) -> Vec<String> {
    machine.set("claude-session", LEAVES_ITS_ENVIRONMENT);
    machine.set("codex-session", LEAVES_ITS_ENVIRONMENT);
    assert!(session.command().status().unwrap().success());
    given_environment(&session.folder)
}

fn text(path: impl AsRef<Path>) -> String {
    std::fs::read_to_string(path).unwrap()
}

fn mode(path: impl AsRef<Path>) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

/// The owner's environment has a key, token, gateway, proxy, provider, home, display,
/// session bus and runtime folder of its own, and none of them reaches a session.
#[test]
fn a_session_inherits_the_allowlist_of_the_owners_environment_and_nothing_else() {
    let mut machine = TestMachine::ready();
    for line in [
        "USER=owner",
        "LOGNAME=owner",
        "SHELL=/bin/bash",
        "LANG=en_GB.UTF-8",
        "LANGUAGE=en",
        "LC_ALL=C.UTF-8",
        "LC_CTYPE=C.UTF-8",
        "LC_MESSAGES=C.UTF-8",
        "TERM=xterm-256color",
        "COLORTERM=truecolor",
        "TERMINFO=/usr/share/terminfo",
        "ANTHROPIC_API_KEY=x",
        "ANTHROPIC_AUTH_TOKEN=x",
        "ANTHROPIC_BASE_URL=x",
        "CLAUDE_CODE_OAUTH_TOKEN=x",
        "CLAUDE_CODE_USE_BEDROCK=1",
        "CLAUDE_CONFIG_DIR=/home/owner/.claude",
        "OPENAI_API_KEY=x",
        "CODEX_API_KEY=x",
        "CODEX_HOME=/home/owner/.codex",
        "HTTPS_PROXY=x",
        "GH_TOKEN=x",
        "SSH_AUTH_SOCK=/run/user/1000/ssh",
        "DISPLAY=:0",
        "WAYLAND_DISPLAY=wayland-0",
        "XAUTHORITY=/home/owner/.Xauthority",
        "DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus",
        "XDG_RUNTIME_DIR=/run/user/1000",
        "XDG_CONFIG_HOME=/home/owner/.config",
        "TMPDIR=/home/owner/tmp",
        "BASH_ENV=/home/owner/.bashrc",
    ] {
        let (key, value) = line.split_once('=').unwrap();
        let env = &mut machine.launcher.machine.env;
        env.push((key.into(), value.into()));
    }
    let data = machine.data("").display().to_string();
    let data = data.trim_end_matches('/');
    let bin = machine.bin.display();

    let seat = machine.seat("keeper");
    for (client, own) in [
        (
            ClaudeCode,
            [
                "ANTHROPIC_CONFIG_DIR=<data>/clients/claude/profiles",
                "CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1",
                "CLAUDE_CODE_DISABLE_AUTO_MEMORY=1",
                "CLAUDE_CODE_DISABLE_CLAUDE_MDS=1",
                "CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS=1",
                "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1",
                "CLAUDE_CODE_DISABLE_TERMINAL_TITLE=1",
                "CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=false",
                "CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS=0",
                "CLAUDE_CONFIG_DIR=<data>/clients/claude",
                "DISABLE_AUTOUPDATER=1",
                "ENABLE_CLAUDEAI_MCP_SERVERS=false",
                "ENABLE_TOOL_SEARCH=false",
            ]
            .as_slice(),
        ),
        (
            Codex,
            &["CODEX_HOME=<data>/clients/codex/seats/monday.keeper"],
        ),
    ] {
        let session = start(&machine, client, &seat, Fresh);
        let runtime = session.runtime().display().to_string();
        let path = format!("PATH={bin}");
        let mut expected: Vec<String> = own
            .iter()
            .copied()
            .chain([
                "COLORTERM=truecolor",
                "DBUS_SESSION_BUS_ADDRESS=unix:path=<runtime>/no-session-bus",
                "GIT_CEILING_DIRECTORIES=<data>/sessions",
                "HOME=<data>/sessions/keeper",
                "LANG=en_GB.UTF-8",
                "LANGUAGE=en",
                "LC_ALL=C.UTF-8",
                "LC_CTYPE=C.UTF-8",
                "LC_MESSAGES=C.UTF-8",
                "LOGNAME=owner",
                &path,
                "SHELL=/bin/bash",
                "TERM=xterm-256color",
                "TERMINFO=/usr/share/terminfo",
                "USER=owner",
                "XDG_CACHE_HOME=<data>/sessions/keeper/.cache",
                "XDG_CONFIG_HOME=<data>/sessions/keeper/.config",
                "XDG_DATA_HOME=<data>/sessions/keeper/.local/share",
                "XDG_RUNTIME_DIR=<runtime>",
                "XDG_STATE_HOME=<data>/sessions/keeper/.local/state",
            ])
            .map(|line| line.replace("<data>", data).replace("<runtime>", &runtime))
            .collect();
        expected.sort();

        assert_eq!(environment(&machine, &session), expected, "{client:?}");
    }
}

/// The version and sign-in checks run the client too, from a home of the launcher's own.
#[test]
fn a_check_of_a_client_gives_it_nothing_of_the_owners_either() {
    let mut machine = TestMachine::ready();
    for (key, value) in [("ANTHROPIC_API_KEY", "x"), ("DISPLAY", ":0")] {
        let env = &mut machine.launcher.machine.env;
        env.push((key.into(), value.into()));
    }

    for client in Client::ALL {
        machine.launcher.readiness(client);

        let name = client.name();
        let env = text(machine.bin.join(format!("{name}-check-env")));
        let own = machine.data(&format!("clients/{name}-home"));
        let home = format!("export HOME='{}'", own.display());
        assert!(env.lines().any(|line| line == home), "{env}");
        for outside in ["ANTHROPIC_API_KEY", "DISPLAY"] {
            assert!(!env.contains(outside), "{env}");
        }
    }
}

#[test]
fn a_fresh_session_and_a_continued_one_are_each_asked_the_games_own_line() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let folder = seat.folder.to_str().unwrap();
    let started = |client, how| {
        let session = start(&machine, client, &seat, how);
        assert_eq!(session.program, machine.bin.join(client.name()));
        assert_eq!(session.folder, seat.folder);
        (session.args, session.typed)
    };

    let (claude, typed) = started(ClaudeCode, Fresh);
    assert_eq!(typed, Some("Come in: call look."));
    let (continued, typed) = started(ClaudeCode, Continued);
    assert_eq!(typed, Some("Come back in: call look."));
    assert_eq!(continued[..claude.len()], claude);
    assert_eq!(continued[claude.len()..], ["--continue"]);

    let codex = ["--profile", "bell-keeper", "--cd", folder];
    assert_eq!(
        started(Codex, Fresh),
        (
            [&codex[..], &["Come in: call look."]]
                .concat()
                .iter()
                .map(OsString::from)
                .collect(),
            None
        )
    );
    assert_eq!(
        started(Codex, Continued),
        (
            [&["resume", "--last"], &codex[..]]
                .concat()
                .iter()
                .map(OsString::from)
                .collect(),
            Some("Come back in: call look.")
        )
    );
}

#[test]
fn two_sessions_side_by_side_each_have_what_is_theirs_alone() {
    let machine = TestMachine::ready();
    for client in Client::ALL {
        let seats = ["keeper", "guest"].map(|name| machine.seat(name));
        let sessions = seats
            .each_ref()
            .map(|seat| start(&machine, client, seat, Fresh));

        // Both run at once: each waits until the other has started.
        let meets = "PATH=/usr/bin:/bin; touch here; until [ -e ../keeper/here ] && [ -e ../guest/here ]; \
                     do sleep 0.01; done; env -0 > env\n";
        machine.set(&format!("{}-session", client.name()), meets);
        let running = sessions
            .each_ref()
            .map(|session| session.command().spawn().unwrap());
        for mut client in running {
            assert!(client.wait().unwrap().success());
        }

        let [one, other] = seats.each_ref().map(|seat| {
            given_environment(&seat.folder)
                .into_iter()
                .filter(|line| {
                    ["HOME=", "XDG_RUNTIME_DIR=", "CODEX_HOME="]
                        .iter()
                        .any(|own| line.starts_with(own))
                })
                .collect::<Vec<_>>()
        });
        assert_eq!(one.len(), if client == Codex { 3 } else { 2 });
        assert!(
            one.iter().all(|own| !other.contains(own)),
            "{one:?} {other:?}"
        );
        assert_ne!(sessions[0].runtime(), sessions[1].runtime());

        for (seat, theirs) in [(&seats[0], &seats[1]), (&seats[1], &seats[0])] {
            let profile = match client {
                ClaudeCode => text(seat.folder.join("mcp.json")),
                Codex => text(
                    machine
                        .data("clients/codex/seats")
                        .join(&seat.key)
                        .join(format!("{}.config.toml", seat.name)),
                ),
            };
            assert!(profile.contains(&seat.args[1]), "{profile}");
            assert!(!profile.contains(&theirs.args[1]), "{profile}");
        }
        for seat in &seats {
            std::fs::remove_file(seat.folder.join("here")).unwrap();
        }
    }
    // Each Codex home holds one seat's profile, and is signed in by the owner's one sign-in.
    for (key, name) in [
        ("monday.keeper", "bell-keeper"),
        ("monday.guest", "bell-guest"),
    ] {
        let home = machine.data("clients/codex/seats").join(key);
        let profiles: Vec<_> = std::fs::read_dir(&home)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|file| file.ends_with(".config.toml"))
            .collect();
        assert_eq!(profiles, [format!("{name}.config.toml")]);
        assert_eq!(
            std::fs::read_link(home.join("auth.json")).unwrap(),
            machine.data("clients/codex/auth.json")
        );
    }
}

#[test]
fn seats_that_start_at_once_keep_each_others_change_to_the_claude_code_home_they_share() {
    let machine = TestMachine::ready();
    let state = machine.data("clients/claude/.claude.json");
    machine.put(
        state.clone(),
        r#"{"oauthAccount": {"the client's": "own"}}"#,
    );
    machine.put(
        machine.data("clients/claude/settings.json"),
        r#"{"theme": "light"}"#,
    );
    let seats: Vec<Seat> = (0..6).map(|n| machine.seat(&format!("seat-{n}"))).collect();

    std::thread::scope(|scope| {
        for seat in &seats {
            let launcher = &machine.launcher;
            scope.spawn(move || launcher.start(ClaudeCode, seat, Fresh).unwrap());
        }
    });

    let state: serde_json::Value = serde_json::from_str(&text(state)).unwrap();
    assert_eq!(state["oauthAccount"]["the client's"], "own");
    assert_eq!(state["hasCompletedOnboarding"], true);
    for seat in &seats {
        let project = &state["projects"][seat.folder.to_str().unwrap()];
        assert_eq!(project["hasTrustDialogAccepted"], true);
    }
    assert_eq!(
        text(machine.data("clients/claude/settings.json")),
        r#"{
  "cleanupPeriodDays": 36500,
  "crossSessionInbound": "refuse",
  "forceLoginMethod": "claudeai",
  "syncClaudeAiPlugins": false,
  "syncClaudeAiSkills": false,
  "theme": "light"
}"#
    );
}

#[test]
fn a_start_turns_the_accounts_skills_and_plugins_off_in_a_home_that_a_client_has_run_in() {
    let machine = TestMachine::ready();
    let settings = machine.data("clients/claude/settings.json");
    machine.put(
        settings.clone(),
        r#"{"syncClaudeAiSkills": true, "syncClaudeAiPlugins": true, "theme": "light"}"#,
    );

    machine
        .launcher
        .start(ClaudeCode, &machine.seat("keeper"), Fresh)
        .unwrap();

    let written: serde_json::Value = serde_json::from_str(&text(settings)).unwrap();
    assert_eq!(written["syncClaudeAiSkills"], false);
    assert_eq!(written["syncClaudeAiPlugins"], false);
    assert_eq!(written["theme"], "light");
    let readiness = machine.launcher.readiness(ClaudeCode);
    assert!(readiness.ready(), "{:?}", readiness.refused);
}

#[test]
fn a_start_replaces_every_setting_but_the_owners_theme() {
    let machine = TestMachine::ready();
    let settings = machine.data("clients/claude/settings.json");
    machine.put(
        settings.clone(),
        r#"{"cleanupPeriodDays": 7, "crossSessionInbound": "allow",
            "syncClaudeAiPlugins": true, "syncClaudeAiSkills": true, "theme": null}"#,
    );

    machine
        .launcher
        .start(ClaudeCode, &machine.seat("keeper"), Fresh)
        .unwrap();

    assert_eq!(
        text(settings),
        r#"{
  "cleanupPeriodDays": 36500,
  "crossSessionInbound": "refuse",
  "forceLoginMethod": "claudeai",
  "syncClaudeAiPlugins": false,
  "syncClaudeAiSkills": false,
  "theme": null
}"#
    );
}

#[test]
fn a_launch_keeps_each_seats_session_admission_beside_its_folder_for_the_owner_alone() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let given = |seat: &Seat| {
        let config: serde_json::Value =
            serde_json::from_str(&text(seat.folder.join("mcp.json"))).unwrap();
        let env = &config["mcpServers"]["bell-seat"]["env"];
        env["BELL_ADMISSION"].as_str().unwrap().to_owned()
    };

    let _first = start(&machine, ClaudeCode, &seat, Fresh);
    let record = admission_path(&seat.folder);
    assert_eq!(record, machine.data("sessions/keeper.admitted"));
    assert_eq!(mode(&record), 0o600);
    let first: serde_json::Value = serde_json::from_str(&text(&record)).unwrap();
    assert_eq!(first["client"], "claude");
    assert_eq!(first["version"], "3.1.4");
    assert_eq!(first["token"], given(&seat));

    let _second = start(&machine, ClaudeCode, &seat, Continued);
    let second: serde_json::Value = serde_json::from_str(&text(&record)).unwrap();
    assert_eq!(second["token"], given(&seat));
    assert_ne!(second["token"], first["token"]);
}

/// One folder is one seat's, however the game spells it.
#[test]
fn a_folder_spelled_another_way_is_the_same_seats() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let mut slashed = seat.clone();
    slashed.folder = machine.data("sessions//./keeper/");

    let session = start(&machine, Codex, &slashed, Fresh);

    let record = machine.data("sessions/keeper.admitted");
    assert_eq!(admission_path(&slashed.folder), record);
    assert_eq!(
        started_path(&slashed.folder),
        machine.data("sessions/keeper.started.json")
    );
    let plain = start(&machine, Codex, &seat, Continued);
    assert_eq!(plain.runtime(), session.runtime());
}

#[test]
fn a_seats_runtime_folder_is_the_owners_alone_and_goes_with_its_last_session() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");

    let first = start(&machine, ClaudeCode, &seat, Fresh);
    let runtime = first.runtime().to_owned();
    assert_eq!(runtime.parent(), Some(machine.root("tmp").as_path()));
    assert_eq!(mode(&runtime), 0o700);
    std::fs::write(runtime.join("left-behind"), "").unwrap();
    let second = start(&machine, ClaudeCode, &seat, Continued);
    assert_eq!(second.runtime(), runtime);
    drop(first);
    assert!(runtime.exists(), "A session that still runs in it kept it");
    drop(second);
    assert!(!runtime.exists(), "The last session took it away");

    // One that nobody held, as a launcher killed outright leaves it, is used again.
    std::fs::create_dir(&runtime).unwrap();
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
    drop(start(&machine, ClaudeCode, &seat, Fresh));
    assert!(!runtime.exists());
}

/// The ending session's launcher holds the folder alone while it removes it.
#[test]
fn a_session_that_starts_while_its_seats_runtime_folder_is_removed_is_refused() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let session = start(&machine, Codex, &seat, Fresh);
    let runtime = session.runtime().to_owned();
    drop(session);
    std::fs::create_dir(&runtime).unwrap();
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700)).unwrap();
    let removing = std::fs::File::open(&runtime).unwrap();
    removing.lock().unwrap();

    let refused = std::thread::scope(|scope| {
        let starting = scope.spawn(|| cause(&machine.launcher, Codex, &seat));
        wait_until_blocked_on(&runtime);
        assert!(!starting.is_finished());
        std::fs::remove_dir_all(&runtime).unwrap();
        removing.unlock().unwrap();
        starting.join().unwrap()
    });

    assert!(matches!(refused, Refusal::RuntimeRemoved { folder } if folder == runtime));
    drop(start(&machine, Codex, &seat, Fresh));
}

/// Wait until a `flock` of `folder` waits for another: `/proc/locks` marks it `->` and names
/// the folder by its inode.
fn wait_until_blocked_on(folder: &Path) {
    use std::os::unix::fs::MetadataExt;
    let inode = format!(":{}", std::fs::metadata(folder).unwrap().ino());
    let until = Instant::now() + Duration::from_secs(20);
    while !text("/proc/locks").lines().any(|lock| {
        lock.contains("-> FLOCK") && lock.split_whitespace().any(|field| field.ends_with(&inode))
    }) {
        assert!(Instant::now() < until, "No start waited for the removal");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_runtime_folder_that_is_not_the_owners_alone_is_refused() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let runtime = start(&machine, Codex, &seat, Fresh).runtime().to_owned();

    std::fs::create_dir(&runtime).unwrap();
    std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o755)).unwrap();
    let open = cause(&machine.launcher, Codex, &seat);
    std::fs::remove_dir(&runtime).unwrap();
    std::os::unix::fs::symlink(&machine.home, &runtime).unwrap();
    let link = cause(&machine.launcher, Codex, &seat);

    for refused in [open, link] {
        assert!(matches!(refused, Refusal::RuntimeNotPrivate { folder } if folder == runtime));
    }
}

/// Claude Code would keep the messaging socket of a session whose runtime folder is too
/// deep in a folder of `/tmp` beside every other session's.
#[test]
fn a_runtime_folder_too_deep_for_a_socket_is_refused_to_claude_code_alone() {
    let mut machine = TestMachine::ready();
    let deep = machine.root(&"d".repeat(60));
    std::fs::create_dir_all(deep.join("tmp")).unwrap();
    machine.launcher.machine.root = deep.clone();
    let seat = machine.seat("keeper");

    let refused = cause(&machine.launcher, ClaudeCode, &seat);
    assert!(
        matches!(&refused, Refusal::RuntimeTooDeep { folder } if folder.starts_with(&deep)),
        "{refused:?}"
    );
    start(&machine, Codex, &seat, Fresh);
}

/// A client reads its state, changes it and replaces it under a lock of its own, a folder
/// beside the file, as Claude Code 2.1.358 was seen to do while another seat was started.
#[test]
fn a_start_and_a_client_that_rewrites_the_state_they_share_keep_each_others_change() {
    let machine = TestMachine::ready();
    let state = machine.data("clients/claude/.claude.json");
    let theirs = machine.data("clients/claude/.claude.json.lock");
    let ours = machine.data("clients/claude/..claude.json.lock");
    machine.put(state.clone(), r#"{"numStartups": 1}"#);
    let seat = machine.seat("keeper");
    std::fs::create_dir(&theirs).unwrap();
    let mut read: serde_json::Value = serde_json::from_str(&text(&state)).unwrap();

    std::thread::scope(|scope| {
        let starting = scope.spawn(|| drop(start(&machine, ClaudeCode, &seat, Fresh)));
        let until = Instant::now() + Duration::from_secs(20);
        while !ours.exists() {
            assert!(Instant::now() < until, "The start never came to the state");
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            !starting.is_finished(),
            "The start did not wait for the client"
        );
        read["numStartups"] = 2.into();
        std::fs::write(&state, read.to_string()).unwrap();
        std::fs::remove_dir(&theirs).unwrap();
        starting.join().unwrap();
    });

    let state: serde_json::Value = serde_json::from_str(&text(state)).unwrap();
    assert_eq!(state["numStartups"], 2);
    let project = &state["projects"][seat.folder.to_str().unwrap()];
    assert_eq!(project["hasTrustDialogAccepted"], true);
    assert!(!theirs.exists(), "The start kept the client's lock");
}

/// The state is a pipe here, so the start stands still while it reads.
#[test]
fn a_start_holds_the_clients_lock_while_it_reads_the_state() {
    let machine = TestMachine::ready();
    let state = machine.data("clients/claude/.claude.json");
    let theirs = machine.data("clients/claude/.claude.json.lock");
    std::fs::create_dir_all(state.parent().unwrap()).unwrap();
    let made = std::process::Command::new("mkfifo").arg(&state).status();
    assert!(made.unwrap().success());
    let seat = machine.seat("keeper");

    std::thread::scope(|scope| {
        let starting = scope.spawn(|| drop(start(&machine, ClaudeCode, &seat, Fresh)));
        // This opens once the start has opened it to read.
        let mut read = std::fs::OpenOptions::new()
            .write(true)
            .open(&state)
            .unwrap();
        assert!(theirs.exists(), "The start read without the client's lock");
        read.write_all(br#"{"numStartups": 1}"#).unwrap();
        drop(read);
        starting.join().unwrap();
    });
    assert!(!theirs.exists());
}

/// A client that was killed as it rewrote its state leaves its lock behind.
#[test]
fn a_lock_that_a_killed_client_left_on_its_state_stops_no_start() {
    let machine = TestMachine::ready();
    let theirs = machine.data("clients/claude/.claude.json.lock");
    std::fs::create_dir_all(&theirs).unwrap();
    let minute_ago = std::time::SystemTime::now() - Duration::from_secs(60);
    let left = std::fs::File::open(&theirs).unwrap();
    left.set_modified(minute_ago).unwrap();
    let seat = machine.seat("keeper");

    drop(start(&machine, ClaudeCode, &seat, Fresh));

    let state = text(machine.data("clients/claude/.claude.json"));
    let state: serde_json::Value = serde_json::from_str(&state).unwrap();
    let project = &state["projects"][seat.folder.to_str().unwrap()];
    assert_eq!(project["hasTrustDialogAccepted"], true);
    assert!(!theirs.exists());
}

#[test]
fn claude_codes_own_state_that_cannot_be_read_is_left_alone() {
    let machine = TestMachine::ready();
    let state = machine.data("clients/claude/.claude.json");
    for unread in ["not JSON", "[]"] {
        machine.put(state.clone(), unread);

        let refused = cause(&machine.launcher, ClaudeCode, &machine.seat("keeper"));

        assert!(matches!(refused, Refusal::StateUnread { file } if file == state));
        assert_eq!(text(&state), unread);
    }
}

/// The catalog that the game's Codex ships decides which tools its model is given, so a
/// seat gets one of its own: the pinned model alone, calling its tools directly.
#[test]
fn a_codex_seat_is_given_the_pinned_model_alone_from_the_catalog_its_program_ships() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let home = machine.data("clients/codex/seats/monday.keeper");

    drop(start(&machine, Codex, &seat, Fresh));
    let catalog: serde_json::Value =
        serde_json::from_str(&text(home.join("seat-models.json"))).unwrap();
    assert_eq!(
        catalog,
        serde_json::json!({"models": [{
            "slug": "gpt-of-the-bell", "display_name": "GPT of the bell", "tool_mode": "direct",
            "apply_patch_tool_type": null, "supports_search_tool": false,
            "experimental_supported_tools": []
        }]})
    );

    std::fs::remove_dir_all(&home).unwrap();
    machine.set(
        "codex-models",
        r#"{"models": [{"slug": "gpt-of-the-hour"}]}"#,
    );
    let missing = cause(&machine.launcher, Codex, &seat);
    assert!(matches!(missing, Refusal::ModelMissing));
    std::fs::remove_file(machine.bin.join("codex-models")).unwrap();
    let refused = cause(&machine.launcher, Codex, &seat);
    assert!(matches!(refused, Refusal::CatalogRefused));
    // Once it has said that it is signed in, this one can't be started any more.
    let gone = "#!/bin/sh\nPATH=/usr/bin:/bin\nhere=${0%/*}\ncase \"$1\" in\n\
                --version) cat \"$here/codex-version\" ;;\n\
                login) printf '#!/no/such/shell\\n' > \"$here/next\"; chmod 755 \"$here/next\"\n\
                mv \"$here/next\" \"$0\"; cat \"$here/codex-status\" ;;\nesac\n";
    machine.set("codex", gone);
    let unread = cause(&machine.launcher, Codex, &seat);
    assert!(
        matches!(unread, Refusal::CatalogUnread { .. }),
        "{unread:?}"
    );
    assert!(!home.exists(), "No profile was written");
}

/// Codex takes the canonical path of a session's folder for the project it trusts.
#[test]
fn a_codex_seat_is_trusted_where_its_folder_really_is() {
    let machine = TestMachine::ready();
    let mut seat = machine.seat("keeper");
    let real = machine.data(r#"a "real" \folder"#);
    std::fs::create_dir(&real).unwrap();
    seat.folder = machine.data("linked");
    std::os::unix::fs::symlink(&real, &seat.folder).unwrap();
    seat.instructions = "Say \"dong\".\u{7f}\n[features]\nshell_tool = true\n".to_owned();

    drop(start(&machine, Codex, &seat, Fresh));

    let profile = text(machine.data("clients/codex/seats/monday.keeper/bell-keeper.config.toml"));
    let data = machine.data("").display().to_string();
    for line in [
        format!(r#"[projects."{data}a \"real\" \\folder"]"#),
        r#"developer_instructions = "Say \"dong\".\u007f\n[features]\nshell_tool = true\n""#
            .to_owned(),
    ] {
        assert!(profile.lines().any(|has| has == line), "{line}\n{profile}");
    }
}

/// A line's end or a quote in one of these would write settings of its own into a client's
/// files, and a `/` would write them elsewhere.
#[test]
fn a_value_of_the_games_that_cannot_stand_in_a_profile_is_refused_and_nothing_is_written() {
    use std::os::unix::ffi::OsStringExt;
    let not_utf8 =
        |start: &str| PathBuf::from(OsString::from_vec([start.as_bytes(), &[0xff]].concat()));
    type GameChange = fn(&mut Game, &'static str);
    let games: [(Supplied, GameChange, &[&'static str]); 5] = [
        (
            Supplied::Writer,
            |game, given| game.writer = given,
            &["", "me\nmodel_provider = \"x\""],
        ),
        (
            Supplied::Server,
            |game, given| game.server = given,
            &["", "a.b", "a]\n[b", "codex_tui"],
        ),
        (
            Supplied::Admission,
            |game, given| game.admission = given,
            &["", "A-B", "A = 1, B", "1A"],
        ),
        (
            Supplied::Opening,
            |game, given| game.opening = given,
            &["", "--help me", "Look now.\nLook.", "resume"],
        ),
        (
            Supplied::Returning,
            |game, given| game.returning = given,
            &["", "Look.\rLook."],
        ),
    ];
    type SeatChange = Box<dyn Fn(&mut Seat)>;
    let mut seats: Vec<(Supplied, String, SeatChange)> = Vec::new();
    for given in ["", "../x", "a/b", "a.b", "-x", "a b"] {
        let change = move |seat: &mut Seat| seat.name = given.to_owned();
        seats.push((Supplied::Name, given.to_owned(), Box::new(change)));
    }
    for given in ["", "..", "a/b"] {
        let change = move |seat: &mut Seat| seat.key = given.to_owned();
        seats.push((Supplied::Key, given.to_owned(), Box::new(change)));
    }
    for given in [PathBuf::from("sessions/keeper"), not_utf8("/tmp/")] {
        let shown = given.to_string_lossy().into_owned();
        let change = move |seat: &mut Seat| seat.folder = given.clone();
        seats.push((Supplied::Folder, shown, Box::new(change)));
    }
    for given in [PathBuf::new(), not_utf8("/opt/bell")] {
        let shown = given.to_string_lossy().into_owned();
        let change = move |seat: &mut Seat| seat.command = given.clone();
        seats.push((Supplied::Command, shown, Box::new(change)));
    }

    let mut machine = TestMachine::ready();
    for (what, change, unusable) in games {
        for given in unusable {
            machine.launcher.game = BELL_TOWER;
            change(&mut machine.launcher.game, given);
            for client in Client::ALL {
                let refused = machine.launcher.game.profile(client).unwrap_err();
                assert_unusable(refused, what, given);
                // Its client check no longer holds either, and this says why.
                let refused = cause(&machine.launcher, client, &machine.seat("keeper"));
                assert_unusable(refused, what, given);
            }
        }
    }
    machine.launcher.game = BELL_TOWER;
    for (what, shown, change) in seats {
        let mut seat = machine.seat("keeper");
        change(&mut seat);
        for client in Client::ALL {
            assert_unusable(cause(&machine.launcher, client, &seat), what, &shown);
        }
    }
    for path in [
        "sessions",
        "clients/codex/seats",
        "clients/claude/settings.json",
    ] {
        assert!(!machine.data(path).exists(), "{path}");
    }
}

/// A profile is written for the game's examples at every check, so one that named a real
/// seat's folder would lose that seat its admission.
#[test]
fn an_example_outside_the_folder_it_is_given_is_refused_and_not_written() {
    fn outside(data: &Path) -> Vec<Example> {
        let mut seat = crate::support::seat(data, "keeper", Path::new("/opt/bell-seat"));
        seat.folder = data.join("../bell-tower-outside");
        vec![Example {
            name: "keeper",
            seat,
        }]
    }
    fn the_folder_itself(data: &Path) -> Vec<Example> {
        let mut examples = outside(data);
        examples[0].seat.folder = data.to_owned();
        examples
    }
    for examples in [outside, the_folder_itself] {
        let mut game = BELL_TOWER;
        game.examples = examples;
        for client in Client::ALL {
            let refused = game.profile(client).unwrap_err();
            assert!(
                matches!(
                    &refused,
                    Refusal::Unusable {
                        what: Supplied::ExampleFolder,
                        ..
                    }
                ),
                "{refused:?}"
            );
        }
    }
    assert!(!std::env::temp_dir().join("bell-tower-outside").exists());
}

#[track_caller]
fn assert_unusable(refused: Refusal, what: Supplied, given: &str) {
    let Refusal::Unusable {
        what: that,
        given: text,
    } = refused
    else {
        panic!("{refused:?}");
    };
    assert_eq!((that, text.as_str()), (what, given));
}

#[test]
fn the_owner_signs_each_clients_home_in_once_for_one_game() {
    let machine = TestMachine::ready();
    let mut other = machine.launcher.clone();
    other.machine.data = "/srv/other-game".into();

    assert_eq!(
        machine.launcher.machine.sign_in(ClaudeCode),
        SignIn {
            variable: "CLAUDE_CONFIG_DIR",
            home: machine.data("clients/claude"),
            command: &["claude", "auth", "login"],
        }
    );
    assert_eq!(
        other.machine.sign_in(Codex),
        SignIn {
            variable: "CODEX_HOME",
            home: "/srv/other-game/clients/codex".into(),
            command: &["codex", "login"],
        }
    );
}

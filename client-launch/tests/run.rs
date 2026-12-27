//! Seam: [`Session::run`], in a test executable of its own with no test harness, since it
//! changes which signals this process answers.

mod support;

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};
use support::TestMachine;
use unfolded_client_launch::{
    Client, RunError, Start, StartUnknown, Started, start_of, started, started_path,
};

/// Restore default dispositions for the signals [`Session::run`] ignores.
fn restore_signals() {
    // SAFETY: setting a signal's disposition to default is always sound.
    unsafe {
        for signal in [libc::SIGINT, libc::SIGQUIT, libc::SIGHUP] {
            libc::signal(signal, libc::SIG_DFL);
        }
    }
}

fn main() -> ExitCode {
    for (name, test) in [
        (
            "a_client_runs_to_its_own_end_and_takes_its_runtime_folder_with_it",
            a_client_runs_to_its_own_end_and_takes_its_runtime_folder_with_it as fn(),
        ),
        (
            "a_session_records_how_it_was_started_without_the_values_it_inherited",
            a_session_records_how_it_was_started_without_the_values_it_inherited,
        ),
        (
            "a_session_whose_start_cannot_be_recorded_starts_no_client",
            a_session_whose_start_cannot_be_recorded_starts_no_client,
        ),
        (
            "a_client_that_cannot_be_started_leaves_the_seats_last_start_record_alone",
            a_client_that_cannot_be_started_leaves_the_seats_last_start_record_alone,
        ),
    ] {
        restore_signals();
        test();
        println!("test {name} ... ok");
    }
    ExitCode::SUCCESS
}

/// The stand-in is interrupted and hung up on as a terminal would, with its launcher, and
/// ends as it likes.
fn a_client_runs_to_its_own_end_and_takes_its_runtime_folder_with_it() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let start = || {
        machine
            .launcher
            .start(Client::ClaudeCode, &seat, Start::Fresh)
            .unwrap()
    };
    let session = start();
    let runtime = session.runtime().to_owned();
    machine.set(
        "claude-session",
        "PATH=/usr/bin:/bin\n\
         trap 'touch interrupted' INT\n\
         touch \"$XDG_RUNTIME_DIR/left-behind\"\n\
         until grep -q '^SigIgn:.*[0-9a-f]*7$' /proc/$PPID/status; do sleep 0.01; done\n\
         kill -INT $PPID; kill -QUIT $PPID; kill -HUP $PPID; kill -INT $$\n\
         exit 7\n",
    );

    let ended = session.run().unwrap();

    assert_eq!(ended.code(), Some(7));
    assert!(seat.folder.join("interrupted").exists());
    assert!(!runtime.exists());

    let session = start();
    std::fs::remove_file(machine.bin.join("claude")).unwrap();
    assert!(matches!(session.run(), Err(RunError::Start(_))));
    assert!(!runtime.exists());
}

fn a_session_records_how_it_was_started_without_the_values_it_inherited() {
    let mut machine = TestMachine::ready();
    machine
        .launcher
        .machine
        .env
        .push((OsString::from("TERM"), OsString::from("canary-term-value")));
    let seat = machine.seat("keeper");
    let slashed = machine.data("sessions//./keeper/");
    let path = machine.data("sessions/keeper.started.json");
    machine.set("claude-session", "exit 0\n");

    assert_eq!(started_path(&seat.folder), path);
    assert_eq!(started_path(&slashed), path);
    assert_eq!(started(&seat.folder).unwrap(), None);
    assert_eq!(start_of(&seat.folder), Start::Fresh);

    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let first = machine
        .launcher
        .start(Client::ClaudeCode, &seat, Start::Fresh)
        .unwrap();
    assert_eq!(
        start_of(&seat.folder),
        Start::Fresh,
        "starting a session prepares it; running it records the start"
    );
    assert!(first.run().unwrap().success());
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    assert_eq!(start_of(&seat.folder), Start::Continued);
    assert_eq!(start_of(&slashed), Start::Continued);
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let recorded = started(&seat.folder).unwrap().expect("a start record");
    assert!((before..=after).contains(&recorded.at), "{recorded:?}");
    let expected_args = [
        "--model",
        "claude-of-the-bell",
        "--effort",
        "low",
        "--strict-mcp-config",
        "--mcp-config",
        "mcp.json",
        "--tools",
        "",
        "--allowedTools",
        "mcp__bell-seat",
        "--permission-mode",
        "dontAsk",
        "--setting-sources",
        "user",
        "--disable-slash-commands",
        "--append-system-prompt-file",
        "role.md",
    ];
    let expected_env = [
        "ANTHROPIC_CONFIG_DIR",
        "CLAUDE_CODE_DISABLE_ADVISOR_TOOL",
        "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
        "CLAUDE_CODE_DISABLE_CLAUDE_MDS",
        "CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS",
        "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL",
        "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
        "CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION",
        "CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS",
        "CLAUDE_CONFIG_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "DISABLE_AUTOUPDATER",
        "ENABLE_CLAUDEAI_MCP_SERVERS",
        "ENABLE_TOOL_SEARCH",
        "GIT_CEILING_DIRECTORIES",
        "HOME",
        "PATH",
        "TERM",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_STATE_HOME",
    ];
    let program = machine.bin.join("claude").display().to_string();
    let folder = seat.folder.display().to_string();
    assert_eq!(
        recorded,
        Started {
            at: recorded.at,
            program: program.clone(),
            args: expected_args.map(str::to_owned).into(),
            env: expected_env.map(str::to_owned).into(),
            folder: folder.clone(),
        }
    );
    let raw = std::fs::read_to_string(&path).unwrap();
    let expected_raw = format!(
        r#"{{"args":{args},"at":{at},"env":{env},"folder":{folder},"program":{program}}}"#,
        args = serde_json::to_string(&expected_args).unwrap(),
        at = recorded.at,
        env = serde_json::to_string(&expected_env).unwrap(),
        folder = serde_json::to_string(&folder).unwrap(),
        program = serde_json::to_string(&program).unwrap(),
    ) + "\n";
    assert_eq!(raw, expected_raw);
    assert!(
        !raw.contains("canary-term-value"),
        "inherited values are never recorded: {raw}"
    );
    assert!(!raw.contains("seat-"), "runtime path is not in env: {raw}");

    // A continued session replaces the record.
    let second = machine
        .launcher
        .start(Client::ClaudeCode, &seat, Start::Continued)
        .unwrap();
    assert!(second.run().unwrap().success());
    let again = started(&slashed).unwrap().expect("the second start");
    assert_eq!(again.args.last().map(String::as_str), Some("--continue"));

    // Malformed and unreadable files each report their cause and path.
    std::fs::write(&path, "{").unwrap();
    assert!(matches!(
        started(&seat.folder),
        Err(StartUnknown::Malformed { path: named, .. }) if named == path
    ));
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(matches!(
        started(&seat.folder),
        Err(StartUnknown::Unreadable { path: named, .. }) if named == path
    ));
}

fn a_session_whose_start_cannot_be_recorded_starts_no_client() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let ran = machine.data("client-ran");
    machine.set(
        "claude-session",
        &format!("/bin/touch '{}'\nexit 0\n", ran.display()),
    );
    let path = started_path(&seat.folder);

    // The record's path is already a directory.
    let session = machine
        .launcher
        .start(Client::ClaudeCode, &seat, Start::Fresh)
        .unwrap();
    let runtime = session.runtime().to_owned();
    std::fs::create_dir(&path).unwrap();
    let error = session.run().unwrap_err();
    assert!(
        matches!(&error, RunError::Record { path: named, .. } if *named == path),
        "{error:?}"
    );
    assert!(!ran.exists(), "no client starts when recording fails");
    assert!(!runtime.exists());
    std::fs::remove_dir(&path).unwrap();

    // The folder that holds the record is read-only.
    let session = machine
        .launcher
        .start(Client::ClaudeCode, &seat, Start::Fresh)
        .unwrap();
    let runtime = session.runtime().to_owned();
    let parent = path.parent().unwrap();
    std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o500)).unwrap();
    let error = session.run().unwrap_err();
    std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        matches!(&error, RunError::Record { path: named, .. } if *named == path),
        "{error:?}"
    );
    assert!(!ran.exists(), "no client starts when staging fails");
    assert!(!runtime.exists());
    assert_eq!(start_of(&seat.folder), Start::Fresh);
}

fn a_client_that_cannot_be_started_leaves_the_seats_last_start_record_alone() {
    let machine = TestMachine::ready();
    let fresh = machine.seat("guest");
    let kept = machine.seat("keeper");
    machine.set("claude-session", "exit 0\n");

    let first = machine
        .launcher
        .start(Client::ClaudeCode, &kept, Start::Fresh)
        .unwrap();
    assert!(first.run().unwrap().success());
    let before = std::fs::read_to_string(started_path(&kept.folder)).unwrap();

    // Prepare both a fresh seat and a continued one, then take the client binary away.
    let unstarted_fresh = machine
        .launcher
        .start(Client::ClaudeCode, &fresh, Start::Fresh)
        .unwrap();
    let unstarted_continued = machine
        .launcher
        .start(Client::ClaudeCode, &kept, Start::Continued)
        .unwrap();
    std::fs::remove_file(machine.bin.join("claude")).unwrap();

    assert!(matches!(unstarted_fresh.run(), Err(RunError::Start(_))));
    assert!(!started_path(&fresh.folder).exists());
    assert_eq!(started(&fresh.folder).unwrap(), None);
    assert_eq!(start_of(&fresh.folder), Start::Fresh);

    assert!(matches!(unstarted_continued.run(), Err(RunError::Start(_))));
    assert_eq!(
        std::fs::read_to_string(started_path(&kept.folder)).unwrap(),
        before,
        "the previous session's start record stays untouched"
    );

    // Neither failed start leaves a staged temporary file behind.
    let leftover: Vec<_> = std::fs::read_dir(machine.data("sessions"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".new"))
        .collect();
    assert!(leftover.is_empty(), "{leftover:?}");
}

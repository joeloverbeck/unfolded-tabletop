//! The `held-start` recorder against a stand-in game. Run as `game <case> --socket
//! <path>`, this executable is that game: a start that prints `ready` and leaves a
//! seat of its own serving the socket, or one that refuses. Run by `cargo test`, it
//! records those starts through the real `held-start` binary. A started game
//! prints on standard output, so this executable has no test harness of its own.

use std::{
    io::{BufRead, BufReader, ErrorKind, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixListener,
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

const READY: &str = r#"{"ok":true,"mode":"seat","status":"ready"}"#;
const REFUSED: &str =
    r#"{"ok":false,"mode":"seat","status":"refused","error":"The stand-in table refuses."}"#;
/// How long a stand-in seat waits for its client.
const UNREACHED: Duration = Duration::from_secs(60);

fn log_of(socket: &Path) -> PathBuf {
    let mut log = socket.as_os_str().to_owned();
    log.push(".log");
    log.into()
}

/// The stand-in game's command.
fn game(arguments: &[String]) -> ExitCode {
    let [case, flag, socket] = arguments else {
        panic!("usage: game <case> --socket <path>");
    };
    assert_eq!(flag, "--socket");
    let socket = Path::new(socket);
    // As Arkham's seat does, the stand-in refuses a socket path that is not absolute.
    if !socket.is_absolute() {
        println!(
            r#"{{"ok":false,"mode":"seat","status":"refused","error":"--socket needs an absolute path"}}"#
        );
        return ExitCode::FAILURE;
    }
    match case.as_str() {
        "ready"
        | "late-log"
        | "open-log"
        | "replaced-log"
        | "ready-without-capture"
        | "ready-with-directory"
        | "unsettled" => {
            let log = std::fs::File::create(log_of(socket)).unwrap();
            // The socket listens before `ready` is printed, so that no client is refused.
            // The seat is handed it, as a launched seat is.
            let listener = UnixListener::bind(socket).unwrap();
            // The seat outlives this launching command, as a launched seat does.
            #[expect(clippy::zombie_processes, reason = "the seat outlives its launcher")]
            Command::new(std::env::current_exe().unwrap())
                .args(["serve", socket.to_str().unwrap(), case])
                .stdin(OwnedFd::from(listener))
                .stdout(Stdio::null())
                .stderr(log)
                .spawn()
                .unwrap();
            println!("{READY}");
            ExitCode::SUCCESS
        }
        "refused" => {
            std::fs::write(log_of(socket), "starting\nThe stand-in table refuses.\n").unwrap();
            println!("{REFUSED}");
            ExitCode::FAILURE
        }
        "occupied" => {
            assert!(socket.is_file(), "the occupied path was removed");
            println!(
                r#"{{"ok":false,"mode":"seat","status":"refused","error":"The socket path is occupied."}}"#
            );
            ExitCode::FAILURE
        }
        "invalid-stdout" => {
            std::io::stdout().write_all(&[0xff]).unwrap();
            ExitCode::SUCCESS
        }
        _ => panic!("no case {case}"),
    }
}

/// The stand-in seat, handed the listener at `socket` as its standard input: one
/// connection, `observed` for `observe`, `settled` for `settle`, `captured` for
/// `capture` after writing a small file at its path, and `bye` for `quit`. A `key`
/// request ends the session unanswered, as a seat that fails would. A seat that no
/// client reaches ends after [`UNREACHED`], so that a failed run leaves none behind.
fn serve(socket: &Path, case: &str) -> ExitCode {
    let listener = UnixListener::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    if case == "late-log" {
        std::io::stderr().write_all(b"raw byte: \xff\n").unwrap();
    }
    eprintln!("listening");
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + UNREACHED;
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) => assert!(
                error.kind() == ErrorKind::WouldBlock && Instant::now() < deadline,
                "no client reached the stand-in seat: {error}"
            ),
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    for line in BufReader::new(stream.try_clone().unwrap()).lines() {
        let request: serde_json::Value = serde_json::from_str(&line.unwrap()).unwrap();
        let status = match request["op"].as_str() {
            Some("observe") if case == "replaced-log" => {
                let log = log_of(socket);
                std::fs::rename(&log, socket.with_extension("old-stderr")).unwrap();
                std::fs::write(log, b"another run's log\n").unwrap();
                "observed"
            }
            Some("observe") => "observed",
            Some("settle") if case == "unsettled" => "unsettled",
            Some("settle") => "settled",
            Some("capture") => {
                let path = request["path"].as_str().unwrap();
                match case {
                    "ready-without-capture" => {}
                    "ready-with-directory" => std::fs::create_dir(path).unwrap(),
                    _ => std::fs::write(path, b"stand-in picture").unwrap(),
                }
                "captured"
            }
            Some("quit") => "bye",
            Some("key") => break,
            _ => "refused",
        };
        let ok = status != "unsettled";
        writeln!(stream, r#"{{"ok":{ok},"mode":"seat","status":"{status}"}}"#).unwrap();
        if status == "bye" {
            break;
        }
    }
    std::fs::remove_file(socket).unwrap();
    drop(stream);
    if case == "late-log" {
        // A separate writer can close without ending the inherited stderr.
        drop(
            std::fs::OpenOptions::new()
                .append(true)
                .open(log_of(socket))
                .unwrap(),
        );
        // The real seat removes its socket and drops the last connection before
        // logging shutdown. Keep the writer open long enough to expose that gap.
        std::thread::sleep(Duration::from_millis(350));
    }
    if case == "open-log" {
        let release = socket.with_extension("release");
        let deadline = Instant::now() + Duration::from_secs(20);
        while !release.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    eprintln!("The agent seat's session ended.");
    ExitCode::SUCCESS
}

/// A directory of this run's own, short enough for a socket path.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `held-start <out> <case> -- <this executable> game <game case>`, run in `out`.
fn record(out: &Path, case: &str, game_case: &str) -> std::process::Output {
    record_from(out, out, case, game_case, &[], &[])
}

/// The same, with a `--request` for each of `requests`.
fn record_requests(
    out: &Path,
    case: &str,
    game_case: &str,
    requests: &[&str],
) -> std::process::Output {
    record_from(out, out, case, game_case, requests, &[])
}

/// The same, run in `directory` and naming `out` as given, which may be relative to it.
fn record_from(
    directory: &Path,
    out: &Path,
    case: &str,
    game_case: &str,
    requests: &[&str],
    flags: &[&str],
) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_held-start"))
        .args(flags)
        .args(requests.iter().flat_map(|request| ["--request", request]))
        .args([out.to_str().unwrap(), case, "--"])
        .arg(std::env::current_exe().unwrap())
        .args(["game", game_case])
        .current_dir(directory)
        // So that a Git repository above the temporary directory is not found.
        .env("GIT_CEILING_DIRECTORIES", directory.parent().unwrap())
        .output()
        .unwrap()
}

/// `held-start --clean <out> <case> -- <this executable> game ready`, run in `directory`.
fn record_clean(directory: &Path, out: &Path, case: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_held-start"))
        .args(["--clean", out.to_str().unwrap(), case, "--"])
        .arg(std::env::current_exe().unwrap())
        .args(["game", "ready"])
        .current_dir(directory)
        .env("GIT_CEILING_DIRECTORIES", directory.parent().unwrap())
        .output()
        .unwrap()
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn a_ready_start_records_its_exchange_and_the_removed_socket(scratch: &Path) {
    let recorded = record_from(
        scratch,
        scratch,
        "up",
        "late-log",
        &[],
        &["--require-success"],
    );
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("up.record"));
    let socket = scratch.join("up.sock");
    let expected = "launcher exit: 0\nlauncher stdout lines: 1\nfirst status: ready\nobserve, quit: observed, bye\nsocket after: removed\nseat log, last lines:\n  listening\n  The agent seat's session ended.\n";
    assert!(record.ends_with(expected), "{record}");
    assert!(
        record.contains(&format!("game late-log --socket {}\n", socket.display())),
        "{record}"
    );
    assert!(
        record.contains("revision: none: not a Git working tree\n"),
        "{record}"
    );
    assert_eq!(read(scratch.join("up.stdout")), format!("{READY}\n"));
    assert_eq!(
        std::fs::read(scratch.join("up.seat.log")).unwrap(),
        b"raw byte: \xff\nlistening\nThe agent seat's session ended.\n"
    );
    assert_eq!(String::from_utf8_lossy(&recorded.stdout), record);
}

fn a_writer_that_remains_open_leaves_a_marked_partial_log(scratch: &Path) {
    let start = Instant::now();
    let output = record_from(
        scratch,
        scratch,
        "open",
        "open-log",
        &[],
        &["--require-success"],
    );
    std::fs::write(scratch.join("open.release"), b"").unwrap();
    assert!(start.elapsed() < Duration::from_secs(18), "{output:?}");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let record = read(scratch.join("open.record"));
    assert!(record.ends_with("observe, quit: observed, bye\nsocket after: removed\nseat log incomplete: could not confirm the runtime log writer closed within ten seconds\nseat log, partial last lines:\n  listening\n"), "{record}");
    assert_eq!(read(scratch.join("open.seat.log")), "listening\n");
    assert_eq!(String::from_utf8_lossy(&output.stdout), record);
}

fn replacing_the_runtime_path_keeps_the_admitted_seats_bytes(scratch: &Path) {
    let output = record_from(
        scratch,
        scratch,
        "swap",
        "replaced-log",
        &[],
        &["--require-success"],
    );
    assert!(output.status.success(), "{output:?}");
    let record = read(scratch.join("swap.record"));
    assert!(
        record.ends_with("seat log, last lines:\n  listening\n  The agent seat's session ended.\n"),
        "{record}"
    );
    assert_eq!(
        read(scratch.join("swap.seat.log")),
        "listening\nThe agent seat's session ended.\n"
    );
    assert_eq!(read(scratch.join("swap.sock.log")), "another run's log\n");
}

fn a_failed_log_destination_is_diagnosed_in_both_modes(scratch: &Path) {
    for (case, flags, exit) in [
        ("copy-default", &[][..], 0),
        ("copy-strict", &["--require-success"][..], 1),
    ] {
        let destination = scratch.join(format!("{case}.seat.log"));
        std::fs::create_dir(&destination).unwrap();
        let output = record_from(scratch, scratch, case, "ready", &[], flags);
        assert_eq!(output.status.code(), Some(exit), "{output:?}");
        let record = read(scratch.join(format!("{case}.record")));
        assert!(
            record.contains("observe, quit: observed, bye\nsocket after: removed\n"),
            "{record}"
        );
        assert!(
            record.contains(&format!(
                "seat log error: cannot save {}",
                destination.display()
            )),
            "{record}"
        );
        assert!(!record.contains("last lines:"), "{record}");
        assert!(destination.is_dir());
        assert_eq!(String::from_utf8_lossy(&output.stdout), record);
    }
}

/// The record names the executable it ran by its SHA-256, so that a capture is tied
/// to the build that made it and not only to the working directory's revision.
fn a_record_names_the_executable_by_its_sha256(scratch: &Path) {
    let recorded = record(scratch, "named", "ready");
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("named.record"));
    let executable = std::env::current_exe().unwrap();
    // Coreutils' digest, independent of the recorder's.
    let sum = Command::new("sha256sum").arg(&executable).output().unwrap();
    let sum = String::from_utf8(sum.stdout).unwrap();
    let digest = sum.split_whitespace().next().unwrap();
    assert!(
        record.contains(&format!(
            "executable: {} sha256 {digest}\n",
            executable.display()
        )),
        "{record}"
    );
}

fn a_refused_start_records_its_error_and_sends_nothing(scratch: &Path) {
    let start = Instant::now();
    let recorded = record(scratch, "down", "refused");
    assert!(start.elapsed() < Duration::from_secs(5), "{recorded:?}");
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("down.record"));
    let expected = "launcher exit: 1\nlauncher stdout lines: 1\nfirst status: refused\nfirst error: The stand-in table refuses.\nsocket after: removed\nseat log, last lines:\n  starting\n  The stand-in table refuses.\n";
    assert!(record.ends_with(expected), "{record}");
    assert_eq!(
        read(scratch.join("down.seat.log")),
        "starting\nThe stand-in table refuses.\n"
    );

    let socket = scratch.join("occupied.sock");
    std::fs::write(&socket, b"an existing file").unwrap();
    let start = Instant::now();
    let output = record_from(
        scratch,
        scratch,
        "occupied",
        "occupied",
        &[],
        &["--require-success"],
    );
    assert!(start.elapsed() < Duration::from_secs(5), "{output:?}");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let record = read(scratch.join("occupied.record"));
    assert!(record.contains("first error: The socket path is occupied.\nsocket after: present\nseat log error: cannot open "), "{record}");
    assert_eq!(read(socket), "an existing file");
    assert!(!scratch.join("occupied.seat.log").exists());
}

fn a_case_already_recorded_is_refused_and_kept(scratch: &Path) {
    let before = read(scratch.join("down.record"));
    let again = record(scratch, "down", "ready");
    assert_eq!(again.status.code(), Some(2), "{again:?}");
    let error = String::from_utf8_lossy(&again.stderr);
    assert!(error.contains("down.record already exists"), "{error}");
    assert_eq!(read(scratch.join("down.record")), before);
    assert!(!scratch.join("down.sock").exists(), "nothing was started");
}

fn a_relative_out_directory_still_hands_the_game_an_absolute_socket(scratch: &Path) {
    let recorded = record_from(scratch, Path::new("relative"), "up", "ready", &[], &[]);
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("relative/up.record"));
    let socket = scratch.join("relative/up.sock");
    assert!(
        record.contains(&format!("game ready --socket {}\n", socket.display())),
        "{record}"
    );
    assert!(record.contains("first status: ready\n"), "{record}");
    assert!(
        record.contains("observe, quit: observed, bye\n"),
        "{record}"
    );
}

fn a_ready_start_sends_extra_requests_in_order_and_records_the_capture(scratch: &Path) {
    let recorded = record_requests(
        scratch,
        "shot",
        "ready",
        &[
            r#"{"op":"settle"}"#,
            r#"{"op":"capture","path":"after.png"}"#,
        ],
    );
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("shot.record"));
    let picture = scratch.join("shot.after.png");
    let expected = format!(
        "first status: ready\nobserve: observed\nrequest 1: {{\"op\":\"settle\"}}\n  status: settled\nrequest 2: {{\"op\":\"capture\",\"path\":\"{picture}\"}}\n  status: captured\n  capture: {picture} (written)\nquit: bye\nsocket after: removed\n",
        picture = picture.display()
    );
    assert!(record.contains(&expected), "{record}");
    assert!(
        record.contains("revision: none: not a Git working tree\n"),
        "{record}"
    );
    assert_eq!(std::fs::read(&picture).unwrap(), b"stand-in picture");
}

fn requests_that_cannot_be_sent_as_given_are_refused_before_launch(scratch: &Path) {
    std::fs::write(scratch.join("no.taken.png"), b"earlier").unwrap();
    let refusals: [(&[&str], &str); 6] = [
        (&[r#"{"op":"wave"}"#], "is not a seat request"),
        (&[r#"{"op":"quit"}"#], "held-start sends quit itself"),
        (
            &[r#"{"op":"capture","path":"pictures/after.png"}"#],
            "must be a plain file name",
        ),
        (
            &[r#"{"op":"capture","path":"record"}"#],
            "held-start writes no.record itself",
        ),
        (
            &[
                r#"{"op":"capture","path":"same.png"}"#,
                r#"{"op":"capture","path":"same.png"}"#,
            ],
            "captures to the same file",
        ),
        (
            &[r#"{"op":"capture","path":"taken.png"}"#],
            "no.taken.png already exists",
        ),
    ];
    for (requests, reason) in refusals {
        let refused = record_requests(scratch, "no", "ready", requests);
        assert_eq!(refused.status.code(), Some(2), "{requests:?}: {refused:?}");
        let error = String::from_utf8_lossy(&refused.stderr);
        assert!(error.contains(reason), "{requests:?}: {error}");
        for written in ["no.record", "no.stdout", "no.sock", "no.same.png"] {
            assert!(
                !scratch.join(written).exists(),
                "{requests:?} launched or wrote {written}"
            );
        }
    }
    assert_eq!(
        std::fs::read(scratch.join("no.taken.png")).unwrap(),
        b"earlier"
    );
}

fn a_refused_start_records_its_extra_requests_as_not_sent(scratch: &Path) {
    let recorded = record_requests(
        scratch,
        "off",
        "refused",
        &[r#"{"op":"capture","path":"after.png"}"#],
    );
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("off.record"));
    let picture = scratch.join("off.after.png");
    let expected = format!(
        "first error: The stand-in table refuses.\nrequest 1: {{\"op\":\"capture\",\"path\":\"{picture}\"}}\n  status: not sent\n  capture: {picture} (absent)\nsocket after: removed\n",
        picture = picture.display()
    );
    assert!(record.contains(&expected), "{record}");
}

fn a_session_that_ends_early_records_the_unanswered_requests(scratch: &Path) {
    let recorded = record_requests(
        scratch,
        "cut",
        "ready",
        &[
            r#"{"op":"key","key":"Enter","revision":0}"#,
            r#"{"op":"settle"}"#,
        ],
    );
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(scratch.join("cut.record"));
    let expected = "first status: ready\nobserve: observed\nrequest 1: {\"op\":\"key\",\"key\":\"Enter\",\"revision\":0}\n  status: unanswered\nrequest 2: {\"op\":\"settle\"}\n  status: unanswered\nquit: unanswered\nexchange: ";
    assert!(record.contains(expected), "{record}");
    assert!(record.contains("socket after: removed\n"), "{record}");
}

fn require_success_checks_the_launch_exchange_and_picture_after_recording(scratch: &Path) {
    let capture = r#"{"op":"capture","path":"proof.png"}"#;
    let capture_only = [capture];
    let settle_then_capture = [r#"{"op":"settle"}"#, capture];
    let cut = [r#"{"op":"key","key":"Enter","revision":0}"#];
    for (case, game, requests, exit, evidence) in [
        ("strict-ready", "ready", &capture_only[..], 0, "(written)"),
        (
            "strict-refused",
            "refused",
            &capture_only,
            1,
            "first status: refused",
        ),
        ("strict-cut", "ready", &cut, 1, "quit: unanswered"),
        (
            "strict-miss",
            "ready-without-capture",
            &capture_only,
            1,
            "(absent)",
        ),
        (
            "strict-directory",
            "ready-with-directory",
            &capture_only,
            1,
            "(not a file)",
        ),
        (
            "strict-unsettled",
            "unsettled",
            &settle_then_capture,
            1,
            "status: unsettled",
        ),
        (
            "strict-invalid",
            "invalid-stdout",
            &capture_only,
            1,
            "launcher output error:",
        ),
    ] {
        let output = record_from(
            scratch,
            scratch,
            case,
            game,
            requests,
            &["--require-success"],
        );
        assert_eq!(output.status.code(), Some(exit), "{case}: {output:?}");
        let record = read(scratch.join(format!("{case}.record")));
        assert!(record.contains(evidence), "{record}");
        assert_eq!(String::from_utf8_lossy(&output.stdout), record);
    }
}

fn require_success_records_a_game_that_cannot_be_launched(scratch: &Path) {
    let run = |flags: &[&str], case: &str| {
        Command::new(env!("CARGO_BIN_EXE_held-start"))
            .args(flags)
            .arg(scratch)
            .args([case, "--"])
            .arg(scratch.join("missing-game"))
            .output()
            .unwrap()
    };
    let start = Instant::now();
    let output = run(&["--require-success"], "strict-spawn");
    assert!(start.elapsed() < Duration::from_secs(5), "{output:?}");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let record = read(scratch.join("strict-spawn.record"));
    assert!(record.contains("launcher exit: not started\nlauncher error: cannot start "));
    assert!(record.contains("seat log error: cannot open "), "{record}");
    assert!(!scratch.join("strict-spawn.seat.log").exists());
    assert_eq!(String::from_utf8_lossy(&output.stdout), record);

    std::fs::write(scratch.join("stale-spawn.sock.log"), b"prior run log\n").unwrap();
    let output = run(&["--require-success"], "stale-spawn");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let record = read(scratch.join("stale-spawn.record"));
    assert!(record.contains("launcher error: cannot start "), "{record}");
    assert!(
        record.contains("the launcher did not create a fresh runtime log"),
        "{record}"
    );
    assert!(!record.contains("prior run log"), "{record}");
    assert!(!scratch.join("stale-spawn.seat.log").exists());
    assert_eq!(
        read(scratch.join("stale-spawn.sock.log")),
        "prior run log\n"
    );

    let output = run(&[], "default-spawn");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!scratch.join("default-spawn.record").exists());
}

fn clean_refuses_an_absent_or_changed_tree_before_launch(scratch: &Path) {
    let out = scratch.join("clean");
    let unlaunched = |case: &str| {
        for written in ["record", "stdout", "sock"] {
            assert!(
                !out.join(format!("{case}.{written}")).exists(),
                "{case}.{written}"
            );
        }
    };
    // Not a Git working tree: the scratch directory, with no repository above it.
    let refused = record_clean(scratch, &out, "nogit");
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        error.contains("--clean: none: not a Git working tree"),
        "{error}"
    );
    unlaunched("nogit");

    let repository = scratch.join("repository");
    std::fs::create_dir(&repository).unwrap();
    let git = |arguments: &[&str]| {
        let done = Command::new("git")
            .args([
                "-c",
                "user.name=held-start",
                "-c",
                "user.email=held-start@example.invalid",
            ])
            .args(arguments)
            .current_dir(&repository)
            .env("GIT_CEILING_DIRECTORIES", scratch)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {arguments:?}: {done:?}");
    };
    std::fs::write(repository.join("tracked"), b"committed").unwrap();
    git(&["init", "-q"]);
    git(&["add", "tracked"]);
    git(&["commit", "-q", "-m", "committed"]);
    std::fs::write(repository.join("tracked"), b"changed").unwrap();
    let refused = record_clean(&repository, &out, "dirty");
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(error.contains("(1 changed tracked files)"), "{error}");
    unlaunched("dirty");

    std::fs::write(repository.join("tracked"), b"committed").unwrap();
    let recorded = record_clean(&repository, &out, "tidy");
    assert!(recorded.status.success(), "{recorded:?}");
    let record = read(out.join("tidy.record"));
    assert!(record.contains(" (clean)\n"), "{record}");
    assert!(record.contains("first status: ready\n"), "{record}");
}

fn help_prints_the_usage_and_writes_nothing(scratch: &Path) {
    let empty = scratch.join("help");
    std::fs::create_dir(&empty).unwrap();
    let help = Command::new(env!("CARGO_BIN_EXE_held-start"))
        .arg("--help")
        .current_dir(&empty)
        .output()
        .unwrap();
    assert!(help.status.success(), "{help:?}");
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(
        text.starts_with(
            "usage: held-start [--clean] [--require-success] [--request <json>]... <out-dir> <case> -- <command> [<argument>...]\n"
        ),
        "{text}"
    );
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        words.contains("A socket path holds at most 107 bytes"),
        "{text}"
    );
    assert!(
        words.contains("the complete seat log could not be saved"),
        "{text}"
    );
    assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
}

/// One test: its name and what it runs.
type Test = (&'static str, fn(&Path));

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("game") => return game(&arguments[1..]),
        Some("serve") => return serve(Path::new(&arguments[1]), &arguments[2]),
        _ => {}
    }
    // In order: the third reads the record the second wrote.
    let tests: [Test; 16] = [
        (
            "a_record_names_the_executable_by_its_sha256",
            a_record_names_the_executable_by_its_sha256,
        ),
        (
            "a_ready_start_records_its_exchange_and_the_removed_socket",
            a_ready_start_records_its_exchange_and_the_removed_socket,
        ),
        (
            "replacing_the_runtime_path_keeps_the_admitted_seats_bytes",
            replacing_the_runtime_path_keeps_the_admitted_seats_bytes,
        ),
        (
            "a_refused_start_records_its_error_and_sends_nothing",
            a_refused_start_records_its_error_and_sends_nothing,
        ),
        (
            "a_case_already_recorded_is_refused_and_kept",
            a_case_already_recorded_is_refused_and_kept,
        ),
        (
            "a_relative_out_directory_still_hands_the_game_an_absolute_socket",
            a_relative_out_directory_still_hands_the_game_an_absolute_socket,
        ),
        (
            "a_ready_start_sends_extra_requests_in_order_and_records_the_capture",
            a_ready_start_sends_extra_requests_in_order_and_records_the_capture,
        ),
        (
            "requests_that_cannot_be_sent_as_given_are_refused_before_launch",
            requests_that_cannot_be_sent_as_given_are_refused_before_launch,
        ),
        (
            "a_refused_start_records_its_extra_requests_as_not_sent",
            a_refused_start_records_its_extra_requests_as_not_sent,
        ),
        (
            "a_session_that_ends_early_records_the_unanswered_requests",
            a_session_that_ends_early_records_the_unanswered_requests,
        ),
        (
            "require_success_checks_the_launch_exchange_and_picture_after_recording",
            require_success_checks_the_launch_exchange_and_picture_after_recording,
        ),
        (
            "require_success_records_a_game_that_cannot_be_launched",
            require_success_records_a_game_that_cannot_be_launched,
        ),
        (
            "clean_refuses_an_absent_or_changed_tree_before_launch",
            clean_refuses_an_absent_or_changed_tree_before_launch,
        ),
        (
            "help_prints_the_usage_and_writes_nothing",
            help_prints_the_usage_and_writes_nothing,
        ),
        (
            "a_writer_that_remains_open_leaves_a_marked_partial_log",
            a_writer_that_remains_open_leaves_a_marked_partial_log,
        ),
        (
            "a_failed_log_destination_is_diagnosed_in_both_modes",
            a_failed_log_destination_is_diagnosed_in_both_modes,
        ),
    ];
    if arguments.iter().any(|argument| argument == "--list") {
        for (name, _) in tests {
            println!("{name}: test");
        }
        return ExitCode::SUCCESS;
    }
    let path = std::env::temp_dir().join(format!("ut-held-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let scratch = Scratch(path);
    for (name, test) in tests {
        test(&scratch.0);
        println!("test {name} ... ok");
    }
    println!("test result: ok. {} passed", tests.len());
    ExitCode::SUCCESS
}

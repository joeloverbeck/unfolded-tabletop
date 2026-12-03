//! Live stdio agent-seat client tests against a stand-in game process.
//!
//! Run as `seat <mode>`, this executable acts as a stand-in game talking the agent-seat
//! JSON-lines protocol on standard input and output and writing diagnostics to standard
//! error. Run by `cargo test`, it drives [`unfolded_seat_client::stdio::Session`] across
//! startup, live request/reply exchanges, refusal, early exit, timeouts, parse errors,
//! clean quit and guaranteed cleanup on drop.

use std::{
    convert::Infallible,
    fs::{self, File},
    io::{self, BufRead, Write},
    panic::{self, AssertUnwindSafe},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};
use unfolded_seat_client::{
    RequestError,
    stdio::{Ended, OpenError, QuitError, Reply, Session, WaitError},
};
use unfolded_seat_protocol::{Request, Status};

const READY_LINE: &str =
    r#"{"ok":true,"mode":"seat","status":"ready","revision":0,"settled":true}"#;
const REFUSED_LINE: &str =
    r#"{"ok":false,"mode":"seat","status":"refused","error":"missing artwork"}"#;

fn process_is_reaped(pid: u32) -> bool {
    let pid = libc::pid_t::try_from(pid).unwrap();
    // SAFETY: signal 0 checks process existence without delivering a signal.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

fn process_is_dead(pid: u32) -> bool {
    if process_is_reaped(pid) {
        return true;
    }
    // A reparented grandchild in a container/subreaper may briefly remain a zombie (`Z`)
    // after dying until PID 1 reaps it; `kill(pid, 0)` still succeeds on a zombie.
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => true,
        Ok(stat) => stat
            .rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')),
    }
}

fn stand_in(args: &[String]) -> ExitCode {
    let mode = args.first().map(String::as_str).unwrap_or("");
    match mode {
        "live" => {
            eprintln!("stand-in starting");
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let mut stdout = io::stdout();
            let mut rev = 0u64;
            for line in stdin.lock().lines() {
                let line = match line {
                    Ok(line) => line,
                    Err(_) => break,
                };
                let parsed: serde_json::Value = match serde_json::from_str(&line) {
                    Ok(value) => value,
                    Err(_) => {
                        writeln!(
                            stdout,
                            r#"{{"ok":false,"mode":"seat","status":"refused","error":"invalid json"}}"#
                        )
                        .unwrap();
                        stdout.flush().unwrap();
                        continue;
                    }
                };
                match parsed["op"].as_str() {
                    Some("observe") => {
                        writeln!(
                            stdout,
                            r#"{{"ok":true,"mode":"seat","status":"observed","revision":{rev},"settled":true}}"#
                        )
                        .unwrap();
                    }
                    Some("activate") => {
                        let component = parsed["component"].as_str().unwrap_or("");
                        if component == "illegal" {
                            writeln!(
                                stdout,
                                r#"{{"ok":false,"mode":"seat","status":"refused","error":"illegal move"}}"#
                            )
                            .unwrap();
                        } else {
                            rev += 1;
                            writeln!(
                                stdout,
                                r#"{{"ok":true,"mode":"seat","status":"activated","revision":{rev},"settled":true}}"#
                            )
                            .unwrap();
                        }
                    }
                    Some("quit") => {
                        writeln!(stdout, r#"{{"ok":true,"mode":"seat","status":"bye"}}"#).unwrap();
                        stdout.flush().unwrap();
                        eprintln!("stand-in goodbye");
                        return ExitCode::SUCCESS;
                    }
                    _ => {
                        writeln!(
                            stdout,
                            r#"{{"ok":false,"mode":"seat","status":"refused","error":"unknown op"}}"#
                        )
                        .unwrap();
                    }
                }
                stdout.flush().unwrap();
            }
            ExitCode::SUCCESS
        }
        "refused" => {
            eprintln!("checking artwork");
            eprintln!("refusal detail: missing artwork");
            println!("{REFUSED_LINE}");
            let _ = io::stdout().flush();
            ExitCode::from(1)
        }
        "early-exit" => {
            eprintln!("fatal startup error");
            ExitCode::from(7)
        }
        "bad-json-start" => {
            println!("not json at all");
            let _ = io::stdout().flush();
            ExitCode::from(1)
        }
        "unrecognised-start" => {
            println!(r#"{{"ok":true,"status":"waved"}}"#);
            let _ = io::stdout().flush();
            ExitCode::from(1)
        }
        "unexpected-start" => {
            println!(r#"{{"ok":true,"mode":"seat","status":"observed"}}"#);
            let _ = io::stdout().flush();
            ExitCode::from(1)
        }
        "silent-start" => {
            let pid_file = Path::new(&args[1]);
            fs::write(pid_file, std::process::id().to_string()).unwrap();
            eprintln!("silent-start waiting");
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        "split-and-silent" => {
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let mut stdout = io::stdout();
            let mut lines = stdin.lock().lines();
            // First request: reply split across a wake interval.
            let _first = lines.next().unwrap().unwrap();
            stdout
                .write_all(br#"{"ok":true,"mode":"seat","status":"#)
                .unwrap();
            stdout.flush().unwrap();
            thread::sleep(Duration::from_millis(140));
            stdout.write_all(br#""observed","revision":0}"#).unwrap();
            stdout.write_all(b"\n").unwrap();
            stdout.flush().unwrap();
            // Second request: go silent until killed.
            let _second = lines.next().unwrap().unwrap();
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        "mid-session-crash" => {
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let mut stdout = io::stdout();
            let mut lines = stdin.lock().lines();
            let _first = lines.next().unwrap().unwrap();
            writeln!(
                stdout,
                r#"{{"ok":true,"mode":"seat","status":"observed","revision":0}}"#
            )
            .unwrap();
            stdout.flush().unwrap();
            let _second = lines.next().unwrap().unwrap();
            eprintln!("fatal mid-session crash");
            ExitCode::from(9)
        }
        "malformed-replies" => {
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let mut stdout = io::stdout();
            let mut lines = stdin.lock().lines();
            // 1: non-JSON
            let _ = lines.next().unwrap().unwrap();
            writeln!(stdout, "not json").unwrap();
            stdout.flush().unwrap();
            // 2: unrecognised status
            let _ = lines.next().unwrap().unwrap();
            writeln!(stdout, r#"{{"ok":true,"status":"waved"}}"#).unwrap();
            stdout.flush().unwrap();
            // 3: raw JSON request echoed with known status, final line without trailing newline
            let third = lines.next().unwrap().unwrap();
            let parsed: serde_json::Value = serde_json::from_str(&third).unwrap();
            let echoed = parsed["op"].as_str().unwrap_or("missing");
            write!(
                stdout,
                r#"{{"ok":true,"mode":"seat","status":"observed","echo":"{echoed}"}}"#
            )
            .unwrap();
            stdout.flush().unwrap();
            ExitCode::SUCCESS
        }
        "quit-nonzero" => {
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let _ = stdin.lock().lines().next();
            println!(r#"{{"ok":true,"mode":"seat","status":"bye"}}"#);
            let _ = io::stdout().flush();
            ExitCode::from(3)
        }
        "quit-unexpected" => {
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let _ = stdin.lock().lines().next();
            println!(r#"{{"ok":false,"mode":"seat","status":"refused","error":"busy"}}"#);
            let _ = io::stdout().flush();
            ExitCode::from(1)
        }
        "quit-hang" => {
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            let stdin = io::stdin();
            let _ = stdin.lock().lines().next();
            println!(r#"{{"ok":true,"mode":"seat","status":"bye"}}"#);
            let _ = io::stdout().flush();
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        "ignore-term" => {
            // SAFETY: installing SIG_IGN for SIGTERM in this dedicated child process.
            unsafe {
                libc::signal(libc::SIGTERM, libc::SIG_IGN);
            }
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        "spawn-descendant" => {
            let pid_file = Path::new(&args[1]);
            #[expect(
                clippy::zombie_processes,
                reason = "descendant stays alive in the leader's process group until Drop cleans the group"
            )]
            let descendant = Command::new(std::env::current_exe().unwrap())
                .args(["seat", "sleep-forever"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            fs::write(pid_file, descendant.id().to_string()).unwrap();
            println!("{READY_LINE}");
            let _ = io::stdout().flush();
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        "spawn-descendant-then-refuse" => {
            let pid_file = Path::new(&args[1]);
            #[expect(
                clippy::zombie_processes,
                reason = "descendant stays alive in the leader's process group until Session signals the group"
            )]
            let descendant = Command::new(std::env::current_exe().unwrap())
                .args(["seat", "sleep-forever"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            fs::write(pid_file, descendant.id().to_string()).unwrap();
            println!("{REFUSED_LINE}");
            let _ = io::stdout().flush();
            ExitCode::from(1)
        }
        "spawn-descendant-then-exit" => {
            let pid_file = Path::new(&args[1]);
            #[expect(
                clippy::zombie_processes,
                reason = "descendant stays alive in the leader's process group until Session signals the group"
            )]
            let descendant = Command::new(std::env::current_exe().unwrap())
                .args(["seat", "sleep-forever"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            fs::write(pid_file, descendant.id().to_string()).unwrap();
            ExitCode::from(7)
        }
        "sleep-forever" => {
            thread::sleep(Duration::from_secs(60));
            ExitCode::SUCCESS
        }
        other => panic!("unknown stand-in mode: {other}"),
    }
}

fn command(args: &[&str]) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.arg("seat").args(args);
    cmd
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn never_stop() -> Result<(), Infallible> {
    Ok(())
}

fn opens_ready_exchanges_successive_requests_and_quits_cleanly(scratch: &Path) {
    let log = scratch.join("live.log");
    let mut session = Session::open(command(&["live"]), File::create(&log).unwrap(), never_stop)
        .expect("live seat opens");

    assert_eq!(session.ready().status, Status::Ready);
    assert_eq!(session.ready().line, READY_LINE);
    assert_eq!(session.ready().response["revision"], 0);
    assert!(session.pid() > 1);

    let observed = match session.request(&Request::Observe {}, never_stop).unwrap() {
        Reply::Answer(answer) => answer,
        other => panic!("expected Answer, got {other:?}"),
    };
    assert_eq!(observed.status, Status::Observed);
    assert_eq!(observed.response["revision"], 0);
    assert_eq!(
        observed.line,
        r#"{"ok":true,"mode":"seat","status":"observed","revision":0,"settled":true}"#
    );

    // Refused reply is returned as Answer without ending the live session.
    let refused = match session
        .request(
            &Request::Activate {
                revision: 0,
                component: Some("illegal".into()),
                choice: None,
            },
            never_stop,
        )
        .unwrap()
    {
        Reply::Answer(answer) => answer,
        other => panic!("expected Answer, got {other:?}"),
    };
    assert_eq!(refused.status, Status::Refused);
    assert_eq!(refused.response["ok"], false);
    assert_eq!(refused.response["error"], "illegal move");

    // Subsequent request on the same live session still succeeds.
    let activated = match session
        .request(
            &Request::Activate {
                revision: 0,
                component: Some("play".into()),
                choice: None,
            },
            never_stop,
        )
        .unwrap()
    {
        Reply::Answer(answer) => answer,
        other => panic!("expected Answer, got {other:?}"),
    };
    assert_eq!(activated.status, Status::Activated);
    assert_eq!(activated.response["revision"], 1);

    let finished = session.quit(never_stop).expect("clean quit");
    assert_eq!(finished.answer.status, Status::Bye);
    assert_eq!(
        finished.answer.line,
        r#"{"ok":true,"mode":"seat","status":"bye"}"#
    );
    assert!(finished.status.success());
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        "stand-in starting\nstand-in goodbye\n"
    );
}

fn open_returns_refused_answer_and_retains_stderr(scratch: &Path) {
    let log = scratch.join("refused.log");
    let err = match Session::open(
        command(&["refused"]),
        File::create(&log).unwrap(),
        never_stop,
    ) {
        Err(err) => err,
        Ok(_) => panic!("expected refused startup error"),
    };
    assert_eq!(
        err.to_string(),
        "the seat refused to start: missing artwork"
    );
    match err {
        OpenError::Refused(answer) => {
            assert_eq!(answer.status, Status::Refused);
            assert_eq!(answer.line, REFUSED_LINE);
            assert_eq!(answer.response["ok"], false);
            assert_eq!(answer.response["error"], "missing artwork");
        }
        other => panic!("expected OpenError::Refused, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        "checking artwork\nrefusal detail: missing artwork\n"
    );
}

fn open_reports_early_exit_and_retains_stderr(scratch: &Path) {
    let log = scratch.join("early-exit.log");
    let err = match Session::open(
        command(&["early-exit"]),
        File::create(&log).unwrap(),
        never_stop,
    ) {
        Err(err) => err,
        Ok(_) => panic!("expected early-exit startup error"),
    };
    match err {
        OpenError::Exited(Some(status)) => assert_eq!(status.code(), Some(7)),
        other => panic!("expected OpenError::Exited(Some(7)), got {other:?}"),
    }
    assert_eq!(fs::read_to_string(&log).unwrap(), "fatal startup error\n");
}

fn open_reports_non_json_unrecognised_unexpected_and_spawn_errors(scratch: &Path) {
    match Session::open(command(&["bad-json-start"]), Stdio::null(), never_stop) {
        Err(OpenError::NotJson { line, .. }) => assert_eq!(line, "not json at all"),
        other => panic!("expected OpenError::NotJson, got {:?}", other.err()),
    }

    match Session::open(command(&["unrecognised-start"]), Stdio::null(), never_stop) {
        Err(OpenError::Unrecognised { line }) => {
            assert_eq!(line, r#"{"ok":true,"status":"waved"}"#);
        }
        other => panic!("expected OpenError::Unrecognised, got {:?}", other.err()),
    }

    match Session::open(command(&["unexpected-start"]), Stdio::null(), never_stop) {
        Err(OpenError::Unexpected(answer)) => {
            assert_eq!(answer.status, Status::Observed);
            assert_eq!(
                answer.line,
                r#"{"ok":true,"mode":"seat","status":"observed"}"#
            );
        }
        other => panic!("expected OpenError::Unexpected, got {:?}", other.err()),
    }

    let missing = Command::new(scratch.join("no-such-binary"));
    match Session::open(missing, Stdio::null(), never_stop) {
        Err(OpenError::Spawn(err)) => assert_eq!(err.kind(), io::ErrorKind::NotFound),
        other => panic!("expected OpenError::Spawn, got {:?}", other.err()),
    }
}

fn open_wakes_for_check_and_reaps_silent_child_on_timeout(scratch: &Path) {
    #[derive(Debug, PartialEq)]
    struct StartupTimeout;

    let log = scratch.join("silent-start.log");
    let pid_file = scratch.join("silent-start.pid");
    let mut checks = 0usize;
    let err = match Session::open(
        command(&["silent-start", pid_file.to_str().unwrap()]),
        File::create(&log).unwrap(),
        || {
            checks += 1;
            if checks == 3 {
                Err(StartupTimeout)
            } else {
                Ok(())
            }
        },
    ) {
        Err(err) => err,
        Ok(_) => panic!("expected startup timeout"),
    };
    assert_eq!(checks, 3);
    match err {
        OpenError::Stopped(StartupTimeout) => {}
        other => panic!("expected OpenError::Stopped(StartupTimeout), got {other:?}"),
    }
    let pid: u32 = fs::read_to_string(&pid_file)
        .expect("silent child wrote its pid")
        .trim()
        .parse()
        .unwrap();
    assert!(
        process_is_reaped(pid),
        "timed-out child {pid} was not reaped"
    );
    assert_eq!(fs::read_to_string(&log).unwrap(), "silent-start waiting\n");
}

fn request_wakes_for_check_on_split_and_silent_replies(_scratch: &Path) {
    #[derive(Debug, PartialEq)]
    struct ReplyTimeout;

    let mut session = Session::open(command(&["split-and-silent"]), Stdio::null(), never_stop)
        .expect("seat opens");

    let mut split_checks = 0usize;
    let reply = session
        .request(&Request::Observe {}, || {
            split_checks += 1;
            Ok::<(), Infallible>(())
        })
        .expect("split reply arrives whole");
    assert!(
        split_checks >= 1,
        "expected at least one wake during split reply, got {split_checks}"
    );
    match reply {
        Reply::Answer(answer) => {
            assert_eq!(answer.status, Status::Observed);
            assert_eq!(
                answer.line,
                r#"{"ok":true,"mode":"seat","status":"observed","revision":0}"#
            );
        }
        other => panic!("expected Reply::Answer, got {other:?}"),
    }

    let mut timeout_checks = 0usize;
    let err = session
        .request(&Request::Observe {}, || {
            timeout_checks += 1;
            if timeout_checks == 3 {
                Err(ReplyTimeout)
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(timeout_checks, 3);
    assert!(
        matches!(err, RequestError::Stopped(ReplyTimeout)),
        "{err:?}"
    );

    let pid = session.pid();
    drop(session);
    assert!(
        process_is_reaped(pid),
        "timed-out child {pid} was not reaped"
    );
}

fn request_reports_mid_session_early_exit_and_retains_stderr(scratch: &Path) {
    let log = scratch.join("mid-crash.log");
    let mut session = Session::open(
        command(&["mid-session-crash"]),
        File::create(&log).unwrap(),
        never_stop,
    )
    .expect("seat opens");

    let first = session.request(&Request::Observe {}, never_stop).unwrap();
    assert!(matches!(
        first,
        Reply::Answer(answer) if answer.status == Status::Observed
    ));

    let second = session.request(&Request::Observe {}, never_stop).unwrap();
    match second {
        Reply::Ended(Ended::Unanswered(Some(status))) => assert_eq!(status.code(), Some(9)),
        other => panic!("expected Reply::Ended(Unanswered(Some(9))), got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(&log).unwrap(),
        "fatal mid-session crash\n"
    );

    // Sending another request after the child exited reports Ended cleanly.
    let third = session.request(&Request::Observe {}, never_stop).unwrap();
    assert!(matches!(third, Reply::Ended(_)), "{third:?}");
}

fn request_handles_non_json_unrecognised_raw_line_and_eof_without_newline(_scratch: &Path) {
    let mut session = Session::open(command(&["malformed-replies"]), Stdio::null(), never_stop)
        .expect("seat opens");

    let err = session
        .request(&Request::Observe {}, never_stop)
        .unwrap_err();
    match err {
        RequestError::NotJson { line, .. } => assert_eq!(line, "not json"),
        other => panic!("expected RequestError::NotJson, got {other:?}"),
    }

    let err = session
        .request(&Request::Observe {}, never_stop)
        .unwrap_err();
    match err {
        RequestError::Unrecognised { request, line } => {
            assert_eq!(request, r#"{"op":"observe"}"#);
            assert_eq!(line, r#"{"ok":true,"status":"waved"}"#);
        }
        other => panic!("expected RequestError::Unrecognised, got {other:?}"),
    }

    let raw_reply = session
        .request_line(r#"{"op":"custom_probe"}"#, never_stop)
        .expect("final line without trailing newline is accepted");
    match raw_reply {
        Reply::Answer(answer) => {
            assert_eq!(answer.status, Status::Observed);
            assert_eq!(answer.response["echo"], "custom_probe");
        }
        other => panic!("expected Reply::Answer, got {other:?}"),
    }
}

fn quit_and_wait_exit_cover_nonzero_unexpected_hung_and_separate_quit(_scratch: &Path) {
    #[derive(Debug, PartialEq)]
    struct ExitTimeout;

    // 1. Non-zero exit status is returned as data, not forced into an error.
    let session =
        Session::open(command(&["quit-nonzero"]), Stdio::null(), never_stop).expect("seat opens");
    let finished = session.quit(never_stop).expect("quit succeeds with data");
    assert_eq!(finished.answer.status, Status::Bye);
    assert_eq!(finished.status.code(), Some(3));

    // 2. Unexpected status on quit returns QuitError::Unexpected with the Answer and reaps child.
    let session = Session::open(command(&["quit-unexpected"]), Stdio::null(), never_stop)
        .expect("seat opens");
    let pid = session.pid();
    let err = session.quit(never_stop).unwrap_err();
    match err {
        QuitError::Unexpected(answer) => {
            assert_eq!(answer.status, Status::Refused);
            assert_eq!(answer.response["error"], "busy");
        }
        other => panic!("expected QuitError::Unexpected, got {other:?}"),
    }
    assert!(
        process_is_reaped(pid),
        "child {pid} was not reaped after unexpected quit"
    );

    // 3. Process that hangs after `bye` stops via check, preserves the `bye` answer, and is reaped.
    let session =
        Session::open(command(&["quit-hang"]), Stdio::null(), never_stop).expect("seat opens");
    let pid = session.pid();
    let mut checks = 0usize;
    let err = session
        .quit(|| {
            checks += 1;
            if checks == 2 {
                Err(ExitTimeout)
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert_eq!(checks, 2);
    match err {
        QuitError::Stopped { answer, error } => {
            assert_eq!(answer.status, Status::Bye);
            assert_eq!(error, ExitTimeout);
        }
        other => panic!("expected QuitError::Stopped, got {other:?}"),
    }
    assert!(process_is_reaped(pid), "hung child {pid} was not reaped");

    // 4. Separate request(Quit) followed by wait_exit works, and wait_exit stops via check when hung.
    let mut session =
        Session::open(command(&["live"]), Stdio::null(), never_stop).expect("seat opens");
    let bye = match session.request(&Request::Quit {}, never_stop).unwrap() {
        Reply::Answer(answer) => answer,
        other => panic!("expected Answer, got {other:?}"),
    };
    assert_eq!(bye.status, Status::Bye);
    let status = session.wait_exit(never_stop).expect("wait_exit succeeds");
    assert!(status.success());

    let mut hung =
        Session::open(command(&["quit-hang"]), Stdio::null(), never_stop).expect("seat opens");
    let pid = hung.pid();
    let _ = hung.request(&Request::Quit {}, never_stop).unwrap();
    let mut wait_checks = 0usize;
    let err = hung
        .wait_exit(|| {
            wait_checks += 1;
            if wait_checks == 2 {
                Err(ExitTimeout)
            } else {
                Ok(())
            }
        })
        .unwrap_err();
    assert!(matches!(err, WaitError::Stopped(ExitTimeout)), "{err:?}");
    assert!(
        process_is_reaped(pid),
        "hung wait_exit child {pid} was not reaped"
    );
}

fn drop_terminates_and_reaps_live_child_sigterm_ignorer_descendant_and_panic(scratch: &Path) {
    // 1. Live responsive child dropped without quit.
    let session = Session::open(command(&["live"]), Stdio::null(), never_stop).expect("seat opens");
    let pid = session.pid();
    drop(session);
    assert!(process_is_reaped(pid), "live child {pid} survived Drop");

    // 2. Child that ignores SIGTERM is escalated to SIGKILL and reaped within bounded time.
    let session =
        Session::open(command(&["ignore-term"]), Stdio::null(), never_stop).expect("seat opens");
    let pid = session.pid();
    let started = Instant::now();
    drop(session);
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "Drop took too long on SIGTERM-ignoring child: {:?}",
        started.elapsed()
    );
    assert!(
        process_is_reaped(pid),
        "SIGTERM-ignoring child {pid} survived Drop"
    );

    // 3. Descendant spawned in the child's process group is also cleaned up on Drop.
    let descendant_pid_file = scratch.join("descendant.pid");
    let session = Session::open(
        command(&["spawn-descendant", descendant_pid_file.to_str().unwrap()]),
        Stdio::null(),
        never_stop,
    )
    .expect("seat opens");
    let leader_pid = session.pid();
    let descendant_pid: u32 = fs::read_to_string(&descendant_pid_file)
        .expect("descendant pid file written")
        .trim()
        .parse()
        .unwrap();
    drop(session);
    assert!(
        process_is_reaped(leader_pid),
        "leader {leader_pid} survived Drop"
    );
    // Give the OS a tiny moment to reap the reparented descendant after group SIGTERM.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !process_is_dead(descendant_pid) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        process_is_dead(descendant_pid),
        "descendant {descendant_pid} survived Drop"
    );

    // 4. Panic unwind drops Session and reaps the child.
    let session = Session::open(command(&["live"]), Stdio::null(), never_stop).expect("seat opens");
    let panic_pid = session.pid();
    let result = panic::catch_unwind(AssertUnwindSafe(move || {
        let _held = session;
        panic!("simulated consumer assertion failure");
    }));
    assert!(result.is_err());
    assert!(
        process_is_reaped(panic_pid),
        "child {panic_pid} survived panic unwind"
    );

    // 5. Fast-exiting child on open error (refused and early-exit) still signals its
    // process group before reaping the direct child, so surviving descendants die too.
    let refused_descendant_file = scratch.join("refused-descendant.pid");
    let refused_err = match Session::open(
        command(&[
            "spawn-descendant-then-refuse",
            refused_descendant_file.to_str().unwrap(),
        ]),
        Stdio::null(),
        never_stop,
    ) {
        Err(err) => err,
        Ok(_) => panic!("expected refused startup error"),
    };
    assert!(
        matches!(refused_err, OpenError::Refused(_)),
        "{refused_err:?}"
    );
    let refused_descendant_pid: u32 = fs::read_to_string(&refused_descendant_file)
        .expect("refused descendant pid written")
        .trim()
        .parse()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !process_is_dead(refused_descendant_pid) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        process_is_dead(refused_descendant_pid),
        "descendant {refused_descendant_pid} survived fast-exiting refused child"
    );

    let early_descendant_file = scratch.join("early-descendant.pid");
    let early_err = match Session::open(
        command(&[
            "spawn-descendant-then-exit",
            early_descendant_file.to_str().unwrap(),
        ]),
        Stdio::null(),
        never_stop,
    ) {
        Err(err) => err,
        Ok(_) => panic!("expected early-exit startup error"),
    };
    match early_err {
        OpenError::Exited(Some(status)) => assert_eq!(status.code(), Some(7)),
        other => panic!("expected OpenError::Exited(Some(7)), got {other:?}"),
    }
    let early_descendant_pid: u32 = fs::read_to_string(&early_descendant_file)
        .expect("early descendant pid written")
        .trim()
        .parse()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !process_is_dead(early_descendant_pid) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        process_is_dead(early_descendant_pid),
        "descendant {early_descendant_pid} survived fast-exiting early-exit child"
    );
}

fn errors_format_plain_english_and_keep_caller_error_out_of_source(_scratch: &Path) {
    use std::error::Error;
    use std::fmt;

    #[derive(Debug)]
    struct CallerStop(&'static str);
    impl fmt::Display for CallerStop {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    let open_stopped = OpenError::Stopped(CallerStop("startup deadline"));
    assert_eq!(open_stopped.to_string(), "startup deadline");
    assert!(open_stopped.source().is_none());

    let open_exited = OpenError::<CallerStop>::Exited(None);
    assert_eq!(
        open_exited.to_string(),
        "the seat closed its output before becoming ready"
    );

    let wait_stopped = WaitError::Stopped(CallerStop("exit deadline"));
    assert_eq!(wait_stopped.to_string(), "exit deadline");
    assert!(wait_stopped.source().is_none());

    let ended = Ended::Unanswered(None);
    assert_eq!(
        ended.to_string(),
        "the seat closed its output without answering"
    );
}

type Test = (&'static str, fn(&Path));

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("seat") {
        return stand_in(&args[1..]);
    }

    let tests: [Test; 11] = [
        (
            "opens_ready_exchanges_successive_requests_and_quits_cleanly",
            opens_ready_exchanges_successive_requests_and_quits_cleanly,
        ),
        (
            "open_returns_refused_answer_and_retains_stderr",
            open_returns_refused_answer_and_retains_stderr,
        ),
        (
            "open_reports_early_exit_and_retains_stderr",
            open_reports_early_exit_and_retains_stderr,
        ),
        (
            "open_reports_non_json_unrecognised_unexpected_and_spawn_errors",
            open_reports_non_json_unrecognised_unexpected_and_spawn_errors,
        ),
        (
            "open_wakes_for_check_and_reaps_silent_child_on_timeout",
            open_wakes_for_check_and_reaps_silent_child_on_timeout,
        ),
        (
            "request_wakes_for_check_on_split_and_silent_replies",
            request_wakes_for_check_on_split_and_silent_replies,
        ),
        (
            "request_reports_mid_session_early_exit_and_retains_stderr",
            request_reports_mid_session_early_exit_and_retains_stderr,
        ),
        (
            "request_handles_non_json_unrecognised_raw_line_and_eof_without_newline",
            request_handles_non_json_unrecognised_raw_line_and_eof_without_newline,
        ),
        (
            "quit_and_wait_exit_cover_nonzero_unexpected_hung_and_separate_quit",
            quit_and_wait_exit_cover_nonzero_unexpected_hung_and_separate_quit,
        ),
        (
            "drop_terminates_and_reaps_live_child_sigterm_ignorer_descendant_and_panic",
            drop_terminates_and_reaps_live_child_sigterm_ignorer_descendant_and_panic,
        ),
        (
            "errors_format_plain_english_and_keep_caller_error_out_of_source",
            errors_format_plain_english_and_keep_caller_error_out_of_source,
        ),
    ];

    if args.iter().any(|arg| arg == "--list") {
        for (name, _) in tests {
            println!("{name}: test");
        }
        return ExitCode::SUCCESS;
    }

    let path = std::env::temp_dir().join(format!("ut-stdio-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    let scratch = Scratch(path);

    for (name, test) in tests {
        test(&scratch.0);
        println!("test {name} ... ok");
    }
    println!("test result: ok. {} passed", tests.len());
    ExitCode::SUCCESS
}

//! Short, runnable example of a live interactive stdio agent-seat session.
//!
//! In a consumer crate (no Bevy required), pin both packages to one immutable commit:
//!
//! ```toml
//! [dependencies]
//! unfolded-seat-client = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "<sha>" }
//! unfolded-seat-protocol = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "<sha>" }
//! ```
//!
//! Run against the built-in stand-in seat:
//!
//! ```sh
//! cargo run -p unfolded-seat-client --example stdio_session
//! ```
//!
//! Or run against a real game executable:
//!
//! ```sh
//! cargo run -p unfolded-seat-client --example stdio_session -- /path/to/game --agent-seat
//! ```

use std::{
    env, fmt,
    fs::{self, File},
    io::{self, BufRead, Write},
    path::PathBuf,
    process::{Command, ExitCode},
    time::{Duration, Instant},
};
use unfolded_seat_client::stdio::{Reply, Session};
use unfolded_seat_protocol::{Request, Status};

#[derive(Debug)]
struct TimedOut(&'static str);

impl fmt::Display for TimedOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "timed out waiting for {}", self.0)
    }
}

fn deadline(limit: Duration, phase: &'static str) -> impl FnMut() -> Result<(), TimedOut> {
    let until = Instant::now() + limit;
    move || {
        if Instant::now() >= until {
            Err(TimedOut(phase))
        } else {
            Ok(())
        }
    }
}

fn run_session(command: Command, stderr_log: PathBuf) -> Result<(), String> {
    let log_file = File::create(&stderr_log)
        .map_err(|err| format!("cannot create {}: {err}", stderr_log.display()))?;

    let mut session = Session::open(
        command,
        log_file,
        deadline(Duration::from_secs(10), "ready"),
    )
    .map_err(|err| {
        let log = fs::read_to_string(&stderr_log).unwrap_or_default();
        format!(
            "open failed: {err}\nstderr ({}):\n{log}",
            stderr_log.display()
        )
    })?;
    println!("ready: {}", session.ready().line);

    for request in [Request::Observe {}, Request::Settle { steps: None }] {
        match session
            .request(&request, deadline(Duration::from_secs(10), "reply"))
            .map_err(|err| format!("request {request} failed: {err}"))?
        {
            Reply::Answer(answer) => {
                println!("reply [{}]: {}", answer.status, answer.line);
                if answer.status == Status::Refused {
                    return Err(format!("seat refused {request}: {}", answer.line));
                }
            }
            Reply::Ended(ended) => {
                let log = fs::read_to_string(&stderr_log).unwrap_or_default();
                return Err(format!(
                    "session ended during {request}: {ended}\nstderr ({}):\n{log}",
                    stderr_log.display()
                ));
            }
        }
    }

    let finished = session
        .quit(deadline(Duration::from_secs(5), "exit"))
        .map_err(|err| format!("quit failed: {err}"))?;
    println!("bye: {} (exit {})", finished.answer.line, finished.status);
    if !finished.status.success() {
        return Err(format!(
            "seat exited with non-zero status: {}",
            finished.status
        ));
    }
    Ok(())
}

/// Tiny self-contained stand-in seat so the example runs with no external binary.
fn run_stand_in() -> ExitCode {
    eprintln!("stand-in seat started");
    println!(r#"{{"ok":true,"mode":"seat","status":"ready","revision":0,"settled":true}}"#);
    let _ = io::stdout().flush();
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let parsed: serde_json::Value = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(_) => break,
        };
        let status = match parsed["op"].as_str() {
            Some("observe") => "observed",
            Some("settle") => "settled",
            Some("quit") => "bye",
            _ => "refused",
        };
        let ok = status != "refused";
        let _ = writeln!(
            stdout,
            r#"{{"ok":{ok},"mode":"seat","status":"{status}","revision":0,"settled":true}}"#
        );
        let _ = stdout.flush();
        if status == "bye" {
            eprintln!("stand-in seat exiting cleanly");
            return ExitCode::SUCCESS;
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--stand-in") {
        return run_stand_in();
    }

    let command = if let Some((program, rest)) = args.split_first() {
        let mut cmd = Command::new(program);
        cmd.args(rest);
        cmd
    } else {
        let exe = env::current_exe().expect("current executable path");
        let mut cmd = Command::new(exe);
        cmd.arg("--stand-in");
        cmd
    };

    let stderr_log =
        env::temp_dir().join(format!("stdio-session-{}.stderr.log", std::process::id()));
    let result = run_session(command, stderr_log.clone());
    let _ = fs::remove_file(&stderr_log);
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

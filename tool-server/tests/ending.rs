//! Seam: [`Server::run`], a tool server as a process of its own, whose client ends it in
//! every way a client does. This executable is also that server, started again with its
//! seat's launch as arguments.

mod support;

use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitCode, ExitStatus, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};
use support::{Client, PATIENCE, Table, server};
use unfolded_client_launch::{
    Client as AgentClient, Example, Game, Launcher, Machine, Pin, Seat, Start,
};
use unfolded_tool_server::{Kept, Record, Served, Unserved};

const SIGNALS: [i32; 3] = [libc::SIGTERM, libc::SIGHUP, libc::SIGINT];

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let [mode, socket, credential, folder] = &arguments[..] {
        let mut server = server(Path::new(socket), credential, Path::new(folder));
        if mode == "unmarked" {
            server
                .offer
                .tools
                .iter_mut()
                .for_each(|tool| tool.held = false);
        } else if mode == "launched-claude" {
            server.served = Served::launched(AgentClient::ClaudeCode, "QUIZ_ADMISSION");
        }
        return match server.run() {
            Ok(()) => ExitCode::SUCCESS,
            Err(Unserved::NotAdmitted) => {
                eprintln!("{}", Unserved::NotAdmitted);
                ExitCode::from(4)
            }
            Err(unserved) => {
                eprintln!("{unserved}");
                ExitCode::from(3)
            }
        };
    }
    // A shell starts what it runs in the background with SIGINT ignored, which the servers
    // started here would inherit.
    for signal in SIGNALS {
        // SAFETY: the default action is a valid one, and no other thread runs yet.
        unsafe { libc::signal(signal, libc::SIG_DFL) };
    }
    for (name, test) in [
        (
            "a_signal_leaves_the_seat_and_then_ends_the_server",
            signalled as fn(),
        ),
        (
            "a_signal_ends_a_held_call_that_the_game_did_not_mark",
            unmarked,
        ),
        (
            "a_signal_ends_a_server_whose_client_no_longer_reads",
            unread,
        ),
        ("a_signal_with_the_input_closed_leaves_the_seat_once", both),
        ("a_signal_that_was_ignored_before_stays_ignored", ignored),
        ("a_closed_input_ends_the_server_in_order", closed),
        (
            "a_closed_input_ends_a_held_call_that_the_game_did_not_mark",
            unmarked_and_closed,
        ),
        (
            "a_client_that_closes_the_input_and_no_longer_reads_leaves_the_seat",
            unread_and_closed,
        ),
        ("what_was_asked_and_not_yet_served_is_recorded", unserved),
        (
            "a_client_that_is_gone_as_it_is_answered_leaves_the_seat",
            gone,
        ),
        ("nothing_goes_out_that_cannot_be_recorded", unrecorded),
        (
            "a_launched_server_reads_session_admission_from_the_environment",
            launched_from_env,
        ),
    ] {
        test();
        println!("test {name} ... ok");
    }
    ExitCode::SUCCESS
}

/// A quiz, and red's client with a tool server of its own.
struct Playing {
    server: Child,
    /// `None` once the client has ended.
    client: Option<Client<ChildStdin, ChildStdout>>,
    record: Record,
    table: Table,
    folder: tempfile::TempDir,
}

impl Playing {
    fn new() -> Self {
        Self::started("marked", "exec \"$@\"")
    }

    /// Red's client, whose server the shell script `starts` starts as `"$@"`.
    fn started(mode: &str, starts: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let table = Table::open(folder.path());
        let credential = table.hands_over("red");
        let seat: PathBuf = folder.path().join("red-1");
        let mut server = Command::new("sh")
            .args(["-c", starts, "sh"])
            .arg(std::env::current_exe().unwrap())
            .args([mode.as_ref(), table.socket.as_os_str(), credential.as_ref()])
            .arg(&seat)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let client = Client::new(server.stdin.take().unwrap(), server.stdout.take().unwrap());
        Self {
            server,
            client: Some(client),
            record: Record::of(&seat),
            table,
            folder,
        }
    }

    /// Red's session has a call open at the table.
    fn waiting() -> Self {
        Self::new().waits()
    }

    fn client(&mut self) -> &mut Client<ChildStdin, ChildStdout> {
        self.client.as_mut().expect("the client goes on")
    }

    fn waits(mut self) -> Self {
        self.client().starts_call("listen", &json!({}));
        self.table.until("red waits", |master| master.waits("red"));
        self
    }

    /// Its client asks and asks, and reads no answer, until the pipe is full of them.
    fn unread(mut self) -> Self {
        let refused = format!(r#"{{"id":"{}","method":"none"}}"#, "x".repeat(1000));
        for _ in 0..100 {
            self.client().sends(&refused);
        }
        std::thread::sleep(support::A_WHILE);
        self
    }

    fn signal(&self, signal: i32) {
        let server = i32::try_from(self.server.id()).unwrap();
        // SAFETY: the server is this process's own child, and it has not been waited for.
        assert_eq!(unsafe { libc::kill(server, signal) }, 0);
    }

    /// How the server ended, and what it said to the terminal.
    fn ended(&mut self) -> (ExitStatus, String) {
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.server.try_wait().unwrap() {
                break status;
            }
            if start.elapsed() > PATIENCE {
                self.server.kill().unwrap();
                panic!("the server goes on: {:?}", self.table.master().log);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let mut said = String::new();
        let mut errors = self.server.stderr.take().unwrap();
        errors.read_to_string(&mut said).unwrap();
        (status, said)
    }

    /// The table heard once that red's session left while it waited, and nothing after.
    fn left_while_waiting(&self) {
        let log = self.table.master().log.clone();
        let after: Vec<&String> = log
            .iter()
            .skip_while(|line| !line.starts_with("leave "))
            .skip(1)
            .collect();
        assert_eq!(after, ["red left while waiting"], "{log:?}");
    }
}

/// Codex 0.177.4 ended its server so, with the input still open (Campaign Unfolded,
/// 2026-12-21).
fn signalled() {
    for signal in SIGNALS {
        let mut playing = Playing::waiting();

        playing.signal(signal);

        assert_eq!(playing.ended().0.signal(), Some(signal));
        playing.left_while_waiting();
    }
}

fn unmarked() {
    let mut playing = Playing::started("unmarked", "exec \"$@\"").waits();

    playing.signal(libc::SIGTERM);

    assert_eq!(playing.ended().0.signal(), Some(libc::SIGTERM));
    playing.left_while_waiting();
}

/// The server's answers fill the pipe that its client no longer reads.
fn unread() {
    let mut playing = Playing::waiting().unread();

    playing.signal(libc::SIGTERM);

    assert_eq!(playing.ended().0.signal(), Some(libc::SIGTERM));
    playing.left_while_waiting();
}

/// Codex 0.179.0 ended its server so (Campaign Unfolded, 2026-12-21). Either may arrive
/// first.
fn both() {
    for _ in 0..20 {
        let mut playing = Playing::waiting();

        playing.signal(libc::SIGTERM);
        playing.client = None;

        playing.ended();
        playing.left_while_waiting();
    }
}

fn ignored() {
    let mut playing = Playing::started("marked", "trap '' HUP; exec \"$@\"").waits();

    playing.signal(libc::SIGHUP);
    let looked = playing.client().calls("look", &json!({}));
    playing.signal(libc::SIGTERM);

    assert_eq!(looked, ("What barks, red?".to_owned(), false));
    assert_eq!(playing.ended().0.signal(), Some(libc::SIGTERM));
    playing.left_while_waiting();
}

fn closed() {
    let mut playing = Playing::waiting();

    playing.client = None;

    assert!(playing.ended().0.success());
    playing.left_while_waiting();
}

fn unmarked_and_closed() {
    let mut playing = Playing::started("unmarked", "exec \"$@\"").waits();

    playing.client = None;

    assert!(playing.ended().0.success());
    playing.left_while_waiting();
}

fn unread_and_closed() {
    let mut playing = Playing::waiting().unread();
    let Client { writes, .. } = playing.client.as_mut().unwrap();
    // Closes the input, and leaves the output open and unread.
    let input = std::mem::replace(writes, elsewhere());

    drop(input);

    playing.table.until_logged("red left while waiting");
    playing.client = None;
    playing.ended();
    playing.left_while_waiting();
}

/// The input of a program that has ended.
fn elsewhere() -> ChildStdin {
    let mut ended = Command::new("true").stdin(Stdio::piped()).spawn().unwrap();
    let input = ended.stdin.take().unwrap();
    ended.wait().unwrap();
    input
}

fn unserved() {
    let mut playing = Playing::new();
    playing.client().calls("look", &json!({}));
    playing.table.master().away = true;
    playing.client().starts_call("look", &json!({}));
    playing
        .client()
        .starts_call("guess", &json!({"word": "dog"}));
    std::thread::sleep(support::A_WHILE);

    playing.signal(libc::SIGTERM);
    std::thread::sleep(support::A_WHILE);
    playing.table.master().away = false;

    assert_eq!(playing.ended().0.signal(), Some(libc::SIGTERM));
    let entries = playing.record.read().unwrap();
    let Kept::Asked(last) = &entries.last().unwrap().kept else {
        panic!("{entries:?}");
    };
    assert_eq!(last["params"]["name"], "guess");
}

/// The client's process is gone, and something that it started still holds the server's
/// input open.
fn gone() {
    let mut playing = Playing::waiting();
    let Client { writes: _input, .. } = playing.client.take().unwrap();

    playing.table.says("red", "Too late.");

    let (status, said) = playing.ended();
    assert_eq!(status.code(), Some(3));
    assert!(said.starts_with("cannot speak with the client: "), "{said}");
    assert_eq!(playing.table.master().log.last().unwrap(), "red left");
}

fn unrecorded() {
    // No file of the server's grows past a few kilobytes, and writing past that fails, as
    // on a full disk.
    let mut playing = Playing::started("marked", "trap '' XFSZ; ulimit -f 4; exec \"$@\"");
    let mut told: Vec<serde_json::Value> = Vec::new();
    for id in 0.. {
        assert!(id < 1000, "the record never filled up");
        playing.client().sends(&format!(
            r#"{{"id":{id},"method":"tools/call","params":{{"name":"look"}}}}"#
        ));
        match playing.client().reads() {
            Some(line) => told.push(serde_json::from_str(&line).unwrap()),
            None => break,
        }
    }

    let (status, said) = playing.ended();

    assert_eq!(status.code(), Some(3));
    let path = playing.folder.path().join("red-1.jsonl");
    let cause = format!("cannot record to {}: ", path.display());
    assert!(said.starts_with(&cause), "{said}");
    let recorded: Vec<serde_json::Value> = playing
        .record
        .read()
        .unwrap()
        .into_iter()
        .filter_map(|entry| match entry.kept {
            Kept::Told(message) => Some(message),
            _ => None,
        })
        .collect();
    assert!(told.len() > 5, "{told:?}");
    assert!(recorded.starts_with(&told), "{recorded:?}");
    assert!(recorded.len() <= told.len() + 1, "{recorded:?}");
    assert_eq!(playing.table.master().log.last().unwrap(), "red left");
}

fn launched_from_env() {
    const GAME: Game = Game {
        claude_code: Pin {
            version: "3.1.4",
            model: "claude-of-the-quiz",
            effort: "low",
        },
        codex: Pin {
            version: "0.99.1",
            model: "gpt-of-the-quiz",
            effort: "medium",
        },
        writer: "the quiz",
        server: "quiz-seat",
        admission: "QUIZ_ADMISSION",
        opening: "Step up: call look.",
        returning: "Come back: call look.",
        examples: |data| {
            vec![Example {
                name: "red",
                seat: Seat {
                    name: "quiz-red".to_owned(),
                    key: "tonight.red".to_owned(),
                    folder: data.join("sessions/red"),
                    instructions: "You play red.\n".to_owned(),
                    command: PathBuf::from("/opt/quiz-seat"),
                    args: vec!["serve".to_owned()],
                    tools: vec!["look".to_owned()],
                },
            }]
        },
    };
    let dir = tempfile::tempdir().unwrap();
    let [bin, home, data, root] = ["bin", "home", "data", "root"].map(|name| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        path
    });
    std::fs::create_dir(root.join("tmp")).unwrap();
    let claude = bin.join("claude");
    std::fs::write(
        &claude,
        "#!/bin/sh\ncase \"$1\" in\n\
         --version) printf '3.1.4 (Claude Code)\\n' ;;\n\
         auth) printf '{\"loggedIn\":true,\"authMethod\":\"claude.ai\",\"apiProvider\":\"firstParty\",\"configDirectory\":\"%s\"}\\n' \"$CLAUDE_CONFIG_DIR\" ;;\n\
         esac\n",
    )
    .unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let launcher = Launcher {
        game: GAME,
        machine: Machine {
            env: vec![
                (OsString::from("PATH"), bin.into_os_string()),
                (OsString::from("HOME"), home.into_os_string()),
            ],
            root,
            data: data.clone(),
        },
    };
    let at = UNIX_EPOCH + Duration::from_secs(1_798_000_000);
    launcher
        .confirm_no_charges(AgentClient::ClaudeCode, at)
        .unwrap();
    launcher.record_check(AgentClient::ClaudeCode, at).unwrap();
    let seat = (GAME.examples)(&data).remove(0).seat;
    let _session = launcher
        .start(AgentClient::ClaudeCode, &seat, Start::Fresh)
        .unwrap();
    let mcp: Value =
        serde_json::from_str(&std::fs::read_to_string(seat.folder.join("mcp.json")).unwrap())
            .unwrap();
    let token = mcp["mcpServers"]["quiz-seat"]["env"]["QUIZ_ADMISSION"]
        .as_str()
        .unwrap()
        .to_owned();
    let table = Table::open(dir.path());
    let credential = table.hands_over("red");
    let record = Record::of(&seat.folder).path();

    // Without the variable set, Server::run refuses before serving or recording.
    let refused = Command::new(std::env::current_exe().unwrap())
        .args([
            "launched-claude",
            table.socket.to_str().unwrap(),
            &credential,
            seat.folder.to_str().unwrap(),
        ])
        .env_remove("QUIZ_ADMISSION")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(4));
    assert!(refused.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains("the session was not admitted by the seat's last launch")
    );
    assert!(!record.exists());

    // With the variable set to the launcher's session admission, Server::run serves.
    let mut admitted = Command::new(std::env::current_exe().unwrap())
        .args([
            "launched-claude",
            table.socket.to_str().unwrap(),
            &credential,
            seat.folder.to_str().unwrap(),
        ])
        .env("QUIZ_ADMISSION", &token)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut client = Client::new(
        admitted.stdin.take().unwrap(),
        admitted.stdout.take().unwrap(),
    );
    assert_eq!(
        client.calls("look", &json!({})),
        ("What barks, red?".to_owned(), false)
    );
    drop(client);
    assert!(admitted.wait().unwrap().success());
}

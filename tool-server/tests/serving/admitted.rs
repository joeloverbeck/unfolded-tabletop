//! Session admission: a tool server serves a launched client's seat only to the session that
//! the seat's last launch admitted, and refuses every other before serving or recording.

use crate::support::{Client as McpClient, PATIENCE, Quiz, Table, offer};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};
use unfolded_client_launch::{Client, Example, Game, Launcher, Machine, Pin, Seat, Start};
use unfolded_tool_server::{Record, Served, Server, Unserved};

const QUIZ_GAME: Game = Game {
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
    examples,
};

fn examples(data: &Path) -> Vec<Example> {
    vec![Example {
        name: "red",
        seat: quiz_seat(data, "red"),
    }]
}

fn quiz_seat(data: &Path, name: &str) -> Seat {
    Seat {
        name: format!("quiz-{name}"),
        key: format!("tonight.{name}"),
        folder: data.join("sessions").join(name),
        instructions: format!("You play {name} at the quiz.\n"),
        command: PathBuf::from("/opt/quiz-seat"),
        args: vec!["serve".to_owned(), name.to_owned()],
        tools: vec!["look".to_owned(), "guess".to_owned(), "listen".to_owned()],
    }
}

const CLAUDE: &str = r#"#!/bin/sh
case "$1" in
  --version) printf '3.1.4 (Claude Code)\n' ;;
  auth) printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","configDirectory":"%s"}\n' "$CLAUDE_CONFIG_DIR" ;;
esac
"#;

const CODEX: &str = r#"#!/bin/sh
case "$1" in
  --version) printf 'codex-cli 0.99.1\n' ;;
  login) printf 'Logged in using ChatGPT\n' >&2 ;;
  debug) printf '{"models":[{"slug":"gpt-of-the-quiz"}]}\n' ;;
esac
"#;

struct ReadyLauncher {
    dir: tempfile::TempDir,
    launcher: Launcher,
}

impl ReadyLauncher {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let [bin, home, data, root] = ["bin", "home", "data", "root"].map(|name| {
            let path = dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            path
        });
        std::fs::create_dir(root.join("tmp")).unwrap();
        for (name, script) in [("claude", CLAUDE), ("codex", CODEX)] {
            let path = bin.join(name);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let launcher = Launcher {
            game: QUIZ_GAME,
            machine: Machine {
                env: vec![
                    (OsString::from("PATH"), bin.into_os_string()),
                    (OsString::from("HOME"), home.into_os_string()),
                ],
                root,
                data,
            },
        };
        let at = UNIX_EPOCH + Duration::from_secs(1_798_000_000);
        for client in Client::ALL {
            launcher.confirm_no_charges(client, at).unwrap();
            launcher.record_check(client, at).unwrap();
        }
        Self { dir, launcher }
    }

    fn seat(&self, name: &str) -> Seat {
        quiz_seat(&self.launcher.machine.data, name)
    }

    fn claude_token(&self, seat: &Seat) -> String {
        let text = std::fs::read_to_string(seat.folder.join("mcp.json")).unwrap();
        let config: Value = serde_json::from_str(&text).unwrap();
        config["mcpServers"]["quiz-seat"]["env"]["QUIZ_ADMISSION"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn codex_token(&self, seat: &Seat) -> String {
        let profile = self
            .launcher
            .machine
            .seat_home(Client::Codex, &seat.key)
            .join(format!("{}.config.toml", seat.name));
        let text = std::fs::read_to_string(profile).unwrap();
        let line = text
            .lines()
            .find(|line| line.starts_with("env = "))
            .expect("env line in Codex profile");
        let (_, value) = line.split_once("QUIZ_ADMISSION = ").unwrap();
        let token = value.trim().trim_end_matches('}').trim();
        serde_json::from_str(token).unwrap()
    }
}

fn start_server(
    table: &Table,
    credential: &str,
    folder: &Path,
    served: Served,
) -> (
    McpClient<UnixStream, UnixStream>,
    thread::JoinHandle<Result<(), Unserved>>,
) {
    let server = Server {
        offer: offer(),
        protocol: Quiz {
            credential: credential.to_owned(),
        },
        socket: table.socket.clone(),
        record: Record::of(folder),
        served,
    };
    let (near, far) = UnixStream::pair().unwrap();
    near.set_read_timeout(Some(PATIENCE)).unwrap();
    let (input, output) = (far.try_clone().unwrap(), far);
    let serving = thread::spawn(move || server.serve(input, output));
    (McpClient::new(near.try_clone().unwrap(), near), serving)
}

/// Starts a server that must refuse immediately without reading input, writing output, or
/// recording anything.
fn assert_refused(table: &Table, credential: &str, folder: &Path, served: Served) {
    let (mut client, serving) = start_server(table, credential, folder, served);
    let result = serving.join().unwrap();
    assert!(matches!(result, Err(Unserved::NotAdmitted)), "{result:?}");
    assert_eq!(
        client.reads(),
        None,
        "nothing written to an unadmitted client"
    );
}

/// Starts an admitted server, calls `look`, closes input, and asserts it served cleanly.
fn assert_admitted(table: &Table, credential: &str, folder: &Path, served: Served) {
    let (mut client, serving) = start_server(table, credential, folder, served);
    assert_eq!(
        client.calls("look", &json!({})),
        ("What barks, red?".to_owned(), false)
    );
    client.writes.shutdown(Shutdown::Write).unwrap();
    serving.join().unwrap().unwrap();
}

#[test]
fn a_tool_server_serves_only_the_session_that_the_seats_last_launch_admitted() {
    let ready = ReadyLauncher::new();
    let table = Table::open(ready.dir.path());
    let credential = table.hands_over("red");
    let red = ready.seat("red");
    let blue = ready.seat("blue");
    let record = Record::of(&red.folder).path();

    // Before any launch, nothing is admitted and nothing is recorded.
    for given in [None, Some("made-up".to_owned())] {
        assert_refused(
            &table,
            &credential,
            &red.folder,
            Served::Launched {
                client: Client::ClaudeCode,
                given,
            },
        );
        assert!(!record.exists(), "nothing recorded on refusal");
    }
    assert!(table.master().log.is_empty());

    let _first = ready
        .launcher
        .start(Client::ClaudeCode, &red, Start::Fresh)
        .unwrap();
    let first = ready.claude_token(&red);
    let _other = ready
        .launcher
        .start(Client::ClaudeCode, &blue, Start::Fresh)
        .unwrap();
    let others = ready.claude_token(&blue);

    // Missing, empty, another seat's, or another client's admission are all refused
    // before anything is served or recorded.
    for (client, given) in [
        (Client::ClaudeCode, None),
        (Client::ClaudeCode, Some(String::new())),
        (Client::ClaudeCode, Some(others)),
        (Client::Codex, Some(first.clone())),
    ] {
        assert_refused(
            &table,
            &credential,
            &red.folder,
            Served::Launched { client, given },
        );
        assert!(!record.exists(), "nothing recorded on refusal");
    }
    assert!(table.master().log.is_empty());

    // The admitted session is served.
    assert_admitted(
        &table,
        &credential,
        &red.folder,
        Served::Launched {
            client: Client::ClaudeCode,
            given: Some(first.clone()),
        },
    );
    let kept_before = std::fs::read_to_string(&record).unwrap();

    // A second launch replaces the seat's admission; the earlier session is refused and
    // adds nothing to the record.
    let _second = ready
        .launcher
        .start(Client::ClaudeCode, &red, Start::Continued)
        .unwrap();
    let second = ready.claude_token(&red);
    assert_refused(
        &table,
        &credential,
        &red.folder,
        Served::Launched {
            client: Client::ClaudeCode,
            given: Some(first),
        },
    );
    assert_eq!(std::fs::read_to_string(&record).unwrap(), kept_before);

    assert_admitted(
        &table,
        &credential,
        &red.folder,
        Served::Launched {
            client: Client::ClaudeCode,
            given: Some(second),
        },
    );
}

#[test]
fn an_admitted_session_is_matched_however_its_folder_is_spelled() {
    let ready = ReadyLauncher::new();
    let table = Table::open(ready.dir.path());
    let credential = table.hands_over("red");
    let red = ready.seat("red");
    let mut slashed = red.clone();
    slashed.folder = ready.launcher.machine.data.join("sessions//./red/");

    let _session = ready
        .launcher
        .start(Client::Codex, &slashed, Start::Fresh)
        .unwrap();
    let token = ready.codex_token(&red);

    for folder in [&red.folder, &slashed.folder] {
        assert_admitted(
            &table,
            &credential,
            folder,
            Served::Launched {
                client: Client::Codex,
                given: Some(token.clone()),
            },
        );
    }
}

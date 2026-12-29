//! The Bell Tower, a made-up game with none of Campaign Unfolded's values, and a machine
//! with stand-ins for `claude` and `codex` on its owner's `PATH`. The stand-ins answer the
//! version, sign-in status and catalog calls as Campaign Unfolded's own stand-ins do, which
//! follow the clients' documentation. No real client runs.

// Each test executable compiles this module and uses a part of it.
#![allow(dead_code)]

use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use unfolded_client_launch::{Client, Example, Game, Launcher, Machine, Pin, Seat};

pub const BELL_TOWER: Game = Game {
    claude_code: Pin {
        version: "3.1.4",
        model: "claude-of-the-bell",
        effort: "low",
    },
    codex: Pin {
        version: "0.99.1",
        model: "gpt-of-the-bell",
        effort: "medium",
    },
    writer: "the Bell Tower",
    server: "bell-seat",
    admission: "BELL_ADMISSION",
    opening: "Come in: call look.",
    returning: "Come back in: call look.",
    examples,
};

fn examples(data: &Path) -> Vec<Example> {
    ["keeper", "guest"]
        .map(|name| Example {
            name,
            seat: seat(data, name, Path::new("<bell-seat>")),
        })
        .into()
}

/// The seat `name` of Monday's evening, played from its folder in `data`.
pub fn seat(data: &Path, name: &str, server: &Path) -> Seat {
    let file = data.join(format!("{name}.json"));
    Seat {
        name: format!("bell-{name}"),
        key: format!("monday.{name}"),
        folder: data.join("sessions").join(name),
        instructions: match name {
            "keeper" => "You keep the bell.\nCall \"look\" first.\n".to_owned(),
            name => format!("You are a {name} at the bell.\n"),
        },
        command: server.to_owned(),
        args: vec!["serve".to_owned(), file.to_str().unwrap().to_owned()],
        tools: vec!["look".to_owned(), "ring_bell".to_owned()],
    }
}

/// Each stand-in keeps its calls and the environment of its last version call. It answers
/// from files beside it. Started with other arguments, it is a session. It names programs
/// by their whole paths, since its `PATH` holds nothing but the stand-ins: a client that is
/// installed on this machine is never found.
const CLAUDE: &str = r#"#!/bin/sh
here=${0%/*}
printf '%s\n' "$*" >> "$here/claude-calls"
case "$1" in
  --version) export -p > "$here/claude-check-env"; exec /bin/cat "$here/claude-version" ;;
  auth) read -r status < "$here/claude-status"
    case "$status" in
      *'<home>'*) status="${status%%<home>*}$CLAUDE_CONFIG_DIR${status#*<home>}" ;;
    esac
    printf '%s\n' "$status" ;;
  *) . "$here/claude-session" ;;
esac
"#;

/// `codex login status` writes its answer to standard error.
const CODEX: &str = r#"#!/bin/sh
here=${0%/*}
printf '%s\n' "$*" >> "$here/codex-calls"
case "$1" in
  --version) export -p > "$here/codex-check-env"; exec /bin/cat "$here/codex-version" ;;
  login) exec /bin/cat "$here/codex-status" >&2 ;;
  debug) [ "$*" = "debug models --bundled" ] && exec /bin/cat "$here/codex-models" ;;
  *) . "$here/codex-session" ;;
esac
"#;

/// What `codex debug models --bundled` gives: the game's model, as Codex 0.180.0 ships the
/// one that Campaign's seats play on, and another.
const MODELS: &str = r#"{"models": [
  {"slug": "gpt-of-the-hour", "tool_mode": "code_mode_only"},
  {"slug": "gpt-of-the-bell", "display_name": "GPT of the bell", "tool_mode": "code_mode_only",
   "apply_patch_tool_type": "freeform", "supports_search_tool": true,
   "experimental_supported_tools": ["clock"]}
]}"#;

/// A sign-in status of Claude Code, by which the stand-in's home is `<home>`.
pub fn claude_status(signed_in: bool, method: &str, provider: &str, home: &str) -> String {
    format!(
        r#"{{"loggedIn": {signed_in}, "authMethod": "{method}", "apiProvider": "{provider}", "subscriptionType": "max", "configDirectory": "{home}"}}"#
    )
}

/// The moment the owner's records are made at.
pub fn monday() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_798_000_000)
}

/// A machine whose owner has both clients installed at the game's versions and signed in
/// with their subscriptions. While one lives no other is made: starting a client forks this
/// process, and the tests of one executable share its files and locks.
pub struct TestMachine {
    pub bin: PathBuf,
    pub home: PathBuf,
    pub launcher: Launcher,
    dir: tempfile::TempDir,
    _alone: MutexGuard<'static, ()>,
}

impl TestMachine {
    pub fn new() -> Self {
        static ALONE: Mutex<()> = Mutex::new(());
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        let [bin, home, data, root] = ["bin", "home", "data", "root"].map(|name| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            folder
        });
        std::fs::create_dir(root.join("tmp")).unwrap();
        let env = [
            ("PATH", bin.display().to_string()),
            ("HOME", home.display().to_string()),
        ];
        let machine = Self {
            launcher: Launcher {
                game: BELL_TOWER,
                machine: Machine {
                    env: env
                        .map(|(key, value)| (OsString::from(key), OsString::from(value)))
                        .into(),
                    root,
                    data,
                },
            },
            bin,
            home,
            dir,
            _alone: alone,
        };
        for (name, script) in [("claude", CLAUDE), ("codex", CODEX)] {
            machine.set(name, script);
            let program = machine.bin.join(name);
            std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        machine.set("claude-version", "3.1.4 (Claude Code)\n");
        machine.set(
            "claude-status",
            &claude_status(true, "claude.ai", "firstParty", "<home>"),
        );
        machine.set("codex-version", "codex-cli 0.99.1\n");
        machine.set("codex-status", "Logged in using ChatGPT\n");
        machine.set("codex-models", MODELS);
        machine
    }

    /// A machine whose owner has also confirmed that neither account allows charges past
    /// its plan, and where both clients passed the game's client check.
    pub fn ready() -> Self {
        let machine = Self::new();
        for client in Client::ALL {
            let launcher = &machine.launcher;
            launcher.confirm_no_charges(client, monday()).unwrap();
            launcher.record_check(client, monday()).unwrap();
        }
        machine
    }

    /// Put `text` in the file `name` beside the stand-ins.
    pub fn set(&self, name: &str, text: &str) {
        std::fs::write(self.bin.join(name), text).unwrap();
    }

    /// Put `text` in the file at `path`, making the folders above it.
    pub fn put(&self, path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A path in the game's private folder.
    pub fn data(&self, path: &str) -> PathBuf {
        self.launcher.machine.data.join(path)
    }

    /// A path on the stand-in for the machine's root.
    pub fn root(&self, path: &str) -> PathBuf {
        self.launcher.machine.root.join(path)
    }

    /// The seat `name`, whose tool server is a program that nothing here runs.
    pub fn seat(&self, name: &str) -> Seat {
        seat(
            &self.launcher.machine.data,
            name,
            Path::new("/opt/bell-seat"),
        )
    }

    /// `causes` as Rust shows them, with this machine's folders named by what they are.
    pub fn shown<T: std::fmt::Debug>(&self, causes: &[T]) -> Vec<String> {
        let dir = self.dir.path().to_str().unwrap();
        causes
            .iter()
            .map(|cause| format!("{cause:?}").replace(dir, "<dir>"))
            .collect()
    }
}

/// What a stand-in's session does to leave the environment it was given in the file `env`
/// of the folder it runs in.
pub const LEAVES_ITS_ENVIRONMENT: &str = "/usr/bin/env -0 > env\n";

/// The environment that the session in `folder` was given, by [`LEAVES_ITS_ENVIRONMENT`],
/// in order of its names, without the three variables that the stand-in's shell adds.
pub fn given_environment(folder: &Path) -> Vec<String> {
    let mut env: Vec<String> = std::fs::read_to_string(folder.join("env"))
        .unwrap()
        .split_terminator('\0')
        .filter(|line| {
            !["PWD=", "SHLVL=", "_="]
                .iter()
                .any(|own| line.starts_with(own))
        })
        .map(str::to_owned)
        .collect();
    env.sort();
    env
}

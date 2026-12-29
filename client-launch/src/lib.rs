//! Starts an official client, Claude Code or Codex, in one seat of a game, on Unix, with
//! the owner's subscription: apart from the owner's own setup and from the other seats'
//! sessions, with no other tool server than the seat's, and only once it is known that it
//! may. Without Bevy.
//!
//! A game describes itself once as a [`Game`]: the client versions that it admits, the
//! model and effort its seats play on, and what its tool server is called. A [`Launcher`]
//! then says whether a client may play ([`Launcher::readiness`]) and starts a seat's
//! session, a fresh one or a continued one ([`Launcher::start`]). There is no other way to
//! a [`Session`], so none starts past the checks.
//!
//! ```no_run
//! use std::path::{Path, PathBuf};
//! use unfolded_client_launch::{Client, Example, Game, Machine, Launcher, Pin, Seat, Start};
//!
//! fn seat(data: &Path, name: &str) -> Seat {
//!     Seat {
//!         name: format!("chess-{name}"),
//!         key: name.to_owned(),
//!         folder: data.join("sessions").join(name),
//!         instructions: format!("You play {name}. Your tools show you the board."),
//!         command: PathBuf::from("/opt/chess/chess-seat"),
//!         args: vec!["serve".to_owned(), name.to_owned()],
//!         tools: vec!["look".to_owned(), "play".to_owned()],
//!     }
//! }
//!
//! fn examples(data: &Path) -> Vec<Example> {
//!     let seat = seat(data, "white");
//!     vec![Example { name: "player", seat }]
//! }
//!
//! const CHESS: Game = Game {
//!     claude_code: Pin { version: "2.1.358", model: "claude-opus-5-6", effort: "high" },
//!     codex: Pin { version: "0.180.0", model: "gpt-6.2-sol", effort: "high" },
//!     writer: "the chess table",
//!     server: "chess",
//!     admission: "CHESS_ADMISSION",
//!     opening: "Take your seat: call look.",
//!     returning: "Take your seat again: call look.",
//!     examples,
//! };
//!
//! let data = Path::new("/home/owner/.local/share/chess");
//! let launcher = Launcher { game: CHESS, machine: Machine::this(data) };
//! match launcher.start(Client::ClaudeCode, &seat(data, "white"), Start::Fresh) {
//!     Ok(session) => {
//!         if let Some(line) = session.typed {
//!             println!("Type this line once the client shows its prompt: {line}");
//!         }
//!         session.run().expect("the client runs");
//!     }
//!     // The game's own words for each cause go here.
//!     Err(readiness) => println!("Not now: {:?}", readiness.refused),
//! }
//! ```
//!
//! # What is checked before play
//!
//! In [`Readiness::found`] and [`Readiness::refused`], each a cause:
//!
//! - The client is installed, at the one version that the game admits.
//! - Its home is signed in with the owner's subscription: a Claude subscription, or ChatGPT.
//!   A key, a token, another provider and a sign-in that can't be read are refused.
//! - No machine-wide settings file of the client's stands on the machine. Any is refused,
//!   whatever it says, since it could bill a session, route it elsewhere or run commands in
//!   it: in `/etc/claude-code`, `managed-settings.json`, `managed-mcp.json` and whatever is
//!   in `managed-settings.d`, and in `/etc/codex`, `managed_config.toml`, `config.toml` and
//!   `requirements.toml`. So a harmless one stops play too, until it is gone.
//! - Claude Code's own settings in the client's home hold no other key than the launcher
//!   writes there ([`SETTINGS_WRITTEN`]), and ask for no other sign-in. Settings that can't
//!   be read are refused. Any other option that the client itself saves there stops the next
//!   start, until the owner takes it out.
//! - The owner confirmed for this version that the account allows no charges past the plan
//!   ([`Launcher::confirm_no_charges`]). No client shows that to a program.
//! - This version passed the game's own client check with the [`Profile`] that the game
//!   gives its seats now ([`Launcher::record_check`]). A change to the profile, by the game
//!   or by this package at another revision, asks for that check again.
//!
//! # What a session is given
//!
//! - **A folder of its own**, which it runs in and has for its `HOME`, and **a runtime
//!   folder of its own** in `/tmp`, which goes with the seat's last session. A Claude Code
//!   seat's folder is an empty Git repository, so that the client reads none above it.
//! - **An allowlist of the owner's environment**: name, path, shell, language and terminal.
//!   No key, token, gateway, proxy, display, session bus or agent socket.
//! - **A home of the game's**, under [`Machine::data`], where the owner signs in once for each
//!   client ([`Machine::sign_in`]). Codex's seats have a home each, signed in through a link to
//!   that one sign-in. Claude Code's share one, a known limitation: see
//!   [`Machine::seat_home`].
//! - **The launch profile**: the game's model and effort, its instructions, its one tool
//!   server with that server's tools approved, and the client's own tools, plugins,
//!   connectors, memory, project files and recaps turned off as far as it lets them be. A
//!   few tools of the client's own remain: Claude Code adds `EndConversation` on the
//!   subscription, and Codex 0.180.0 has some too. What each setting does, what remains, and
//!   how it was measured, is in `docs/agents/clients.md`.
//!
//! # What stays in the game
//!
//! - **Versions, models and efforts.** `unfolded-client-check` checks a new version against
//!   a fake model before the game admits it.
//! - **Every word**: a cause here has no text of its own, not even in English, and nothing
//!   is printed. The game also says how the owner signs in, confirms, runs its client
//!   check, and closes a [`Session`].
//! - **Roles, instructions and tools**, the program that serves them, and which seats there
//!   are. `unfolded-tool-server` serves them and checks each session's admission before it
//!   serves or records anything, so that a client started past the launcher finds no tools.
//!   [`Session::run`] records how the last session was started, [`started`] reads it back,
//!   and [`start_of`] says whether the next session is fresh or continued.
//! - **Where a session runs**: in the owner's own terminal, or in one that nobody has to
//!   look at, which `unfolded-client-terminals` holds, and types [`Session::typed`] into.
//! - **Its private folder** and the names in it. Two seats with one [`Seat::key`] or one
//!   [`Seat::folder`] are not kept apart.
//!
//! # What is not checked, and what no test here holds
//!
//! - **The real clients.** The tests run stand-ins, so they show what a client is given and
//!   not what it does with it. Hold each client to `unfolded-client-check`, at the version
//!   that you admit, before [`Launcher::record_check`].
//! - **Settings kept anywhere else** than in the files named above, such as the folder where
//!   Claude Code has its machine-wide ones on macOS.
//! - **The account.** The owner's confirmation is taken at its word.
//! - **The moment after a check.** A setting that changes while a session runs is not seen
//!   until the next start.
//! - **A home that several users share, or a folder of the game's that others can write
//!   to.** Folders made here are the owner's alone; a folder that was there above them keeps
//!   its permissions.
//! - [`RunError::Lost`], and most of what the operating system can refuse
//!   ([`Refusal::File`]).
#![cfg(unix)]

mod checks;
mod key;
mod machine;
mod private;
mod profile;
mod refusal;
mod runtime;
mod session;

pub use machine::{Machine, SignIn};
pub use profile::Profile;
pub use refusal::{Doing, Found, Readiness, Refusal, SettingsFault, Supplied};
pub use session::{
    RunError, Session, StartUnknown, Started, admission_path, start_of, started, started_path,
};

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// An official client that plays a seat with the owner's subscription. A record names it as
/// its program is named: `claude` or `codex`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Client {
    #[serde(rename = "claude")]
    ClaudeCode,
    #[serde(rename = "codex")]
    Codex,
}

impl Client {
    pub const ALL: [Client; 2] = [Client::ClaudeCode, Client::Codex];

    /// The client whose program is `name`: `claude` or `codex`.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|client| client.name() == name)
    }

    /// The name of its program.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    /// The name its maker gives it.
    pub fn title(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Whether a session that starts as `start` says waits at its prompt until its first
    /// line is typed into it ([`Session::typed`]). Only a fresh Codex session is given its
    /// line at launch.
    pub fn starts_idle(self, start: Start) -> bool {
        (self, start) != (Self::Codex, Start::Fresh)
    }
}

/// The one version of a client that a game admits, and what its seats play on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    /// The one version the game admits, as the client says it.
    pub version: &'static str,
    /// The model every seat's session plays on. Name it in full: on 2026-12-22 the alias
    /// `opus` gave two Claude Code seats started by one profile different versions.
    pub model: &'static str,
    /// The reasoning effort every seat's session plays at.
    pub effort: &'static str,
}

/// What one game supplies for all of its seats. [`Supplied`] says which values must keep to
/// a form.
#[derive(Clone, Copy, Debug)]
pub struct Game {
    pub claude_code: Pin,
    pub codex: Pin,
    /// Who writes the clients' files, as a comment in each of Codex's says: "written by
    /// …".
    pub writer: &'static str,
    /// The name of a seat's one tool server, under which the client shows its tools.
    pub server: &'static str,
    /// The variable in which that server finds the session admission that
    /// `unfolded-tool-server` checks.
    pub admission: &'static str,
    /// What a fresh session is first asked.
    pub opening: &'static str,
    /// What a continued session is asked.
    pub returning: &'static str,
    /// One seat of every kind the game has, in the private folder it is given: the seats
    /// that a [`Profile`] is written for, and so what a client check holds for. Each runs in
    /// a folder of its own inside that one. Let nothing else in them depend on the machine.
    pub examples: fn(&Path) -> Vec<Example>,
}

impl Game {
    /// What the game admits of `client`.
    pub fn pin(&self, client: Client) -> Pin {
        match client {
            Client::ClaudeCode => self.claude_code,
            Client::Codex => self.codex,
        }
    }

    /// The launch profile that the game gives `client`'s seats, the same on every machine.
    /// It is written in a scratch folder in the temporary directory, then removed.
    pub fn profile(&self, client: Client) -> Result<Profile, Refusal> {
        profile::of(self, client)
    }
}

/// A seat that stands for its kind in a [`Profile`], which calls it `name`.
#[derive(Clone, Debug)]
pub struct Example {
    pub name: &'static str,
    pub seat: Seat,
}

/// One seat, as a game describes it to have a session play it: where the session runs, what
/// it is told and how its tool server is started. [`Supplied`] says which values must keep
/// to a form.
#[derive(Clone, Debug)]
pub struct Seat {
    /// A name for the session's Codex profile. Keep it apart from that of every other
    /// session in the seat's home.
    pub name: String,
    /// The seat's own key, which names its Codex home: see [`Machine::seat_home`]. Two seats
    /// with one key could read each other's conversations.
    pub key: String,
    /// The folder the session runs in, its own alone. A session is continued from the
    /// folder it was started in.
    pub folder: PathBuf,
    /// What the session is told besides the client's own words, whole.
    pub instructions: String,
    /// The seat's tool server, a program that speaks MCP on its standard input and output,
    /// and its arguments.
    pub command: PathBuf,
    pub args: Vec<String>,
    /// The names of the tools that the server has.
    pub tools: Vec<String>,
}

/// How a seat's session starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// A new conversation, asked the game's [`opening`](Game::opening).
    Fresh,
    /// The last conversation in the seat's folder, asked the game's
    /// [`returning`](Game::returning).
    Continued,
}

/// The keys that the launcher writes into the clients' own Claude Code settings, and the
/// only ones that may stand there: any other is refused ([`Refusal::HomeSettings`]). The
/// owner may choose the last, a colour theme.
pub const SETTINGS_WRITTEN: [&str; 6] = [
    "cleanupPeriodDays",
    "crossSessionInbound",
    "forceLoginMethod",
    "syncClaudeAiPlugins",
    "syncClaudeAiSkills",
    "theme",
];

/// Starts the clients of one game's seats on one machine.
#[derive(Clone, Debug)]
pub struct Launcher {
    pub game: Game,
    pub machine: Machine,
}

/// What [`Launcher::record_check`] recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    pub version: String,
    /// The fingerprint of the launch profile that the check holds for.
    pub fingerprint: String,
}

/// Why a record of the owner's was not made.
#[derive(Debug)]
pub enum NotRecorded {
    /// The client's version is not known, and a record holds for one version. The
    /// readiness has why.
    NoVersion(Readiness),
    /// Another version is installed than the one the game admits, which alone may play.
    OtherVersion { installed: String },
    /// Something stood in the way of the record itself.
    Refused(Refusal),
}

impl Launcher {
    /// Check whether `client` may play the game's seats now. This starts the client for its
    /// version and its sign-in status, which starts no model turn, and makes the client's
    /// home where there is none.
    pub fn readiness(&self, client: Client) -> Readiness {
        checks::readiness(self, client)
    }

    /// Record the owner's confirmation that `client`'s account allows no charges past the
    /// plan, for the version installed now, which is returned. Neither client shows that
    /// setting to a program. The record stands until the version changes, even when the owner
    /// has changed the account since: ask them to confirm again whenever they do.
    /// This asks the client only for its version and builds no launch profile.
    pub fn confirm_no_charges(
        &self,
        client: Client,
        at: SystemTime,
    ) -> Result<String, NotRecorded> {
        checks::confirm(self, client, at)
    }

    /// Record that `client` passed the game's client check at the version installed now,
    /// with the launch profile that the game gives its seats now. Call it only once that
    /// check has passed. This asks the client only for its version and fingerprints the
    /// current profile once, even when renewing a previous record.
    pub fn record_check(&self, client: Client, at: SystemTime) -> Result<Checked, NotRecorded> {
        checks::record(self, client, at)
    }

    /// Check `client` as [`readiness`](Self::readiness) does and, when it may play, write
    /// `seat`'s profile and give the session that plays it. This is the only way to a
    /// [`Session`], a fresh one or a continued one. Nothing is written for the seat of a
    /// client that is not ready. The refusal is the readiness, with what stood in the way
    /// last among its causes.
    ///
    /// A game's Claude Code seats share a file that their running clients rewrite. The start
    /// of one waits until no other start and no client is changing it, for a client up to 15
    /// seconds, and is then refused with [`Refusal::File`].
    pub fn start(&self, client: Client, seat: &Seat, start: Start) -> Result<Session, Readiness> {
        session::start(self, client, seat, start)
    }
}

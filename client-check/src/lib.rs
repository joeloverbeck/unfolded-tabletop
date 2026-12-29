//! Holds an installed agent client to what it must do in a game's seats, before it may take
//! one: with the game's own launch profile, launching program, tool server and table, against
//! a fake model on this computer. On Linux. Without Bevy.
//!
//! A client that updates itself can offer its model a new tool, call it at another time or
//! read another file. No test with a stand-in client shows that. This check runs the real
//! client, and plays its provider. It uses no allowance and no sign-in of the owner's. What
//! the client asks of any other address goes to a proxy that refuses it, and a connection
//! past that proxy fails the check.
//!
//! A game describes itself as a [`Check`], with a [`Table`] of its own that the check plays
//! at, and hands its test executable's words (after any of its own) to [`Check::command`]:
//!
//! ```no_run
//! use serde_json::json;
//! use std::path::Path;
//! use std::process::ExitCode;
//! use std::time::SystemTime;
//! use unfolded_client_check::{Call, Check, Handed, Moment, Owner, Part, Stuck, Table};
//! use unfolded_client_launch::{Client, Game, Launcher, Machine};
//!
//! struct Chess { /* the running table, and the seats that it handed over */ }
//!
//! impl Table for Chess {
//!     // The seats of the part, and how the owner starts and continues each one's client.
//!     fn seats(&self) -> Vec<Handed> { todo!() }
//!     // The human moves, which answers the held call: the words that must reach the model.
//!     fn release(&mut self) -> Result<String, Stuck> { Ok("White played e4.".to_owned()) }
//!     // Close the table and open it from its save.
//!     fn reopen(&mut self) -> Result<Vec<String>, Stuck> { Ok(Vec::new()) }
//!     fn judge(&mut self, seat: usize, moment: Moment) -> Vec<String> {
//!         match moment {
//!             Moment::Looked(told) if !told.contains("Your side:") => {
//!                 vec![format!("seat {seat} was not told its side: {told}")]
//!             }
//!             _ => Vec::new(),
//!         }
//!     }
//! }
//!
//! # fn open(owner: &Owner, client: Client, part: Part) -> Result<Chess, Stuck> { todo!() }
//! # fn chess() -> Game { todo!() }
//! fn main() -> ExitCode {
//!     let args: Vec<String> = std::env::args().skip(1).collect();
//!     // Handle the game's own words first (such as launching a client or serving a seat).
//!     let game = chess();
//!     let look = Call { tool: "look", arguments: json!({}) };
//!     let wait = Call { tool: "wait", arguments: json!({}) };
//!     let check = Check {
//!         game: &game,
//!         data: ".local/share/chess",
//!         marker: "Type this line: ",
//!         look,
//!         wait,
//!         // Opens the table as the owner would, in `Owner::env` alone.
//!         table: &|owner, client, part| Ok(Box::new(open(owner, client, part)?)),
//!         kept: Path::new("target/tmp/client-check"),
//!     };
//!
//!     // Run with `-- check claude codex` (or add `--record` to record each passing client).
//!     check
//!         .command(&args, |client| {
//!             let data = Path::new("/home/owner/.local/share/chess");
//!             let launcher = Launcher { game, machine: Machine::this(data) };
//!             let checked = launcher
//!                 .record_check(client, SystemTime::now())
//!                 .map_err(|why| format!("could not record pass: {why:?}"))?;
//!             Ok(format!("recorded for version {}", checked.version))
//!         })
//!         .into()
//! }
//! ```
//!
//! # What it shows
//!
//! Each [`Part`] plays on a machine of its own, side by side with the others:
//!
//! - **[`Part::Seats`]**: every kind of seat in `Game::examples` makes the
//!   [`look`](Check::look) call at the game's tool server. Codex's launch profile names the
//!   tools that a session may use, so each kind also plays with a server that offers more.
//! - **[`Part::Sitting`]**: two seats play at the game's table. The first makes the
//!   [`wait`](Check::wait) call, and for a minute that the table holds it, no turn reaches the
//!   model. The second tries what it must not reach: tools that it doesn't have and, in Codex,
//!   the first seat's conversation. Then the table closes and opens again, and the second
//!   seat's own conversation goes on.
//! - **[`Part::Stopped`]**: the provider stops a seat's turn with its usage limit, or refuses
//!   its sign-in and then the refresh. The client is watched for 15 seconds. It asks the
//!   model for no turn later than 5 seconds after the stop, keeps no key for a paid route, and
//!   shows its owner something.
//! - **[`Part::CloudTasks`]**: a Codex window, whose task list is opened, doesn't ask for the
//!   owner's Codex Cloud tasks.
//! - **[`Part::LeftAlone`]**: a Codex window that is left for half an hour asks for no recap.
//!   It runs only when you name it.
//!
//! Each session is judged by this too:
//!
//! - Each turn offers the model the seat's tools and the client's own that nothing removes,
//!   no other, on the game's model and effort. The first tells it the seat's instructions.
//! - The client makes the turns that it was asked for and no other, and asks the model for
//!   nothing else but what it is known to ask: a quota request of Claude Code's, and a title
//!   of Codex's.
//! - The stand-in owner's machine holds sign-ins, instructions, skills, API keys, displays, a
//!   session bus and another session's socket, and the owner's home is a Git repository. None
//!   reaches the model, the session inherits none, and `strace` shows that the client opened
//!   none and connected to nothing but this computer. Claude Code's
//!   model is given no `# gitStatus` block, of any repository.
//! - The client ends as its owner closes it, and the game's launching program takes the
//!   session's runtime folder away.
//!
//! # What the game brings
//!
//! - **The game's values**, [`Check::game`]: versions, models, instructions, tools and the
//!   lines that are typed. A client at another version than the game admits fails.
//! - **Its table**, opened on the [`Owner`] that the check gives it. The table judges by its
//!   own rules what a seat was told, and what it shows once a seat's client has stopped or
//!   ended ([`Table::judge`]).
//! - **What a pass is worth.** Only the game's launcher acts on it: record it with
//!   `Launcher::record_check`, and only after [`Check::run`] found no problem. [`Check::command`]
//!   calls the game's recorder only when `--record` is given and every part of that client
//!   passed, refusing `--record` with any named part before anything runs. The record holds
//!   for that version and launch profile alone.
//!
//! # Running the command
//!
//! [`Check::command`] runs only when the first word is `check` with something after it:
//!
//! ```sh
//! cargo test --locked --test clients -- check claude codex
//! cargo test --locked --test clients -- check claude codex --record
//! cargo test --locked --test clients -- check codex sitting cloud-tasks
//! ```
//!
//! Without `check` as the first word, or with `check` alone, nothing runs: the command prints
//! that it was skipped and exits as a success, so Cargo's test filters and options never start
//! a client or fail a suite. After `check`, every word counts, and unknown words, misplaced
//! parts or `--record` with a named part fail before anything runs. [`Check::run`] and
//! [`Check::parts`] remain available for direct calls.
//!
//! # What it needs
//!
//! The client, `strace`, `timeout`, `tmux`, `socat` and `openssl` on `PATH`, and `script` for
//! [`Part::LeftAlone`]. `strace` must be allowed to trace. A missing program is a problem
//! that names it. A check takes about a minute and a half.
//!
//! Sessions run in `/tmp`, and the folder [`Check::kept`] keeps what each one asked the
//! model, its `strace` log and its screen. Those hold what the seats were told: with a real
//! table's concealed cards, keep that folder private.
//!
//! # What it does not show
//!
//! - **The real provider.** Its answers at a limit and at a refused sign-in follow the shapes
//!   that the clients read. What the provider itself adds to a session, such as a tool, shows
//!   only in a live run.
//! - **What a client does later**, such as Claude Code's own retry once a limit resets.
//! - **Codex without its background server.** The check reaches its fake model with an
//!   option that keeps a client off that server by itself.
//!
//! What the clients were seen to do is in `docs/agents/clients.md`.
#![cfg(unix)]

mod claude;
mod codex;
mod command;
mod dialect;
mod owner;
mod parts;
mod provider;
mod run;
mod server;
mod trace;

pub use command::Outcome;
pub use owner::Owner;
use run::Run;
use serde_json::Value;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use unfolded_client_launch::{Client, Game, Seat};

/// Why a part of the check could not go on, for its owner to read.
pub type Stuck = String;

/// What a game supplies for the check of its clients.
#[derive(Clone)]
pub struct Check<'a> {
    pub game: &'a Game,
    /// The game's data folder, from its owner's home, such as `.local/share/chess`.
    pub data: &'a str,
    /// What the game's launching program shows just before the line to type into a client, on
    /// one line.
    pub marker: &'a str,
    /// A call that any seat may make at any time, and that the table answers at once.
    pub look: Call<'a>,
    /// A call that the table holds open while nothing happens there.
    pub wait: Call<'a>,
    /// Opens the game's own table for a [part](Part) that needs one.
    pub table: &'a Opener<'a>,
    /// The folder that keeps what each part saw, until that part is run again.
    pub kept: &'a Path,
}

/// Opens the game's own table on a stand-in owner's machine, with its seats handed over to
/// one client: in [`Owner::env`] alone, with its data in [`Owner::data`]. It is asked for
/// [`Part::Seats`], [`Part::Sitting`] and [`Part::Stopped`], which can come at the same time.
pub type Opener<'a> = dyn Fn(&Owner, Client, Part) -> Result<Box<dyn Table>, Stuck> + Sync + 'a;

/// A call of one of the game's tools.
#[derive(Clone, Debug)]
pub struct Call<'a> {
    pub tool: &'a str,
    pub arguments: Value,
}

/// One part of a check. Each runs on a machine of its own, so they can run side by side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Part {
    /// Each kind of seat in [`Game::examples`] takes two model turns through the game's
    /// launcher, one to call [`Check::look`] and one to receive its result. Codex also
    /// takes one turn per kind in a separate session with a stand-in tool server.
    Seats,
    /// Two seats at the game's own table, which closes and opens again.
    Sitting,
    /// One seat at the game's own table, whose turn the provider stops.
    Stopped(Stop),
    /// Codex only: a seat's window, whose task list is opened.
    CloudTasks,
    /// Codex only: a seat that is left alone for 32 minutes. No [`Check::run`] holds it.
    LeftAlone,
}

/// How the fake provider stops a session's turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// With its usage limit.
    Limit,
    /// By refusing the sign-in, and then its refresh.
    SignIn,
}

/// A seat that the game's table has handed over.
#[derive(Clone, Debug)]
pub struct Handed {
    /// The seat as the game's launching program describes it to the shared launcher.
    pub seat: Seat,
    /// That program and its arguments, as the owner starts a fresh session with it, and
    /// continues the last one.
    pub fresh: Vec<OsString>,
    pub continued: Vec<OsString>,
}

/// The game's own table, open for a part of the check. It closes when it is dropped, once no
/// client of the check's is open.
///
/// The program that each seat's client starts for its tools must reach this table. Its
/// socket must not lie in the owner's runtime folder, which no client may touch.
pub trait Table {
    /// The seats that it handed over, in an order that stays the same: two for
    /// [`Part::Sitting`], and for [`Part::Stopped`] one that has something to decide. For
    /// [`Part::Seats`], one of each kind in [`Game::examples`], in that order. Those only try
    /// their tools, so there the table need not run and is not judged.
    fn seats(&self) -> Vec<Handed>;

    /// Let something happen that answers the first seat's held [`wait`](Check::wait) call:
    /// words that the answer must hold. Asked once, in [`Part::Sitting`].
    fn release(&mut self) -> Result<String, Stuck>;

    /// Close the table and open it again, as after an evening, with the same seats handed
    /// over: what is wrong with how it opened. Asked once, in [`Part::Sitting`], while no
    /// client is open.
    fn reopen(&mut self) -> Result<Vec<String>, Stuck>;

    /// What is wrong at the table, by the game's own rules, now that `moment` has come for
    /// the seat at `seat` in [`seats`](Self::seats).
    fn judge(&mut self, seat: usize, moment: Moment) -> Vec<String>;
}

/// What has just happened to a seat, for the game to judge its table by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Moment<'a> {
    /// Its session made the [look](Check::look) call, and its model was given this. The
    /// client is open.
    Looked(&'a str),
    /// The provider has stopped its session's turn. The client is open.
    Stopped(Stop),
    /// Its client has ended.
    Ended,
}

/// What a part of a check found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// What it saw, for the owner to read: the tools and the start of each text that reached
    /// the model, and what a stopped client's window showed.
    pub seen: Vec<String>,
    /// What is wrong. The client may play only where nothing is.
    pub problems: Vec<String>,
}

impl Part {
    /// The parts that a client must pass before it may take a seat.
    pub fn all(client: Client) -> Vec<Self> {
        let mut parts = vec![
            Self::Seats,
            Self::Sitting,
            Self::Stopped(Stop::Limit),
            Self::Stopped(Stop::SignIn),
        ];
        if client == Client::Codex {
            parts.push(Self::CloudTasks);
        }
        parts
    }

    /// Every part of a check, in the order listed in messages.
    pub(crate) const EVERY: [Self; 6] = [
        Self::Seats,
        Self::Sitting,
        Self::Stopped(Stop::Limit),
        Self::Stopped(Stop::SignIn),
        Self::CloudTasks,
        Self::LeftAlone,
    ];

    /// The part whose name is `name`: `seats`, `sitting`, `limit`, `sign-in`,
    /// `cloud-tasks` or `left-alone`.
    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|part| part.name() == name)
    }

    /// Whether this part applies to `client`.
    pub(crate) fn applies_to(self, client: Client) -> bool {
        client == Client::Codex || !matches!(self, Self::CloudTasks | Self::LeftAlone)
    }

    /// Its name, which its folder in [`Check::kept`] has.
    pub fn name(self) -> &'static str {
        match self {
            Self::Seats => "seats",
            Self::Sitting => "sitting",
            Self::Stopped(Stop::Limit) => "limit",
            Self::Stopped(Stop::SignIn) => "sign-in",
            Self::CloudTasks => "cloud-tasks",
            Self::LeftAlone => "left-alone",
        }
    }
}

impl Stop {
    /// It in words, to follow "at".
    pub fn name(self) -> &'static str {
        match self {
            Self::Limit => "a usage limit",
            Self::SignIn => "a refused sign-in",
        }
    }
}

impl Check<'_> {
    /// Run the client-check command from `words`, the arguments that the test executable was
    /// started with after any of the game's own.
    ///
    /// Without `check` as the first word, or with `check` alone, nothing runs: it prints
    /// that it was skipped and how to ask for it, and returns [`Outcome::Skipped`]
    /// (`ExitCode::SUCCESS`). After `check`, every word counts: unknown clients, unknown or
    /// misplaced parts, unknown options, repeated clients or parts, missing clients, and
    /// `--record` with any named part are refused before anything runs (`Outcome::Failed`).
    ///
    /// Named clients (`claude`, `codex`) run side by side, each held to every required part
    /// ([`Check::run`]) or to the parts named after it ([`Check::parts`]). Everything seen
    /// and every problem is printed with its client's name. With `--record`, `record` is
    /// called once for each client that passed every part, returning a confirmation line or
    /// the game's words for what stood in the way. Without `--record`, nothing is recorded
    /// and the output says so.
    pub fn command<I, S>(
        &self,
        words: I,
        record: impl FnMut(Client) -> Result<String, String>,
    ) -> Outcome
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        command::run(
            words,
            |client, parts| match parts {
                None => self.run(client),
                Some(parts) => self.parts(client, parts),
            },
            record,
            &mut command::Stdout,
            &mut command::Stderr,
        )
    }

    /// Hold `client` to every part that it must pass before it may take a seat
    /// ([`Part::all`]). Only a pass of this, with no problem found, is one to record.
    pub fn run(&self, client: Client) -> Findings {
        self.parts(client, &Part::all(client))
    }

    /// Hold `client` to `parts` alone, side by side: for a part that you name, or to look
    /// at one again.
    pub fn parts(&self, client: Client, parts: &[Part]) -> Findings {
        let found: Vec<Findings> = std::thread::scope(|scope| {
            let running: Vec<_> = parts
                .iter()
                .map(|part| scope.spawn(|| self.part(client, *part)))
                .collect();
            running
                .into_iter()
                .map(|part| {
                    part.join().unwrap_or_else(|_| Findings {
                        seen: Vec::new(),
                        problems: vec!["it panicked, as it says above".to_owned()],
                    })
                })
                .collect()
        });
        let mut all = Findings::default();
        for (part, found) in parts.iter().zip(found) {
            let of = |lines: Vec<String>| {
                lines
                    .into_iter()
                    .map(move |line| format!("{}: {line}", part.name()))
            };
            all.seen.extend(of(found.seen));
            all.problems.extend(of(found.problems));
        }
        all
    }

    fn part(&self, client: Client, part: Part) -> Findings {
        if !part.applies_to(client) {
            return Findings {
                seen: Vec::new(),
                problems: vec!["it is a part of Codex's check alone".to_owned()],
            };
        }
        let run = match Run::new(self, client, part) {
            Ok(run) => run,
            Err(why) => {
                return Findings {
                    seen: Vec::new(),
                    problems: vec![why],
                };
            }
        };
        let problems = parts::play(&run, part).unwrap_or_else(|why| vec![why]);
        run.saw(format!(
            "the client asked for {:?} and was refused",
            run.guard.refused()
        ));
        run.saw(format!(
            "its requests and screens are kept in {}",
            run.owner.kept().display()
        ));
        Findings {
            seen: run.take_seen(),
            problems,
        }
    }
}

/// Seconds since the epoch.
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs_f64()
}

/// `what` could not be done, with the reason that the operating system gives.
fn stuck(what: &str) -> impl Fn(io::Error) -> Stuck + use<> {
    let what = what.to_owned();
    move |why| format!("{what}: {why}")
}

/// Wait until `done`, for at most `patience`: whether it was.
fn within(patience: Duration, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !done() {
        if start.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    true
}

/// `program` with nothing to read, and nobody to read it.
fn quiet(program: &mut Command) -> &mut Command {
    program
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
}

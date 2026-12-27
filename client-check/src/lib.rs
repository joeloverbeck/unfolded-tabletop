//! x
#![cfg(unix)]

mod claude;
mod codex;
mod dialect;
mod owner;
mod parts;
mod provider;
mod run;
mod server;
mod trace;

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
/// one client.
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
    /// Every kind of seat that the game has ([`Game::examples`]), for one turn, with no
    /// table.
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

/// The game's own table, open for a part of the check.
pub trait Table {
    fn seats(&self) -> Vec<Handed>;
    fn release(&mut self) -> Result<String, Stuck>;
    fn reopen(&mut self) -> Result<Vec<String>, Stuck>;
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
    /// What it saw, for the game's account of its clients.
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
    pub fn name(self) -> &'static str {
        match self {
            Self::Limit => "a usage limit",
            Self::SignIn => "a refused sign-in",
        }
    }
}

impl Check<'_> {
    pub fn run(&self, client: Client) -> Findings {
        self.parts(client, &Part::all(client))
    }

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

//! One seat's session, from the checks to the end of its client.

use crate::private::Staged;
use crate::profile::Usable;
use crate::refusal::{Readiness, Refusal};
use crate::runtime::Runtime;
use crate::{Client, Launcher, Seat, Start, checks, key, private, profile};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::DirBuilder;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// What the launcher records when it admits a session for a seat: the client and version
/// it checked, and the session admission it gives that session's tool server.
/// `unfolded-tool-server` reads `client` and `token` from [`admission_path`].
#[derive(Serialize)]
struct Admitted {
    client: Client,
    version: String,
    token: String,
}

/// How a seat's last session was started, recorded beside its folder when [`Session::run`]
/// starts the client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    /// When, in seconds since the Unix epoch.
    pub at: u64,
    pub program: String,
    pub args: Vec<String>,
    /// The names of the variables it was given, and not their values.
    pub env: Vec<String>,
    /// The folder it was started in.
    pub folder: String,
}

/// Why the record of how a session was started doesn't tell it.
#[derive(Debug)]
#[non_exhaustive]
pub enum StartUnknown {
    /// The file at `path` could not be read.
    Unreadable { path: PathBuf, error: io::Error },
    /// The file at `path` holds something else.
    Malformed {
        path: PathBuf,
        error: serde_json::Error,
    },
}

/// Where the launcher records the session admission of the last session it started in
/// `folder`: beside that folder, where the session is not told of it.
pub fn admission_path(folder: &Path) -> PathBuf {
    beside(folder, ".admitted")
}

/// Where [`Session::run`] records how the last session in `folder` was started: beside that
/// folder, readable only by the owner.
pub fn started_path(folder: &Path) -> PathBuf {
    beside(folder, ".started.json")
}

fn beside(folder: &Path, ending: &str) -> PathBuf {
    let mut path = plain(folder).into_os_string();
    path.push(ending);
    path.into()
}

/// `folder` without a slash at its end, a doubled one or a `.` between two, so that one
/// folder has one record, and one runtime folder, however the game spells it.
fn plain(folder: &Path) -> PathBuf {
    folder.components().collect()
}

/// How the last session in `folder` was started, `None` when none has been started there.
pub fn started(folder: &Path) -> Result<Option<Started>, StartUnknown> {
    let path = started_path(folder);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .map_err(|error| StartUnknown::Malformed { path, error }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(StartUnknown::Unreadable { path, error }),
    }
}

/// How a seat's next session starts whose sessions run in `folder`: its last session is
/// continued where [`Session::run`] recorded one there, and a fresh one is started
/// otherwise.
pub fn start_of(folder: &Path) -> Start {
    if started_path(folder).exists() {
        Start::Continued
    } else {
        Start::Fresh
    }
}

/// A session of one seat, checked and ready to run in a terminal. It holds the seat's
/// runtime folder: let it go by [`run`](Self::run)ning it to its end, or by dropping it.
///
/// A Claude Code session has no slash commands, so `/exit` and `/quit` don't close it.
/// Pressing Ctrl-C twice does. Tell the owner, in the game's words.
#[derive(Debug)]
pub struct Session {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// Its whole environment.
    pub env: Vec<(OsString, OsString)>,
    /// The folder it runs in, which is its `HOME` too.
    pub folder: PathBuf,
    /// The line to type into the session once it shows its prompt, when the client is not
    /// given it at launch. Before that a Claude Code session has no tools yet.
    pub typed: Option<&'static str>,
    runtime: Runtime,
}

impl Session {
    /// The client, as this session starts it. The runtime folder it is given stays only as
    /// long as this session does.
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .env_clear()
            .envs(self.env.iter().map(|(key, value)| (key, value)))
            .current_dir(&self.folder);
        command
    }

    /// The session's runtime folder, in the machine's `/tmp`.
    pub fn runtime(&self) -> &Path {
        self.runtime.folder()
    }

    /// Run the client in this process's terminal until it ends, record how it was started at
    /// [`started_path`] once it starts, and then remove its runtime folder unless another
    /// session of the seat still runs in it.
    ///
    /// If the start record can't be staged, no client starts; if replacing it fails once the
    /// client has started, the client is ended. If the client can't be started, nothing is
    /// recorded and any earlier start record stays untouched.
    ///
    /// Call this last, in a process that only launches: from here on the process ignores
    /// `SIGINT`, `SIGQUIT` and `SIGHUP`, which are the client's to answer. A process killed
    /// outright leaves the runtime folder, which the seat's next session takes up.
    pub fn run(self) -> Result<ExitStatus, RunError> {
        let path = started_path(&self.folder);
        let staged = self
            .stage_started(&path)
            .map_err(|error| RunError::Record {
                path: path.clone(),
                error,
            })?;
        // The client is this process's child, so that its runtime folder can be removed
        // once it ends.
        let mut client = self.command().spawn().map_err(RunError::Start)?;
        if let Err(error) = staged.commit() {
            let _ = client.kill();
            let _ = client.wait();
            return Err(RunError::Record { path, error });
        }
        // Only now, since the client starts with the signals as this process has them.
        // SAFETY: setting a signal's disposition to ignore is always sound.
        unsafe {
            for signal in [libc::SIGINT, libc::SIGQUIT, libc::SIGHUP] {
                libc::signal(signal, libc::SIG_IGN);
            }
        }
        client.wait().map_err(RunError::Lost)
    }

    fn stage_started(&self, path: &Path) -> io::Result<Staged> {
        let mut env: Vec<String> = self
            .env
            .iter()
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        env.sort();
        env.dedup();
        let started = Started {
            at: seconds(SystemTime::now()),
            program: self.program.to_string_lossy().into_owned(),
            args: self
                .args
                .iter()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect(),
            env,
            folder: self.folder.to_string_lossy().into_owned(),
        };
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
        }
        let text = format!("{}\n", serde_json::json!(started));
        Staged::write(path, &text)
    }
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Why a session's client did not run to its end.
#[derive(Debug)]
pub enum RunError {
    /// How the session starts could not be recorded at `path`. No client is left running (none
    /// starts when staging fails; if replacing the record fails after spawn, the client is
    /// ended).
    Record { path: PathBuf, error: io::Error },
    /// It could not be started. What was recorded of the seat's last session stays.
    Start(io::Error),
    /// It was started, and how it ended can't be told.
    Lost(io::Error),
}

/// Check `client`, write `seat`'s profile and give the session that plays it.
pub(crate) fn start(
    launcher: &Launcher,
    client: Client,
    seat: &Seat,
    start: Start,
) -> Result<Session, Readiness> {
    let mut ready = checks::readiness(launcher, client);
    if !ready.ready() {
        return Err(ready);
    }
    prepare(launcher, &ready, seat, start).map_err(|refusal| {
        ready.refused.push(refusal);
        ready
    })
}

fn prepare(
    launcher: &Launcher,
    ready: &Readiness,
    seat: &Seat,
    start: Start,
) -> Result<Session, Refusal> {
    let (game, machine, client) = (&launcher.game, &launcher.machine, ready.client);
    let program = machine.program(client).ok_or(Refusal::NotInstalled)?;
    let seat = &Seat {
        folder: plain(&seat.folder),
        ..seat.clone()
    };
    let usable = Usable::of(game, seat)?;
    private::folder(&seat.folder)?;
    let admitted = Admitted {
        client,
        version: ready.version.clone().unwrap_or_default(),
        token: key::fresh::<32>()?,
    };
    let mut args = profile::write(client, usable, machine, &admitted.token, || {
        let own = machine.process_home(client);
        let env = machine.session_env(client, &machine.home(client), &own, &own);
        bundled_models(&program, &env, &seat.folder)
    })?;
    let runtime = Runtime::take(client, &machine.root, &machine.data, &seat.folder)?;
    let typed = profile::started(game, client, start, &mut args);
    private::write(
        &admission_path(&seat.folder),
        &serde_json::to_string(&admitted).expect("JSON"),
    )?;
    let home = machine.seat_home(client, &seat.key);
    Ok(Session {
        program,
        args,
        env: machine.session_env(client, &home, &seat.folder, runtime.folder()),
        folder: seat.folder.clone(),
        typed,
        runtime,
    })
}

/// The model catalog the Codex program `program` ships with, read as a session started
/// with `env` would read it, from `folder`. No model turn starts.
fn bundled_models(
    program: &Path,
    env: &[(OsString, OsString)],
    folder: &Path,
) -> Result<String, Refusal> {
    let out = Command::new(program)
        .args(["debug", "models", "--bundled"])
        .env_clear()
        .envs(env.iter().map(|(key, value)| (key, value)))
        .current_dir(folder)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| Refusal::CatalogUnread { error })?;
    if !out.status.success() {
        return Err(Refusal::CatalogRefused);
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

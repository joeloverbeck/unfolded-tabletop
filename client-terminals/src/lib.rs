//! Holds the agent clients of one table's seats in terminals that nobody has to look at, on
//! Unix with `tmux` and `timeout`: opens them, hears whether they arrive, and closes them.
//! Without Bevy.
//!
//! A game starts a seat's client with a program of its own, which runs
//! `unfolded_client_launch::Session::run` in the terminal it is given. [`Terminals`] gives
//! that program a window, types the client's first line into it once the client is ready for
//! it, and tells the game what became of the client, as causes ([`Heard`]).
//!
//! ```no_run
//! use std::ffi::OsString;
//! use std::path::Path;
//! use std::time::Duration;
//! use unfolded_client_launch::{Client, start_of};
//! use unfolded_client_terminals::{Heard, Terminals, Window};
//!
//! let data = Path::new("/home/owner/.local/share/chess");
//! let terminals = Terminals::of(&data.join("tonight.db"));
//! let folder = data.join("sessions/white-1");
//! let arriving = terminals.open(&Window {
//!     seat: "white",
//!     client: Client::Codex,
//!     // The seat's earlier session goes on, where it has one.
//!     start: start_of(&folder),
//!     folder: &folder,
//!     // Prints "Type this line: " and the session's line, where it has one to type.
//!     launcher: &["/opt/chess/chess-launch".into(), "white".into()] as &[OsString],
//!     marker: "Type this line: ",
//! });
//! let arriving = arriving.expect("tmux opens a window");
//!
//! // Run this on a game thread. The game supplies inspect and stopped.
//! # fn inspect(_seat: &str) {}
//! # fn stopped() -> bool { false }
//! let outcome = terminals.arrive_and_wait_for_call(
//!     &arriving,
//!     Duration::from_secs(60),  // from the start of this wait
//!     Duration::from_secs(240), // from opening the window
//!     &stopped,
//!     &mut |news| match news {
//!         Heard::Connected => inspect(&arriving.seat),
//!         other => println!("{} ({:?}): {other:?}", arriving.seat, arriving.start),
//!     },
//! );
//! match outcome {
//!     Some(Heard::Called) => println!("The tool server received a call."),
//!     Some(why) => println!("Startup stopped: {why:?}"),
//!     None => println!("The game cancelled the wait."),
//! }
//!
//! // When the table closes.
//! terminals.close(&terminals.seats());
//! terminals.end();
//! ```
//!
//! # Whose terminals these are
//!
//! A table's windows are on a `tmux` server of its own, named by the table's path
//! ([`Terminals::of`]) and started without the owner's configuration. So they are never the
//! owner's or another table's, and a game that starts again finds what it left running. It
//! closes what it opened, and touches no program that it did not start. The owner can watch
//! with `tmux -L <server> attach`, and leave with Ctrl-b d.
//!
//! # Arriving
//!
//! - **The line is typed once**, after the session's tool server has listed its tools and
//!   the client shows its prompt. Claude Code sends a line that it is given earlier without
//!   any tools. The launching program shows the line after [`Window::marker`] before it runs
//!   the client, since it alone knows that the client may play. A fresh Codex session is
//!   given its line at launch and has none to type.
//! - **What the session asks for** is read in its `unfolded_tool_server::Record` from opening
//!   or waking the client. A request can still be refused. If the record exists but its
//!   end cannot be found at that moment, neither wait credits the client with a request.
//! - **Going on or starting afresh** is the game's choice, and
//!   `unfolded_client_launch::start_of` says whether there is a session to go on with.
//!   [`Arriving::start`] says which it was, and [`Heard::Ended`] that it failed. What a
//!   client does when the session it is to continue is gone was read and not run: Claude
//!   Code 2.1.358 holds the words "No conversation found to continue", and Codex 0.180.0
//!   starts a fresh conversation.
//!
//! # What the window shows
//!
//! It can hold concealed cards, so no method here returns it, and no cause quotes it. The
//! owner may look for themselves. The line in [`Heard::Up`] is the launching program's own.
//!
//! # What no test here holds
//!
//! - **The real clients**: the prompts that each shows and that Ctrl-C twice closes it.
//!   `unfolded-client-check` opens its windows through this package, so a game's client
//!   check meets both. No check holds what they show during a turn, which
//!   [`Terminals::is_idle`] rests on: one that showed its prompt, not that a turn runs, and
//!   nothing new for two seconds would be taken for idle.
//! - **A program that the client leaves behind** when it ends, or that a window's end does
//!   not reach.
#![cfg(unix)]

use sha2::{Digest, Sha256};
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use unfolded_client_launch::{Client, Start};
use unfolded_tool_server::{Record, Requests, ToolRequest};

/// The tmux session that holds a table's windows.
const SESSION: &str = "seats";

/// How often a client that is starting or closing, or that may be idle, is looked at.
const LOOK: Duration = Duration::from_millis(200);

/// What each installed client shows while a turn runs, and not at its prompt.
const IN_TURN: &str = "esc to interrupt";

/// How long a client's screen stays the same before the client is taken for idle. Codex's
/// can rest for a little longer than a second while its model holds a turn, by
/// `docs/agents/clients.md`.
const STILL: Duration = Duration::from_secs(2);

/// How long a window waits for its game to let it go on, which takes a few calls of `tmux`,
/// before it closes with nothing run in it.
const TO_GO_ON: Duration = Duration::from_secs(10);

/// The window option that holds the folder of the sessions that a window was opened for.
const FOLDER: &str = "@folder";

/// The terminals of one table's clients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminals {
    server: String,
}

/// A window to open for a seat's client.
#[derive(Clone, Copy, Debug)]
pub struct Window<'a> {
    /// The seat, which names its window: letters, digits, `_` and `-`.
    pub seat: &'a str,
    pub client: Client,
    pub start: Start,
    /// The folder that the seat's sessions run in, beside which their record lies.
    pub folder: &'a Path,
    /// The game's program that launches the client in the terminal it is started in, and
    /// its arguments.
    pub launcher: &'a [OsString],
    /// What that program shows just before the line to type into the client, on one line.
    pub marker: &'a str,
}

/// A seat's client from the opening of its window or a Wake attempt until it calls the game.
#[derive(Clone, Debug)]
pub struct Arriving {
    pub seat: String,
    pub client: Client,
    /// Whether this is a fresh session or the seat's earlier one, continued.
    pub start: Start,
    /// Arrival can pause at connection, and the first call can already be in the
    /// same read as the list. Keep both observations across waits and clones.
    following: Arc<Mutex<Following>>,
    opened: Instant,
    /// The line to type, for a client that starts idle.
    line: Option<Shown>,
}

impl Arriving {
    /// `seat`'s client as it arrives from now, with no line to type.
    fn now(seat: &str, client: Client, start: Start, folder: &Path) -> Self {
        Self {
            seat: seat.to_owned(),
            client,
            start,
            following: Arc::new(Mutex::new(Following {
                requests: Record::of(folder).requests_from_now().ok(),
                asked: Asked::default(),
            })),
            opened: Instant::now(),
            line: None,
        }
    }

    fn asked(&self) -> Asked {
        let mut following = self.following.lock().expect("no thread panics holding it");
        if let Some(requests) = &mut following.requests
            && let Ok(new) = requests.read()
        {
            for request in new {
                match request {
                    ToolRequest::List => following.asked.listed = true,
                    ToolRequest::Call(_) => following.asked.called = true,
                }
            }
        }
        following.asked
    }
}

/// The line that a launching program shows, as `tmux` keeps it from the window's output.
#[derive(Clone, Debug)]
struct Shown {
    marker: String,
    kept: Arc<tempfile::TempPath>,
}

impl Shown {
    /// The whole line, once it was shown.
    fn line(&self) -> Option<String> {
        let kept = std::fs::read_to_string(self.kept.as_ref()).ok()?;
        let kept = kept.strip_suffix('\n')?;
        let kept = kept.strip_suffix('\r').unwrap_or(kept);
        Some(kept.split_once(&self.marker)?.1.to_owned())
    }
}

#[derive(Debug)]
struct Following {
    /// None when the starting point was unknown. Never fall back to earlier sessions.
    requests: Option<Requests>,
    asked: Asked,
}

#[derive(Clone, Copy, Debug, Default)]
struct Asked {
    listed: bool,
    called: bool,
}

/// What became of a seat's client as it arrived.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Heard {
    /// Its tool server was asked for the seat's tools. From now on it can be told something.
    Connected,
    /// It is up. The line the terminal tried to type, or none if given at launch.
    Up(Option<String>),
    /// Its session called one of the game's tools.
    Called,
    /// It ended before its session called the game: the launching program refused it, or
    /// could not continue its session, or the client ended. A window that took more than ten
    /// seconds to [open](Terminals::open) ran none, and is told so too.
    Ended,
    /// It was not up in time, for want of this. Its window stays open.
    NotReady(Missing),
    /// It was up, and its session had not called the game in time, as at a usage limit. Its
    /// window stays open.
    Silent,
}

/// What a client that was not up in time still lacked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Missing {
    /// Its tool server was not asked for the seat's tools.
    Tools,
    /// The launching program showed no line to type.
    Line,
    /// It showed no prompt.
    Prompt,
}

/// Why [`Terminals::wake_when_idle`] left the line untyped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotWoken {
    /// The game gave up the attempt.
    Cancelled,
    /// The client did not appear idle within the wait.
    Busy,
    /// The window was unavailable or tmux refused the line.
    Gone,
}

impl fmt::Display for NotWoken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "the game cancelled the wait",
            Self::Busy => "the client is still busy",
            Self::Gone => "the client's window is unavailable",
        })
    }
}

impl std::error::Error for NotWoken {}

/// Why no window was opened.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unopened {
    /// A window can't be named so.
    Name(String),
    /// The seat has a window open: close it first.
    Open,
    /// `tmux` could not be run, as where it isn't installed.
    Tmux(io::Error),
    /// `tmux` opened no window, and said this.
    Refused(String),
    /// There is nowhere to keep the line to type.
    Line(io::Error),
}

impl fmt::Display for Unopened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(name) => write!(f, "no window can be named {name:?}"),
            Self::Open => f.write_str("the seat has a window open"),
            Self::Tmux(error) => write!(f, "cannot run tmux: {error}"),
            Self::Refused(why) => write!(f, "tmux opened no window: {why}"),
            Self::Line(error) => write!(f, "cannot keep the line to type: {error}"),
        }
    }
}

/// Each cause's text is this error's, so only the cause's own source is passed on.
impl std::error::Error for Unopened {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Tmux(error) | Self::Line(error) => error.source(),
            Self::Name(_) | Self::Open | Self::Refused(_) => None,
        }
    }
}

impl Terminals {
    /// The terminals of the table at `table`, a path that no other table has, such as its
    /// store's. It need not exist. The server is named `seats-<name>-<digits>`, after the
    /// file's name without its extension and the path with every link in it followed, so the
    /// same table always finds the same server.
    pub fn of(table: &Path) -> Self {
        let table = resolved(table);
        let name = table
            .file_stem()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let name: String = name
            .chars()
            .map(|c| if may_name(c) { c } else { '-' })
            .collect();
        let digest: String = Sha256::digest(table.as_os_str().as_bytes())
            .iter()
            .take(4)
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Self {
            server: format!("seats-{name}-{digest}"),
        }
    }

    /// The server's name, as `tmux -L` takes it.
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The seats that have a window open.
    pub fn seats(&self) -> Vec<String> {
        self.asks([
            "list-windows",
            "-t",
            &format!("={SESSION}"),
            "-F",
            "#{window_name}",
        ])
        .map(|names| names.lines().map(str::to_owned).collect())
        .unwrap_or_default()
    }

    /// Whether `seat` has a window open. It closes by itself when its client ends.
    pub fn is_open(&self, seat: &str) -> bool {
        self.seats().iter().any(|open| open == seat)
    }

    /// The folder of the sessions that `seat`'s open window was opened for.
    pub fn folder(&self, seat: &str) -> Option<PathBuf> {
        let folder = self.asks(["show-options", "-w", "-v", "-t", &target(seat), FOLDER])?;
        Some(folder.trim_end_matches('\n').into())
    }

    /// Open a window for a seat's client. Use [`arrive`](Self::arrive) to hear it start
    /// or [`arrive_and_wait_for_call`](Self::arrive_and_wait_for_call) to follow it
    /// through its first tool call.
    ///
    /// The window runs its launching program once this lets it go on, just before it returns.
    /// If the game is lost before then, the window runs nothing and closes by itself about
    /// ten seconds after it opened. If the game is lost later, the launching program runs,
    /// and has to find for itself that no game is there.
    pub fn open(&self, window: &Window) -> Result<Arriving, Unopened> {
        let seat = window.seat;
        if seat.is_empty() || seat.starts_with('-') || !seat.chars().all(may_name) {
            return Err(Unopened::Name(seat.to_owned()));
        }
        if self.is_open(seat) {
            return Err(Unopened::Open);
        }
        let line = if window.client.starts_idle(window.start) {
            let kept = tempfile::NamedTempFile::new().map_err(Unopened::Line)?;
            Some(Shown {
                marker: window.marker.to_owned(),
                kept: Arc::new(kept.into_temp_path()),
            })
        } else {
            None
        };
        let arriving = Arriving {
            line,
            ..Arriving::now(seat, window.client, window.start, window.folder)
        };
        // The launching program waits until the window's output is being read for the line
        // to type, which the client's own drawing would soon cover. A game that is lost
        // meanwhile never lets it go on.
        let gate = format!("open-{seat}-{}", std::process::id());
        let script = format!(
            "timeout {} tmux wait-for \"$0\" && exec \"$@\"",
            TO_GO_ON.as_secs()
        );
        let waiting = ["sh", "-c", &script, &gate];
        let run: Vec<&OsStr> = waiting
            .iter()
            .map(OsStr::new)
            .chain(window.launcher.iter().map(OsString::as_os_str))
            .collect();
        self.start(seat, &run)?;
        let target = target(seat);
        self.does([
            OsStr::new("set-option"),
            OsStr::new("-w"),
            OsStr::new("-t"),
            OsStr::new(&target),
            OsStr::new(FOLDER),
            window.folder.as_os_str(),
        ]);
        if let Some(line) = &arriving.line {
            let reading = format!(
                "exec grep -a -m 1 -F -e {} > {}",
                quoted(&line.marker),
                quoted(&line.kept.to_string_lossy())
            );
            // tmux reads formats and dates in this command.
            let reading = reading.replace('%', "%%").replace('#', "##");
            self.does(["pipe-pane", "-t", &target, &reading]);
        }
        self.does(["wait-for", "-S", &gate]);
        Ok(arriving)
    }

    /// Start `run` in a window named `seat`, on a server that is started with the first.
    fn start(&self, seat: &str, run: &[&OsStr]) -> Result<(), Unopened> {
        let session = format!("={SESSION}:");
        let another = ["new-window", "-d", "-t", &session, "-n", seat, "--"];
        let first = [
            "new-session",
            "-d",
            "-s",
            SESSION,
            "-n",
            seat,
            "-x",
            "200",
            "-y",
            "50",
            "--",
        ];
        let mut said = String::new();
        // Another seat's window may have become the first meanwhile.
        for arguments in [&another[..], &first[..], &another[..]] {
            let arguments = arguments.iter().map(OsStr::new).chain(run.iter().copied());
            let out = self.tmux(arguments).output().map_err(Unopened::Tmux)?;
            if out.status.success() {
                return Ok(());
            }
            said = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        }
        Err(Unopened::Refused(said))
    }

    /// Follow a client from [opening](Self::open) through its first tool call.
    ///
    /// `progress` hears [Connected](Heard::Connected) before any typing, then
    /// [Up](Heard::Up) with the line attempted, or none if it was given at launch.
    /// Only after `Up` does the wait for a call begin. Arrival has `to_arrive` from
    /// entry to this method. The first call has `from_open` from opening the window,
    /// including time spent waiting for arrival and handling progress.
    ///
    /// Returns [NotReady](Heard::NotReady) if arrival times out, [Ended](Heard::Ended)
    /// if the client ends at either stage, or [Silent](Heard::Silent) if it stays up
    /// without calling in time. Timeouts leave the window open. Once up, a call
    /// recorded since opening, even alongside the list of tools, yields
    /// [Called](Heard::Called) ahead of exit or timeout in the same observation.
    /// The game's host still decides whether the session joins the player seat.
    ///
    /// Returns `None` if `stopped` says to give up, including just after either
    /// progress report. Use [arrive](Self::arrive) alone to pause at connection.
    pub fn arrive_and_wait_for_call(
        &self,
        arriving: &Arriving,
        to_arrive: Duration,
        from_open: Duration,
        stopped: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(Heard),
    ) -> Option<Heard> {
        let mut outcome = None;
        self.arrive(arriving, to_arrive, stopped, &mut |news| match news {
            Heard::Connected => progress(news),
            Heard::Up(_) => {
                progress(news);
                // first_call checks stopped before looking at even an already recorded call.
                self.first_call(arriving, from_open, stopped, &mut |end| outcome = Some(end));
            }
            other => outcome = Some(other),
        });
        outcome
    }

    /// Hear `arriving` start, and type its line into it once, when it is ready. `heard` is
    /// told that it is [connected](Heard::Connected), and in the end that it is
    /// [up](Heard::Up), that it [ended](Heard::Ended), or that it was [not
    /// ready](Heard::NotReady) within `patience`. Once `stopped` says so, this gives up and
    /// tells nothing more.
    ///
    /// A game may hold a client at its prompt by letting `stopped` return `true` once it
    /// hears [`Heard::Connected`], and calling `arrive` again later with the same `arriving`:
    /// that second call hears [`Heard::Connected`] and [`Heard::Up`] and types the line once.
    pub fn arrive(
        &self,
        arriving: &Arriving,
        patience: Duration,
        stopped: &dyn Fn() -> bool,
        heard: &mut dyn FnMut(Heard),
    ) {
        let seat = arriving.seat.as_str();
        let started = Instant::now();
        let mut connected = false;
        loop {
            if stopped() {
                return;
            }
            if !connected && arriving.asked().listed {
                connected = true;
                heard(Heard::Connected);
                // Hearing that may have taken the game a while.
                if stopped() {
                    return;
                }
            }
            let missing = match &arriving.line {
                _ if !connected => Missing::Tools,
                None => return heard(Heard::Up(None)),
                Some(shown) => match shown.line() {
                    None => Missing::Line,
                    Some(line) if self.shows_prompt(seat, arriving.client) => {
                        self.type_line(seat, &line);
                        return heard(Heard::Up(Some(line)));
                    }
                    Some(_) => Missing::Prompt,
                },
            };
            if !self.is_open(seat) {
                return heard(Heard::Ended);
            }
            if started.elapsed() >= patience {
                return heard(Heard::NotReady(missing));
            }
            std::thread::sleep(LOOK);
        }
    }

    /// Hear the first call of `arriving`'s session, once the client is
    /// [up](Heard::Up). `heard` is told once what came first: that
    /// [call](Heard::Called), the client's [end](Heard::Ended), or
    /// [silence](Heard::Silent) for `patience` since opening or waking the client. Once
    /// `stopped` says so, this gives up and tells nothing.
    pub fn first_call(
        &self,
        arriving: &Arriving,
        patience: Duration,
        stopped: &dyn Fn() -> bool,
        heard: &mut dyn FnMut(Heard),
    ) {
        while !stopped() {
            // Whether it is open is asked first, so a call just before its end is heard.
            let open = self.is_open(&arriving.seat);
            if arriving.asked().called {
                return heard(Heard::Called);
            }
            if !open {
                return heard(Heard::Ended);
            }
            if arriving.opened.elapsed() >= patience {
                return heard(Heard::Silent);
            }
            std::thread::sleep(LOOK);
        }
    }

    /// Type `line` into the client that `seat`'s open window holds, `client`, so that its
    /// session goes on: [`first_call`](Self::first_call) then hears it, from now. `None`
    /// where the seat has no window open. This takes half a second.
    pub fn wake(&self, seat: &str, client: Client, line: &str) -> Option<Arriving> {
        let arriving = self.prepare_wake(seat, client)?;
        self.type_line(seat, line);
        Some(arriving)
    }

    /// Wait for `seat`'s client to be [idle](Self::is_idle), then try to type `line` once.
    ///
    /// After a busy observation, check for cancellation, a lost window and expired
    /// `patience`, in that order. Otherwise retry after half a second. An observation
    /// that finds the client idle can finish past the deadline.
    ///
    /// On idle, find the window's folder and mark the current end of the session record.
    /// Check `stopped` again right before typing. Once typing begins, send Enter half a
    /// second later even if the game gives up meanwhile.
    ///
    /// Success means an attempt. Use [`first_call`](Self::first_call) with the returned
    /// [`Arriving`] to hear a call since that mark. Calls during the idle wait do not
    /// count. The game decides what a new call means for the seat.
    pub fn wake_when_idle(
        &self,
        seat: &str,
        client: Client,
        line: &str,
        patience: Duration,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Arriving, NotWoken> {
        let started = Instant::now();
        while !self.is_idle(seat, client) {
            if stopped() {
                return Err(NotWoken::Cancelled);
            }
            if !self.is_open(seat) {
                return Err(NotWoken::Gone);
            }
            if started.elapsed() >= patience {
                return Err(NotWoken::Busy);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let arriving = self.prepare_wake(seat, client).ok_or(NotWoken::Gone)?;
        let target = target(seat);
        if stopped() {
            return Err(NotWoken::Cancelled);
        }
        // The window can close even between the folder lookup and the first key.
        if !self.type_text(&target, line) {
            return Err(NotWoken::Gone);
        }
        self.enter(&target);
        Ok(arriving)
    }

    fn prepare_wake(&self, seat: &str, client: Client) -> Option<Arriving> {
        let folder = self.folder(seat)?;
        Some(Arriving::now(seat, client, Start::Continued, &folder))
    }

    /// Whether `seat`'s client, `client`, waits at its prompt: it shows its prompt and no turn
    /// that could be interrupted, and its screen stays the same for two seconds. A client
    /// shows its prompt during a turn too, and its screen can rest then. A yes takes the two
    /// seconds; a no comes at once, or with the first change.
    pub fn is_idle(&self, seat: &str, client: Client) -> bool {
        let before = self.screen(seat);
        if !before
            .as_ref()
            .is_some_and(|screen| has_prompt(screen, client) && !screen.contains(IN_TURN))
        {
            return false;
        }
        let since = Instant::now();
        while since.elapsed() < STILL {
            std::thread::sleep(LOOK);
            if self.screen(seat) != before {
                return false;
            }
        }
        true
    }

    /// Type `line` into `seat`'s open window, then Enter.
    fn type_line(&self, seat: &str, line: &str) {
        let target = target(seat);
        self.type_text(&target, line);
        self.enter(&target);
    }

    fn type_text(&self, target: &str, line: &str) -> bool {
        self.asks(["send-keys", "-t", target, "-l", "--", line])
            .is_some()
    }

    fn enter(&self, target: &str) {
        // Claude Code takes text and Enter that arrive together as a paste, and does not
        // send it.
        std::thread::sleep(Duration::from_millis(500));
        self.does(["send-keys", "-t", target, "Enter"]);
    }

    /// What `seat`'s window shows. It may hold concealed cards: no caller may pass it on.
    fn screen(&self, seat: &str) -> Option<String> {
        self.asks(["capture-pane", "-p", "-t", &target(seat)])
    }

    /// Whether `seat`'s client, `client`, shows its prompt.
    fn shows_prompt(&self, seat: &str, client: Client) -> bool {
        self.screen(seat)
            .is_some_and(|screen| has_prompt(&screen, client))
    }

    /// Quit the clients of `seats` as their owner would, with Ctrl-C twice, and end the
    /// windows that are still open after that: the seats whose windows had to be ended.
    /// This takes up to 14 seconds.
    pub fn close(&self, seats: &[String]) -> Vec<String> {
        let mut closing = seats.to_vec();
        let interrupt = |seats: &[String]| {
            for seat in seats {
                self.does(["send-keys", "-t", &target(seat), "C-c"]);
            }
        };
        for seconds in [3, 10] {
            interrupt(&closing);
            std::thread::sleep(Duration::from_millis(300));
            interrupt(&closing);
            let deadline = Instant::now() + Duration::from_secs(seconds);
            loop {
                let open = self.seats();
                closing.retain(|seat| open.contains(seat));
                if closing.is_empty() {
                    return closing;
                }
                if Instant::now() >= deadline {
                    break;
                }
                std::thread::sleep(LOOK);
            }
        }
        for seat in &closing {
            self.does(["kill-window", "-t", &target(seat)]);
        }
        closing
    }

    /// End the server, and every window still on it. Nothing of it is left.
    pub fn end(&self) {
        self.does(["kill-server"]);
        // tmux 3.6 leaves the socket of a server that has ended.
        if let Some(socket) = self.socket() {
            let _ = std::fs::remove_file(socket);
        }
    }

    /// Where `tmux` has this server listen.
    fn socket(&self) -> Option<PathBuf> {
        let owner = tempfile::tempfile().ok()?.metadata().ok()?.uid();
        let sockets = std::env::var_os("TMUX_TMPDIR")
            .filter(|folder| !folder.is_empty())
            .unwrap_or_else(|| "/tmp".into());
        let folder = Path::new(&sockets).join(format!("tmux-{owner}"));
        Some(folder.join(&self.server))
    }

    /// Run `tmux` on this server with `arguments`: what it printed, or `None` where it
    /// failed.
    fn asks(&self, arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Option<String> {
        let out = self.tmux(arguments).output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Run `tmux` on this server with `arguments`. A window that has ended meanwhile is
    /// noticed where it is next looked for.
    fn does(&self, arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) {
        let _ = self.asks(arguments);
    }

    /// `tmux` on this server, which reads none of the owner's configuration.
    fn tmux(&self, arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Command {
        let mut tmux = Command::new("tmux");
        tmux.args(["-u", "-L", &self.server, "-f", "/dev/null"])
            .stdin(Stdio::null());
        for argument in arguments {
            // A `;` at an argument's end would begin another command.
            let mut argument = argument.as_ref().as_bytes().to_vec();
            if argument.last() == Some(&b';') {
                argument.insert(argument.len() - 1, b'\\');
            }
            tmux.arg(OsString::from_vec(argument));
        }
        tmux
    }
}

/// Whether `screen` shows `client`'s prompt.
fn has_prompt(screen: &str, client: Client) -> bool {
    match client {
        Client::ClaudeCode => screen.contains('❯'),
        Client::Codex => screen.contains('›') || screen.contains("Ask Codex"),
    }
}

/// The tmux target of `seat`'s window.
fn target(seat: &str) -> String {
    format!("={SESSION}:={seat}")
}

/// Whether a window's or a server's name may hold `c`.
fn may_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// `text` as one word for `sh`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `path` made absolute, with every link in it that exists followed, as `realpath -m` gives
/// it.
fn resolved(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    if let Ok(real) = std::fs::canonicalize(&absolute) {
        return real;
    }
    match (absolute.parent(), absolute.file_name()) {
        (Some(parent), Some(name)) => resolved(parent).join(name),
        _ => absolute,
    }
}

//! A game's start of its agent seat through [`Start`], end to end: this executable
//! is the game. Run with `game <case> [--socket <path>]` it is the game's own
//! command, and its table belongs to no game and needs no graphics adapter. Run
//! by `cargo test` with no such arguments, it starts itself as that command in
//! each case, as an agent's shell would, and reads what the command prints.
//!
//! A held start goes through the real launcher: the launching command starts this
//! executable again, in its own session, as the seat. So this executable has no
//! test harness of its own. Each game command it runs is a process of its own; the
//! cases run one after another in this one. As a harness would, it runs only the
//! cases whose names contain a filter given on its command line, and `--list` lists
//! them.
#![cfg(feature = "seat")]

use bevy::{asset::AssetPlugin, prelude::*};
use serde_json::{Value, json};
use std::{
    fs::{DirBuilder, File, Metadata},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::Shutdown,
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::UnixStream,
    },
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Output, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use unfolded_tabletop::{
    capture,
    seat::{
        Admission, Game, Hit, Name, Observed,
        start::{ADMISSION, IDLE, Start, Table},
    },
};

/// The variable that marks the seat this game's launcher started.
const MARKER: &str = "UNFOLDED_TABLETOP_START_TEST_SEAT";
/// The table's refusal of play, when it refuses.
const REFUSAL: &str = "The table of no game refuses play.";
/// Why the table cannot be built, when it cannot.
const UNBUILT: &str = "The table of no game cannot be built here.";
/// What still blocks the table's admission, which the game's words read from it.
const BLOCKER: &str = "its pieces are still loading";

/// What the game's words for an unfinished admission read from the table.
#[derive(Resource)]
struct Blocker(&'static str);

/// The game's own admission of its table.
#[derive(Resource)]
struct Admitting(Admission);

/// The camera the seat's image is rendered by.
#[derive(Component)]
struct Seen;

/// The game's side of the seat: an empty table that admits as it was built to.
struct Empty;

impl Game for Empty {
    fn observe(&self, _: &mut World) -> Observed {
        Observed {
            observation: json!({"table": "empty"}),
            table: json!({"settled": true}),
        }
    }

    fn revision(&self, _: &mut World) -> u64 {
        0
    }

    fn resolve(&self, _: &mut World, name: &Name) -> Result<Vec<Vec2>, String> {
        Err(format!("The empty table shows no {name:?}."))
    }

    fn identify(&self, _: &mut World, _: Entity) -> Hit {
        Hit {
            name: None,
            description: Value::Null,
        }
    }

    fn unsettled(&self, _: &mut World) -> Vec<String> {
        Vec::new()
    }

    fn admission(&self, world: &World) -> Admission {
        world.resource::<Admitting>().0.clone()
    }
}

/// The game's start: its marker, a short admission limit, an idle end that cannot
/// outlast a failed test for long, and its words for an unfinished admission.
const START: Start = Start::new(MARKER, unfinished)
    .admission(Duration::from_millis(300))
    .idle(Duration::from_secs(60));

fn unfinished(world: &World, limit: Duration) -> String {
    format!(
        "The empty table was not admitted within {} milliseconds: {}.",
        limit.as_millis(),
        world.resource::<Blocker>().0
    )
}

/// How the table is built in each case.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    /// Admitted at once.
    Ready,
    /// The game cannot build its table.
    Unbuilt,
    /// The table has no camera for the seat's image, so the seat cannot open.
    Unopened,
    /// The game refuses play.
    Refused,
    /// The game is still checking when the limit passes.
    Unfinished,
}

impl Case {
    const ALL: [Self; 5] = [
        Self::Ready,
        Self::Unbuilt,
        Self::Unopened,
        Self::Refused,
        Self::Unfinished,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Unbuilt => "unbuilt",
            Self::Unopened => "unopened",
            Self::Refused => "refused",
            Self::Unfinished => "unfinished",
        }
    }

    fn named(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|case| case.name() == name)
            .unwrap_or_else(|| panic!("no case {name}"))
    }

    /// The table as the game builds it, with its windowless surface installed.
    fn build(self) -> Result<Table<Empty>, String> {
        if self == Self::Unbuilt {
            return Err(UNBUILT.into());
        }
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .insert_resource(Blocker(BLOCKER))
            .insert_resource(Admitting(match self {
                Self::Refused => Admission::Refused(REFUSAL.into()),
                Self::Unfinished => Admission::Checking,
                _ => Admission::Admitted,
            }));
        capture::install::<Seen>(&mut app, UVec2::new(64, 40));
        if self != Self::Unopened {
            app.world_mut().spawn(Seen);
        }
        Ok(Table::new(app, Empty))
    }

    /// The `refused` error the case's start answers with, or none for a start that is
    /// ready.
    fn refusal(self) -> Option<String> {
        match self {
            Self::Ready => None,
            Self::Unbuilt => Some(UNBUILT.into()),
            Self::Unopened => Some("The table spawned no camera for the seat's image.".into()),
            Self::Refused => Some(REFUSAL.into()),
            Self::Unfinished => Some(format!(
                "The empty table was not admitted within 300 milliseconds: {BLOCKER}."
            )),
        }
    }
}

/// The game's own command: `game <case> [--socket <path>]`.
fn game(arguments: &[String]) -> ExitCode {
    let (case, socket) = match arguments {
        [case] => (Case::named(case), None),
        [case, flag, path] if flag == "--socket" => (Case::named(case), Some(Path::new(path))),
        _ => panic!("usage: game <case> [--socket <path>]"),
    };
    match START.run(socket, || case.build()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Wait budget for held-seat I/O, socket removal, and session-end shutdown checks.
const WAIT: Duration = Duration::from_secs(10);
/// Final line a held seat writes to its log after closing its last connection.
const SESSION_ENDED: &str = "The agent seat's session ended.";

static NEXT_SCRATCH: AtomicUsize = AtomicUsize::new(0);

/// A directory of this run's own, removed when empty so dropping it never deletes a
/// surviving replacement or uncertain-ownership listener. Its path stays short, since
/// a socket path holds at most 107 bytes.
struct Scratch {
    path: PathBuf,
    next: AtomicUsize,
}

impl Scratch {
    fn new() -> Self {
        let id = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ut-start-{}-{id}", std::process::id()));
        let mut builder = DirBuilder::new();
        builder.mode(0o700);
        builder.create(&path).unwrap();
        Self {
            path,
            next: AtomicUsize::new(0),
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    /// A fresh, owner-only directory inside this scratch root for one held-start exchange.
    fn private_dir(&self) -> PathBuf {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let dir = self.path.join(format!("d{id}"));
        let mut builder = DirBuilder::new();
        builder.mode(0o700);
        builder.create(&dir).unwrap();
        dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.path);
    }
}

/// Which file a path names: its device and inode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct FileIdentity {
    device: u64,
    inode: u64,
}

impl FileIdentity {
    fn of(metadata: &Metadata) -> Self {
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        }
    }
}

fn file_id(path: &Path) -> Option<FileIdentity> {
    std::fs::symlink_metadata(path)
        .ok()
        .map(|meta| FileIdentity::of(&meta))
}

fn log_path(socket: &Path) -> PathBuf {
    let mut log = socket.as_os_str().to_owned();
    log.push(".log");
    log.into()
}

fn read_open_log(file: &File) -> io::Result<String> {
    let mut reader = file;
    reader.seek(SeekFrom::Start(0))?;
    let mut text = String::new();
    reader.read_to_string(&mut text)?;
    Ok(text)
}

/// One established connection to a held seat, split into a writer and buffered reader.
struct Connection {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
}

impl Connection {
    fn from_stream(stream: UnixStream) -> io::Result<Self> {
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Self {
            writer: stream,
            reader,
        })
    }

    fn set_deadline(&self, deadline: Instant) -> Result<(), String> {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("cleanup wait budget expired".into());
        }
        self.writer
            .set_write_timeout(Some(remaining))
            .map_err(|error| format!("cannot bound write timeout: {error}"))?;
        self.reader
            .get_ref()
            .set_read_timeout(Some(remaining))
            .map_err(|error| format!("cannot bound read timeout: {error}"))?;
        Ok(())
    }

    fn send_line(&mut self, request: &Value) -> io::Result<()> {
        writeln!(self.writer, "{request}")?;
        self.writer.flush()
    }

    fn shutdown_write(&self) -> io::Result<()> {
        self.writer.shutdown(Shutdown::Write)
    }

    fn read_line_json(&mut self) -> Result<Option<Value>, String> {
        let mut line = String::new();
        let read = self
            .reader
            .read_line(&mut line)
            .map_err(|error| format!("cannot read seat response: {error}"))?;
        if read == 0 {
            return Ok(None);
        }
        serde_json::from_str(&line)
            .map(Some)
            .map_err(|error| format!("invalid JSON from seat ({error}): {line}"))
    }
}

/// Lifecycle of the connection established for one launched held seat.
enum SeatState {
    /// Connected and not yet asked to quit.
    Active(Connection),
    /// `quit` was sent; remaining responses and/or shutdown log are still being drained.
    Quitting {
        connection: Option<Connection>,
        saw_bye: bool,
    },
    /// `quit` was sent and both `bye` and stream EOF were observed.
    Ended,
    /// Ownership or attachment could not be established; cleanup must not reconnect by path.
    Uncertain(String),
}

/// A detached held seat from a successful launch, bound to the single connection
/// established for that launch so unwinding quits only this seat without reconnecting
/// by path or disturbing a replacement listener.
struct HeldSeat {
    dir: PathBuf,
    socket: PathBuf,
    log_path: PathBuf,
    log: Option<(File, FileIdentity)>,
    state: SeatState,
    cleanup_wait: Duration,
    notes: Option<Arc<Mutex<Vec<String>>>>,
}

impl HeldSeat {
    /// Launch `case` in a fresh private directory and attach immediately on success.
    /// A failed or refused launch returns `None` and never connects or sends `quit`.
    fn launch(scratch: &Scratch, socket_name: &str, case: &str) -> (Output, Option<Self>) {
        Self::launch_in(scratch.private_dir(), socket_name, case)
    }

    /// Launch `case` at `dir/socket_name` and attach immediately if the launcher succeeded.
    fn launch_in(dir: PathBuf, socket_name: &str, case: &str) -> (Output, Option<Self>) {
        let socket = dir.join(socket_name);
        let output = command(&[case, "--socket", socket.to_str().unwrap()])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        if !output.status.success() {
            return (output, None);
        }
        (output, Some(Self::attach(dir, socket)))
    }

    /// Attach to the seat that a successful launch just handed over on `socket`.
    fn attach(dir: PathBuf, socket: PathBuf) -> Self {
        let log_path = log_path(&socket);
        let log = File::open(&log_path).ok().and_then(|file| {
            file.metadata()
                .ok()
                .map(|meta| (file, FileIdentity::of(&meta)))
        });
        let state = match UnixStream::connect(&socket).and_then(Connection::from_stream) {
            Ok(connection) => SeatState::Active(connection),
            Err(error) => SeatState::Uncertain(format!(
                "cannot attach to launched seat at {}: {error}",
                socket.display()
            )),
        };
        Self {
            dir,
            socket,
            log_path,
            log,
            state,
            cleanup_wait: WAIT,
            notes: None,
        }
    }

    fn socket(&self) -> &Path {
        &self.socket
    }

    fn log_path(&self) -> &Path {
        &self.log_path
    }

    fn dir(&self) -> &Path {
        &self.dir
    }

    fn clone_log(&self) -> Option<File> {
        self.log
            .as_ref()
            .and_then(|(file, _)| file.try_clone().ok())
    }

    fn read_log(&self) -> String {
        if let Some((file, _)) = &self.log
            && let Ok(text) = read_open_log(file)
        {
            return text;
        }
        std::fs::read_to_string(&self.log_path).unwrap_or_default()
    }

    fn log_contains(&self, needle: &str) -> bool {
        self.read_log().contains(needle)
    }

    fn take_active(&mut self, next: SeatState) -> Connection {
        match std::mem::replace(&mut self.state, next) {
            SeatState::Active(connection) => connection,
            SeatState::Uncertain(reason) => panic!("no active seat connection: {reason}"),
            SeatState::Quitting { .. } | SeatState::Ended => {
                panic!("no active seat connection: already closed")
            }
        }
    }

    /// Send one request and read its single response on the established connection.
    /// Keeps the connection open unless the request is `quit`.
    fn ask(&mut self, request: &Value) -> Value {
        let mut connection = self.take_active(SeatState::Uncertain(
            "connection interrupted during ask".into(),
        ));
        connection.set_deadline(Instant::now() + WAIT).unwrap();
        connection.send_line(request).unwrap();
        let reply = connection
            .read_line_json()
            .unwrap()
            .expect("seat closed connection without answering");
        self.state = if request["op"] == "quit" {
            SeatState::Quitting {
                connection: Some(connection),
                saw_bye: reply["status"] == "bye",
            }
        } else {
            SeatState::Active(connection)
        };
        reply
    }

    /// Send a batch of requests ending with `quit` on the established connection,
    /// close the write half, and return every response until EOF.
    fn converse_and_quit(&mut self, requests: &[Value]) -> Vec<Value> {
        assert!(
            requests
                .last()
                .is_some_and(|request| request["op"] == "quit"),
            "converse_and_quit requires requests ending with quit"
        );
        let mut connection = self.take_active(SeatState::Uncertain(
            "exchange failed before quit was sent".into(),
        ));
        let deadline = Instant::now() + WAIT;
        connection.set_deadline(deadline).unwrap();
        for request in requests {
            connection.send_line(request).unwrap();
            if request["op"] == "quit" {
                self.state = SeatState::Quitting {
                    connection: None,
                    saw_bye: false,
                };
            }
        }
        connection.shutdown_write().unwrap();
        let mut replies = Vec::new();
        while let Some(reply) = connection.read_line_json().unwrap() {
            replies.push(reply);
        }
        self.state = SeatState::Ended;
        replies
    }

    fn report_uncertainty(&self, message: String) {
        eprintln!("seat_start cleanup uncertain: {message}");
        if let Some(notes) = &self.notes
            && let Ok(mut guard) = notes.lock()
        {
            guard.push(message);
        }
    }

    fn drain_cleanup_stream(
        &self,
        connection: &mut Connection,
        deadline: Instant,
        saw_bye: &mut bool,
    ) {
        loop {
            if let Err(error) = connection.set_deadline(deadline) {
                self.report_uncertainty(error);
                break;
            }
            match connection.read_line_json() {
                Ok(Some(reply)) => {
                    if reply["status"] == "bye" {
                        *saw_bye = true;
                    }
                }
                Ok(None) => {
                    if !*saw_bye {
                        self.report_uncertainty(
                            "seat closed cleanup connection without sending bye".into(),
                        );
                    }
                    break;
                }
                Err(error) => {
                    self.report_uncertainty(error);
                    break;
                }
            }
        }
    }

    fn wait_for_session_end(&self, deadline: Instant) {
        let Some((file, _)) = &self.log else {
            return;
        };
        let logged_end = wait_until(deadline, || {
            read_open_log(file).is_ok_and(|text| text.contains(SESSION_ENDED))
        });
        if !logged_end {
            self.report_uncertainty(format!(
                "seat at {} did not log session end within {:?}",
                self.socket.display(),
                self.cleanup_wait
            ));
        }
    }

    fn cleanup_on_drop(&mut self) {
        let deadline = Instant::now() + self.cleanup_wait;
        match std::mem::replace(&mut self.state, SeatState::Ended) {
            SeatState::Ended => {}
            SeatState::Uncertain(message) => self.report_uncertainty(message),
            SeatState::Active(mut connection) => {
                let sent = connection
                    .set_deadline(deadline)
                    .and_then(|()| {
                        connection
                            .send_line(&json!({"op": "quit"}))
                            .map_err(|error| format!("cannot send quit: {error}"))
                    })
                    .and_then(|()| {
                        connection
                            .shutdown_write()
                            .map_err(|error| format!("cannot shut down write half: {error}"))
                    });
                match sent {
                    Ok(()) => {
                        let mut saw_bye = false;
                        self.drain_cleanup_stream(&mut connection, deadline, &mut saw_bye);
                        self.wait_for_session_end(deadline);
                    }
                    Err(error) => self.report_uncertainty(error),
                }
            }
            SeatState::Quitting {
                connection,
                mut saw_bye,
            } => {
                if let Some(mut connection) = connection {
                    let _ = connection.shutdown_write();
                    self.drain_cleanup_stream(&mut connection, deadline, &mut saw_bye);
                }
                self.wait_for_session_end(deadline);
            }
        }

        // Preserve replacement protection: never unlink the socket path directly (the
        // seat's own Listener removes it only if its identity still matches), unlink the
        // log only if it is still ours, and remove the folder only when empty.
        if let Some((_, expected)) = self.log
            && file_id(&self.log_path) == Some(expected)
        {
            let _ = std::fs::remove_file(&self.log_path);
        }
        let _ = std::fs::remove_dir(&self.dir);
    }
}

impl Drop for HeldSeat {
    fn drop(&mut self) {
        self.cleanup_on_drop();
    }
}

/// The game's command, as an agent's shell starts it.
fn command(arguments: &[&str]) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.arg("game").args(arguments).env_remove(MARKER);
    command
}

/// What a command printed on standard output, one response per line.
fn responses(output: &Output) -> Vec<Value> {
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line}")))
        .collect()
}

fn refused(error: &str) -> Value {
    json!({"ok": false, "mode": "seat", "status": "refused", "error": error})
}

/// Wait until `done` holds or `deadline` passes.
fn wait_until(deadline: Instant, mut done: impl FnMut() -> bool) -> bool {
    while !done() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        std::thread::sleep(remaining.min(Duration::from_millis(20)));
    }
    true
}

/// Wait until `done` holds, for at most [`WAIT`].
fn eventually(done: impl FnMut() -> bool) -> bool {
    wait_until(Instant::now() + WAIT, done)
}

/// Exchange `observe` and `quit` on `seat` and verify reply order, socket removal,
/// and the final session-ended log line.
fn assert_observes_and_ends(seat: &mut HeldSeat) {
    let answered = seat.converse_and_quit(&[json!({"op": "observe"}), json!({"op": "quit"})]);
    let statuses: Vec<_> = answered.iter().map(|line| &line["status"]).collect();
    assert_eq!(statuses, ["observed", "bye"], "{answered:?}");
    assert!(
        eventually(|| !seat.socket().exists()),
        "the session left its socket"
    );
    assert!(
        eventually(|| seat.log_contains(SESSION_ENDED)),
        "{}",
        seat.read_log()
    );
}

fn a_held_start_prints_the_launched_seats_ready_and_leaves_it_serving(scratch: &Scratch) {
    let (started, seat) = HeldSeat::launch(scratch, "ready.sock", "ready");
    assert!(started.status.success(), "{started:?}");
    let mut seat = seat.expect("successful held start attaches to its seat");
    let printed = responses(&started);
    assert_eq!(printed.len(), 1, "{printed:?}");
    assert_eq!(printed[0]["status"], "ready", "{printed:?}");
    assert_eq!(printed[0]["observation"], json!({"table": "empty"}));

    assert_observes_and_ends(&mut seat);
}

/// A panic before observation validation still quits the launched seat on its
/// established connection and cleans up its private directory.
fn a_panic_before_observation_checks_still_quits_the_launched_seat(scratch: &Scratch) {
    let (started, seat) = HeldSeat::launch(scratch, "ready.sock", "ready");
    assert!(started.status.success(), "{started:?}");
    let seat = seat.expect("successful held start attaches to its seat");
    let socket = seat.socket().to_path_buf();
    let dir = seat.dir().to_path_buf();
    let log = seat.clone_log().expect("launched seat created a log");

    let panicked = catch_unwind(AssertUnwindSafe(move || {
        let _seat = seat;
        let _printed = responses(&Output {
            status: started.status,
            stdout: b"not-json\n".to_vec(),
            stderr: Vec::new(),
        });
        unreachable!("invalid launcher stdout panics before observation checks");
    }));

    let payload = panicked.expect_err("pre-observation parsing failure must panic");
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("");
    assert!(
        message.contains("not JSON: not-json"),
        "original panic message lost: {message}"
    );
    assert!(!socket.exists(), "cleanup left the socket behind");
    assert!(
        read_open_log(&log).unwrap().contains(SESSION_ENDED),
        "seat did not log session end on unwind"
    );
    assert!(!dir.exists(), "cleanup left the empty private directory");
}

/// When cleanup cannot reach a seat during unwind, it stays bounded, reports
/// uncertainty, preserves the original panic, and never reconnects by path.
fn a_cleanup_failure_during_unwind_stays_bounded_reports_uncertainty_and_keeps_the_original_panic(
    scratch: &Scratch,
) {
    // 1. Unresponsive established connection during unwind: bounded timeout, uncertainty
    // reported, and original panic preserved.
    let dir = scratch.private_dir();
    let (client, _unresponsive_peer) = UnixStream::pair().unwrap();
    let notes = Arc::new(Mutex::new(Vec::new()));
    let seat = HeldSeat {
        socket: dir.join("unresponsive.sock"),
        log_path: dir.join("unresponsive.sock.log"),
        dir: dir.clone(),
        log: None,
        state: SeatState::Active(Connection::from_stream(client).unwrap()),
        cleanup_wait: Duration::from_millis(80),
        notes: Some(notes.clone()),
    };

    let start = Instant::now();
    let panicked = catch_unwind(AssertUnwindSafe(move || {
        let _seat = seat;
        panic!("original assertion failure");
    }));
    let elapsed = start.elapsed();

    let payload = panicked.expect_err("original panic must survive cleanup failure");
    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some("original assertion failure")
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "cleanup was not bounded: {elapsed:?}"
    );
    assert!(
        !notes.lock().unwrap().is_empty(),
        "cleanup failure must report uncertainty"
    );
    assert!(!dir.exists(), "empty private dir still cleaned up");

    // 2. Uncertain ownership at a path where a live seat answers: cleanup must never
    // reconnect by path to send quit, and the live seat must keep answering.
    let (live_output, live) = HeldSeat::launch(scratch, "live.sock", "ready");
    assert!(live_output.status.success(), "{live_output:?}");
    let mut live = live.expect("live seat attached");
    let uncertain_notes = Arc::new(Mutex::new(Vec::new()));
    let uncertain = HeldSeat {
        dir: live.dir().to_path_buf(),
        socket: live.socket().to_path_buf(),
        log_path: live.log_path().to_path_buf(),
        log: None,
        state: SeatState::Uncertain("simulated attachment failure".into()),
        cleanup_wait: Duration::from_millis(80),
        notes: Some(uncertain_notes.clone()),
    };

    let panicked = catch_unwind(AssertUnwindSafe(move || {
        let _uncertain = uncertain;
        panic!("failure while ownership is uncertain");
    }));
    let payload = panicked.expect_err("panic must propagate");
    assert_eq!(
        payload.downcast_ref::<&str>().copied(),
        Some("failure while ownership is uncertain")
    );
    assert_eq!(
        uncertain_notes.lock().unwrap().as_slice(),
        ["simulated attachment failure"]
    );
    assert!(
        live.socket().exists(),
        "uncertain cleanup removed another owner's socket"
    );
    let observed = live.ask(&json!({"op": "observe"}));
    assert_eq!(observed["status"], "observed", "{observed:?}");

    // 3. A refused launch produces no HeldSeat handle (no right to send quit).
    let refused_dir = scratch.private_dir();
    let (refused_output, refused_seat) =
        HeldSeat::launch_in(refused_dir.clone(), "refused.sock", "refused");
    assert!(!refused_output.status.success(), "{refused_output:?}");
    assert!(refused_seat.is_none(), "refused launch must not attach");
    let _ = std::fs::remove_file(refused_dir.join("refused.sock.log"));
    let _ = std::fs::remove_dir(&refused_dir);
}

/// A duplicate held start on an active socket is refused and leaves the original seat
/// answering.
fn a_duplicate_start_refusal_leaves_the_original_seat_answering(scratch: &Scratch) {
    let (started, seat) = HeldSeat::launch(scratch, "dup.sock", "ready");
    assert!(started.status.success(), "{started:?}");
    let mut seat = seat.expect("original seat attached");

    let (duplicate, duplicate_seat) =
        HeldSeat::launch_in(seat.dir().to_path_buf(), "dup.sock", "ready");
    assert!(!duplicate.status.success(), "{duplicate:?}");
    assert!(
        duplicate_seat.is_none(),
        "refused duplicate launch must not acquire cleanup ownership"
    );
    let error = format!(
        "Cannot listen on {}: an agent seat already answers there and was left untouched; quit that seat or choose another path",
        seat.socket().display()
    );
    assert_eq!(responses(&duplicate), [refused(&error)]);

    assert_observes_and_ends(&mut seat);
}

/// When a socket path is replaced by a new listener, the old owner's cleanup (quit on
/// its own connection, log cleanup, and both private and scratch folder cleanup) leaves
/// the replacement alive and answering.
fn a_replaced_socket_survives_the_previous_owners_cleanup(_: &Scratch) {
    let first_scratch = Scratch::new();
    let first_root = first_scratch.path().to_path_buf();
    let (first_output, first) = HeldSeat::launch(&first_scratch, "shared.sock", "ready");
    assert!(first_output.status.success(), "{first_output:?}");
    let first = first.expect("first seat attached");
    let dir = first.dir().to_path_buf();
    let first_log = first.clone_log().expect("first seat created a log");

    std::fs::remove_file(first.socket()).unwrap();
    let (second_output, second) = HeldSeat::launch_in(dir.clone(), "shared.sock", "ready");
    assert!(second_output.status.success(), "{second_output:?}");
    let mut second = second.expect("replacement seat attached");
    let second_socket_id = file_id(second.socket()).expect("replacement socket exists");
    let second_log_id = file_id(second.log_path()).expect("replacement log exists");

    // Dropping both the first owner and its scratch root quits only the first seat
    // over its established connection and runs non-recursive folder cleanup.
    drop(first);
    drop(first_scratch);

    assert!(
        read_open_log(&first_log).unwrap().contains(SESSION_ENDED),
        "first seat did not finish shutting down"
    );
    assert_eq!(
        file_id(second.socket()),
        Some(second_socket_id),
        "old owner's cleanup disturbed the replacement socket"
    );
    assert_eq!(
        file_id(second.log_path()),
        Some(second_log_id),
        "old owner's cleanup disturbed the replacement log"
    );

    assert_observes_and_ends(&mut second);
    drop(second);
    assert!(
        !dir.exists(),
        "empty folder should be removed once the replacement ends"
    );
    std::fs::remove_dir(&first_root).expect("scratch root should now be empty");
}

fn batch_form_answers_ready_first_and_then_its_input(_: &Scratch) {
    let mut started = command(&["ready"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(started.stdin.take().unwrap(), "{}", json!({"op": "quit"})).unwrap();
    let ended = started.wait_with_output().unwrap();
    assert!(ended.status.success(), "{ended:?}");
    let statuses: Vec<_> = responses(&ended)
        .into_iter()
        .map(|line| line["status"].clone())
        .collect();
    assert_eq!(statuses, ["ready", "bye"]);
}

/// Each failure before `ready` is one `refused` line and an unsuccessful exit, in batch
/// form and from the command that starts a held seat, which relays the seat's.
fn every_failure_before_ready_is_one_refused_line_in_both_forms(scratch: &Scratch) {
    for case in Case::ALL {
        let Some(error) = case.refusal() else {
            continue;
        };
        let batch = command(&[case.name()])
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(!batch.status.success(), "{case:?}: {batch:?}");
        assert_eq!(responses(&batch), [refused(&error)], "batch form, {case:?}");

        let dir = scratch.private_dir();
        let socket_name = format!("{}.sock", case.name());
        let socket = dir.join(&socket_name);
        let log_file = log_path(&socket);
        let (held, unexpected_seat) = HeldSeat::launch_in(dir.clone(), &socket_name, case.name());
        let _guard = unexpected_seat;
        assert!(!held.status.success(), "{case:?}: {held:?}");
        assert!(_guard.is_none(), "{case:?} must not attach on refusal");
        assert_eq!(responses(&held), [refused(&error)], "held, {case:?}");
        assert!(!socket.exists(), "{case:?} left its socket");
        let log = std::fs::read_to_string(&log_file).unwrap();
        assert!(
            log.contains(&error),
            "{case:?}: the seat's log has its error: {log}"
        );
        let _ = std::fs::remove_file(&log_file);
        let _ = std::fs::remove_dir(&dir);
    }
}

/// A socket that cannot be claimed refuses the start before any seat is launched.
fn a_socket_that_cannot_be_claimed_is_one_refused_line(scratch: &Scratch) {
    let dir = scratch.private_dir();
    let path = dir.join("taken");
    std::fs::write(&path, "kept").unwrap();
    let (held, unexpected_seat) = HeldSeat::launch_in(dir.clone(), "taken", "ready");
    let _guard = unexpected_seat;
    assert!(!held.status.success(), "{held:?}");
    assert!(_guard.is_none(), "refused claim must not attach");
    let error = format!(
        "Cannot listen on {}: the path exists and is not a socket; it was left unchanged",
        path.display()
    );
    assert_eq!(responses(&held), [refused(&error)]);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "kept");
    assert!(!dir.join("taken.log").exists(), "no seat was launched");
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

/// A process marked as a launched seat that was handed no listener refuses.
fn a_marked_seat_handed_no_listener_is_one_refused_line(scratch: &Scratch) {
    let dir = scratch.private_dir();
    let path = dir.join("unhanded.sock");
    let seat = command(&["ready", "--socket", path.to_str().unwrap()])
        .env(MARKER, "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!seat.status.success(), "{seat:?}");
    let printed = responses(&seat);
    assert_eq!(printed.len(), 1, "{printed:?}");
    assert_eq!(printed[0]["status"], "refused");
    let error = printed[0]["error"].as_str().unwrap();
    let handed = format!(
        "The seat was not handed a listening socket for {} (",
        path.display()
    );
    assert!(error.starts_with(&handed), "{error}");
    assert!(
        error.ends_with(&format!("); start it without {MARKER}.")),
        "{error}"
    );
    let _ = std::fs::remove_dir(&dir);
}

/// The defaults are what the games used before they moved here: Arkham, Netrunner and
/// Cuba Libre admitted within 120 seconds, and all four idled for 30 minutes.
fn the_defaults_are_the_games_own(_: &Scratch) {
    assert_eq!(ADMISSION, Duration::from_secs(120));
    assert_eq!(IDLE, Duration::from_secs(1_800));
}

/// Something whose drop is recorded, in order with the others.
struct Ends(&'static str, Arc<Mutex<Vec<&'static str>>>);

impl Drop for Ends {
    fn drop(&mut self) {
        self.1.lock().unwrap().push(self.0);
    }
}

/// Held by the app, so it drops with the app.
#[derive(Resource)]
struct InApp(#[expect(dead_code, reason = "held for its drop")] Ends);

/// The case's table, keeping something, and the record of what has dropped.
fn kept_table(case: Case) -> (Table<Empty, Ends>, Arc<Mutex<Vec<&'static str>>>) {
    let ended = Arc::new(Mutex::new(Vec::new()));
    let mut table = case.build().unwrap();
    table.app.insert_resource(InApp(Ends("app", ended.clone())));
    (table.keeping(Ends("kept", ended.clone())), ended)
}

/// What a table keeps outlives its app, and a test seats an agent with no process of
/// its own and no graphics adapter.
fn a_table_seated_in_process_keeps_what_outlives_its_app(_: &Scratch) {
    let (table, ended) = kept_table(Case::Ready);
    let mut seated = START.admit(table).unwrap_or_else(|error| panic!("{error}"));
    let ready = seated.seat.ready(&mut seated.app);
    assert_eq!(ready["status"], "ready");
    drop(seated);
    assert_eq!(*ended.lock().unwrap(), ["app", "kept"]);
}

/// A table that is not admitted still drops what it keeps after its app.
fn a_refused_table_drops_what_it_keeps_after_its_app(_: &Scratch) {
    let (table, ended) = kept_table(Case::Refused);
    assert_eq!(START.admit(table).err().as_deref(), Some(REFUSAL));
    assert_eq!(*ended.lock().unwrap(), ["app", "kept"]);
}

/// One test: its name and what it runs.
type Test = (&'static str, fn(&Scratch));

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|first| first == "game") {
        return game(&arguments[1..]);
    }
    let tests: [Test; 12] = [
        (
            "a_held_start_prints_the_launched_seats_ready_and_leaves_it_serving",
            a_held_start_prints_the_launched_seats_ready_and_leaves_it_serving,
        ),
        (
            "a_panic_before_observation_checks_still_quits_the_launched_seat",
            a_panic_before_observation_checks_still_quits_the_launched_seat,
        ),
        (
            "a_cleanup_failure_during_unwind_stays_bounded_reports_uncertainty_and_keeps_the_original_panic",
            a_cleanup_failure_during_unwind_stays_bounded_reports_uncertainty_and_keeps_the_original_panic,
        ),
        (
            "a_duplicate_start_refusal_leaves_the_original_seat_answering",
            a_duplicate_start_refusal_leaves_the_original_seat_answering,
        ),
        (
            "a_replaced_socket_survives_the_previous_owners_cleanup",
            a_replaced_socket_survives_the_previous_owners_cleanup,
        ),
        (
            "batch_form_answers_ready_first_and_then_its_input",
            batch_form_answers_ready_first_and_then_its_input,
        ),
        (
            "every_failure_before_ready_is_one_refused_line_in_both_forms",
            every_failure_before_ready_is_one_refused_line_in_both_forms,
        ),
        (
            "a_socket_that_cannot_be_claimed_is_one_refused_line",
            a_socket_that_cannot_be_claimed_is_one_refused_line,
        ),
        (
            "a_marked_seat_handed_no_listener_is_one_refused_line",
            a_marked_seat_handed_no_listener_is_one_refused_line,
        ),
        (
            "the_defaults_are_the_games_own",
            the_defaults_are_the_games_own,
        ),
        (
            "a_table_seated_in_process_keeps_what_outlives_its_app",
            a_table_seated_in_process_keeps_what_outlives_its_app,
        ),
        (
            "a_refused_table_drops_what_it_keeps_after_its_app",
            a_refused_table_drops_what_it_keeps_after_its_app,
        ),
    ];
    let filters: Vec<&str> = arguments
        .iter()
        .filter(|argument| !argument.starts_with('-'))
        .map(String::as_str)
        .collect();
    let chosen: Vec<&Test> = tests
        .iter()
        .filter(|(name, _)| filters.is_empty() || filters.iter().any(|f| name.contains(f)))
        .collect();
    if arguments.iter().any(|argument| argument == "--list") {
        for (name, _) in &chosen {
            println!("{name}: test");
        }
        return ExitCode::SUCCESS;
    }
    let scratch = Scratch::new();
    for (name, test) in &chosen {
        test(&scratch);
        println!("test {name} ... ok");
    }
    println!("test result: ok. {} passed", chosen.len());
    ExitCode::SUCCESS
}

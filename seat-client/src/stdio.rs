//! Live interactive client for an agent seat over standard input and output.
//!
//! Unlike [`crate::Connection`] (which sends one call to a held seat on a Unix socket
//! whose lifetime another process owns) and prewritten batch input (which closes standard
//! input before reading any answer), a [`Session`] owns the seat's child process across
//! successive turns: it spawns the caller's [`Command`] in its own Unix process group with
//! piped standard input and output and the caller's chosen standard error, waits for the
//! initial `ready` line, sends one request line and reads one answer line per call, and
//! ends cleanly with [`Session::quit`] or [`Session::wait_exit`], or signals the child's
//! process group and reaps the direct child on drop.
//!
//! Consumers own the command, the standard-error destination (typically a log file so
//! diagnostics stay on disk without pipe deadlock), deadlines and interrupt checks,
//! transcript recording, status and exit-code policy, and error wording. Every waiting call
//! runs the caller's `check` about twenty times a second and returns the caller's own error
//! unchanged. Every parsed protocol answer — including `refused`, `missed`, `skipped`,
//! `bye` and `exited` — is returned as [`Reply::Answer`] with its raw line and parsed JSON
//! before any consumer status check runs.
//!
//! Response lines have no size limit, and nothing bounds a write; a final line without a
//! trailing newline is accepted as it arrived. Cleanup closes standard input, signals the
//! unreaped child's Unix process group (`SIGTERM`, escalating to `SIGKILL` if the direct
//! child does not exit within a short grace period), and reaps the direct child within a
//! bounded deadline. Once the direct child has been reaped (including after a clean
//! [`Session::quit`] or [`Session::wait_exit`]), its process group is no longer signaled
//! so a reused PID is never signaled. When the direct child exits on its own during a
//! failed [`Session::open`] or an unanswered request, its process group is sent `SIGTERM`
//! before the direct child is reaped; a descendant that ignores `SIGTERM` after the direct
//! child has already exited, or that detached into a new session of its own, escapes that
//! cleanup, and no test holds otherwise.

use crate::{Answer, AskError, ParseAnswerError, RequestError, parse_answer};
use serde_json::Value;
use std::{
    error::Error,
    fmt,
    io::{self, ErrorKind, Read, Write},
    os::fd::AsRawFd,
    os::unix::process::CommandExt,
    process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};
use unfolded_seat_protocol::{Request, Status};

/// How often a call waiting on the seat wakes to run its caller's check.
const WAKE: Duration = Duration::from_millis(50);

/// How often a bounded exit wait polls `try_wait`.
const EXIT_POLL: Duration = Duration::from_millis(10);

/// How long to wait for a child that already closed standard output to finish exiting
/// naturally so its exit status and final standard-error flush are preserved.
const NATURAL_EXIT_GRACE: Duration = Duration::from_millis(500);

/// How long [`Drop`] waits after `SIGTERM` before sending `SIGKILL`.
const TERM_GRACE: Duration = Duration::from_secs(2);

/// How long [`Drop`] waits to reap the child after `SIGKILL`, bounding cleanup time.
const KILL_GRACE: Duration = Duration::from_secs(2);

/// One live agent-seat session over a child process's standard input and output.
///
/// Dropping a session whose direct child has not yet been reaped closes standard input,
/// signals the child's Unix process group (`SIGTERM`, escalating to `SIGKILL` if the
/// direct child does not exit within its grace period), and reaps the direct child within
/// a bounded deadline.
pub struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    pending: Vec<u8>,
    ready: Answer,
    reaped: bool,
}

/// What a single request on a live [`Session`] came to.
#[derive(Debug)]
pub enum Reply {
    /// The seat answered with a line carrying a status the protocol names (including
    /// `refused`, `missed`, `skipped`, `bye` and `exited`). The caller decides what each
    /// status means and may record [`Answer::line`] before checking it.
    Answer(Answer),
    /// The process ended or closed its pipe without answering this request.
    Ended(Ended),
}

/// How a live session ended at a single request without answering.
#[derive(Debug)]
pub enum Ended {
    /// Standard input could not be written, as when the child exited first.
    Closed(io::Error),
    /// Standard output closed without an answer line; holds the child's exit status if it
    /// had exited by then.
    Unanswered(Option<ExitStatus>),
}

impl fmt::Display for Ended {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed(error) => write!(formatter, "the seat closed its input: {error}"),
            Self::Unanswered(Some(status)) => {
                write!(formatter, "the seat exited without answering ({status})")
            }
            Self::Unanswered(None) => {
                formatter.write_str("the seat closed its output without answering")
            }
        }
    }
}

/// The result of a clean [`Session::quit`].
#[derive(Debug)]
pub struct Finished {
    /// The seat's `bye` answer, including its raw line.
    pub answer: Answer,
    /// The child process's exit status. The caller decides whether a non-zero status is
    /// an error.
    pub status: ExitStatus,
}

/// Why [`Session::open`] did not open a ready session. `E` is the caller's check's own
/// error. If a child process was spawned, its Unix process group is signaled (`SIGTERM`,
/// escalating to `SIGKILL` if the direct child stays alive past its grace period) and the
/// direct child is reaped within a bounded deadline before this error is returned.
#[derive(Debug)]
#[non_exhaustive]
pub enum OpenError<E> {
    /// The child command could not be spawned.
    Spawn(io::Error),
    /// The caller's check ended the wait for the start line, with its error.
    Stopped(E),
    /// Reading the start line failed.
    Unreadable(io::Error),
    /// The process closed standard output before printing a start line.
    Exited(Option<ExitStatus>),
    /// The start line is not JSON: the line, and why it does not parse.
    NotJson {
        line: String,
        error: serde_json::Error,
    },
    /// The start line is JSON with no status the protocol names.
    Unrecognised { line: String },
    /// The seat refused to start (`status` is [`Status::Refused`]).
    Refused(Answer),
    /// The seat printed another known status instead of [`Status::Ready`].
    Unexpected(Answer),
}

impl<E: fmt::Display> fmt::Display for OpenError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Spawn(error) => write!(formatter, "cannot start the seat: {error}"),
            Self::Stopped(error) => error.fmt(formatter),
            Self::Unreadable(_) => formatter.write_str("cannot read the seat's start line"),
            Self::Exited(Some(status)) => {
                write!(
                    formatter,
                    "the seat exited before becoming {} ({status})",
                    Status::Ready
                )
            }
            Self::Exited(None) => write!(
                formatter,
                "the seat closed its output before becoming {}",
                Status::Ready
            ),
            Self::NotJson { line, .. } => {
                write!(formatter, "the seat's start line is not JSON: {line}")
            }
            Self::Unrecognised { line } => {
                write!(
                    formatter,
                    "the seat's start line has no known status: {line}"
                )
            }
            Self::Refused(answer) => {
                if let Some(reason) = answer.response["error"].as_str() {
                    write!(formatter, "the seat refused to start: {reason}")
                } else {
                    write!(formatter, "the seat refused to start: {}", answer.line)
                }
            }
            Self::Unexpected(answer) => write!(
                formatter,
                "the seat started with {} instead of {}: {}",
                answer.status,
                Status::Ready,
                answer.line
            ),
        }
    }
}

/// The caller's own error is its own: as a source it is not named.
impl<E: fmt::Debug + fmt::Display> Error for OpenError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Spawn(error) => error.source(),
            Self::Unreadable(error) => Some(error),
            Self::NotJson { error, .. } => Some(error),
            Self::Stopped(_)
            | Self::Exited(_)
            | Self::Unrecognised { .. }
            | Self::Refused(_)
            | Self::Unexpected(_) => None,
        }
    }
}

/// Why [`Session::quit`] did not end cleanly. `E` is the caller's check's own error.
/// Before this error is returned, the child's Unix process group is signaled (`SIGTERM`,
/// escalating to `SIGKILL` if the direct child stays alive past its grace period) and the
/// direct child is reaped within a bounded deadline.
#[derive(Debug)]
#[non_exhaustive]
pub enum QuitError<E> {
    /// Sending `quit` or reading its answer failed.
    Request(RequestError<E>),
    /// The process ended without answering `quit`.
    Ended(Ended),
    /// The seat answered `quit` with a status other than [`Status::Bye`].
    Unexpected(Answer),
    /// The caller's check ended the wait for the process to exit, after `bye` arrived.
    Stopped { answer: Answer, error: E },
    /// Waiting on the child process failed, after `bye` arrived.
    Wait { answer: Answer, error: io::Error },
}

impl<E: fmt::Display> fmt::Display for QuitError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Request(error) => error.fmt(formatter),
            Self::Ended(ended) => ended.fmt(formatter),
            Self::Unexpected(answer) => write!(
                formatter,
                "the seat answered {} with {} instead of {}: {}",
                Request::Quit {},
                answer.status,
                Status::Bye,
                answer.line
            ),
            Self::Stopped { error, .. } => error.fmt(formatter),
            Self::Wait { error, .. } => write!(formatter, "cannot wait for the seat: {error}"),
        }
    }
}

/// The caller's own error is its own: as a source it is not named.
impl<E: fmt::Debug + fmt::Display> Error for QuitError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Request(error) => error.source(),
            Self::Wait { error, .. } => error.source(),
            Self::Ended(_) | Self::Unexpected(_) | Self::Stopped { .. } => None,
        }
    }
}

/// Why [`Session::wait_exit`] did not observe the child's exit. `E` is the caller's
/// check's own error. Before this error is returned, the child's Unix process group is
/// signaled (`SIGTERM`, escalating to `SIGKILL` if the direct child stays alive past its
/// grace period) and the direct child is reaped within a bounded deadline.
#[derive(Debug)]
#[non_exhaustive]
pub enum WaitError<E> {
    /// The caller's check ended the wait for the process to exit.
    Stopped(E),
    /// Waiting on the child process failed.
    Wait(io::Error),
}

impl<E: fmt::Display> fmt::Display for WaitError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stopped(error) => error.fmt(formatter),
            Self::Wait(error) => write!(formatter, "cannot wait for the seat: {error}"),
        }
    }
}

/// The caller's own error is its own: as a source it is not named.
impl<E: fmt::Debug + fmt::Display> Error for WaitError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Wait(error) => error.source(),
            Self::Stopped(_) => None,
        }
    }
}

/// Why reading one line from the child's standard output failed.
enum ReadError<E> {
    Stopped(E),
    Unreadable(io::Error),
}

impl Session {
    /// Spawn `command` in its own Unix process group with piped standard input and output
    /// and `stderr` as its standard error, then wait for its [`Status::Ready`] line.
    ///
    /// Pass a log [`std::fs::File`], [`Stdio::null`] or [`Stdio::inherit`] for `stderr`;
    /// do not pass [`Stdio::piped`], since nothing reads it. Taking `command` by value
    /// drops the parent's copy of `stderr` as soon as the child starts.
    ///
    /// While nothing arrives on standard output, `check` runs about twenty times a second,
    /// and its error ends the wait, signals the child's process group, and reaps the
    /// direct child.
    pub fn open<E>(
        mut command: Command,
        stderr: impl Into<Stdio>,
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<Self, OpenError<E>> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .process_group(0);
        let mut child = command.spawn().map_err(OpenError::Spawn)?;
        drop(command);
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| OpenError::Spawn(io::Error::other("child stdin was not piped")))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| OpenError::Spawn(io::Error::other("child stdout was not piped")))?;

        // Wrap in `Session` immediately so every early return signals the process group
        // and reaps the direct child on drop.
        let mut session = Self {
            child,
            stdin: Some(stdin),
            stdout,
            pending: Vec::new(),
            ready: Answer {
                status: Status::Ready,
                response: Value::Null,
                line: String::new(),
            },
            reaped: false,
        };

        let raw = match session.read_line(&mut check) {
            Ok(Some(line)) => line,
            Ok(None) => {
                session.stdin.take();
                let status = session.reap_after_natural_exit(NATURAL_EXIT_GRACE);
                return Err(OpenError::Exited(status));
            }
            Err(ReadError::Stopped(error)) => return Err(OpenError::Stopped(error)),
            Err(ReadError::Unreadable(error)) => return Err(OpenError::Unreadable(error)),
        };

        let open_err = match parse_answer(&raw) {
            Ok(answer) if answer.status == Status::Ready => {
                session.ready = answer;
                return Ok(session);
            }
            Ok(answer) if answer.status == Status::Refused => OpenError::Refused(answer),
            Ok(answer) => OpenError::Unexpected(answer),
            Err(ParseAnswerError::NotJson { line, error }) => OpenError::NotJson { line, error },
            Err(ParseAnswerError::Unrecognised { line }) => OpenError::Unrecognised { line },
        };
        session.wait_natural_exit_before_drop();
        Err(open_err)
    }

    /// The [`Status::Ready`] answer the seat printed when the session opened.
    pub fn ready(&self) -> &Answer {
        &self.ready
    }

    /// The child process's identifier, which is also its Unix process group.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Send one protocol request on this open session and read its answer.
    ///
    /// While the seat says nothing, `check` runs about twenty times a second, and its
    /// error ends the wait. Every response carrying a status the protocol names is
    /// returned as [`Reply::Answer`] without imposing consumer status assertions.
    pub fn request<E>(
        &mut self,
        request: &Request,
        check: impl FnMut() -> Result<(), E>,
    ) -> Result<Reply, RequestError<E>> {
        self.request_line(&request.to_string(), check)
    }

    /// Send one raw JSON request line (given without its line ending) and read its parsed
    /// seat answer.
    pub fn request_line<E>(
        &mut self,
        request: &str,
        check: impl FnMut() -> Result<(), E>,
    ) -> Result<Reply, RequestError<E>> {
        let raw = match self.ask(request, check) {
            Ok(Some(line)) => line,
            Ok(None) => {
                let status = self.reap_after_natural_exit(NATURAL_EXIT_GRACE);
                return Ok(Reply::Ended(Ended::Unanswered(status)));
            }
            Err(AskError::Unwritable(error)) => return Ok(Reply::Ended(Ended::Closed(error))),
            Err(AskError::Stopped(error)) => return Err(RequestError::Stopped(error)),
            Err(AskError::Unreadable(error)) => return Err(RequestError::Unreadable(error)),
        };
        let answer =
            parse_answer(&raw).map_err(|error| error.into_request_error(request.to_owned()))?;
        Ok(Reply::Answer(answer))
    }

    /// Send one raw line (given without its line ending) and read one raw line back, as it
    /// arrived; `None` when standard output closed without one. While nothing arrives,
    /// `check` runs about twenty times a second, and its error ends the wait.
    fn ask<E>(
        &mut self,
        request: &str,
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<Option<Vec<u8>>, AskError<E>> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(AskError::Unwritable(io::Error::new(
                ErrorKind::BrokenPipe,
                "seat input is already closed",
            )));
        };
        if let Err(error) = stdin
            .write_all(format!("{request}\n").as_bytes())
            .and_then(|()| stdin.flush())
        {
            return Err(AskError::Unwritable(error));
        }
        match self.read_line(&mut check) {
            Ok(line) => Ok(line),
            Err(ReadError::Stopped(error)) => Err(AskError::Stopped(error)),
            Err(ReadError::Unreadable(error)) => Err(AskError::Unreadable(error)),
        }
    }

    /// End the session cleanly: send [`Request::Quit`], expect [`Status::Bye`], close
    /// standard input and wait for the child process to exit while `check` runs about
    /// twenty times a second.
    ///
    /// On any error, the child's Unix process group is signaled (`SIGTERM`, escalating to
    /// `SIGKILL` if the direct child stays alive past its grace period) and the direct
    /// child is reaped within a bounded deadline before returning.
    pub fn quit<E>(
        mut self,
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<Finished, QuitError<E>> {
        let answer = match self
            .request(&Request::Quit {}, &mut check)
            .map_err(QuitError::Request)?
        {
            Reply::Answer(answer) if answer.status == Status::Bye => answer,
            Reply::Answer(answer) => return Err(QuitError::Unexpected(answer)),
            Reply::Ended(ended) => return Err(QuitError::Ended(ended)),
        };
        match self.wait_exit_inner(&mut check) {
            Ok(status) => Ok(Finished { answer, status }),
            Err(WaitError::Stopped(error)) => Err(QuitError::Stopped { answer, error }),
            Err(WaitError::Wait(error)) => Err(QuitError::Wait { answer, error }),
        }
    }

    /// Close standard input and wait for the child process to exit while `check` runs
    /// about twenty times a second. Use this after sending [`Request::Quit`] through
    /// [`Session::request`] when a caller needs its own separate wait check or wants to
    /// record the `bye` answer before waiting for exit.
    ///
    /// On any error, the child's Unix process group is signaled (`SIGTERM`, escalating to
    /// `SIGKILL` if the direct child stays alive past its grace period) and the direct
    /// child is reaped within a bounded deadline before returning.
    pub fn wait_exit<E>(
        mut self,
        mut check: impl FnMut() -> Result<(), E>,
    ) -> Result<ExitStatus, WaitError<E>> {
        self.wait_exit_inner(&mut check)
    }

    fn wait_exit_inner<E>(
        &mut self,
        check: &mut impl FnMut() -> Result<(), E>,
    ) -> Result<ExitStatus, WaitError<E>> {
        self.stdin.take();
        let mut next_check = Instant::now() + WAKE;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.reaped = true;
                    return Ok(status);
                }
                Ok(None) => {
                    let now = Instant::now();
                    if now >= next_check {
                        check().map_err(WaitError::Stopped)?;
                        next_check = Instant::now() + WAKE;
                    }
                    thread::sleep(EXIT_POLL);
                }
                Err(error) => return Err(WaitError::Wait(error)),
            }
        }
    }

    /// Read one raw line (ending at `\n`, or the remaining bytes at EOF). Wakes about
    /// twenty times a second while nothing arrives to run `check`.
    fn read_line<E>(
        &mut self,
        check: &mut impl FnMut() -> Result<(), E>,
    ) -> Result<Option<Vec<u8>>, ReadError<E>> {
        loop {
            if let Some(newline) = self.pending.iter().position(|&byte| byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=newline).collect();
                return Ok(Some(line));
            }
            match poll_readable(&self.stdout, WAKE) {
                Ok(true) => {
                    let mut chunk = [0u8; 4096];
                    match self.stdout.read(&mut chunk) {
                        Ok(0) => {
                            if self.pending.is_empty() {
                                return Ok(None);
                            }
                            return Ok(Some(std::mem::take(&mut self.pending)));
                        }
                        Ok(read) => self.pending.extend_from_slice(&chunk[..read]),
                        Err(error) if error.kind() == ErrorKind::Interrupted => {
                            check().map_err(ReadError::Stopped)?;
                        }
                        Err(error) => return Err(ReadError::Unreadable(error)),
                    }
                }
                Ok(false) => {
                    check().map_err(ReadError::Stopped)?;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {
                    check().map_err(ReadError::Stopped)?;
                }
                Err(error) => return Err(ReadError::Unreadable(error)),
            }
        }
    }

    /// Close standard input and give the child a brief grace period to flush stderr and
    /// exit naturally without reaping it, so [`Drop`] still signals its process group
    /// before reaping the direct child.
    fn wait_natural_exit_before_drop(&mut self) {
        self.stdin.take();
        let _ = self.wait_exited_unreaped(NATURAL_EXIT_GRACE);
    }

    /// Poll until the direct child has exited without reaping it, up to `grace`.
    /// Leaving the child unreaped keeps its PID pinned so the caller can safely signal
    /// its process group before reaping.
    fn wait_exited_unreaped(&self, grace: Duration) -> bool {
        if self.reaped {
            return false;
        }
        let pid = libc::id_t::from(self.child.id());
        let deadline = Instant::now() + grace;
        loop {
            // SAFETY: `siginfo_t` is a C POD struct; zeroing it before `waitid(..., WNOHANG)`
            // is required by POSIX so `si_signo == 0` unambiguously means no waitable child.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: `info` points to a valid `siginfo_t` for the duration of the call, and
            // `pid` is our unreaped child's PID.
            let rc = unsafe {
                libc::waitid(
                    libc::P_PID,
                    pid,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            if rc == 0 {
                if info.si_signo == libc::SIGCHLD {
                    return true;
                }
            } else if io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            } else {
                return false;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(EXIT_POLL);
        }
    }

    /// Wait up to `grace` for the direct child to exit naturally. If it exits in time,
    /// signal its process group with `SIGTERM` while the child is still unreaped (so its
    /// PID cannot be reused) and then reap the direct child to preserve its natural exit
    /// status. If it stays alive past `grace`, leave it unreaped for [`Drop`].
    fn reap_after_natural_exit(&mut self, grace: Duration) -> Option<ExitStatus> {
        if !self.wait_exited_unreaped(grace) {
            return None;
        }
        self.signal_group(libc::SIGTERM);
        match self.child.try_wait() {
            Ok(Some(status)) => {
                self.reaped = true;
                Some(status)
            }
            Ok(None) | Err(_) => None,
        }
    }

    fn wait_bounded(&mut self, grace: Duration) -> Option<ExitStatus> {
        if self.reaped {
            return None;
        }
        let deadline = Instant::now() + grace;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    self.reaped = true;
                    return Some(status);
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    thread::sleep(EXIT_POLL);
                }
                Err(_) => return None,
            }
        }
    }

    fn signal_group(&self, signal: i32) {
        if self.reaped {
            return;
        }
        // While unreaped, the child's PID cannot be reused and `-pid` names its process
        // group. Guarding `pgid > 1` guarantees `-pgid` is never `0` or `-1`.
        let Ok(pgid) = libc::pid_t::try_from(self.child.id()) else {
            return;
        };
        if pgid <= 1 {
            return;
        }
        // SAFETY: `-pgid` is strictly less than `-1` and names the unreaped child's own
        // process group created by `process_group(0)`.
        let _ = unsafe { libc::kill(-pgid, signal) };
    }

    fn cleanup(&mut self) {
        if self.reaped {
            return;
        }
        self.stdin.take();
        self.signal_group(libc::SIGTERM);
        if self.wait_bounded(TERM_GRACE).is_some() {
            return;
        }
        self.signal_group(libc::SIGKILL);
        let _ = self.wait_bounded(KILL_GRACE);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cleanup();
    }
}

/// Wait up to `timeout` for `stdout` to become readable or reach EOF/error.
fn poll_readable(stdout: &ChildStdout, timeout: Duration) -> io::Result<bool> {
    let timeout_ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
    let mut fd = libc::pollfd {
        fd: stdout.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `fd` points to a single valid `libc::pollfd` for the duration of the call.
    let ready = unsafe { libc::poll(&mut fd, 1, timeout_ms) };
    if ready < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ready > 0)
}

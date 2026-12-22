//! Plant a fault, run a check and put the code back, to show that the check fails when the
//! behaviour it guards is broken. `ABOUT`, which `plant-fault --help` prints, describes
//! what the command does and refuses.
//!
//! A game runs it from the revision it pins, in a tool of its own that hands [`run_from`]
//! its command line. `run_from` installs this crate's interrupt handler, so the files are
//! restored when the tool is interrupted.
//!
//! What it leaves to the game: which check it runs and through which wrapper, which files
//! it lets a fault be planted in, whether a checkout with changes is refused, whether a
//! check that leaves a change of its own is an error, where receipts are kept, and which
//! of its standards ask for a planted fault. A script of the game's that starts the tool
//! passes on an interrupt, a hang-up or a termination signal it receives and waits for
//! the tool: one that ends alone returns to its caller while the fault is still planted.
//!
//! What no test holds: the refusal of a file whose modification time cannot be set, and
//! a restore that gives a file its bytes back without that time. Each needs a file that
//! another user owns.

use crate::process::{self, Completion, OwnedChild};
use anyhow::{Context, Result, bail, ensure};
use clap::{Arg, ArgAction, ArgMatches, value_parser};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{ErrorKind, PipeReader, Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, SystemTime},
};

const NAME: &str = "plant-fault";

/// The exit statuses `ABOUT` gives.
const CAUGHT: u8 = 0;
const MISSED: u8 = 1;
const NO_VERDICT: u8 = 2;
const INTERRUPTED: u8 = 130;

/// How many characters are shown of a log's error line, and of the `first panic: ` line with
/// that label included; and how many error lines are shown.
const LINE_SHOWN: usize = 300;
const ERRORS_SHOWN: usize = 3;

/// What `--help` prints above the options.
const ABOUT: &str = "\
Plant a fault, run a check and put the code back.

It replaces text in one or more files, runs COMMAND, and restores every file byte for
byte. A check that fails with the fault planted has caught it. A check that passes has
missed it, so it cannot see that change.

Every text is literal, never a pattern, and may hold newlines. An edit is refused, before
anything is written or run, when its old text is empty or equal to its new text, when it
does not occur exactly the stated number of times, when its new text would leave the old
text in the file, or when its file is missing or cannot be written. Several edits apply
in the order given, each to the file as the earlier ones left it.

COMMAND first runs on the unchanged code, and must pass there: a check that already
fails shows nothing, and nothing is planted. Nothing is planted either when that run
changed a file an edit names. COMMAND reads no standard input.

A COMMAND in which sh, bash, dash or zsh is given a script with -c is refused when the
script holds a | that is not half of || and nowhere says pipefail, because a pipe's
status is its last command's, so a failing check would read as passing. The script is
not parsed: a | inside a quoted text counts too, and `set -o pipefail;` at its start
settles either.

While COMMAND runs with the fault planted, each file's original is kept in a temporary
file that the command names, so a killed run can be put back by hand. Every file is
restored however COMMAND ends, an interrupt included, with a modification time later
than the end of that run, so that a build that follows does not reuse the faulted one.
COMMAND runs in a process group of its own, which is ended with it.

The verdict is COMMAND's exit status and nothing else. Beside a caught fault the command
names each test that COMMAND's output marks FAILED as Rust's tests do, in their usual
format or their terse one, and the first panic with its place and the start of its
message. When the output names neither, it shows the output's first three lines that begin
with error: or error[, each cut to 300 characters: a build that fails says why in such a
line, and a shell check can. When there is none, it says so. Read the output to see that
the check failed at the assertion it claims. With --require-failed-test, a failed COMMAND
whose output names no failed test gives no verdict; when it names no panic either, the
command shows those lines or says that there is none, as beside a caught fault.

Without --receipt, COMMAND's standard output and standard error are passed on to this
command's own. With it, they go together to PATH.first.log for the run on the unchanged
code and to PATH.log for the run with the fault planted, and PATH records the directory;
the Git revision there, and whether the checkout had changes; when the probe started;
each edit, with how often its old and new text occurred before and after, the lines the
old text started on, and both texts; the command; the first run; the exit status and the
log's last 40 lines; the restore; the failed tests, the first panic and any error lines
shown for want of both; and the verdict.
A receipt is written once every edit has applied, so a refusal before that leaves none;
a first run that fails leaves PATH.first.log, which shows why. A PATH, PATH.log or
PATH.first.log that exists is refused.

Exit status: 0 when the fault is caught, 1 when it is missed, 2 when there is no
verdict: a refusal, a COMMAND that could not be started or that exited 126 or 127, or a
file that was not restored. 130 when an interrupt, a hang-up or a termination signal
stopped it, once every file is restored.";

/// One replacement in one file.
struct Edit {
    file: PathBuf,
    old: Vec<u8>,
    new: Vec<u8>,
    /// How many times `old` must occur. Every occurrence is replaced.
    times: usize,
    /// `old` and `new` are each one whole line, without its line ending.
    whole_line: bool,
}

/// A fault to plant and the check to run on it.
struct Probe {
    edits: Vec<Edit>,
    /// The check: a program and its arguments.
    command: Vec<OsString>,
    /// Give no verdict for a check that failed without its output naming a failed test.
    require_failed_test: bool,
    /// Where to write the receipt. The check's output goes beside it and nowhere else.
    receipt: Option<PathBuf>,
}

fn command() -> clap::Command {
    let edit = |name: &'static str, values: [&'static str; 3], help: &'static str| {
        Arg::new(name)
            .long(name)
            .num_args(3)
            .value_names(values)
            .action(ArgAction::Append)
            .allow_hyphen_values(true)
            .value_parser(value_parser!(OsString))
            .help(help)
    };
    clap::Command::new(NAME)
        .about("Plant a fault, run a check and put the code back.")
        .long_about(ABOUT)
        .arg(edit(
            "edit",
            ["FILE", "OLD", "NEW"],
            "Replace OLD, which must occur in FILE once, with NEW",
        ))
        .arg(
            Arg::new("edit-times")
                .long("edit-times")
                .num_args(4)
                .value_names(["FILE", "TIMES", "OLD", "NEW"])
                .action(ArgAction::Append)
                .allow_hyphen_values(true)
                .value_parser(value_parser!(OsString))
                .help("Replace OLD, which must occur in FILE exactly TIMES times, with NEW"),
        )
        .arg(edit(
            "edit-line",
            ["FILE", "LINE", "NEW"],
            "Replace the whole line LINE, which must be one line of FILE, with the line NEW",
        ))
        .arg(
            Arg::new("require-failed-test")
                .long("require-failed-test")
                .action(ArgAction::SetTrue)
                .help("Give no verdict when COMMAND fails and its output names no failed test"),
        )
        .arg(
            Arg::new("receipt")
                .long("receipt")
                .value_name("PATH")
                .value_parser(value_parser!(PathBuf))
                .help("Write a receipt to PATH, and COMMAND's output to PATH.log"),
        )
        .arg(
            Arg::new("command")
                .value_name("COMMAND")
                .num_args(1..)
                .required(true)
                .last(true)
                .value_parser(value_parser!(OsString))
                .help("The check, a program and its arguments, after --"),
        )
}

/// Each occurrence of the option `id`, with the place of its first value on the command line.
fn occurrences(matches: &ArgMatches, id: &str, values: usize) -> Vec<(usize, Vec<OsString>)> {
    let Some(found) = matches.get_occurrences::<OsString>(id) else {
        return Vec::new();
    };
    let places: Vec<usize> = matches.indices_of(id).into_iter().flatten().collect();
    found
        .enumerate()
        .map(|(occurrence, group)| (places[occurrence * values], group.cloned().collect()))
        .collect()
}

fn probe(matches: &ArgMatches) -> Result<Probe> {
    let mut edits = Vec::new();
    let edit = |file: &OsString, times: usize, old: &OsString, new: &OsString, whole_line| Edit {
        file: PathBuf::from(file),
        old: old.clone().into_vec(),
        new: new.clone().into_vec(),
        times,
        whole_line,
    };
    for (place, values) in occurrences(matches, "edit", 3) {
        edits.push((place, edit(&values[0], 1, &values[1], &values[2], false)));
    }
    for (place, values) in occurrences(matches, "edit-line", 3) {
        edits.push((place, edit(&values[0], 1, &values[1], &values[2], true)));
    }
    for (place, values) in occurrences(matches, "edit-times", 4) {
        let times = values[1]
            .to_str()
            .and_then(|times| times.parse().ok())
            .with_context(|| format!("TIMES is {:?}, not a number", values[1]))?;
        edits.push((
            place,
            edit(&values[0], times, &values[2], &values[3], false),
        ));
    }
    edits.sort_by_key(|(place, _)| *place);
    Ok(Probe {
        edits: edits.into_iter().map(|(_, edit)| edit).collect(),
        command: matches
            .get_many::<OsString>("command")
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        require_failed_test: matches.get_flag("require-failed-test"),
        receipt: matches.get_one::<PathBuf>("receipt").cloned(),
    })
}

/// Run the command line `args`, which includes `argv[0]`, and return the exit status.
///
/// It installs the process's interrupt handler, as [`crate::run_cli`] does, so a process
/// calls one of the two, and once.
pub fn run_from(args: impl IntoIterator<Item = OsString>) -> u8 {
    let matches = match command().try_get_matches_from(args) {
        Ok(matches) => matches,
        Err(error) => {
            let code = error.exit_code() as u8;
            let _ = error.print();
            return code;
        }
    };
    match probe(&matches) {
        Ok(probe) => run(probe),
        Err(error) => {
            eprintln!("{NAME}: {error:#}");
            NO_VERDICT
        }
    }
}

/// Plant the fault, run the check, restore the files, and return the exit status that
/// `ABOUT` describes. The verdict and every refusal are printed to standard error.
fn run(probe: Probe) -> u8 {
    match process::install_interrupt_handler().and_then(|()| carry_out(&probe)) {
        Ok(code) => code,
        Err(error) => {
            if process::interrupted() && error.downcast_ref::<NotRestored>().is_none() {
                eprintln!("{NAME}: interrupted: no verdict");
                INTERRUPTED
            } else {
                eprintln!("{NAME}: no verdict: {error:#}");
                NO_VERDICT
            }
        }
    }
}

/// One file as it is, and as it will be with the fault planted.
struct FilePlan {
    shown: PathBuf,
    path: PathBuf,
    original: Vec<u8>,
    faulted: Vec<u8>,
}

/// The line, counted from 1, on which each occurrence of `sought` in `text` starts:
/// whole lines, or text that does not overlap.
fn lines_of(text: &[u8], sought: &[u8], whole_line: bool) -> Vec<usize> {
    if whole_line {
        return text
            .split(|byte| *byte == b'\n')
            .enumerate()
            .filter(|(_, line)| *line == sought)
            .map(|(index, _)| index + 1)
            .collect();
    }
    let mut lines = Vec::new();
    if sought.is_empty() {
        return lines;
    }
    let (mut at, mut line) = (0, 1);
    while at + sought.len() <= text.len() {
        if text[at..].starts_with(sought) {
            lines.push(line);
            line += sought.iter().filter(|byte| **byte == b'\n').count();
            at += sought.len();
        } else {
            line += usize::from(text[at] == b'\n');
            at += 1;
        }
    }
    lines
}

fn replaced(text: &[u8], edit: &Edit) -> Vec<u8> {
    if edit.whole_line {
        let lines: Vec<&[u8]> = text
            .split(|byte| *byte == b'\n')
            .map(|line| {
                if line == edit.old {
                    &edit.new[..]
                } else {
                    line
                }
            })
            .collect();
        return lines.join(&b'\n');
    }
    let mut result = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if text[at..].starts_with(&edit.old) {
            result.extend_from_slice(&edit.new);
            at += edit.old.len();
        } else {
            result.push(text[at]);
            at += 1;
        }
    }
    result
}

/// Read every file and work out what each edit makes of it, writing nothing. The second
/// value is the receipt's account of the edits.
fn plan(edits: &[Edit]) -> Result<(Vec<FilePlan>, Vec<u8>)> {
    ensure!(!edits.is_empty(), "refused: no edit was given");
    let mut planned: Vec<FilePlan> = Vec::new();
    let mut account = Vec::new();
    for (number, edit) in edits.iter().enumerate() {
        let number = number + 1;
        let shown = edit.file.display();
        ensure!(
            !edit.old.is_empty(),
            "refused: edit {number}: the old text is empty"
        );
        ensure!(
            edit.old != edit.new,
            "refused: edit {number}: the new text is the old text"
        );
        ensure!(
            edit.times > 0,
            "refused: edit {number}: the old text must occur at least once"
        );
        ensure!(
            !edit.whole_line || !(edit.old.contains(&b'\n') || edit.new.contains(&b'\n')),
            "refused: edit {number}: a whole line and its replacement are one line each"
        );
        let path = fs::canonicalize(&edit.file)
            .with_context(|| format!("refused: edit {number}: no file {shown}"))?;
        let place = match planned.iter().position(|file| file.path == path) {
            Some(place) => place,
            None => {
                ensure!(
                    path.is_file(),
                    "refused: edit {number}: {shown} is not a file"
                );
                // The restore sets a modification time, which only a file's owner may.
                File::options()
                    .write(true)
                    .open(&path)
                    .and_then(|file| file.set_modified(file.metadata()?.modified()?))
                    .with_context(|| {
                        format!(
                            "refused: edit {number}: {shown} cannot be written, or its \
                             modification time cannot be set"
                        )
                    })?;
                let original = fs::read(&path)
                    .with_context(|| format!("refused: edit {number}: {shown} cannot be read"))?;
                planned.push(FilePlan {
                    shown: edit.file.clone(),
                    path,
                    faulted: original.clone(),
                    original,
                });
                planned.len() - 1
            }
        };
        let file = &mut planned[place];
        let count = |text: &[u8], sought: &[u8]| lines_of(text, sought, edit.whole_line).len();
        let places = lines_of(&file.faulted, &edit.old, edit.whole_line);
        let (found, new_before) = (places.len(), count(&file.faulted, &edit.new));
        let what = if edit.whole_line { "line" } else { "text" };
        ensure!(
            found == edit.times,
            "refused: edit {number}: the old {what} occurs {found} times in {shown}, not {}",
            edit.times
        );
        file.faulted = replaced(&file.faulted, edit);
        let (left, new_after) = (
            count(&file.faulted, &edit.old),
            count(&file.faulted, &edit.new),
        );
        ensure!(
            left == 0,
            "refused: edit {number}: the new {what} leaves the old one in {shown} {left} times, \
             so its count cannot show that the edit applied"
        );
        let whole_line = if edit.whole_line { " (whole line)" } else { "" };
        let places: Vec<String> = places.iter().map(usize::to_string).collect();
        account.extend_from_slice(
            format!(
                "edit {number}{whole_line}: {}: OLD {found} -> {left}, NEW {new_before} -> \
                 {new_after}, at line {}\n",
                file.path.display(),
                places.join(", ")
            )
            .as_bytes(),
        );
        for (mark, text) in [(b'-', &edit.old), (b'+', &edit.new)] {
            for line in text.split(|byte| *byte == b'\n') {
                account.push(mark);
                account.extend_from_slice(line);
                account.push(b'\n');
            }
        }
    }
    Ok((planned, account))
}

/// Whether `command` hands a shell a script that may pipe without `pipefail`: `sh`,
/// `bash`, `dash` or `zsh`, then its options, one of them a group of letters holding
/// `c`, then a script with a `|` that is not half of `||`, where neither the script nor
/// an option says `pipefail`. A `|` inside a quoted text counts too: the script is not
/// parsed.
fn hides_a_status(command: &[OsString]) -> bool {
    let shell = |word: &OsStr| {
        let name = Path::new(word).file_name().map(OsStr::as_bytes);
        [&b"sh"[..], b"bash", b"dash", b"zsh"]
            .iter()
            .any(|shell| name == Some(shell))
    };
    let pipes = |script: &[u8]| {
        (0..script.len()).any(|at| {
            script[at] == b'|'
                && (at == 0 || script[at - 1] != b'|')
                && script.get(at + 1) != Some(&b'|')
        })
    };
    let says_pipefail =
        |word: &OsString| word.as_bytes().windows(8).any(|part| part == b"pipefail");
    (0..command.len())
        .filter(|at| shell(&command[*at]))
        .any(|at| {
            let words = &command[at + 1..];
            script_after_options(words).is_some_and(|script| {
                pipes(words[script].as_bytes()) && !words[..=script].iter().any(says_pipefail)
            })
        })
}

/// Where a shell's script stands among the `words` after the shell's name, when its
/// options ask for one with `c`. The options end at `--`, at `-` or at the first word
/// that starts with neither `-` nor `+`. A group that ends in `o` or `O` takes the next
/// word as its value, as `--rcfile` and `--init-file` do.
fn script_after_options(words: &[OsString]) -> Option<usize> {
    let mut takes_a_script = false;
    let mut at = 0;
    while let Some(word) = words.get(at).map(|word| word.as_bytes()) {
        at += 1;
        match word {
            b"--" | b"-" => break,
            b"--rcfile" | b"--init-file" => at += 1,
            [b'-', b'-', ..] => {}
            [sign @ (b'-' | b'+'), letters @ ..] if !letters.is_empty() => {
                takes_a_script |= *sign == b'-' && letters.contains(&b'c');
                if matches!(letters.last(), Some(b'o' | b'O')) {
                    at += 1;
                }
            }
            _ => {
                at -= 1;
                break;
            }
        }
    }
    (takes_a_script && at < words.len()).then_some(at)
}

/// The files with the fault planted, and a copy of each one's original outside it.
/// Dropping it restores them if nothing else has.
struct Planted<'a> {
    files: &'a [FilePlan],
    /// One for each file planted so far, until that file is restored.
    copies: Vec<Option<tempfile::NamedTempFile>>,
    restored: bool,
}

/// Write `bytes` to `path`, with a modification time later than `after`.
fn write_now(path: &Path, bytes: &[u8], after: SystemTime) -> Result<()> {
    fs::write(path, bytes)?;
    // The kernel stamps a write from a coarse clock, which can read earlier than a time
    // already taken from the fine one.
    let now = SystemTime::now().max(after + Duration::from_nanos(1));
    File::options().write(true).open(path)?.set_modified(now)?;
    Ok(())
}

impl<'a> Planted<'a> {
    fn plant(files: &'a [FilePlan]) -> Result<Self> {
        let mut planted = Self {
            files,
            copies: Vec::new(),
            restored: false,
        };
        // Every file is looked at before any is written, so a refusal plants nothing.
        for file in files {
            ensure!(
                fs::read(&file.path).is_ok_and(|bytes| bytes == file.original),
                "refused: {} changed while the check ran on the unchanged code",
                file.shown.display()
            );
        }
        for file in files {
            let shown = file.shown.display();
            let mut copy = tempfile::NamedTempFile::new()?;
            copy.write_all(&file.original)?;
            copy.as_file().sync_all()?;
            eprintln!(
                "{NAME}: the original of {shown} is kept in {} until it is restored",
                copy.path().display()
            );
            planted.copies.push(Some(copy));
            write_now(&file.path, &file.faulted, SystemTime::UNIX_EPOCH)
                .with_context(|| format!("the fault could not be planted in {shown}"))?;
            ensure!(
                fs::read(&file.path).is_ok_and(|bytes| bytes == file.faulted),
                "the fault did not land in {shown}"
            );
        }
        Ok(planted)
    }

    /// Give every planted file its original bytes and a modification time later than
    /// `ended`.
    fn restore(&mut self, ended: SystemTime) -> std::result::Result<(), NotRestored> {
        self.restored = true;
        let mut failures = Vec::new();
        for (file, copy) in self.files.iter().zip(&mut self.copies) {
            let shown = file.shown.display();
            let written = write_now(&file.path, &file.original, ended);
            let restored = fs::read(&file.path).is_ok_and(|bytes| bytes == file.original);
            match (restored, written) {
                (true, Ok(())) => {}
                (true, Err(error)) => failures.push(format!(
                    "{shown} has its original bytes, but its modification time could not be \
                     set, so a build may reuse the faulted one: {error}"
                )),
                (false, _) => {
                    let copy = match copy.take().map(tempfile::NamedTempFile::keep) {
                        Some(Ok((_, path))) => format!("its original is in {}", path.display()),
                        _ => "its original could not be kept".to_owned(),
                    };
                    failures.push(format!("{shown} was not restored; {copy}"));
                }
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(NotRestored(failures.join("; ")))
        }
    }
}

impl Drop for Planted<'_> {
    fn drop(&mut self) {
        if self.restored {
            return;
        }
        match self.restore(SystemTime::now()) {
            Ok(()) => eprintln!("{NAME}: every file is restored"),
            Err(error) => eprintln!("{NAME}: {error}"),
        }
    }
}

/// How one run of the check ended.
enum Ended {
    Exited(ExitStatus),
    NotStarted(std::io::Error),
}

/// Where one run of the check writes its standard output and standard error.
enum Output<'a> {
    /// Where this process writes its own.
    Inherited,
    /// To a new file, and nowhere else.
    Logged(&'a Path),
    /// To a file, and on to this process's standard output and standard error as they come.
    LoggedAndPassedOn(&'a Path),
}

/// Copy what `from` gives to `log` and to `passed_on`, until every writer has closed it.
fn copy_to_both(
    mut from: PipeReader,
    mut log: File,
    mut passed_on: impl Write,
) -> std::io::Result<()> {
    let mut buffer = [0; 8192];
    loop {
        let count = match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        log.write_all(&buffer[..count])?;
        // A reader that has gone away must not stop the log.
        let _ = passed_on.write_all(&buffer[..count]);
        let _ = passed_on.flush();
    }
}

fn run_check(command: &[OsString], output: Output) -> Result<Ended> {
    let mut child = Command::new(&command[0]);
    // The check runs in a process group of its own, which may not read the terminal.
    child.args(&command[1..]).stdin(Stdio::null());
    let (copied, copying) = mpsc::channel();
    let mut copies = 0;
    match output {
        Output::Inherited => {}
        Output::Logged(path) => {
            let log = File::create_new(path)
                .with_context(|| format!("cannot write {}", path.display()))?;
            child.stdout(log.try_clone()?).stderr(log);
        }
        Output::LoggedAndPassedOn(path) => {
            // Both copies write through one open file, so each chunk lands after the last.
            let log =
                File::create(path).with_context(|| format!("cannot write {}", path.display()))?;
            let (output, check_output) = std::io::pipe()?;
            let (errors, check_errors) = std::io::pipe()?;
            child.stdout(check_output).stderr(check_errors);
            let (errors_log, errors_copied) = (log.try_clone()?, copied.clone());
            thread::spawn(move || copied.send(copy_to_both(output, log, std::io::stdout())));
            thread::spawn(move || {
                errors_copied.send(copy_to_both(errors, errors_log, std::io::stderr()))
            });
            copies = 2;
        }
    }
    let spawned = OwnedChild::spawn(&mut child);
    // The command holds this process's writing ends of the pipes: a copy ends only once
    // they are closed here and in every process the check started.
    drop(child);
    let ended = match spawned {
        Ok(mut running) => {
            let completion = loop {
                match running.wait(Duration::from_secs(3600))? {
                    Completion::TimedOut => continue,
                    completion => break completion,
                }
            };
            running.cleanup()?;
            match completion {
                Completion::Exited(status) => Ok(Ended::Exited(status)),
                _ => Err(anyhow::anyhow!("interrupted")),
            }
        }
        Err(error) => match error.downcast::<std::io::Error>() {
            Ok(error) => Ok(Ended::NotStarted(error)),
            Err(error) => Err(error),
        },
    };
    for _ in 0..copies {
        // A process that left the check's group can hold the pipe open after the check has
        // ended. Its later output is not waited for.
        match copying.recv_timeout(Duration::from_secs(2)) {
            Ok(copied) => copied.context("the check's output could not be kept")?,
            Err(_) => eprintln!(
                "{NAME}: a process the check started still holds its output; what it writes \
                 from here on is not read"
            ),
        }
    }
    process::check_interrupt()?;
    ended
}

/// A file that does not have its original bytes back. It outranks every other outcome,
/// an interrupt included.
#[derive(Debug)]
struct NotRestored(String);

impl std::fmt::Display for NotRestored {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for NotRestored {}

/// The receipt, written as the probe goes, so that an interrupted one still shows its
/// edits. Without a file it keeps nothing.
struct Receipt(Option<File>);

impl Receipt {
    fn line(&mut self, text: impl AsRef<[u8]>) -> Result<()> {
        if let Some(file) = &mut self.0 {
            file.write_all(text.as_ref())?;
            file.write_all(b"\n")?;
        }
        Ok(())
    }
}

/// `time` in UTC, to the second, as `2026-12-21T13:12:00Z`.
fn utc(time: SystemTime) -> String {
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (days, second_of_day) = (seconds / 86_400, seconds % 86_400);
    // The civil date of a day number, by Howard Hinnant's `civil_from_days`, for days
    // after 1970.
    let shifted = days + 719_468;
    let (era, day_of_era) = (shifted / 146_097, shifted % 146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        second_of_day / 3_600,
        second_of_day % 3_600 / 60,
        second_of_day % 60
    )
}

fn beside(receipt: &Path, suffix: &str) -> PathBuf {
    let mut name = receipt.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The working directory's Git revision and whether its tracked files had changes, in
/// the words `held-start` records them with.
fn revision() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
    };
    match (
        git(&["rev-parse", "HEAD"]),
        git(&["status", "--porcelain", "--untracked-files=no"]),
    ) {
        (Some(head), Some(changes)) => match changes.lines().count() {
            0 => format!("{} (clean)", head.trim()),
            changed => format!("{} ({changed} changed tracked files)", head.trim()),
        },
        _ => "none: not a Git working tree".to_owned(),
    }
}

fn quoted(command: &[OsString]) -> Vec<u8> {
    let mut line = b"command:".to_vec();
    for word in command {
        line.extend_from_slice(b" '");
        for byte in word.as_bytes() {
            match byte {
                b'\'' => line.extend_from_slice(b"'\\''"),
                byte => line.push(*byte),
            }
        }
        line.push(b'\'');
    }
    line
}

/// The tests a log marks as failed, in order, each once. Rust's test harness writes
/// `test NAME ... FAILED`, with the test's mode after the name when it has one
/// (`test NAME - should panic ... FAILED`), and `NAME --- FAILED` in its terse format,
/// which `cargo test -q` asks for. Under one test thread it writes `test NAME ... ` before
/// the test runs, so with the capture off what the test writes can end that line; the
/// `FAILED` that then stands alone on a later line is that test's.
fn failed_tests(log: &str) -> Vec<&str> {
    fn without_mode(name: &str) -> &str {
        [" - should panic", " - compile fail", " - compile"]
            .iter()
            .find_map(|mode| name.strip_suffix(mode))
            .unwrap_or(name)
    }
    let mut names = Vec::new();
    let mut started = None;
    for line in log.lines() {
        let line = line.trim_end_matches('\r');
        let name = match line.strip_prefix("test ") {
            Some(rest) => {
                started = rest.strip_suffix(" ... ");
                rest.strip_suffix(" ... FAILED")
            }
            None if line == "FAILED" => started.take(),
            None => line.strip_suffix(" --- FAILED"),
        };
        if let Some(name) = name.map(without_mode)
            && !names.contains(&name)
        {
            names.push(name);
        }
    }
    names
}

/// The place of a log's first panic and the first line of its message.
fn first_panic(log: &str) -> Option<String> {
    let mut lines = log.lines().map(|line| line.trim_end_matches('\r'));
    while let Some(line) = lines.next() {
        let Some((_, place)) = line.rsplit_once("panicked at ") else {
            continue;
        };
        // `<file>:<line>:<column>:` ends the line where a panic is reported.
        let mut parts = place.rsplitn(4, ':');
        let numbered = parts.next() == Some("")
            && (0..2).all(|_| {
                parts.next().is_some_and(|part| {
                    !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
                })
            })
            && parts.next().is_some_and(|file| !file.is_empty());
        if numbered {
            return Some(match lines.next() {
                Some(message) => format!("{place} {message}"),
                None => place.to_owned(),
            });
        }
    }
    None
}

/// A log's first error lines, in order, each as it is shown: those that begin as Rust's
/// compiler and Cargo begin theirs, `error:` or `error[E0308]:`. A shell check can begin the
/// line that says why it fails the same way.
fn first_errors(log: &str) -> Vec<String> {
    log.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| line.starts_with("error:") || line.starts_with("error["))
        .take(ERRORS_SHOWN)
        .map(|line| {
            let line: String = line.chars().take(LINE_SHOWN).collect();
            format!("error in the log: {line}")
        })
        .collect()
}

fn exit_words(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exited {code}"),
        (None, Some(signal)) => format!("was ended by signal {signal}"),
        (None, None) => "ended without a status".to_owned(),
    }
}

/// Where a probe with a receipt keeps what it learns.
struct Records {
    receipt: PathBuf,
    log: PathBuf,
    first_log: PathBuf,
    /// The receipt's first lines, read before anything ran.
    header: String,
}

impl Records {
    /// Refuse a receipt that exists, and read what its first lines say.
    fn prepare(receipt: &Path) -> Result<Self> {
        let records = Self {
            receipt: receipt.to_owned(),
            log: beside(receipt, ".log"),
            first_log: beside(receipt, ".first.log"),
            header: format!(
                "planted fault receipt\ndirectory: {}\nrevision: {}\nstarted: {}",
                std::env::current_dir()?.display(),
                revision(),
                utc(SystemTime::now())
            ),
        };
        for path in [&records.receipt, &records.log, &records.first_log] {
            ensure!(
                path.symlink_metadata().is_err(),
                "refused: {} exists; name a new receipt",
                path.display()
            );
        }
        if let Some(parent) = receipt
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)
                .with_context(|| format!("refused: cannot make {}", parent.display()))?;
        }
        Ok(records)
    }

    /// Start the receipt, once every edit has applied.
    fn begin(&self, account: &[u8], command: &[OsString]) -> Result<Receipt> {
        let file = File::create_new(&self.receipt)
            .with_context(|| format!("cannot write the receipt {}", self.receipt.display()))?;
        let mut receipt = Receipt(Some(file));
        receipt.line(&self.header)?;
        receipt.line(account.strip_suffix(b"\n").unwrap_or(account))?;
        receipt.line(quoted(command))?;
        receipt.line("first run: passed")?;
        Ok(receipt)
    }
}

/// What the run with the fault planted showed: the receipt's remaining `lines`, what is
/// said on standard error, and the exit status.
fn conclude(
    probe: &Probe,
    ended: Result<Ended>,
    restored: std::result::Result<(), NotRestored>,
    log: &str,
    records: Option<&Records>,
    lines: &mut Vec<String>,
) -> Result<u8> {
    let could_not_run = match &ended {
        Err(error) => {
            lines.push(format!("exit: none (the run did not finish: {error:#})"));
            None
        }
        Ok(Ended::NotStarted(error)) => {
            lines.push(format!(
                "exit: none (the command could not be started: {error})"
            ));
            Some(match error.kind() {
                ErrorKind::NotFound => 127,
                _ => 126,
            })
        }
        Ok(Ended::Exited(status)) => {
            lines.push(match (status.code(), status.signal()) {
                (Some(code), _) => format!("exit: {code}"),
                (None, Some(signal)) => format!("exit: none (signal {signal})"),
                (None, None) => "exit: none (it ended without a status)".to_owned(),
            });
            status.code().filter(|code| matches!(code, 126 | 127))
        }
    };
    if let Some(records) = records {
        lines.push(format!("last 40 lines of {}:", records.log.display()));
        let all: Vec<&str> = log.lines().collect();
        lines.extend(
            all[all.len().saturating_sub(40)..]
                .iter()
                .map(|line| (*line).to_owned()),
        );
    }
    match &restored {
        Ok(()) => lines.push("restore: clean (every file has its original bytes)".to_owned()),
        Err(error) => {
            lines.push(format!("restore: {error}"));
            lines.push("verdict: none (a file was not restored)".to_owned());
        }
    }
    restored?;
    let receipt = match records {
        Some(records) => format!("; receipt {}", records.receipt.display()),
        None => String::new(),
    };
    let ended = match ended {
        Ok(ended) => ended,
        Err(error) => {
            lines.push("verdict: none (the run with the fault planted did not finish)".to_owned());
            return Err(error.context(format!("every file is restored{receipt}")));
        }
    };
    if let Some(code) = could_not_run {
        lines.push(format!(
            "verdict: none (the command could not run: exit {code})"
        ));
        bail!("the check could not run (exit {code}); every file is restored{receipt}");
    }
    let Ended::Exited(status) = ended else {
        unreachable!("a check that was not started could not run");
    };
    if status.success() {
        lines.push("verdict: missed (the check passed with the fault planted)".to_owned());
        eprintln!(
            "{NAME}: missed: the check passed with the fault planted, so it cannot see this \
             change; every file is restored{receipt}"
        );
        return Ok(MISSED);
    }
    let failed = failed_tests(log);
    let tests = if failed.is_empty() {
        "failed tests: none named in the log".to_owned()
    } else {
        format!("failed tests: {}", failed.join(", "))
    };
    let panic = first_panic(log);
    let panicked: String = format!(
        "first panic: {}",
        panic.as_deref().unwrap_or("none in the log")
    )
    .chars()
    .take(LINE_SHOWN)
    .collect();
    // `None` when the log names a failed test or a panic, which are then shown alone.
    let errors = (failed.is_empty() && panic.is_none()).then(|| first_errors(log));
    // What standard error gives as the reason below the rest, on lines of its own.
    let reason = match errors.as_deref() {
        None => String::new(),
        Some([]) => format!(
            "\n{NAME}: the log names no failed test, no panic and no error: read it to see why \
             the check failed"
        ),
        Some(errors) => format!("\n{}", errors.join("\n")),
    };
    lines.push(tests.clone());
    lines.push(panicked.clone());
    lines.extend(errors.into_iter().flatten());
    if probe.require_failed_test && failed.is_empty() {
        lines.push("verdict: none (the check failed, but its log names no failed test)".to_owned());
        bail!(
            "the check {}, but its log names no failed test; every file is \
             restored{receipt}{reason}",
            exit_words(status)
        );
    }
    lines.push(format!(
        "verdict: caught (the check {} with the fault planted)",
        exit_words(status)
    ));
    eprintln!(
        "{NAME}: caught: the check {} with the fault planted; every file is restored{receipt}",
        exit_words(status)
    );
    eprintln!("{tests}\n{panicked}{reason}");
    Ok(CAUGHT)
}

fn carry_out(probe: &Probe) -> Result<u8> {
    ensure!(!probe.command.is_empty(), "refused: no command was given");
    ensure!(
        !hides_a_status(&probe.command),
        "refused: the command's script pipes without pipefail, so its status is its last \
         command's and a failing check would read as passing: start the script with \
         `set -o pipefail;`"
    );
    let (planned, account) = plan(&probe.edits)?;
    let records = probe.receipt.as_deref().map(Records::prepare).transpose()?;
    // Without a receipt the log lasts only until it has been read below.
    let scratch = tempfile::NamedTempFile::new()?;

    let (output, first_log) = match &records {
        Some(records) => (
            Output::Logged(&records.first_log),
            format!("; its output is in {}", records.first_log.display()),
        ),
        None => (Output::Inherited, String::new()),
    };
    match run_check(&probe.command, output)? {
        Ended::Exited(status) if status.success() => {}
        Ended::Exited(status) => bail!(
            "refused: the check {} on the unchanged code, so its failure with a fault planted \
             would show nothing; nothing was planted{first_log}",
            exit_words(status)
        ),
        Ended::NotStarted(error) => bail!(
            "refused: the check could not be started: {}: {error}",
            probe.command[0].to_string_lossy()
        ),
    }

    let mut planted = Planted::plant(&planned)?;
    let mut receipt = match &records {
        Some(records) => match records.begin(&account, &probe.command) {
            Ok(receipt) => receipt,
            Err(error) => {
                planted.restore(SystemTime::now())?;
                return Err(error);
            }
        },
        None => Receipt(None),
    };
    let (log, output) = match &records {
        Some(records) => (records.log.as_path(), Output::Logged(&records.log)),
        None => (scratch.path(), Output::LoggedAndPassedOn(scratch.path())),
    };
    let ended = run_check(&probe.command, output);
    let restored = planted.restore(SystemTime::now());
    let log = fs::read(log).unwrap_or_else(|error| {
        eprintln!("{NAME}: the check's output could not be read back: {error}");
        Vec::new()
    });
    let mut lines = Vec::new();
    let concluded = conclude(
        probe,
        ended,
        restored,
        &String::from_utf8_lossy(&log),
        records.as_ref(),
        &mut lines,
    );
    let recorded = lines.iter().try_for_each(|line| receipt.line(line));
    let code = concluded?;
    recorded.context("the receipt could not be finished")?;
    Ok(code)
}

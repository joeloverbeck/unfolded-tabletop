//! Plant a fault, run a check and put the code back, to show that the check fails when the
//! behaviour it guards is broken. `ABOUT`, which `plant-fault --help` prints, describes
//! what the command does and refuses.
//!
//! A game runs it from the revision it pins, in a tool of its own: [`run_from`] takes the
//! command line, and [`run`] a [`Probe`] the game builds itself. Both install this crate's
//! interrupt handler, so the files are restored when the tool is interrupted.
//!
//! What it leaves to the game: which check it runs and through which wrapper, which files
//! it lets a fault be planted in, whether a checkout with changes is refused, whether a
//! check that leaves a change of its own is an error, where receipts are kept, and which
//! of its standards ask for a planted fault.
//!
//! What no test holds: a restore that fails, which needs a file that stops accepting
//! writes while the check runs.

use crate::process::{self, Completion, OwnedChild};
use anyhow::{Context, Result, bail, ensure};
use clap::{Arg, ArgAction, ArgMatches, value_parser};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{Read, Write},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        process::ExitStatusExt,
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    thread,
    time::{Duration, SystemTime},
};

const NAME: &str = "plant-fault";

/// What `--help` prints above the options.
pub const ABOUT: &str = "\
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
fails shows nothing. --skip-first-run leaves that run out, and the verdict says so. A
COMMAND that gives a shell a script with -c is refused when the script pipes without
pipefail, because its status would be its last command's.

While COMMAND runs with the fault planted, each file's original is kept in a temporary
file that the command names, so a killed run can be put back by hand. Every file is
restored however COMMAND ends, an interrupt included, with a modification time later
than the end of that run, so that a build that follows does not reuse the faulted one.
COMMAND runs in a process group of its own, which is ended with it.

The verdict is COMMAND's exit status and nothing else. Beside a caught fault the command
names each test that COMMAND's output marks FAILED in Rust's test format, and the first
panic with its place and the start of its message. When the output names neither, it
says so: the faulted code may not have compiled. Read the output to see that the check
failed at the assertion it claims. With --require-failed-test, a failed COMMAND whose
output names no failed test gives no verdict.

Without --receipt, COMMAND's output is passed on to standard output. With it, the output
of the run on the unchanged code goes to PATH.first.log and that of the run with the
fault planted to PATH.log, and PATH records the directory; the Git revision there, and
whether the checkout had changes; each edit, with how often its old and new text
occurred before and after; the command; the first run; the exit status and the log's
last 40 lines; the restore; the failed tests and the first panic; and the verdict. A
receipt is written once every edit has applied, so a refusal before that leaves none,
and a PATH that exists is refused.

Exit status: 0 when the fault is caught, 1 when it is missed, 2 when there is no
verdict: a refusal, a COMMAND that could not be started or that exited 126 or 127, or a
file that was not restored. 130 when interrupted.";

/// One replacement in one file.
pub struct Edit {
    pub file: PathBuf,
    pub old: Vec<u8>,
    pub new: Vec<u8>,
    /// How many times `old` must occur. Every occurrence is replaced.
    pub times: usize,
    /// `old` and `new` are each one whole line, without its line ending.
    pub whole_line: bool,
}

/// A fault to plant and the check to run on it.
pub struct Probe {
    pub edits: Vec<Edit>,
    /// The check: a program and its arguments.
    pub command: Vec<OsString>,
    /// Leave out the run on the unchanged code.
    pub skip_first_run: bool,
    /// Give no verdict for a check that failed without its output naming a failed test.
    pub require_failed_test: bool,
    /// Where to write the receipt. The check's output goes beside it and nowhere else.
    pub receipt: Option<PathBuf>,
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
            Arg::new("skip-first-run")
                .long("skip-first-run")
                .action(ArgAction::SetTrue)
                .help("Do not run COMMAND on the unchanged code first"),
        )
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
        skip_first_run: matches.get_flag("skip-first-run"),
        require_failed_test: matches.get_flag("require-failed-test"),
        receipt: matches.get_one::<PathBuf>("receipt").cloned(),
    })
}

/// Run the command line `args`, which includes `argv[0]`, and return the exit status.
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
            2
        }
    }
}

/// Plant the fault, run the check, restore the files, and return the exit status that
/// `ABOUT` describes. The verdict and every refusal are printed to standard error.
pub fn run(probe: Probe) -> u8 {
    match process::install_interrupt_handler().and_then(|()| verdict(&probe)) {
        Ok(code) => code,
        Err(error) => {
            if process::interrupted() {
                eprintln!("{NAME}: interrupted: no verdict");
                130
            } else {
                eprintln!("{NAME}: no verdict: {error:#}");
                2
            }
        }
    }
}

/// One file as it is, and as it will be with the fault planted.
struct Planned {
    shown: PathBuf,
    path: PathBuf,
    original: Vec<u8>,
    faulted: Vec<u8>,
}

/// How often `sought` occurs in `text`, as whole lines or as text that does not overlap.
fn occurrences_of(text: &[u8], sought: &[u8], whole_line: bool) -> usize {
    if whole_line {
        return text
            .split(|byte| *byte == b'\n')
            .filter(|line| *line == sought)
            .count();
    }
    if sought.is_empty() {
        return 0;
    }
    let mut count = 0;
    let mut at = 0;
    while at + sought.len() <= text.len() {
        if text[at..].starts_with(sought) {
            count += 1;
            at += sought.len();
        } else {
            at += 1;
        }
    }
    count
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
fn plan(edits: &[Edit]) -> Result<(Vec<Planned>, Vec<u8>)> {
    ensure!(!edits.is_empty(), "refused: no edit was given");
    let mut planned: Vec<Planned> = Vec::new();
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
                File::options().write(true).open(&path).with_context(|| {
                    format!("refused: edit {number}: {shown} cannot be written")
                })?;
                let original = fs::read(&path)
                    .with_context(|| format!("refused: edit {number}: {shown} cannot be read"))?;
                planned.push(Planned {
                    shown: edit.file.clone(),
                    path,
                    faulted: original.clone(),
                    original,
                });
                planned.len() - 1
            }
        };
        let file = &mut planned[place];
        let count = |text: &[u8], sought: &[u8]| occurrences_of(text, sought, edit.whole_line);
        let (found, new_before) = (
            count(&file.faulted, &edit.old),
            count(&file.faulted, &edit.new),
        );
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
        account.extend_from_slice(
            format!(
                "edit {number}{whole_line}: {}: OLD {found} -> {left}, NEW {new_before} -> {new_after}\n",
                file.path.display()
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

/// Whether `command` hands a shell a script that pipes without `pipefail`.
fn hides_a_status(command: &[OsString]) -> bool {
    let shell = |word: &OsStr| {
        let name = Path::new(word).file_name().map(OsStr::as_bytes);
        [&b"sh"[..], b"bash", b"dash", b"zsh"]
            .iter()
            .any(|shell| name == Some(shell))
    };
    let script_flag = |word: &OsStr| {
        let word = word.as_bytes();
        word.len() > 1
            && word[0] == b'-'
            && word[1..].iter().all(u8::is_ascii_lowercase)
            && word.contains(&b'c')
    };
    let pipes = |script: &OsStr| {
        let script = script.as_bytes();
        (0..script.len()).any(|at| {
            script[at] == b'|'
                && (at == 0 || script[at - 1] != b'|')
                && script.get(at + 1) != Some(&b'|')
        }) && !script.windows(8).any(|window| window == b"pipefail")
    };
    command
        .windows(3)
        .any(|words| shell(&words[0]) && script_flag(&words[1]) && pipes(&words[2]))
}

/// The files with the fault planted. Dropping it restores them if nothing else has.
struct Planted {
    files: Vec<Kept>,
    restored: bool,
}

struct Kept {
    shown: PathBuf,
    path: PathBuf,
    original: Vec<u8>,
    copy: Option<tempfile::NamedTempFile>,
}

fn write_now(path: &Path, bytes: &[u8], after: SystemTime) -> Result<()> {
    fs::write(path, bytes)?;
    // The kernel stamps a write from a coarse clock, which can read earlier than a time
    // already taken from the fine one.
    let now = SystemTime::now().max(after + Duration::from_nanos(1));
    File::options().write(true).open(path)?.set_modified(now)?;
    Ok(())
}

impl Planted {
    fn plant(planned: &[Planned]) -> Result<Self> {
        let mut planted = Self {
            files: Vec::new(),
            restored: false,
        };
        for file in planned {
            let shown = file.shown.display();
            ensure!(
                fs::read(&file.path).is_ok_and(|bytes| bytes == file.original),
                "refused: {shown} changed while the check ran on the unchanged code"
            );
            let mut copy = tempfile::NamedTempFile::new()?;
            copy.write_all(&file.original)?;
            copy.as_file().sync_all()?;
            eprintln!(
                "{NAME}: the original of {shown} is kept in {} until it is restored",
                copy.path().display()
            );
            planted.files.push(Kept {
                shown: file.shown.clone(),
                path: file.path.clone(),
                original: file.original.clone(),
                copy: Some(copy),
            });
            write_now(&file.path, &file.faulted, SystemTime::UNIX_EPOCH)
                .with_context(|| format!("the fault could not be planted in {shown}"))?;
            ensure!(
                fs::read(&file.path).is_ok_and(|bytes| bytes == file.faulted),
                "the fault did not land in {shown}"
            );
        }
        Ok(planted)
    }

    /// Give every file its original bytes and a modification time later than `ended`.
    fn restore(&mut self, ended: SystemTime) -> Result<()> {
        self.restored = true;
        let mut failures = Vec::new();
        for file in &mut self.files {
            let written = write_now(&file.path, &file.original, ended);
            if written.is_ok() && fs::read(&file.path).is_ok_and(|bytes| bytes == file.original) {
                continue;
            }
            let kept = match file.copy.take().map(tempfile::NamedTempFile::keep) {
                Some(Ok((_, path))) => format!("its original is in {}", path.display()),
                _ => "its original could not be kept".to_owned(),
            };
            failures.push(format!("{} was not restored; {kept}", file.shown.display()));
        }
        ensure!(failures.is_empty(), "{}", failures.join("; "));
        Ok(())
    }
}

impl Drop for Planted {
    fn drop(&mut self) {
        if self.restored {
            return;
        }
        match self.restore(SystemTime::now()) {
            Ok(()) => eprintln!("{NAME}: every file is restored"),
            Err(error) => eprintln!("{NAME}: {error:#}"),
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
    Kept(&'a Path),
    /// To a file, and on to standard output as it comes.
    Passed(&'a Path),
}

fn check(command: &[OsString], output: Output) -> Result<Ended> {
    let mut check = Command::new(&command[0]);
    check.args(&command[1..]).stdin(Stdio::null());
    let mut copying = None;
    match output {
        Output::Inherited => {}
        Output::Kept(path) => {
            let log = File::create_new(path)
                .with_context(|| format!("cannot write {}", path.display()))?;
            check.stdout(log.try_clone()?).stderr(log);
        }
        Output::Passed(path) => {
            let mut log =
                File::create(path).with_context(|| format!("cannot write {}", path.display()))?;
            let (mut reader, writer) = std::io::pipe()?;
            check.stdout(writer.try_clone()?).stderr(writer);
            copying = Some(thread::spawn(move || -> std::io::Result<()> {
                let mut buffer = [0; 8192];
                let mut passed_on = std::io::stdout();
                loop {
                    let count = reader.read(&mut buffer)?;
                    if count == 0 {
                        return Ok(());
                    }
                    log.write_all(&buffer[..count])?;
                    // A reader that has gone away must not stop the log.
                    let _ = passed_on.write_all(&buffer[..count]);
                    let _ = passed_on.flush();
                }
            }));
        }
    }
    let spawned = OwnedChild::spawn(&mut check);
    // The command holds this process's writing ends of the pipe: the copy ends only once
    // they are closed here and in the check's process group.
    drop(check);
    let ended = match spawned {
        Ok(mut child) => {
            let completion = loop {
                match child.wait(Duration::from_secs(3600))? {
                    Completion::TimedOut => continue,
                    completion => break completion,
                }
            };
            child.cleanup()?;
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
    if let Some(copying) = copying {
        match copying.join() {
            Ok(copied) => copied.context("the check's output could not be kept")?,
            Err(_) => bail!("the check's output could not be kept"),
        }
    }
    process::check_interrupt()?;
    ended
}

/// The receipt, written as the probe goes, so that an interrupted one still shows its edits.
struct Receipt {
    file: File,
}

impl Receipt {
    fn line(&mut self, text: impl AsRef<[u8]>) -> Result<()> {
        self.file.write_all(text.as_ref())?;
        self.file.write_all(b"\n")?;
        Ok(())
    }
}

fn beside(receipt: &Path, suffix: &str) -> PathBuf {
    let mut name = receipt.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// The revision of the Git checkout this directory is in, and whether it had changes.
fn revision() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let Some(revision) = git(&["rev-parse", "HEAD"]) else {
        return "none (not a Git checkout)".to_owned();
    };
    match git(&["status", "--porcelain"]) {
        Some(changes) if changes.is_empty() => format!("{revision}, checkout clean"),
        Some(_) => format!("{revision}, checkout with changes"),
        None => format!("{revision}, checkout not read"),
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

/// The tests a log marks as failed in Rust's test format, in order, each once.
fn failed_tests(log: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for line in log.lines() {
        let line = line.trim_end_matches('\r');
        let name = line
            .strip_prefix("test ")
            .and_then(|rest| rest.strip_suffix(" ... FAILED"))
            .or_else(|| line.strip_suffix(" --- FAILED"));
        if let Some(name) = name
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

fn exit_words(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exited {code}"),
        (None, Some(signal)) => format!("was ended by signal {signal}"),
        (None, None) => "ended without a status".to_owned(),
    }
}

fn verdict(probe: &Probe) -> Result<u8> {
    ensure!(!probe.command.is_empty(), "refused: no check was given");
    ensure!(
        !hides_a_status(&probe.command),
        "refused: the check's script pipes without pipefail, so its status is its last \
         command's: start the script with `set -o pipefail;`"
    );
    let (planned, account) = plan(&probe.edits)?;
    let program = probe.command[0].to_string_lossy();
    let logs = probe
        .receipt
        .as_ref()
        .map(|receipt| (beside(receipt, ".log"), beside(receipt, ".first.log")));
    let mut header = None;
    if let (Some(receipt), Some((log, first_log))) = (&probe.receipt, &logs) {
        for path in [receipt, log, first_log] {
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
        header = Some((std::env::current_dir()?, revision()));
    }
    if !probe.skip_first_run {
        let output = match &logs {
            Some((_, first_log)) => Output::Kept(first_log),
            None => Output::Inherited,
        };
        let kept = match &logs {
            Some((_, first_log)) => format!("; its output is in {}", first_log.display()),
            None => String::new(),
        };
        match check(&probe.command, output)? {
            Ended::Exited(status) if status.success() => {}
            Ended::Exited(status) => bail!(
                "refused: the check {} on the unchanged code, so its failure with a fault \
                 planted would show nothing; nothing was planted{kept}",
                exit_words(status)
            ),
            Ended::NotStarted(error) => {
                bail!("refused: the check could not be started: {program}: {error}")
            }
        }
    }
    let mut planted = Planted::plant(&planned)?;
    process::check_interrupt()?;
    let mut receipt = match (&probe.receipt, header) {
        (Some(path), Some((directory, revision))) => {
            let file = File::create_new(path)
                .with_context(|| format!("cannot write the receipt {}", path.display()))?;
            let mut receipt = Receipt { file };
            receipt.line("planted fault receipt")?;
            receipt.line(format!("directory: {}", directory.display()))?;
            receipt.line(format!("revision: {revision}"))?;
            receipt.file.write_all(&account)?;
            receipt.line(quoted(&probe.command))?;
            receipt.line(if probe.skip_first_run {
                "first run: skipped at the caller's word"
            } else {
                "first run: passed"
            })?;
            Some(receipt)
        }
        _ => None,
    };
    // Without a receipt the log lasts only until it has been read below.
    let scratch = tempfile::NamedTempFile::new()?;
    let (log, output) = match &logs {
        Some((log, _)) => (log.as_path(), Output::Kept(log)),
        None => (scratch.path(), Output::Passed(scratch.path())),
    };
    let ended = check(&probe.command, output);
    let restored = planted.restore(SystemTime::now());
    let mut note = |line: String| match &mut receipt {
        Some(receipt) => receipt.line(line),
        None => Ok(()),
    };
    let ended = match ended {
        Ok(ended) => ended,
        Err(error) => {
            note("verdict: none (the run with the fault planted did not finish)".to_owned())?;
            restored?;
            return Err(error);
        }
    };
    let could_not_run = match &ended {
        Ended::NotStarted(error) => {
            note(format!(
                "exit: none (the command could not be started: {error})"
            ))?;
            Some(match error.kind() {
                std::io::ErrorKind::NotFound => 127,
                _ => 126,
            })
        }
        Ended::Exited(status) => {
            note(match (status.code(), status.signal()) {
                (Some(code), _) => format!("exit: {code}"),
                (None, signal) => format!("exit: none (signal {})", signal.unwrap_or(0)),
            })?;
            status.code().filter(|code| matches!(code, 126 | 127))
        }
    };
    let text = fs::read(log).with_context(|| format!("cannot read {}", log.display()))?;
    let text = String::from_utf8_lossy(&text);
    if logs.is_some() {
        note(format!("last 40 lines of {}:", log.display()))?;
        let lines: Vec<&str> = text.lines().collect();
        for line in &lines[lines.len().saturating_sub(40)..] {
            note((*line).to_owned())?;
        }
    }
    match &restored {
        Ok(()) => note("restore: clean (every file has its original bytes)".to_owned())?,
        Err(error) => {
            note(format!("restore: {error:#}"))?;
            note("verdict: none (a file was not restored)".to_owned())?;
        }
    }
    restored?;
    let skipped = if probe.skip_first_run {
        " (the first run on the unchanged code was skipped)"
    } else {
        ""
    };
    let kept = match &probe.receipt {
        Some(receipt) => format!("; receipt {}", receipt.display()),
        None => String::new(),
    };
    if let Some(code) = could_not_run {
        note(format!(
            "verdict: none (the command could not run: exit {code})"
        ))?;
        bail!("the check could not run (exit {code}); every file is restored{kept}");
    }
    let Ended::Exited(status) = ended else {
        unreachable!("a check that was not started could not run");
    };
    if status.success() {
        note("verdict: missed (the check passed with the fault planted)".to_owned())?;
        eprintln!(
            "{NAME}: missed: the check passed with the fault planted, so it cannot see this \
             change{skipped}; every file is restored{kept}"
        );
        return Ok(1);
    }
    let failed = failed_tests(&text);
    let tests = if failed.is_empty() {
        "failed tests: none named in the log".to_owned()
    } else {
        format!("failed tests: {}", failed.join(", "))
    };
    let panic = first_panic(&text);
    let panicked: String = format!(
        "first panic: {}",
        panic.as_deref().unwrap_or("none in the log")
    )
    .chars()
    .take(300)
    .collect();
    note(tests.clone())?;
    note(panicked.clone())?;
    if probe.require_failed_test && failed.is_empty() {
        note("verdict: none (the check failed, but its log names no failed test)".to_owned())?;
        bail!(
            "the check {}, but its log names no failed test: the faulted code may not have \
             compiled; every file is restored{kept}",
            exit_words(status)
        );
    }
    note(format!(
        "verdict: caught (the check {} with the fault planted)",
        exit_words(status)
    ))?;
    eprintln!(
        "{NAME}: caught: the check {} with the fault planted{skipped}; every file is \
         restored{kept}",
        exit_words(status)
    );
    eprintln!("{tests}\n{panicked}");
    if failed.is_empty() && panic.is_none() {
        eprintln!(
            "{NAME}: the log names no failed test and no panic: the faulted code may not have \
             compiled"
        );
    }
    Ok(0)
}

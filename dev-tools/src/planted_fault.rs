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
//! a restore that gives a file its bytes back without that time, each of which needs a file
//! that another user owns; and an interrupt that comes between two named faults, when no
//! check runs.

use crate::process::{self, Completion, OwnedChild};
use anyhow::{Context, Result, anyhow, bail, ensure};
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
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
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

/// What the names of a named fault's receipt and of its log end with, after the fault's own.
const RECEIPT: &str = ".receipt";
const LOG: &str = ".log";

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

With --fault NAME, one run plants several faults, each by itself, for one COMMAND. The
edits after a --fault, up to the next one, make that fault. COMMAND runs once on the
unchanged code and once for each fault, which is planted on the original bytes and
restored before the next. A fault that is missed or gives no verdict does not keep the
next from being planted. An interrupt does. So does a file that was not restored, or one
named by any fault that no longer has its original bytes: the run on the unchanged code
then speaks for no other fault.

Every fault is looked at before anything runs, and one refusal names each that does not
fit: one with an edit that is refused, with no edit, or with a NAME that another has or
that cannot be used. A NAME is UTF-8 text of at most 247 bytes, neither empty nor . or ..,
with no / and no control character: its receipt is the file NAME.receipt, and its outcome
is one line. The same refusal names an edit before the first --fault and an
--expect-missed whose NAME no fault has.

Unless this command stops before it first tries to run COMMAND, the output ends with one
line for each named fault, in order: caught, with the first failed test and the first
panic or, for want of both, the first error line; missed; no verdict, or not run, and why.
--expect-missed NAME marks a fault that COMMAND is known not to see: when it is missed,
the line says that this was expected, and when it is caught, that this was not.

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
COMMAND runs in a process group of its own, which is ended with it. A process that has
left that group is not. With a fault planted and no --receipt, what it still writes is
passed on for a few seconds at most, and writing after that can end it.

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

With --fault, PATH is a folder instead, and one that exists is refused. It holds
NAME.receipt and NAME.log for each fault that was planted, and first-run.txt, the output
of the one run on the unchanged code.

Exit status: 0 when the fault is caught, 1 when it is missed, 2 when there is no
verdict: a refusal, a COMMAND that could not be started or that exited 126 or 127, or a
file that was not restored. 130 when an interrupt, a hang-up or a termination signal
stopped it, once every file is restored. With --fault and no such interrupt, 0 when each
fault is caught, or missed while --expect-missed names it; 2 when any has no verdict or
was not run; otherwise 1.";

/// One replacement in one file.
struct Edit {
    file: PathBuf,
    old: Vec<u8>,
    new: Vec<u8>,
    /// How many times `old` must occur, or what was given for it that is no number. Every
    /// occurrence is replaced.
    times: std::result::Result<usize, OsString>,
    /// `old` and `new` are each one whole line, without its line ending.
    whole_line: bool,
}

/// One deliberate change, planted by itself.
struct Fault {
    /// What `--fault` calls it. Without that option there is one fault, and it has no name.
    name: Option<OsString>,
    edits: Vec<Edit>,
    /// `--expect-missed` names it: the run does not fail when the check passes on it.
    expected_missed: bool,
}

impl Fault {
    /// Its name, or nothing for the one fault that has none.
    fn shown_name(&self) -> String {
        let name = self.name.as_deref().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }
}

/// The faults to plant, one at a time, and the check to run on each.
struct Probe {
    faults: Vec<Fault>,
    /// What the command line gets wrong about named faults that is no one fault's.
    misplaced: Vec<String>,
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
        .arg(
            Arg::new("fault")
                .long("fault")
                .value_name("NAME")
                .action(ArgAction::Append)
                .value_parser(value_parser!(OsString))
                .help("Start a fault called NAME, which the edits after it make"),
        )
        .arg(
            Arg::new("expect-missed")
                .long("expect-missed")
                .value_name("NAME")
                .action(ArgAction::Append)
                .value_parser(value_parser!(OsString))
                .help("Do not fail when COMMAND passes on the fault called NAME"),
        )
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
                .help(
                    "Write a receipt to PATH, and COMMAND's output to PATH.log; with --fault, \
                     make the folder PATH for each fault's",
                ),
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

/// The faults that `edits`, each with its place on the command line, make: one without a
/// name, or for each `--fault` the edits between it and the next. With them, what belongs
/// to none of them: an edit before the first, and a mark for a fault that is not there.
fn faults(matches: &ArgMatches, edits: Vec<(usize, Edit)>) -> (Vec<Fault>, Vec<String>) {
    let starts = occurrences(matches, "fault", 1);
    let expected: Vec<&OsString> = matches
        .get_many("expect-missed")
        .into_iter()
        .flatten()
        .collect();
    let mut misplaced: Vec<String> = expected
        .iter()
        .filter(|name| !starts.iter().any(|(_, start)| start[0] == ***name))
        .map(|name| format!("--expect-missed: no fault is called {}", name.display()))
        .collect();
    if starts.is_empty() {
        let unnamed = Fault {
            name: None,
            edits: edits.into_iter().map(|(_, edit)| edit).collect(),
            expected_missed: false,
        };
        return (vec![unnamed], misplaced);
    }
    let mut faults: Vec<Fault> = starts
        .iter()
        .map(|(_, name)| Fault {
            name: Some(name[0].clone()),
            edits: Vec::new(),
            expected_missed: expected.contains(&&name[0]),
        })
        .collect();
    for (place, edit) in edits {
        match starts.partition_point(|(start, _)| *start < place) {
            0 => misplaced.push(format!(
                "an edit of {} stands before the first --fault",
                edit.file.display()
            )),
            started => faults[started - 1].edits.push(edit),
        }
    }
    (faults, misplaced)
}

fn not_a_number(times: &OsStr) -> String {
    format!("TIMES is {times:?}, not a number")
}

fn probe(matches: &ArgMatches) -> Result<Probe> {
    let mut edits = Vec::new();
    let edit = |file: &OsString, times, old: &OsString, new: &OsString, whole_line| Edit {
        file: PathBuf::from(file),
        old: old.clone().into_vec(),
        new: new.clone().into_vec(),
        times,
        whole_line,
    };
    for (place, values) in occurrences(matches, "edit", 3) {
        edits.push((
            place,
            edit(&values[0], Ok(1), &values[1], &values[2], false),
        ));
    }
    for (place, values) in occurrences(matches, "edit-line", 3) {
        edits.push((place, edit(&values[0], Ok(1), &values[1], &values[2], true)));
    }
    for (place, values) in occurrences(matches, "edit-times", 4) {
        let times = values[1]
            .to_str()
            .and_then(|times| times.parse().ok())
            .ok_or_else(|| values[1].clone());
        edits.push((
            place,
            edit(&values[0], times, &values[2], &values[3], false),
        ));
    }
    edits.sort_by_key(|(place, _)| *place);
    // A named fault's is told with whatever else does not fit.
    if !matches.contains_id("fault") {
        for (_, edit) in &edits {
            if let Err(given) = &edit.times {
                bail!("{}", not_a_number(given));
            }
        }
    }
    let (faults, misplaced) = faults(matches, edits);
    Ok(Probe {
        faults,
        misplaced,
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

/// Plant each fault by itself, run the check on it, restore its files, and return the exit
/// status that `ABOUT` describes. Every verdict and refusal is printed to standard error.
fn run(probe: Probe) -> u8 {
    match process::install_interrupt_handler().and_then(|()| carry_out(&probe)) {
        Ok(code) => code,
        Err(error) => Stop::told(&error).code(),
    }
}

/// Why the tool goes no further.
enum Stop {
    Interrupted,
    /// Why there is no verdict, on one line.
    NoVerdict(String),
}

impl Stop {
    /// What `error` comes to: a file that was not restored outranks an interrupt.
    fn after(error: &anyhow::Error) -> Self {
        if process::interrupted() && error.downcast_ref::<NotRestored>().is_none() {
            Self::Interrupted
        } else {
            Self::NoVerdict(why(error))
        }
    }

    /// The same, said on standard error.
    fn told(error: &anyhow::Error) -> Self {
        let stop = Self::after(error);
        match stop {
            Self::Interrupted => eprintln!("{NAME}: interrupted: no verdict"),
            Self::NoVerdict(_) => eprintln!("{NAME}: no verdict: {error:#}"),
        }
        stop
    }

    /// Why the next named fault may not be planted, if anything keeps it from being. The run
    /// on the unchanged code speaks for a fault only while every file is as it was then.
    fn before_the_next(plans: &[Plan]) -> Option<Self> {
        if process::interrupted() {
            return Some(Self::Interrupted);
        }
        changed(plans).map(|file| {
            Self::NoVerdict(format!(
                "{} no longer has its original bytes",
                file.display()
            ))
        })
    }

    fn code(&self) -> u8 {
        match self {
            Self::Interrupted => INTERRUPTED,
            Self::NoVerdict(_) => NO_VERDICT,
        }
    }
}

impl std::fmt::Display for Stop {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Interrupted => "interrupted",
            Self::NoVerdict(why) => why,
        })
    }
}

/// One file as it is, and as it will be with the fault planted.
struct FilePlan {
    shown: PathBuf,
    path: PathBuf,
    original: Vec<u8>,
    faulted: Vec<u8>,
}

impl FilePlan {
    /// Whether the file holds its original bytes now.
    fn is_original(&self) -> bool {
        fs::read(&self.path).is_ok_and(|bytes| bytes == self.original)
    }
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

/// One fault's files, and the receipt's account of its edits.
struct Plan {
    files: Vec<FilePlan>,
    account: Vec<u8>,
}

/// The first file of `plans` that does not hold its original bytes.
fn changed(plans: &[Plan]) -> Option<&Path> {
    plans
        .iter()
        .flat_map(|plan| &plan.files)
        .find(|file| !file.is_original())
        .map(|file| &*file.shown)
}

fn changed_meanwhile(file: &Path) -> String {
    format!(
        "{} changed while the check ran on the unchanged code",
        file.display()
    )
}

/// Read every file and work out what each edit makes of it, writing nothing.
fn plan(edits: &[Edit]) -> Result<Plan> {
    ensure!(!edits.is_empty(), "no edit was given");
    let mut planned: Vec<FilePlan> = Vec::new();
    let mut account = Vec::new();
    for (number, edit) in edits.iter().enumerate() {
        let number = number + 1;
        let shown = edit.file.display();
        ensure!(!edit.old.is_empty(), "edit {number}: the old text is empty");
        ensure!(
            edit.old != edit.new,
            "edit {number}: the new text is the old text"
        );
        let times = match &edit.times {
            Ok(times) => *times,
            Err(given) => bail!("edit {number}: {}", not_a_number(given)),
        };
        ensure!(
            times > 0,
            "edit {number}: the old text must occur at least once"
        );
        ensure!(
            !edit.whole_line || !(edit.old.contains(&b'\n') || edit.new.contains(&b'\n')),
            "edit {number}: a whole line and its replacement are one line each"
        );
        let path = fs::canonicalize(&edit.file)
            .with_context(|| format!("edit {number}: no file {shown}"))?;
        let place = match planned.iter().position(|file| file.path == path) {
            Some(place) => place,
            None => {
                ensure!(path.is_file(), "edit {number}: {shown} is not a file");
                // The restore sets a modification time, which only a file's owner may.
                File::options()
                    .write(true)
                    .open(&path)
                    .and_then(|file| file.set_modified(file.metadata()?.modified()?))
                    .with_context(|| {
                        format!(
                            "edit {number}: {shown} cannot be written, or its \
                             modification time cannot be set"
                        )
                    })?;
                let original = fs::read(&path)
                    .with_context(|| format!("edit {number}: {shown} cannot be read"))?;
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
            found == times,
            "edit {number}: the old {what} occurs {found} times in {shown}, not {times}"
        );
        file.faulted = replaced(&file.faulted, edit);
        let (left, new_after) = (
            count(&file.faulted, &edit.old),
            count(&file.faulted, &edit.new),
        );
        ensure!(
            left == 0,
            "edit {number}: the new {what} leaves the old one in {shown} {left} times, \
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
    Ok(Plan {
        files: planned,
        account,
    })
}

/// Whether a receipt and a log can be files named after a fault called `name`, and its closing
/// line one line.
fn can_name_a_fault(name: &OsStr) -> bool {
    name.to_str().is_some_and(|name| {
        !matches!(name, "" | "." | "..")
            && !name.contains(|letter: char| letter == '/' || letter.is_control())
            && name.len() + RECEIPT.len() <= 255
    })
}

/// What to plant for each of `probe`'s faults. A refusal of named ones names all that do not
/// fit.
fn plans(probe: &Probe) -> Result<Vec<Plan>> {
    let mut plans = Vec::new();
    let mut unfit = probe.misplaced.clone();
    for (number, fault) in probe.faults.iter().enumerate() {
        let planned = plan(&fault.edits);
        let Some(name) = &fault.name else {
            plans.push(planned.map_err(|error| anyhow!("refused: {error:#}"))?);
            continue;
        };
        if !can_name_a_fault(name) {
            unfit.push(format!(
                "{name:?} cannot name a fault: --help says what a NAME is"
            ));
        } else if probe.faults[..number]
            .iter()
            .any(|other| other.name == fault.name)
        {
            unfit.push(format!("{}: another fault has this name", name.display()));
        } else {
            match planned {
                Ok(plan) => plans.push(plan),
                Err(error) => unfit.push(format!("{}: {error:#}", name.display())),
            }
        }
    }
    ensure!(
        unfit.is_empty(),
        "refused, and nothing was run:\n{}",
        unfit.join("\n")
    );
    Ok(plans)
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
                file.is_original(),
                "refused: {}",
                changed_meanwhile(&file.shown)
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

/// Whether the output of one run of the check is still copied: until this is dropped.
struct Heard(Arc<AtomicBool>);

impl Drop for Heard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Copy what `from` gives to `log` and to `passed_on`, until every writer has closed it or
/// it is no longer `heard`.
fn copy_to_both(
    mut from: PipeReader,
    mut log: File,
    mut passed_on: impl Write,
    heard: &AtomicBool,
) -> std::io::Result<()> {
    let mut buffer = [0; 8192];
    loop {
        let count = match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if !heard.load(Ordering::Relaxed) {
            return Ok(());
        }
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
    // What a process that outlives this run still writes is no later run's output.
    let heard = Heard(Arc::new(AtomicBool::new(true)));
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
            let (output_heard, errors_heard) = (heard.0.clone(), heard.0.clone());
            thread::spawn(move || {
                copied.send(copy_to_both(output, log, std::io::stdout(), &output_heard))
            });
            thread::spawn(move || {
                let copy = copy_to_both(errors, errors_log, std::io::stderr(), &errors_heard);
                errors_copied.send(copy)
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

/// Why a run of the check gives no verdict, when nothing is left planted.
#[derive(Debug)]
struct NoVerdict {
    /// Why, on one line, as a named fault's closing line gives it.
    why: String,
    /// The same with what else is said on standard error.
    told: String,
}

impl NoVerdict {
    fn refused(why: String) -> Self {
        let told = format!("refused: {why}");
        Self { why, told }
    }
}

impl std::fmt::Display for NoVerdict {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.told)
    }
}

impl std::error::Error for NoVerdict {}

/// Why `error` leaves a fault without a verdict, on one line.
fn why(error: &anyhow::Error) -> String {
    match error.downcast_ref::<NoVerdict>() {
        Some(none) => none.why.clone(),
        None => format!("{error:#}"),
    }
}

/// What a check showed of a fault.
enum Verdict {
    /// It failed. The text is what its log gives as the reason, on one line.
    Caught(String),
    /// It passed.
    Missed,
}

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
    /// What the receipt says of the run on the unchanged code.
    first_run: String,
}

/// Make the folder that `path` is to stand in.
fn make_parent(path: &Path) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .with_context(|| format!("refused: cannot make {}", parent.display()))?;
    }
    Ok(())
}

/// A receipt's first lines.
fn header() -> Result<String> {
    Ok(format!(
        "planted fault receipt\ndirectory: {}\nrevision: {}\nstarted: {}",
        std::env::current_dir()?.display(),
        revision(),
        utc(SystemTime::now())
    ))
}

impl Records {
    /// Refuse a receipt that exists, and read what its first lines say.
    fn prepare(receipt: &Path) -> Result<Self> {
        let records = Self {
            receipt: receipt.to_owned(),
            log: beside(receipt, ".log"),
            first_log: beside(receipt, ".first.log"),
            header: header()?,
            first_run: "first run: passed".to_owned(),
        };
        for path in [&records.receipt, &records.log, &records.first_log] {
            ensure!(
                path.symlink_metadata().is_err(),
                "refused: {} exists; name a new receipt",
                path.display()
            );
        }
        make_parent(receipt)?;
        Ok(records)
    }

    /// Make `folder`, which must not exist, for a receipt and a log for each of `faults`. The
    /// log of the run on the unchanged code ends in neither of their two ways, so no fault's
    /// name can take it.
    fn in_folder(folder: &Path, faults: &[Fault]) -> Result<Vec<Self>> {
        ensure!(
            folder.symlink_metadata().is_err(),
            "refused: {} exists; name a new folder",
            folder.display()
        );
        let header = header()?;
        make_parent(folder)?;
        fs::create_dir(folder)
            .with_context(|| format!("refused: cannot make {}", folder.display()))?;
        let first_log = folder.join("first-run.txt");
        Ok(faults
            .iter()
            .map(|fault| {
                let name = fault.shown_name();
                Self {
                    receipt: folder.join(format!("{name}{RECEIPT}")),
                    log: folder.join(format!("{name}{LOG}")),
                    first_log: first_log.clone(),
                    header: format!("{header}\nfault: {name}"),
                    first_run: format!(
                        "first run: passed, once for every fault; its output is in {}",
                        first_log.display()
                    ),
                }
            })
            .collect())
    }

    /// Start the receipt, once every edit has applied.
    fn begin(&self, account: &[u8], command: &[OsString]) -> Result<Receipt> {
        let file = File::create_new(&self.receipt)
            .with_context(|| format!("cannot write the receipt {}", self.receipt.display()))?;
        let mut receipt = Receipt(Some(file));
        receipt.line(&self.header)?;
        receipt.line(account.strip_suffix(b"\n").unwrap_or(account))?;
        receipt.line(quoted(command))?;
        receipt.line(&self.first_run)?;
        Ok(receipt)
    }
}

/// What the run with the fault planted showed: the receipt's remaining `lines`, what is
/// said on standard error, and the verdict.
fn conclude(
    probe: &Probe,
    ended: Result<Ended>,
    restored: std::result::Result<(), NotRestored>,
    log: &str,
    records: Option<&Records>,
    lines: &mut Vec<String>,
) -> Result<Verdict> {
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
        let why = format!("the check could not run (exit {code})");
        let told = format!("{why}; every file is restored{receipt}");
        return Err(NoVerdict { why, told }.into());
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
        return Ok(Verdict::Missed);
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
    // The reason below the rest on standard error, on lines of its own, and the reason on one
    // line, for a named fault's closing line.
    let (reason, shown) = match errors.as_deref() {
        None => {
            let test = failed.first().map(|test| match failed.len() {
                1 => format!("failed test: {test}"),
                all => format!("failed test: {test}, and {} more", all - 1),
            });
            let panicked = panic.is_some().then(|| panicked.clone());
            let shown: Vec<String> = test.into_iter().chain(panicked).collect();
            (String::new(), shown.join("; "))
        }
        Some([]) => {
            let none = "the log names no failed test, no panic and no error";
            let reason = format!("\n{NAME}: {none}: read it to see why the check failed");
            (reason, none.to_owned())
        }
        Some(errors) => (format!("\n{}", errors.join("\n")), errors[0].clone()),
    };
    lines.push(tests.clone());
    lines.push(panicked.clone());
    lines.extend(errors.into_iter().flatten());
    if probe.require_failed_test && failed.is_empty() {
        lines.push("verdict: none (the check failed, but its log names no failed test)".to_owned());
        let why = format!(
            "the check {}, but its log names no failed test",
            exit_words(status)
        );
        let told = format!("{why}; every file is restored{receipt}{reason}");
        let why = format!("{why}; {shown}");
        return Err(NoVerdict { why, told }.into());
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
    Ok(Verdict::Caught(shown))
}

fn carry_out(probe: &Probe) -> Result<u8> {
    ensure!(!probe.command.is_empty(), "refused: no command was given");
    ensure!(
        !hides_a_status(&probe.command),
        "refused: the command's script pipes without pipefail, so its status is its last \
         command's and a failing check would read as passing: start the script with \
         `set -o pipefail;`"
    );
    let plans = plans(probe)?;
    let named = probe.faults.iter().any(|fault| fault.name.is_some());
    // One for each fault, or none.
    let records = match &probe.receipt {
        Some(folder) if named => Records::in_folder(folder, &probe.faults)?,
        Some(receipt) => vec![Records::prepare(receipt)?],
        None => Vec::new(),
    };
    // Without a receipt each fault's output goes to one of these. They are made before the
    // check first runs, so that it does not run for nothing.
    let mut scratch = Vec::new();
    for _ in &plans {
        scratch.push(tempfile::NamedTempFile::new()?.into_temp_path());
    }

    let unchanged = passes_unchanged(probe, records.first());
    if named {
        let unchanged = unchanged.and_then(|()| match changed(&plans) {
            None => Ok(()),
            Some(file) => Err(NoVerdict::refused(changed_meanwhile(file)).into()),
        });
        return Ok(each_alone(probe, &plans, &records, scratch, unchanged));
    }
    unchanged?;
    let verdict = plant_and_check(probe, &plans[0], records.first(), &scratch[0])?;
    Ok(match verdict {
        Verdict::Caught(_) => CAUGHT,
        Verdict::Missed => MISSED,
    })
}

/// Run the check on the unchanged code, where it must pass.
fn passes_unchanged(probe: &Probe, records: Option<&Records>) -> Result<()> {
    let (output, first_log) = match records {
        Some(records) => (
            Output::Logged(&records.first_log),
            format!("; its output is in {}", records.first_log.display()),
        ),
        None => (Output::Inherited, String::new()),
    };
    let refused = match run_check(&probe.command, output)? {
        Ended::Exited(status) if status.success() => return Ok(()),
        Ended::Exited(status) => {
            let why = format!("the check {} on the unchanged code", exit_words(status));
            let told = format!(
                "refused: {why}, so its failure with a fault planted would show nothing; \
                 nothing was planted{first_log}"
            );
            NoVerdict { why, told }
        }
        Ended::NotStarted(error) => {
            let program = probe.command[0].to_string_lossy();
            NoVerdict::refused(format!(
                "the check could not be started: {program}: {error}"
            ))
        }
    };
    Err(refused.into())
}

/// Plant one fault, run the check, restore the files and say what it showed.
/// Without `records`, `scratch` takes the check's output.
fn plant_and_check(
    probe: &Probe,
    plan: &Plan,
    records: Option<&Records>,
    scratch: &Path,
) -> Result<Verdict> {
    let mut planted = Planted::plant(&plan.files)?;
    let mut receipt = match records {
        Some(records) => match records.begin(&plan.account, &probe.command) {
            Ok(receipt) => receipt,
            Err(error) => {
                planted.restore(SystemTime::now())?;
                return Err(error);
            }
        },
        None => Receipt(None),
    };
    let (log, output) = match records {
        Some(records) => (records.log.as_path(), Output::Logged(&records.log)),
        None => (scratch, Output::LoggedAndPassedOn(scratch)),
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
        records,
        &mut lines,
    );
    let recorded = lines.iter().try_for_each(|line| receipt.line(line));
    let verdict = concluded?;
    recorded.context("the receipt could not be finished")?;
    Ok(verdict)
}

/// How a named fault came out.
enum Outcome {
    Judged(Verdict),
    /// Why it has no verdict, on one line.
    NoVerdict(String),
    /// Why it was not planted, on one line.
    NotRun(String),
}

/// Plant each named fault by itself, if the check passed on the `unchanged` code, say at the
/// end how each came out, and return the exit status.
fn each_alone(
    probe: &Probe,
    plans: &[Plan],
    records: &[Records],
    scratch: Vec<tempfile::TempPath>,
    unchanged: Result<()>,
) -> u8 {
    let mut outcomes = Vec::new();
    let mut stop = unchanged.err().map(|error| Stop::told(&error));
    let faults = probe.faults.iter().zip(plans).zip(scratch);
    // Each `scratch` is deleted with its turn, so a long list does not keep every log.
    for (number, ((fault, plan), scratch)) in faults.enumerate() {
        stop = stop.or_else(|| Stop::before_the_next(plans));
        if let Some(stop) = &stop {
            outcomes.push(Outcome::NotRun(stop.to_string()));
            continue;
        }
        eprintln!(
            "{NAME}: fault {} of {}: {}",
            number + 1,
            probe.faults.len(),
            fault.shown_name()
        );
        let judged = plant_and_check(probe, plan, records.get(number), &scratch);
        outcomes.push(match judged {
            Ok(verdict) => Outcome::Judged(verdict),
            Err(error) => {
                eprintln!("{NAME}: no verdict: {error:#}");
                let after = Stop::after(&error);
                let why = after.to_string();
                if error.downcast_ref::<NotRestored>().is_some() {
                    stop = Some(Stop::NoVerdict("a file was not restored".to_owned()));
                } else if matches!(after, Stop::Interrupted) {
                    stop = Some(after);
                }
                Outcome::NoVerdict(why)
            }
        });
    }

    // The highest status stands: no verdict above missed, and missed above caught.
    let mut code = CAUGHT;
    for (fault, outcome) in probe.faults.iter().zip(&outcomes) {
        let came_out = match (outcome, fault.expected_missed) {
            (Outcome::Judged(Verdict::Caught(shown)), false) => format!("caught: {shown}"),
            (Outcome::Judged(Verdict::Caught(shown)), true) => {
                format!("caught, though it was expected to be missed: {shown}")
            }
            (Outcome::Judged(Verdict::Missed), false) => {
                code = code.max(MISSED);
                "missed".to_owned()
            }
            (Outcome::Judged(Verdict::Missed), true) => "missed, as expected".to_owned(),
            (Outcome::NoVerdict(why), _) => {
                code = code.max(NO_VERDICT);
                format!("no verdict: {why}")
            }
            (Outcome::NotRun(why), _) => format!("not run: {why}"),
        };
        eprintln!("{NAME}: {}: {came_out}", fault.shown_name());
    }
    stop.map_or(code, |stop| stop.code())
}

//! The `plant-fault` binary, run in directories each test builds. Every file, text and
//! expected exit status is written out here: the edits and their verdicts are the cases of
//! Cuba Libre's `scripts/check-breakage` at `180931c` and the outcomes Campaign's
//! `scripts/mutate` documented at `5ecb577`, and the output a check prints is Rust's test
//! format or the error lines of a build or a shell check, written by hand.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const CARD_17: &str = "        if self.current_card == 17 {";
const ALWAYS: &str = "        if true {";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// `plant-fault` in `directory`, seeing no Git checkout above it and no Git settings of
/// the host's.
fn tool(directory: &Path) -> Command {
    let mut tool = Command::new(env!("CARGO_BIN_EXE_plant-fault"));
    tool.current_dir(directory)
        .env("GIT_CEILING_DIRECTORIES", directory.parent().unwrap())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(Stdio::null());
    tool
}

fn plant(directory: &Path, args: &[&str]) -> Run {
    let output = tool(directory).args(args).output().unwrap();
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// Cuba Libre's scratch files, and Campaign's three-line function.
fn files() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("code.rs", "        if self.current_card == 17 {\n"),
        ("test.rs", "published: Some(x)\n"),
        ("join.rs", "abb\n"),
        ("lib.rs", "fn value() -> u32 {\n    1\n}\n"),
        ("near.rs", "    1\n    10\n"),
        ("twice.rs", "    1\n    1\n"),
    ] {
        fs::write(directory.path().join(name), text).unwrap();
    }
    directory
}

fn read(directory: &tempfile::TempDir, name: &str) -> String {
    fs::read_to_string(directory.path().join(name)).unwrap()
}

/// Exit 2 with every file as `files` wrote it, and the check never started: each refusal
/// is given a check that would leave `ran` behind.
fn refused(args: &[&str]) -> Run {
    let directory = files();
    let mut all = args.to_vec();
    all.extend(["--", "sh", "-c", ": > ran"]);
    let run = plant(directory.path(), &all);
    assert_eq!(run.code, Some(2), "{args:?}: {}", run.stderr);
    assert!(
        !directory.path().join("ran").exists(),
        "{args:?} ran the check"
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
    assert_eq!(read(&directory, "test.rs"), "published: Some(x)\n");
    assert_eq!(read(&directory, "join.rs"), "abb\n");
    assert_eq!(
        read(&directory, "lib.rs"),
        "fn value() -> u32 {\n    1\n}\n"
    );
    assert_eq!(read(&directory, "near.rs"), "    1\n    10\n");
    run
}

#[test]
fn a_fault_the_check_fails_on_is_caught_and_one_it_passes_on_is_missed() {
    let directory = files();
    let caught = plant(
        directory.path(),
        &[
            "--edit-times",
            "code.rs",
            "1",
            CARD_17,
            ALWAYS,
            "--",
            "grep",
            "-q",
            "current_card == 17",
            "code.rs",
        ],
    );
    assert_eq!(caught.code, Some(0), "{}", caught.stderr);
    assert!(
        caught.stderr.contains("plant-fault: caught: "),
        "{}",
        caught.stderr
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));

    // `test -s` passes on any file that is not empty, so it cannot see the fault.
    let missed = plant(
        directory.path(),
        &[
            "--edit", "code.rs", CARD_17, ALWAYS, "--", "test", "-s", "code.rs",
        ],
    );
    assert_eq!(missed.code, Some(1), "{}", missed.stderr);
    assert!(
        missed.stderr.contains("plant-fault: missed: "),
        "{}",
        missed.stderr
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn the_check_sees_the_fault_while_it_runs() {
    let directory = files();
    // The first run sees the original line and passes; the second must see the fault.
    let run = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            "cat code.rs >> seen; grep -q '== 17' code.rs",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        read(&directory, "seen"),
        "        if self.current_card == 17 {\n        if self.current_card == 18 {\n"
    );
}

#[test]
fn a_whole_line_is_replaced_where_it_occurs_once() {
    let directory = files();
    let red = plant(
        directory.path(),
        &[
            "--edit-line",
            "lib.rs",
            "    1",
            "    2",
            "--",
            "grep",
            "-qx",
            "    1",
            "lib.rs",
        ],
    );
    assert_eq!(red.code, Some(0), "{}", red.stderr);
    let green = plant(
        directory.path(),
        &["--edit-line", "lib.rs", "    1", "    2", "--", "true"],
    );
    assert_eq!(green.code, Some(1), "{}", green.stderr);
    assert_eq!(
        read(&directory, "lib.rs"),
        "fn value() -> u32 {\n    1\n}\n"
    );

    // `    1` is one whole line of near.rs, though the text occurs twice in it.
    let line = plant(
        directory.path(),
        &[
            "--edit-line",
            "near.rs",
            "    1",
            "    2",
            "--",
            "sh",
            "-c",
            "cat near.rs >> seen; grep -qx '    1' near.rs",
        ],
    );
    assert_eq!(line.code, Some(0), "{}", line.stderr);
    assert_eq!(read(&directory, "seen"), "    1\n    10\n    2\n    10\n");
    assert_eq!(read(&directory, "near.rs"), "    1\n    10\n");
}

#[test]
fn an_edit_that_cannot_apply_as_stated_is_refused_before_anything_runs() {
    // A new text that holds the old one, and one that makes the old text where it joins.
    refused(&["--edit", "code.rs", "current_card", "current_card_x"]);
    refused(&["--edit", "join.rs", "ab", "a"]);
    // The second edit's text is absent: the first is not left applied.
    refused(&[
        "--edit", "code.rs", CARD_17, ALWAYS, "--edit", "test.rs", "absent", "x",
    ]);
    // The text occurs, but not the stated number of times.
    refused(&["--edit-times", "code.rs", "2", "current_card", "x"]);
    refused(&["--edit", "near.rs", "    1", "    2"]);
    refused(&["--edit-line", "twice.rs", "    1", "    2"]);
    refused(&["--edit-line", "lib.rs", "1", "2"]);
    refused(&["--edit-times", "code.rs", "0", "current_card", "x"]);
    // Nothing to change, nothing to find, and no file.
    refused(&["--edit", "code.rs", "current_card", "current_card"]);
    refused(&["--edit", "code.rs", "", "x"]);
    refused(&["--edit", "none.rs", "current_card", "x"]);
    refused(&["--edit-line", "lib.rs", "    1", "    2\n    3"]);
    refused(&[]);
}

#[test]
fn a_text_may_hold_newlines_quotes_and_a_leading_hyphen() {
    let directory = files();
    fs::write(directory.path().join("odd.rs"), "- a \"b\" | c # d\ne's\n").unwrap();
    let run = plant(
        directory.path(),
        &[
            "--edit",
            "odd.rs",
            "- a \"b\" | c # d\ne's",
            "--x\n\ny",
            "--",
            "sh",
            "-c",
            "cat odd.rs >> seen; grep -q \"e's\" odd.rs",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        read(&directory, "seen"),
        "- a \"b\" | c # d\ne's\n--x\n\ny\n"
    );
    assert_eq!(read(&directory, "odd.rs"), "- a \"b\" | c # d\ne's\n");
}

#[test]
fn a_check_that_fails_on_the_unchanged_code_plants_nothing() {
    let directory = files();
    let run = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            "cat code.rs >> seen; false",
        ],
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(read(&directory, "seen"), format!("{CARD_17}\n"));
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));

    // A check that cannot be started is no verdict either.
    let absent = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "./no-such-command",
        ],
    );
    assert_eq!(absent.code, Some(2), "{}", absent.stderr);
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn a_file_the_first_run_changed_or_that_cannot_be_written_is_left_alone() {
    let directory = files();
    let changed = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            "grep -q 17 code.rs && echo added >> code.rs",
        ],
    );
    assert_eq!(changed.code, Some(2), "{}", changed.stderr);
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\nadded\n"));

    // Nothing is planted in an earlier file either: it is not written at all.
    let directory = files();
    let earlier = directory.path().join("lib.rs");
    let written = fs::metadata(&earlier).unwrap().modified().unwrap();
    let later = plant(
        directory.path(),
        &[
            "--edit",
            "lib.rs",
            "    1",
            "    2",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            "grep -q 17 code.rs && echo added >> code.rs",
        ],
    );
    assert_eq!(later.code, Some(2), "{}", later.stderr);
    assert_eq!(
        fs::metadata(&earlier).unwrap().modified().unwrap(),
        written,
        "{}",
        later.stderr
    );
    assert_eq!(
        read(&directory, "lib.rs"),
        "fn value() -> u32 {\n    1\n}\n"
    );

    // An ordinary user cannot open a read-only file for writing.
    use std::os::unix::fs::PermissionsExt;
    let locked = directory.path().join("test.rs");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
    let run = plant(
        directory.path(),
        &[
            "--edit", "test.rs", "Some(x)", "None", "--", "sh", "-c", ": > ran",
        ],
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert!(!directory.path().join("ran").exists());
    assert_eq!(read(&directory, "test.rs"), "published: Some(x)\n");
}

#[test]
fn the_checks_output_and_errors_are_passed_on_apart_and_it_reads_no_input() {
    let directory = files();
    // Both runs start with `cat`, which would print what `plant-fault` is given to read.
    let mut child = tool(directory.path())
        .args([
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            "cat; grep -q '== 17' code.rs && exit 0; echo out; echo err >&2; exit 1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"typed\n").unwrap();
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "out\n");
    assert!(lines(&stderr).contains(&"err"), "{stderr}");
    assert!(!stderr.contains("typed"), "{stderr}");
}

#[test]
fn a_check_whose_descendant_keeps_its_output_open_does_not_hold_the_restore() {
    let directory = files();
    // With the fault planted the check fails and leaves, outside its process group, a
    // sleeper that still holds the check's standard output and standard error. The check
    // waits for the sleeper's own word that it has left the group: one still on its way
    // out would be ended with the group, and would hold nothing.
    let script = "grep -q '== 17' code.rs && exit 0; \
                  setsid sh -c 'echo $$ > descendant; exec sleep 30' & \
                  until test -s descendant; do sleep 0.05; done; exit 1";
    let started = Instant::now();
    let run = plant(
        directory.path(),
        &[
            "--edit", "code.rs", "== 17", "== 18", "--", "sh", "-c", script,
        ],
    );
    let descendant: i32 = read(&directory, "descendant").trim().parse().unwrap();
    // SAFETY: the pid is the sleeper this test's check started; ending it early harms
    // nothing if it has already gone.
    unsafe { libc::kill(descendant, libc::SIGKILL) };
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("still holds its output"),
        "{}",
        run.stderr
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn a_shell_script_that_pipes_without_pipefail_is_refused() {
    for shell in [
        vec!["sh", "-c", "grep -q 17 code.rs | tail -1"],
        vec!["/bin/bash", "-euc", "grep -q 17 code.rs | tail -1"],
        vec!["env", "bash", "-c", "grep -q 17 code.rs |& cat"],
        vec!["bash", "-e", "-c", "grep -q 17 code.rs | cat"],
        // An option's value, a capital letter and a long option come before `-c` too.
        vec!["bash", "-o", "errexit", "-c", "grep -q 17 code.rs | cat"],
        vec!["bash", "-eEc", "grep -q 17 code.rs | cat"],
        vec!["bash", "--norc", "-c", "grep -q 17 code.rs | cat"],
        vec![
            "bash",
            "--rcfile",
            "/dev/null",
            "-c",
            "grep -q 17 code.rs | cat",
        ],
        // The script is not parsed, so a `|` inside a quoted text is refused too.
        vec!["sh", "-c", "grep -qE '17|18' code.rs"],
    ] {
        let directory = files();
        let mut args = vec!["--edit", "code.rs", "== 17", "== 18", "--"];
        args.extend(&shell);
        let run = plant(directory.path(), &args);
        assert_eq!(run.code, Some(2), "{shell:?}: {}", run.stderr);
        assert!(run.stderr.contains("pipefail"), "{shell:?}: {}", run.stderr);
        assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
    }
    // With pipefail the pipe's status is the failing command's, and `||` is no pipe.
    for (script, code) in [
        ("set -o pipefail; grep -q 17 code.rs | cat", 0),
        ("grep -q 17 code.rs || false", 0),
        ("set -o pipefail; true | cat", 1),
    ] {
        let directory = files();
        let run = plant(
            directory.path(),
            &[
                "--edit", "code.rs", "== 17", "== 18", "--", "bash", "-c", script,
            ],
        );
        assert_eq!(run.code, Some(code), "{script}: {}", run.stderr);
    }
    let directory = files();
    let option = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "bash",
            "-o",
            "pipefail",
            "-c",
            "grep -q 17 code.rs | cat",
        ],
    );
    assert_eq!(option.code, Some(0), "{}", option.stderr);
}

#[test]
fn several_edits_apply_in_the_order_given_across_files_and_within_one() {
    let directory = files();
    let two = plant(
        directory.path(),
        &[
            "--edit-times",
            "code.rs",
            "1",
            "if self.current_card == 17 {",
            "if true {",
            "--edit-times",
            "test.rs",
            "1",
            "published: Some(x)",
            "published: None",
            "--",
            "grep",
            "-q",
            "Some",
            "test.rs",
        ],
    );
    assert_eq!(two.code, Some(0), "{}", two.stderr);
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
    assert_eq!(read(&directory, "test.rs"), "published: Some(x)\n");

    // Each later edit's old text exists only once the one before it has applied, and the
    // three kinds of edit are given in an order that is not the order of their options.
    let chained = plant(
        directory.path(),
        &[
            "--edit-line",
            "join.rs",
            "abb",
            "acd",
            "--edit",
            "join.rs",
            "cd",
            "xy",
            "--edit-times",
            "lib.rs",
            "2",
            "u",
            "v",
            "--edit",
            "lib.rs",
            "valve",
            "verb",
            "--",
            "sh",
            "-c",
            "cat join.rs lib.rs >> seen; grep -q abb join.rs",
        ],
    );
    assert_eq!(chained.code, Some(0), "{}", chained.stderr);
    assert_eq!(
        read(&directory, "seen"),
        "abb\nfn value() -> u32 {\n    1\n}\naxy\nfn verb() -> v32 {\n    1\n}\n"
    );
    assert_eq!(read(&directory, "join.rs"), "abb\n");
    assert_eq!(
        read(&directory, "lib.rs"),
        "fn value() -> u32 {\n    1\n}\n"
    );
}

#[test]
fn the_restored_file_is_newer_than_the_faulted_run() {
    let directory = files();
    let run = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            "grep -q '== 17' code.rs || { : > ended; false; }",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let modified = |name: &str| {
        fs::metadata(directory.path().join(name))
            .unwrap()
            .modified()
            .unwrap()
    };
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
    assert!(modified("code.rs") > modified("ended"));
}

fn wait_for(path: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && text.ends_with('\n')
        {
            return text;
        }
        assert!(
            Instant::now() < deadline,
            "{} was not written",
            path.display()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn alive(pid: i32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        !stat
            .rsplit_once(')')
            .unwrap()
            .1
            .trim_start()
            .starts_with('Z')
    })
}

/// 130 is the status `unfolded-dev-tools` already ends with on any of the three signals
/// its handler takes (`run_cli`), not either game's: Campaign's script exited 129 on a
/// hang-up and both exited 143 on a termination signal.
#[test]
fn an_interrupt_restores_the_file_and_ends_the_checks_process_group() {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        let directory = files();
        // With the fault planted the check leaves a sleeping descendant and waits on it.
        let script = "grep -q '== 17' code.rs && exit 0; sleep 60 & echo $! > descendant; wait";
        let child = tool(directory.path())
            .args([
                "--receipt",
                "out/stopped",
                "--edit",
                "code.rs",
                "== 17",
                "== 18",
                "--",
                "sh",
                "-c",
                script,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let descendant: i32 = wait_for(&directory.path().join("descendant"))
            .trim()
            .parse()
            .unwrap();
        assert_eq!(
            read(&directory, "code.rs"),
            "        if self.current_card == 18 {\n"
        );
        // SAFETY: the pid is this test's own child, which it has not yet waited on.
        assert_eq!(unsafe { libc::kill(child.id() as i32, signal) }, 0);
        let output = child.wait_with_output().unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(130), "{stderr}");
        assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
        // The receipt of a stopped probe records the restore, and no verdict of caught
        // or missed.
        let receipt = read(&directory, "out/stopped");
        let last: Vec<&str> = receipt.lines().rev().take(2).collect();
        assert_eq!(
            last,
            [
                "verdict: none (the run with the fault planted did not finish)",
                "restore: clean (every file has its original bytes)"
            ],
            "{receipt}"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive(descendant) {
            assert!(
                Instant::now() < deadline,
                "the check's descendant outlived it"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A check that passes on the unchanged `code.rs` and, with `current_card` gone from it,
/// prints the file named after it and exits 101, as a failed Rust test run does.
const PRINTS: &str = "grep -q current_card code.rs && exit 0; cat \"$1\"; exit 101";

fn lines(text: &str) -> Vec<&str> {
    text.lines().collect()
}

fn has_line(text: &str, start: &str, end: &str) -> bool {
    text.lines()
        .any(|line| line.starts_with(start) && line.ends_with(end))
}

#[test]
fn a_receipt_holds_the_edits_the_command_the_exit_the_restore_and_the_verdict() {
    let directory = files();
    let caught = plant(
        directory.path(),
        &[
            "--receipt",
            "out/caught",
            "--edit-times",
            "code.rs",
            "1",
            CARD_17,
            ALWAYS,
            "--",
            "grep",
            "-q",
            "current_card == 17",
            "code.rs",
        ],
    );
    assert_eq!(caught.code, Some(0), "{}", caught.stderr);
    let receipt = read(&directory, "out/caught");
    assert!(
        has_line(
            &receipt,
            "edit 1: ",
            "code.rs: OLD 1 -> 0, NEW 0 -> 1, at line 1"
        ),
        "{receipt}"
    );
    // The time it started, in UTC to the second.
    let started = receipt
        .lines()
        .find_map(|line| line.strip_prefix("started: "))
        .unwrap_or_else(|| panic!("{receipt}"));
    let shape: String = started
        .chars()
        .map(|c| if c.is_ascii_digit() { '0' } else { c })
        .collect();
    assert_eq!(shape, "0000-00-00T00:00:00Z", "{started}");
    assert!(
        ("2026-12-21T00:00:00Z".."2100").contains(&started),
        "{started}"
    );
    for line in [
        "planted fault receipt",
        "revision: none: not a Git working tree",
        "-        if self.current_card == 17 {",
        "+        if true {",
        "command: 'grep' '-q' 'current_card == 17' 'code.rs'",
        "first run: passed",
        "exit: 1",
        "restore: clean (every file has its original bytes)",
        "failed tests: none named in the log",
        "first panic: none in the log",
        "verdict: caught (the check exited 1 with the fault planted)",
    ] {
        assert!(
            lines(&receipt).contains(&line),
            "no line {line:?} in:\n{receipt}"
        );
    }
    assert!(directory.path().join("out/caught.log").is_file());
    assert!(directory.path().join("out/caught.first.log").is_file());
    assert!(caught.stderr.contains("out/caught"), "{}", caught.stderr);

    let missed = plant(
        directory.path(),
        &[
            "--receipt",
            "out/missed",
            "--edit",
            "code.rs",
            CARD_17,
            ALWAYS,
            "--",
            "sh",
            "-c",
            "echo checked",
        ],
    );
    assert_eq!(missed.code, Some(1), "{}", missed.stderr);
    // With a receipt the check's output goes to its logs alone.
    assert_eq!(missed.stdout, "");
    assert_eq!(read(&directory, "out/missed.log"), "checked\n");
    let receipt = read(&directory, "out/missed");
    assert!(
        has_line(
            &receipt,
            "edit 1: ",
            "code.rs: OLD 1 -> 0, NEW 0 -> 1, at line 1"
        ),
        "{receipt}"
    );
    assert!(lines(&receipt).contains(&"exit: 0"), "{receipt}");
    assert!(
        lines(&receipt).contains(&"verdict: missed (the check passed with the fault planted)"),
        "{receipt}"
    );
    assert!(!receipt.contains("first panic: "), "{receipt}");

    let two = plant(
        directory.path(),
        &[
            "--receipt",
            "out/two",
            "--edit",
            "code.rs",
            "if self.current_card == 17 {",
            "if true {",
            "--edit-line",
            "test.rs",
            "published: Some(x)",
            "published: None",
            "--",
            "grep",
            "-q",
            "Some",
            "test.rs",
        ],
    );
    assert_eq!(two.code, Some(0), "{}", two.stderr);
    let receipt = read(&directory, "out/two");
    assert!(
        has_line(
            &receipt,
            "edit 2 (whole line): ",
            "test.rs: OLD 1 -> 0, NEW 0 -> 1, at line 1"
        ),
        "{receipt}"
    );

    // An edit in several places names the line each starts on, a text of two lines
    // included, and the receipt ends the log's last 40 lines where the log ends.
    fs::write(directory.path().join("many.rs"), "a\nb\nc\na\nb\nd\na\nb\n").unwrap();
    let many = plant(
        directory.path(),
        &[
            "--receipt",
            "out/many",
            "--edit-times",
            "many.rs",
            "3",
            "a\nb",
            "x",
            "--",
            "sh",
            "-c",
            "grep -q a many.rs && exit 0; seq 1 45; exit 1",
        ],
    );
    assert_eq!(many.code, Some(0), "{}", many.stderr);
    let receipt = read(&directory, "out/many");
    assert!(
        has_line(
            &receipt,
            "edit 1: ",
            "many.rs: OLD 3 -> 0, NEW 0 -> 3, at line 1, 4, 7"
        ),
        "{receipt}"
    );
    let all = lines(&receipt);
    let tail = all
        .iter()
        .position(|line| line.starts_with("last 40 lines of ") && line.ends_with("out/many.log:"))
        .unwrap_or_else(|| panic!("{receipt}"));
    let expected: Vec<String> = (6..=45).map(|number| number.to_string()).collect();
    assert_eq!(all[tail + 1..tail + 41], expected, "{receipt}");
    assert_eq!(
        all[tail + 41],
        "restore: clean (every file has its original bytes)"
    );
    assert_eq!(read(&directory, "many.rs"), "a\nb\nc\na\nb\nd\na\nb\n");
}

#[test]
fn a_refusal_writes_no_receipt_and_an_existing_one_is_kept() {
    let directory = files();
    let holds = plant(
        directory.path(),
        &[
            "--receipt",
            "out/holds",
            "--edit",
            "code.rs",
            "current_card",
            "current_card_x",
            "--",
            "true",
        ],
    );
    assert_eq!(holds.code, Some(2), "{}", holds.stderr);
    assert!(!directory.path().join("out/holds").exists());

    fs::write(directory.path().join("existing"), "kept\n").unwrap();
    let existing = plant(
        directory.path(),
        &[
            "--receipt",
            "existing",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "true",
        ],
    );
    assert_eq!(existing.code, Some(2), "{}", existing.stderr);
    assert_eq!(read(&directory, "existing"), "kept\n");
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn a_check_that_could_not_run_with_the_fault_planted_gives_no_verdict() {
    let directory = files();
    // A check that passes on the unchanged code and then cannot be started again: one
    // that removes itself, and one that takes away its own permission to run.
    use std::os::unix::fs::PermissionsExt;
    for (name, body, exit) in [
        ("gone", "#!/bin/sh\nrm -- \"$0\"\n", 127),
        ("barred", "#!/bin/sh\nchmod a-x \"$0\"\n", 126),
    ] {
        let script = directory.path().join(name);
        fs::write(&script, body).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let receipt = format!("out/{name}");
        let command = format!("./{name}");
        let run = plant(
            directory.path(),
            &[
                "--receipt",
                &receipt,
                "--edit",
                "code.rs",
                "current_card",
                "x",
                "--",
                &command,
            ],
        );
        assert_eq!(run.code, Some(2), "{name}: {}", run.stderr);
        assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
        let receipt = read(&directory, &receipt);
        let verdict = format!("verdict: none (the command could not run: exit {exit})");
        assert_eq!(lines(&receipt).last(), Some(&verdict.as_str()), "{receipt}");
        assert!(
            lines(&receipt).contains(&"restore: clean (every file has its original bytes)"),
            "{receipt}"
        );
    }

    // A command that is not there on the unchanged code is refused, and leaves no receipt.
    let absent = plant(
        directory.path(),
        &[
            "--receipt",
            "out/absent",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "./no-such-command",
        ],
    );
    assert_eq!(absent.code, Some(2), "{}", absent.stderr);
    assert!(!directory.path().join("out/absent").exists());
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));

    // A check that a signal ends has failed, and the receipt names the signal.
    let killed = plant(
        directory.path(),
        &[
            "--receipt",
            "out/killed",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            "grep -q current_card code.rs || kill -KILL $$",
        ],
    );
    assert_eq!(killed.code, Some(0), "{}", killed.stderr);
    assert!(
        lines(&read(&directory, "out/killed")).contains(&"exit: none (signal 9)"),
        "{}",
        read(&directory, "out/killed")
    );

    let shell = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            "grep -q current_card code.rs || exit 126",
        ],
    );
    assert_eq!(shell.code, Some(2), "{}", shell.stderr);
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn a_caught_fault_names_the_first_panic_alone() {
    let directory = files();
    fs::write(
        directory.path().join("panics"),
        "test first ... a note that it panicked at some point\n\
         thread 'first' (12) panicked at src/first.rs:516:5:\n\
         assertion `left == right` failed: the click step\n  left: Null\n\
         thread 'second' (13) panicked at src/second.rs:9:1:\nlater\n",
    )
    .unwrap();
    let run = plant(
        directory.path(),
        &[
            "--receipt",
            "out/panicked",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            PRINTS,
            "_",
            "panics",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let named = "first panic: src/first.rs:516:5: assertion `left == right` failed: the click step";
    let receipt = read(&directory, "out/panicked");
    for text in [&receipt, &run.stderr] {
        let panics: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("first panic: "))
            .collect();
        assert_eq!(panics, [named], "{text}");
    }
    assert!(!run.stderr.contains("src/second.rs"), "{}", run.stderr);

    // A long message is cut, and a log with carriage returns is read.
    fs::write(
        directory.path().join("long"),
        format!(
            "thread 'long' (1) panicked at src/long.rs:1:2:\r\n{}\r\n",
            "x".repeat(400)
        ),
    )
    .unwrap();
    let long = plant(
        directory.path(),
        &[
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            PRINTS,
            "_",
            "long",
        ],
    );
    assert_eq!(long.code, Some(0), "{}", long.stderr);
    let line = long
        .stderr
        .lines()
        .find(|line| line.starts_with("first panic: src/long.rs:1:2: x"))
        .unwrap_or_else(|| panic!("{}", long.stderr));
    assert_eq!(line.chars().count(), 300);
    // Without a receipt the check's output is passed on as it comes.
    assert!(
        long.stdout
            .starts_with("thread 'long' (1) panicked at src/long.rs:1:2:\r\n")
    );
}

#[test]
fn a_caught_fault_names_the_tests_that_failed_or_says_that_none_is_named() {
    let directory = files();
    fs::write(
        directory.path().join("tests"),
        "running 3 tests\ntest facts::opening_bet ... ok\ntest facts::short_blind ... FAILED\n\
         test views::target ... FAILED\ntest views::refuses - should panic ... FAILED\n\n\
         failures:\n    facts::short_blind\n    views::target\n    views::refuses\n\n\
         test result: FAILED. 1 passed; 3 failed; 0 ignored; 0 measured; 0 filtered out\n",
    )
    .unwrap();
    let build = "error[E0308]: mismatched types\n";

    let named = plant(
        directory.path(),
        &[
            "--require-failed-test",
            "--receipt",
            "out/named",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            PRINTS,
            "_",
            "tests",
        ],
    );
    assert_eq!(named.code, Some(0), "{}", named.stderr);
    // A test's mode, such as "should panic", is no part of its name.
    let line = "failed tests: facts::short_blind, views::target, views::refuses";
    assert!(lines(&named.stderr).contains(&line), "{}", named.stderr);
    assert!(lines(&read(&directory, "out/named")).contains(&line));

    // `cargo test -q` asks for the terse format, which puts a failed test's name on a
    // line of its own (Rust 1.100's `library/test/src/formatters/terse.rs`).
    fs::write(
        directory.path().join("terse"),
        "running 3 tests\n. 1/3\nfacts::short_blind --- FAILED\n. 3/3\n\nfailures:\n",
    )
    .unwrap();
    let terse = plant(
        directory.path(),
        &[
            "--require-failed-test",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            PRINTS,
            "_",
            "terse",
        ],
    );
    assert_eq!(terse.code, Some(0), "{}", terse.stderr);
    assert!(
        lines(&terse.stderr).contains(&"failed tests: facts::short_blind"),
        "{}",
        terse.stderr
    );

    // With one test thread and its capture off, the harness writes a test's name before
    // the test runs, so what the test writes to standard error stands between the name
    // and `FAILED`.
    let one_thread = plant(
        directory.path(),
        &[
            "--require-failed-test",
            "--receipt",
            "out/one-thread",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            "grep -q current_card code.rs && exit 0; \
             printf 'running 2 tests\\ntest facts::opening_bet ... '; printf 'ok\\n'; \
             printf 'test facts::short_blind ... '; \
             printf '\\nthread main panicked at src/facts.rs:3:5:\\nFAILED to post\\n' >&2; \
             printf 'FAILED\\n'; exit 101",
        ],
    );
    assert_eq!(one_thread.code, Some(0), "{}", one_thread.stderr);
    assert!(
        lines(&one_thread.stderr).contains(&"failed tests: facts::short_blind"),
        "{}",
        one_thread.stderr
    );

    // The check failed, but nothing in its output says that a test did: its build failed.
    let unnamed = failing_with(&directory, &[], build);
    assert_eq!(unnamed.code, Some(0), "{}", unnamed.stderr);
    assert_eq!(
        closing(&unnamed.stderr),
        [
            "plant-fault: caught: the check exited 101 with the fault planted; every file is \
             restored",
            "failed tests: none named in the log",
            "first panic: none in the log",
            "error in the log: error[E0308]: mismatched types",
        ]
    );

    let required = failing_with(
        &directory,
        &["--require-failed-test", "--receipt", "out/required"],
        build,
    );
    assert_eq!(required.code, Some(2), "{}", required.stderr);
    assert!(
        lines(&read(&directory, "out/required"))
            .contains(&"verdict: none (the check failed, but its log names no failed test)")
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

/// What the command itself says once the check has ended, from its verdict on. The check's
/// own output is passed on above it.
fn closing(stderr: &str) -> Vec<&str> {
    let all = lines(stderr);
    let verdict = all
        .iter()
        .rposition(|line| {
            line.starts_with("plant-fault: caught: ")
                || line.starts_with("plant-fault: no verdict: ")
        })
        .unwrap_or_else(|| panic!("{stderr}"));
    all[verdict..].to_vec()
}

/// `plant-fault` with a check that passes on the unchanged code and, with the fault
/// planted, prints `log` and exits 101.
fn failing_with(directory: &tempfile::TempDir, options: &[&str], log: &str) -> Run {
    fs::write(directory.path().join("log"), log).unwrap();
    let mut args = options.to_vec();
    args.extend(["--edit", "code.rs", "current_card", "x", "--"]);
    args.extend(["sh", "-c", PRINTS, "_", "log"]);
    plant(directory.path(), &args)
}

/// The check of issue #232, a shell script that says in an `error` line why it fails.
#[test]
fn a_shell_check_that_fails_shows_its_own_error_below_the_verdict() {
    let directory = files();
    fs::write(directory.path().join("settings.sh"), "limit=3\n").unwrap();
    fs::write(
        directory.path().join("check"),
        "source ./settings.sh\n\
         if [[ $limit != 3 ]]; then echo \"error: the limit is $limit, not 3\" >&2; exit 1; fi\n",
    )
    .unwrap();
    let run = plant(
        directory.path(),
        &[
            "--edit",
            "settings.sh",
            "limit=3",
            "limit=4",
            "--",
            "bash",
            "check",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        closing(&run.stderr),
        [
            "plant-fault: caught: the check exited 1 with the fault planted; every file is restored",
            "failed tests: none named in the log",
            "first panic: none in the log",
            "error in the log: error: the limit is 4, not 3",
        ]
    );
}

#[test]
fn the_first_three_errors_are_shown_each_cut_to_300_characters() {
    let run = failing_with(
        &files(),
        &[],
        &format!(
            "error: first\r\nnoted\nerror[E0425]: {}\nerror: third\nerror: fourth\n",
            "é".repeat(400)
        ),
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    // `error[E0425]: ` is 14 characters, so 286 of the 400 are left.
    let second = format!("error in the log: error[E0425]: {}", "é".repeat(286));
    assert_eq!(
        closing(&run.stderr)[3..],
        [
            "error in the log: error: first",
            &second,
            "error in the log: error: third",
        ]
    );
    // `lines` would hide the carriage return of the log's first line.
    assert!(!run.stderr.contains('\r'), "{:?}", run.stderr);

    // Nor is one shown that no newline follows, or that another follows.
    let bare = failing_with(&files(), &[], "error: first\r\r\nerror: last\r");
    assert_eq!(bare.code, Some(0), "{}", bare.stderr);
    assert_eq!(
        closing(&bare.stderr)[3..],
        [
            "error in the log: error: first",
            "error in the log: error: last",
        ]
    );
    assert!(!bare.stderr.contains('\r'), "{:?}", bare.stderr);
}

#[test]
fn a_failure_whose_log_says_nothing_known_is_left_to_the_reader() {
    // None of these lines begins as an error does.
    let run = failing_with(
        &files(),
        &[],
        "check: the limit is 4, not 3\nFAIL limit\n  error: quoted\nerrors: 0\nError: capital\n",
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        closing(&run.stderr),
        [
            "plant-fault: caught: the check exited 101 with the fault planted; every file is \
             restored",
            "failed tests: none named in the log",
            "first panic: none in the log",
            "plant-fault: the log names no failed test, no panic and no error: read it to see \
             why the check failed",
        ]
    );
}

#[test]
fn an_error_in_the_log_is_not_shown_beside_a_failed_test_or_a_panic() {
    // Cargo ends the output of a failed test program with an error of its own.
    let test = failing_with(
        &files(),
        &[],
        "test facts::short_blind ... FAILED\nerror: test failed, to rerun pass `--lib`\n",
    );
    assert_eq!(test.code, Some(0), "{}", test.stderr);
    assert_eq!(
        closing(&test.stderr)[1..],
        [
            "failed tests: facts::short_blind",
            "first panic: none in the log",
        ]
    );
    let panic = failing_with(
        &files(),
        &[],
        "error: before\nthread 'main' (1) panicked at src/main.rs:3:5:\nno table\n",
    );
    assert_eq!(panic.code, Some(0), "{}", panic.stderr);
    assert_eq!(
        closing(&panic.stderr)[1..],
        [
            "failed tests: none named in the log",
            "first panic: src/main.rs:3:5: no table",
        ]
    );
}

#[test]
fn a_required_failed_test_that_is_not_named_gives_no_verdict_and_shows_why_the_check_failed() {
    let no_verdict = "plant-fault: no verdict: the check exited 101, but its log names no \
                      failed test; every file is restored";
    let cases: [(&str, &[&str]); 3] = [
        (
            "error[E0308]: mismatched types\n",
            &[
                no_verdict,
                "error in the log: error[E0308]: mismatched types",
            ],
        ),
        (
            "check: the limit is 4, not 3\n",
            &[
                no_verdict,
                "plant-fault: the log names no failed test, no panic and no error: read it to \
                 see why the check failed",
            ],
        ),
        (
            "error: before\nthread 'main' (1) panicked at src/main.rs:3:5:\nno table\n",
            &[no_verdict],
        ),
    ];
    for (log, expected) in cases {
        let run = failing_with(&files(), &["--require-failed-test"], log);
        assert_eq!(run.code, Some(2), "{}", run.stderr);
        assert_eq!(closing(&run.stderr), expected, "{log}");
    }
}

#[test]
fn a_receipt_records_the_errors_shown_and_still_ends_with_the_verdict() {
    let cases: [(&[&str], i32, &str); 2] = [
        (
            &["--receipt", "out/receipt"],
            0,
            "verdict: caught (the check exited 101 with the fault planted)",
        ),
        (
            &["--require-failed-test", "--receipt", "out/receipt"],
            2,
            "verdict: none (the check failed, but its log names no failed test)",
        ),
    ];
    for (options, code, verdict) in cases {
        let directory = files();
        let run = failing_with(
            &directory,
            options,
            "error: 1\nerror: 2\nerror: 3\nerror: 4\n",
        );
        assert_eq!(run.code, Some(code), "{}", run.stderr);
        let receipt = read(&directory, "out/receipt");
        let (_, end) = receipt.split_once("\nrestore: ").unwrap();
        assert_eq!(
            lines(end),
            [
                "clean (every file has its original bytes)",
                "failed tests: none named in the log",
                "first panic: none in the log",
                "error in the log: error: 1",
                "error in the log: error: 2",
                "error in the log: error: 3",
                verdict,
            ]
        );
    }
}

#[test]
fn a_receipt_names_the_revision_and_whether_the_checkout_had_changes() {
    let directory = files();
    let receipts = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_DATE", "2026-12-21T00:00:00+00:00")
            .env("GIT_COMMITTER_DATE", "2026-12-21T00:00:00+00:00")
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .arg("-C")
            .arg(directory.path())
            .args([
                "-c",
                "user.name=plant-fault",
                "-c",
                "user.email=plant-fault@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}");
    };
    git(&["init", "-q", "--object-format=sha1"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "base"]);
    // The commit `files` makes with that name, address and date, worked out once by
    // hand: the test does not ask Git, as the command does.
    let revision = "8a502c42d56c66f1d84c7e12c5ccd5edc8b2eb74";
    let receipt = |name: &str| {
        let path = receipts.path().join(name);
        let run = plant(
            directory.path(),
            &[
                "--receipt",
                path.to_str().unwrap(),
                "--edit",
                "code.rs",
                "current_card",
                "x",
                "--",
                "grep",
                "-q",
                "current_card",
                "code.rs",
            ],
        );
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        fs::read_to_string(path).unwrap()
    };
    // An untracked file, as a receipt kept in the checkout would be, is no change.
    fs::write(directory.path().join("untracked"), "new\n").unwrap();
    let clean = receipt("clean");
    assert!(
        lines(&clean).contains(&format!("revision: {revision} (clean)").as_str()),
        "{clean}"
    );
    fs::write(directory.path().join("join.rs"), "changed\n").unwrap();
    let changed = receipt("changed");
    assert!(
        lines(&changed)
            .contains(&format!("revision: {revision} (1 changed tracked files)").as_str()),
        "{changed}"
    );
}

/// With the fault planted, this check takes away the permission to write `code.rs`, so an
/// ordinary user's restore fails. It then fails, or with `wait` as its argument waits to
/// be interrupted.
const BARS_THE_RESTORE: &str = "grep -q '== 17' code.rs && exit 0; chmod a-w code.rs; \
     test \"$1\" = wait || exit 1; echo ready > ready; sleep 60";

fn kept_copy(stderr: &str) -> String {
    let line = stderr
        .lines()
        .find(|line| line.contains("code.rs was not restored; its original is in "))
        .unwrap_or_else(|| panic!("{stderr}"));
    let path = line.rsplit_once("its original is in ").unwrap().1;
    let original = fs::read_to_string(path).unwrap();
    fs::remove_file(path).unwrap();
    original
}

#[test]
fn a_file_that_is_not_restored_is_named_with_the_copy_of_its_original() {
    let directory = files();
    let run = plant(
        directory.path(),
        &[
            "--receipt",
            "out/barred",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            BARS_THE_RESTORE,
            "_",
            "fail",
        ],
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(
        read(&directory, "code.rs"),
        "        if self.current_card == 18 {\n"
    );
    assert_eq!(kept_copy(&run.stderr), format!("{CARD_17}\n"));
    let receipt = read(&directory, "out/barred");
    assert_eq!(
        lines(&receipt).last(),
        Some(&"verdict: none (a file was not restored)"),
        "{receipt}"
    );
    assert!(!receipt.contains("verdict: caught"), "{receipt}");
}

#[test]
fn a_failed_restore_outranks_the_interrupt_that_stopped_the_check() {
    let directory = files();
    let child = tool(directory.path())
        .args([
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            BARS_THE_RESTORE,
            "_",
            "wait",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for(&directory.path().join("ready"));
    // SAFETY: the pid is this test's own child, which it has not yet waited on.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGINT) }, 0);
    let output = child.wait_with_output().unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert_eq!(kept_copy(&stderr), format!("{CARD_17}\n"));
}

/// A check that counts its runs in `runs`, keeps what it saw of two files in `seen`, and
/// fails when either has lost its original text.
const COUNTS: &str = "echo run >> runs; cat code.rs test.rs >> seen; \
                      grep -q '== 17' code.rs && grep -q 'Some(x)' test.rs";

/// The last `count` lines of standard error.
fn last(stderr: &str, count: usize) -> Vec<&str> {
    let all = lines(stderr);
    all[all.len().saturating_sub(count)..].to_vec()
}

#[test]
fn named_faults_are_planted_one_at_a_time_after_one_run_on_the_unchanged_code() {
    let directory = files();
    let run = plant(
        directory.path(),
        &[
            "--fault",
            "one more",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--fault",
            "one less",
            "--edit",
            "code.rs",
            "== 17",
            "== 16",
            "--fault",
            "nothing-published",
            "--edit",
            "test.rs",
            "Some(x)",
            "None",
            "--",
            "sh",
            "-c",
            COUNTS,
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    // Three faults and one run without any.
    assert_eq!(read(&directory, "runs"), "run\nrun\nrun\nrun\n");
    let code = |number| format!("        if self.current_card == {number} {{\n");
    assert_eq!(
        read(&directory, "seen"),
        [
            code(17),
            "published: Some(x)\n".to_owned(),
            code(18),
            "published: Some(x)\n".to_owned(),
            code(16),
            "published: Some(x)\n".to_owned(),
            code(17),
            "published: None\n".to_owned(),
        ]
        .concat()
    );
    assert_eq!(read(&directory, "code.rs"), code(17));
    assert_eq!(read(&directory, "test.rs"), "published: Some(x)\n");
    assert_eq!(
        last(&run.stderr, 3),
        [
            "plant-fault: one more: caught: the log names no failed test, no panic and no error",
            "plant-fault: one less: caught: the log names no failed test, no panic and no error",
            "plant-fault: nothing-published: caught: the log names no failed test, no panic and \
             no error",
        ],
        "{}",
        run.stderr
    );
}

#[test]
fn a_list_with_faults_that_do_not_fit_names_each_of_them_and_runs_nothing() {
    let run = refused(&[
        "--fault",
        "absent",
        "--edit",
        "code.rs",
        "== 71",
        "== 18",
        "--fault",
        "fits",
        "--edit",
        "code.rs",
        "== 17",
        "== 18",
        "--fault",
        "second edit",
        "--edit",
        "lib.rs",
        "    1",
        "    2",
        "--edit",
        "near.rs",
        "    1",
        "    2",
    ]);
    assert_eq!(
        lines(&run.stderr),
        [
            "plant-fault: no verdict: refused, and nothing was run:",
            "absent: edit 1: the old text occurs 0 times in code.rs, not 1",
            "second edit: edit 2: the old text occurs 2 times in near.rs, not 1",
        ]
    );
}

#[test]
fn a_fault_needs_a_name_and_edits_of_its_own() {
    let edit = ["--edit", "code.rs", "== 17", "== 18"];
    let named = |name: &str, says: &str| {
        let mut args = vec!["--fault", name];
        args.extend(edit);
        let run = refused(&args);
        assert!(run.stderr.contains(says), "{name:?}: {}", run.stderr);
    };
    // A receipt is a file named after its fault, and a closing line is one line.
    for name in ["", ".", "..", "a/b", "a\nb"] {
        named(name, "cannot name a fault");
    }
    // Linux allows a file name 255 bytes, and `.receipt` takes eight.
    named(&"n".repeat(248), "cannot name a fault");

    // One name for two faults, a fault without an edit, and both told at once.
    let twice = refused(&[
        "--fault", "a", "--edit", "code.rs", "== 17", "== 18", "--fault", "a", "--edit", "lib.rs",
        "    1", "    2", "--fault", "bare",
    ]);
    assert!(
        twice
            .stderr
            .contains("\na: another fault has this name\nbare: no edit was given\n"),
        "{}",
        twice.stderr
    );
    // Without its value `--fault` does not take the next option for a name: the rest would
    // make a fault of its own.
    let left_out = refused(&[
        "--edit",
        "code.rs",
        "== 17",
        "== 18",
        "--fault",
        "--receipt=r",
    ]);
    assert!(
        left_out
            .stderr
            .contains("a value is required for '--fault <NAME>'"),
        "{}",
        left_out.stderr
    );
}

#[test]
fn what_the_command_line_gets_wrong_is_told_with_the_faults_that_do_not_fit() {
    let run = refused(&[
        "--expect-missed",
        "gone",
        "--edit",
        "lib.rs",
        "    1",
        "    2",
        "--fault",
        "absent",
        "--edit",
        "code.rs",
        "== 71",
        "== 18",
        "--fault",
        "often",
        "--edit",
        "code.rs",
        "== 17",
        "== 18",
        "--edit-times",
        "test.rs",
        "many",
        "Some(x)",
        "None",
    ]);
    assert_eq!(
        lines(&run.stderr),
        [
            "plant-fault: no verdict: refused, and nothing was run:",
            "--expect-missed: no fault is called gone",
            "an edit of lib.rs stands before the first --fault",
            "absent: edit 1: the old text occurs 0 times in code.rs, not 1",
            "often: edit 2: TIMES is \"many\", not a number",
        ]
    );
}

#[test]
fn a_name_may_be_as_long_as_its_receipt_allows_and_two_faults_may_be_one_edit() {
    let directory = files();
    let long = "n".repeat(247);
    let run = plant(
        directory.path(),
        &[
            "--receipt",
            "out",
            "--fault",
            &long,
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--fault",
            "again",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--",
            "sh",
            "-c",
            COUNTS,
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(
        directory
            .path()
            .join(format!("out/{long}.receipt"))
            .exists()
    );
    assert_eq!(read(&directory, "runs"), "run\nrun\nrun\n");
}

/// A check that passes on `== 17`, misses `== 99`, cannot run on `== 127`, fails to build on
/// `== x` and otherwise fails as two Rust tests do.
const JUDGES: &str = "echo run >> runs
case $(cat code.rs) in
*'== 17 '*) exit 0 ;;
*'== 99 '*) exit 0 ;;
*'== 127 '*) exit 127 ;;
*'== x '*) echo 'error[E0425]: cannot find value `x` in this scope'; exit 101 ;;
esac
echo 'test turn::first ... FAILED'
echo 'test turn::second ... FAILED'
echo \"thread 'turn::first' (7) panicked at src/turn.rs:3:5:\"
echo 'the wrong card'
exit 101";

/// `plant-fault` with `options`, then a fault for each of `faults`, which makes the 17 of
/// `code.rs` its second word, then `JUDGES`.
fn judged(directory: &tempfile::TempDir, options: &[&str], faults: &[(&str, &str)]) -> Run {
    let texts: Vec<String> = faults.iter().map(|(_, new)| format!("== {new} ")).collect();
    let mut args = options.to_vec();
    for ((name, _), new) in faults.iter().zip(&texts) {
        args.extend(["--fault", name, "--edit", "code.rs", "== 17 ", new]);
    }
    args.extend(["--", "sh", "-c", JUDGES]);
    let run = plant(directory.path(), &args);
    assert_eq!(read(directory, "code.rs"), format!("{CARD_17}\n"));
    run
}

#[test]
fn every_fault_is_judged_whatever_became_of_the_ones_before_it() {
    let directory = files();
    let run = judged(
        &directory,
        &[],
        &[("unseen", "99"), ("gone", "127"), ("seen", "18")],
    );
    // A fault without a verdict outranks one that was missed.
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(read(&directory, "runs"), "run\nrun\nrun\nrun\n");
    assert_eq!(
        last(&run.stderr, 3),
        [
            "plant-fault: unseen: missed",
            "plant-fault: gone: no verdict: the check could not run (exit 127)",
            "plant-fault: seen: caught: failed test: turn::first, and 1 more; first panic: \
             src/turn.rs:3:5: the wrong card",
        ]
    );

    let directory = files();
    let run = judged(&directory, &[], &[("unseen", "99"), ("seen", "18")]);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
}

#[test]
fn a_named_fault_that_does_not_build_gives_no_verdict_when_a_failed_test_is_required() {
    let faults = [("no such name", "x"), ("seen", "18")];
    let directory = files();
    let run = judged(&directory, &["--require-failed-test"], &faults);
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(
        last(&run.stderr, 2)[0],
        "plant-fault: no such name: no verdict: the check exited 101, but its log names no \
         failed test; error in the log: error[E0425]: cannot find value `x` in this scope"
    );

    // Without the option the same fault is caught, and its line shows the error.
    let directory = files();
    let run = judged(&directory, &[], &faults);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        last(&run.stderr, 2)[0],
        "plant-fault: no such name: caught: error in the log: error[E0425]: cannot find value \
         `x` in this scope"
    );
}

#[test]
fn a_fault_expected_to_be_missed_fails_the_run_only_without_a_verdict() {
    let directory = files();
    let run = judged(
        &directory,
        &["--expect-missed", "kept", "--expect-missed", "stale"],
        &[("kept", "99"), ("stale", "18"), ("seen", "18")],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        last(&run.stderr, 3)[..2],
        [
            "plant-fault: kept: missed, as expected",
            "plant-fault: stale: caught, though it was expected to be missed: failed test: \
             turn::first, and 1 more; first panic: src/turn.rs:3:5: the wrong card",
        ]
    );

    // The mark is one fault's: another that is missed fails the run.
    let marked = ["--expect-missed", "kept"];
    let directory = files();
    let run = judged(&directory, &marked, &[("kept", "99"), ("unseen", "99")]);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    let directory = files();
    let run = judged(&directory, &marked, &[("kept", "127")]);
    assert_eq!(run.code, Some(2), "{}", run.stderr);

    // Without `--fault` there is no fault to mark.
    let unnamed = refused(&[
        "--expect-missed",
        "b",
        "--edit",
        "code.rs",
        "== 17",
        "== 18",
    ]);
    assert!(
        unnamed
            .stderr
            .contains("--expect-missed: no fault is called b"),
        "{}",
        unnamed.stderr
    );
}

/// The names in a folder, sorted.
fn held(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_folder_holds_a_receipt_and_a_log_for_each_fault_and_one_log_of_the_first_run() {
    let directory = files();
    // Neither a fault called `first-run` nor one named after another's log takes a file that
    // is not its own.
    let run = judged(
        &directory,
        &["--receipt", "out/list"],
        &[("first-run", "18"), ("a", "99"), ("a.log", "127")],
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    let folder = directory.path().join("out/list");
    assert_eq!(
        held(&folder),
        [
            "a.log",
            "a.log.log",
            "a.log.receipt",
            "a.receipt",
            "first-run.log",
            "first-run.receipt",
            "first-run.txt",
        ]
    );
    assert_eq!(read(&directory, "out/list/first-run.txt"), "");
    assert_eq!(read(&directory, "out/list/a.log"), "");
    assert_eq!(
        read(&directory, "out/list/first-run.log"),
        "test turn::first ... FAILED\ntest turn::second ... FAILED\n\
         thread 'turn::first' (7) panicked at src/turn.rs:3:5:\nthe wrong card\n"
    );

    // Each receipt names its fault, and holds that fault's edit and verdict alone.
    let first = "first run: passed, once for every fault; its output is in \
                 out/list/first-run.txt";
    for (name, new, verdict) in [
        (
            "first-run",
            "18",
            "verdict: caught (the check exited 101 with the fault planted)",
        ),
        (
            "a",
            "99",
            "verdict: missed (the check passed with the fault planted)",
        ),
        (
            "a.log",
            "127",
            "verdict: none (the command could not run: exit 127)",
        ),
    ] {
        let receipt = read(&directory, &format!("out/list/{name}.receipt"));
        let text = lines(&receipt);
        assert!(
            text.contains(&format!("fault: {name}").as_str()),
            "{receipt}"
        );
        assert!(text.contains(&first), "{receipt}");
        assert!(
            text.contains(&format!("last 40 lines of out/list/{name}.log:").as_str()),
            "{receipt}"
        );
        assert!(text.contains(&format!("+== {new} ").as_str()), "{receipt}");
        assert_eq!(receipt.matches("\nedit ").count(), 1, "{receipt}");
        assert_eq!(text.last(), Some(&verdict), "{receipt}");
    }
}

#[test]
fn a_folder_that_exists_is_refused_and_one_is_made_only_once_every_fault_fits() {
    let list = |receipt: &'static str, old: &'static str| {
        [
            "--receipt",
            receipt,
            "--fault",
            "a",
            "--edit",
            "code.rs",
            old,
            "== 18",
        ]
    };
    // `refused` builds its files anew, among them `code.rs`; `.` is there as well.
    for there in [".", "code.rs"] {
        let run = refused(&list(there, "== 17"));
        assert!(
            run.stderr
                .contains(&format!("refused: {there} exists; name a new folder")),
            "{}",
            run.stderr
        );
    }

    let directory = files();
    let mut args = list("out/list", "absent").to_vec();
    args.extend(["--", "true"]);
    let unfit = plant(directory.path(), &args);
    assert_eq!(unfit.code, Some(2), "{}", unfit.stderr);
    assert!(!directory.path().join("out").exists());

    // A check that fails on the unchanged code leaves its log, which shows why.
    let mut args = list("out/list", "== 17").to_vec();
    args.extend(["--", "sh", "-c", "echo why; false"]);
    let failed = plant(directory.path(), &args);
    assert_eq!(failed.code, Some(2), "{}", failed.stderr);
    assert_eq!(
        lines(&failed.stderr),
        [
            "plant-fault: no verdict: refused: the check exited 1 on the unchanged code, so its \
             failure with a fault planted would show nothing; nothing was planted; its output \
             is in out/list/first-run.txt",
            "plant-fault: a: not run: the check exited 1 on the unchanged code",
        ]
    );
    assert_eq!(held(&directory.path().join("out/list")), ["first-run.txt"]);
    assert_eq!(read(&directory, "out/list/first-run.txt"), "why\n");
}

#[test]
fn an_interrupt_restores_the_file_and_shows_the_faults_that_were_not_reached() {
    let directory = files();
    let script = "echo run >> runs; grep -q '== 17' code.rs && exit 0; \
                  grep -q '== 18' code.rs && exit 1; echo ready > ready; sleep 60";
    let (stderr, code) = stopped_when_ready(
        &directory,
        &[
            "--receipt",
            "out/stopped",
            "--fault",
            "first",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--fault",
            "second",
            "--edit",
            "code.rs",
            "== 17",
            "== 19",
            "--fault",
            "third",
            "--edit",
            "lib.rs",
            "    1",
            "    2",
            "--",
            "sh",
            "-c",
            script,
        ],
    );
    assert_eq!(code, Some(130), "{stderr}");
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
    assert_eq!(
        read(&directory, "lib.rs"),
        "fn value() -> u32 {\n    1\n}\n"
    );
    // The unchanged code, the first fault and the second, and no more.
    assert_eq!(read(&directory, "runs"), "run\nrun\nrun\n");
    assert_eq!(
        last(&stderr, 3),
        [
            "plant-fault: first: caught: the log names no failed test, no panic and no error",
            "plant-fault: second: no verdict: interrupted",
            "plant-fault: third: not run: interrupted",
        ]
    );
    let ends = |name: &str| {
        let receipt = read(&directory, &format!("out/stopped/{name}.receipt"));
        lines(&receipt).last().unwrap().to_string()
    };
    assert_eq!(
        ends("first"),
        "verdict: caught (the check exited 1 with the fault planted)"
    );
    assert_eq!(
        ends("second"),
        "verdict: none (the run with the fault planted did not finish)"
    );
    assert!(!directory.path().join("out/stopped/third.receipt").exists());
}

#[test]
fn nothing_more_is_planted_once_a_file_is_not_restored_or_the_check_changed_one() {
    let two = |script: &'static str| {
        [
            "--fault", "first", "--edit", "code.rs", "== 17", "== 18", "--fault", "second",
            "--edit", "lib.rs", "    1", "    2", "--", "sh", "-c", script,
        ]
    };
    let directory = files();
    let mut args = two(BARS_THE_RESTORE).to_vec();
    args.extend(["_", "fail"]);
    let barred = plant(directory.path(), &args);
    assert_eq!(barred.code, Some(2), "{}", barred.stderr);
    assert!(
        last(&barred.stderr, 2)[0].starts_with(
            "plant-fault: first: no verdict: code.rs was not restored; its original is in /"
        ),
        "{}",
        barred.stderr
    );
    assert_eq!(
        last(&barred.stderr, 1),
        ["plant-fault: second: not run: a file was not restored"]
    );
    assert_eq!(kept_copy(&barred.stderr), format!("{CARD_17}\n"));

    // With the first fault planted the check changes the file that the second one names.
    let directory = files();
    let changed = plant(
        directory.path(),
        &two("echo run >> runs; grep -q '== 17' code.rs && exit 0; echo added >> lib.rs; exit 1"),
    );
    assert_eq!(changed.code, Some(2), "{}", changed.stderr);
    assert_eq!(read(&directory, "runs"), "run\nrun\n");
    assert_eq!(
        last(&changed.stderr, 2),
        [
            "plant-fault: first: caught: the log names no failed test, no panic and no error",
            "plant-fault: second: not run: lib.rs no longer has its original bytes",
        ]
    );
    // What the check wrote is left as it is.
    assert_eq!(
        read(&directory, "lib.rs"),
        "fn value() -> u32 {\n    1\n}\nadded\n"
    );
}

#[test]
fn a_build_that_goes_by_modification_times_never_reuses_an_earlier_faults() {
    let directory = files();
    // As Cargo does, this check copies a file again only when it is newer than its copy. Shells
    // differ on -nt when there is no copy yet.
    let run = plant(
        directory.path(),
        &[
            "--fault",
            "one more",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--fault",
            "one less",
            "--edit",
            "code.rs",
            "== 17",
            "== 16",
            "--fault",
            "another file",
            "--edit",
            "test.rs",
            "Some(x)",
            "None",
            "--",
            "sh",
            "-c",
            "for file in code.rs test.rs; do
               if ! test -e \"$file.built\" || test \"$file\" -nt \"$file.built\"; then
                 cat \"$file\" > \"$file.built\"
               fi
             done
             cat code.rs.built test.rs.built >> seen
             grep -q '== 17' code.rs.built && grep -q 'Some(x)' test.rs.built",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let seen = read(&directory, "seen");
    let numbers: Vec<&str> = seen
        .lines()
        .map(|line| line.trim_start_matches("        if self.current_card == "))
        .collect();
    assert_eq!(
        numbers,
        [
            "17 {",
            "published: Some(x)",
            "18 {",
            "published: Some(x)",
            "16 {",
            "published: Some(x)",
            "17 {",
            "published: None",
        ]
    );
}

/// Send a termination signal to the tool once its check has written `ready`, and return its standard
/// error and exit status.
fn stopped_when_ready(directory: &tempfile::TempDir, args: &[&str]) -> (String, Option<i32>) {
    let child = tool(directory.path())
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    wait_for(&directory.path().join("ready"));
    // SAFETY: the pid is this test's own child, which it has not yet waited on.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    let output = child.wait_with_output().unwrap();
    (
        String::from_utf8(output.stderr).unwrap(),
        output.status.code(),
    )
}

#[test]
fn an_interrupt_is_told_whether_no_fault_was_reached_or_the_last_one_was() {
    let two = |script: &'static str| {
        [
            "--fault", "a", "--edit", "code.rs", "== 17", "== 18", "--fault", "b", "--edit",
            "code.rs", "== 17", "== 19", "--", "sh", "-c", script,
        ]
    };
    let directory = files();
    let (stderr, code) = stopped_when_ready(&directory, &two("echo ready > ready; sleep 60"));
    assert_eq!(code, Some(130), "{stderr}");
    assert_eq!(
        lines(&stderr),
        [
            "plant-fault: interrupted: no verdict",
            "plant-fault: a: not run: interrupted",
            "plant-fault: b: not run: interrupted",
        ]
    );

    let directory = files();
    let (stderr, code) = stopped_when_ready(
        &directory,
        &two("grep -q '== 19' code.rs || exit 0; echo ready > ready; sleep 60"),
    );
    assert_eq!(code, Some(130), "{stderr}");
    assert_eq!(
        last(&stderr, 2),
        [
            "plant-fault: a: missed",
            "plant-fault: b: no verdict: interrupted",
        ]
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn nothing_is_planted_when_the_first_run_changed_a_file_that_any_fault_names() {
    let directory = files();
    let run = plant(
        directory.path(),
        &[
            "--fault",
            "a",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--fault",
            "b",
            "--edit",
            "lib.rs",
            "    1",
            "    2",
            "--",
            "sh",
            "-c",
            "cat code.rs >> seen; echo added >> lib.rs",
        ],
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
    assert_eq!(read(&directory, "seen"), format!("{CARD_17}\n"));
    assert_eq!(
        lines(&run.stderr),
        [
            "plant-fault: no verdict: refused: lib.rs changed while the check ran on the unchanged \
             code",
            "plant-fault: a: not run: lib.rs changed while the check ran on the unchanged code",
            "plant-fault: b: not run: lib.rs changed while the check ran on the unchanged code",
        ]
    );
}

#[test]
fn what_an_earlier_faults_check_left_running_is_not_heard_during_a_later_one() {
    let directory = files();
    // Under the first fault the check leaves a process that has left its group and still
    // holds its output. It writes once the check runs on the second fault, which waits for it.
    let run = plant(
        directory.path(),
        &[
            "--fault",
            "leaves one",
            "--edit",
            "code.rs",
            "== 17",
            "== 18",
            "--fault",
            "waits for it",
            "--edit",
            "code.rs",
            "== 17",
            "== 19",
            "--",
            "sh",
            "-c",
            "case $(cat code.rs) in
             *'== 17'*) exit 0 ;;
             *'== 18'*)
               echo early
               setsid sh -c ': > left; until test -e go; do sleep 0.02; done
                 echo late; : > wrote' &
               until test -e left; do sleep 0.02; done ;;
             *) : > go; until test -e wrote; do sleep 0.02; done; sleep 0.2; echo own ;;
             esac
             exit 1",
        ],
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(
        run.stderr.contains("still holds its output"),
        "{}",
        run.stderr
    );
    assert_eq!(run.stdout, "early\nown\n");
}

#[test]
fn nothing_is_run_when_there_is_no_place_to_keep_the_checks_output() {
    let edit = ["--edit", "code.rs", "== 17", "== 18"];
    for name in [&[][..], &["--fault", "a"]] {
        let directory = files();
        let output = tool(directory.path())
            .env("TMPDIR", directory.path().join("gone"))
            .args([name, &edit, &["--", "sh", "-c", ": > ran"]].concat())
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(2), "{stderr}");
        let gone = directory.path().join("gone");
        assert!(stderr.contains(gone.to_str().unwrap()), "{stderr}");
        assert!(!directory.path().join("ran").exists(), "{stderr}");
    }
}

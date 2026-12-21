//! The `plant-fault` binary, run in directories each test builds. Every file, text and
//! expected exit status is written out here: the edits and their verdicts are the cases of
//! Cuba Libre's `scripts/check-breakage` at `2d9aa57` and the outcomes Campaign's
//! `scripts/mutate` documented at `5ecb577`, and the output a check prints is Rust's test
//! format, written by hand.

use std::{
    fs,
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

fn plant(directory: &Path, args: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_plant-fault"))
        .current_dir(directory)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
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
fn the_first_run_is_skipped_only_when_asked_and_the_verdict_says_so() {
    let directory = files();
    let run = plant(
        directory.path(),
        &[
            "--skip-first-run",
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
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert_eq!(
        read(&directory, "seen"),
        "        if self.current_card == 18 {\n"
    );
    assert!(
        run.stderr
            .contains("the first run on the unchanged code was skipped"),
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

#[test]
fn an_interrupt_restores_the_file_and_ends_the_checks_process_group() {
    for signal in [libc::SIGINT, libc::SIGTERM] {
        let directory = files();
        // With the fault planted the check leaves a sleeping descendant and waits on it.
        let script = "grep -q '== 17' code.rs && exit 0; sleep 60 & echo $! > descendant; wait";
        let child = Command::new(env!("CARGO_BIN_EXE_plant-fault"))
            .current_dir(directory.path())
            .args([
                "--edit", "code.rs", "== 17", "== 18", "--", "sh", "-c", script,
            ])
            .stdin(Stdio::null())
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
        has_line(&receipt, "edit 1: ", "code.rs: OLD 1 -> 0, NEW 0 -> 1"),
        "{receipt}"
    );
    for line in [
        "planted fault receipt",
        "revision: none (not a Git checkout)",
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
        has_line(&receipt, "edit 1: ", "code.rs: OLD 1 -> 0, NEW 0 -> 1"),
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
            "test.rs: OLD 1 -> 0, NEW 0 -> 1"
        ),
        "{receipt}"
    );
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
    let absent = plant(
        directory.path(),
        &[
            "--skip-first-run",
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
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
    let receipt = read(&directory, "out/absent");
    assert!(
        lines(&receipt).contains(&"verdict: none (the command could not run: exit 127)"),
        "{receipt}"
    );
    assert!(
        lines(&receipt).contains(&"first run: skipped at the caller's word"),
        "{receipt}"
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
         test views::target ... FAILED\n\nfailures:\n    facts::short_blind\n    views::target\n\n\
         test result: FAILED. 1 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out\n",
    )
    .unwrap();
    fs::write(
        directory.path().join("build"),
        "error[E0308]: mismatched types\n",
    )
    .unwrap();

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
    let line = "failed tests: facts::short_blind, views::target";
    assert!(lines(&named.stderr).contains(&line), "{}", named.stderr);
    assert!(lines(&read(&directory, "out/named")).contains(&line));

    // The check failed, but nothing in its output says that a test did.
    let unnamed = plant(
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
            "build",
        ],
    );
    assert_eq!(unnamed.code, Some(0), "{}", unnamed.stderr);
    assert!(
        unnamed.stderr.contains("names no failed test and no panic"),
        "{}",
        unnamed.stderr
    );

    let required = plant(
        directory.path(),
        &[
            "--require-failed-test",
            "--receipt",
            "out/required",
            "--edit",
            "code.rs",
            "current_card",
            "x",
            "--",
            "sh",
            "-c",
            PRINTS,
            "_",
            "build",
        ],
    );
    assert_eq!(required.code, Some(2), "{}", required.stderr);
    assert!(
        lines(&read(&directory, "out/required"))
            .contains(&"verdict: none (the check failed, but its log names no failed test)")
    );
    assert_eq!(read(&directory, "code.rs"), format!("{CARD_17}\n"));
}

#[test]
fn a_receipt_names_the_revision_and_whether_the_checkout_had_changes() {
    let directory = files();
    let receipts = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = Command::new("git")
            .arg("-C")
            .arg(directory.path())
            .args([
                "-c",
                "user.name=plant-fault",
                "-c",
                "user.email=plant-fault@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "base"]);
    let revision = git(&["rev-parse", "HEAD"]);
    let revision = revision.trim();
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
    let clean = receipt("clean");
    assert!(
        lines(&clean).contains(&format!("revision: {revision}, checkout clean").as_str()),
        "{clean}"
    );
    fs::write(directory.path().join("join.rs"), "changed\n").unwrap();
    let changed = receipt("changed");
    assert!(
        lines(&changed).contains(&format!("revision: {revision}, checkout with changes").as_str()),
        "{changed}"
    );
}

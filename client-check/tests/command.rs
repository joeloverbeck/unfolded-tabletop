//! Seam: [`Check::command`] and [`Outcome`], in an isolated `harness = false` test
//! executable so child-process exit codes and stdout/stderr are verified with no installed
//! client and no test-harness threads beside them.

use serde_json::json;
use std::path::Path;
use std::process::{Command, ExitCode, Output, Termination};
use unfolded_client_check::{Call, Check, Outcome};
use unfolded_client_launch::{Game, Pin};

const STAND_IN: Game = Game {
    claude_code: Pin {
        version: "0.0.0",
        model: "model-a",
        effort: "medium",
    },
    codex: Pin {
        version: "0.0.0",
        model: "model-b",
        effort: "medium",
    },
    writer: "test",
    server: "test",
    admission: "TEST_ADMISSION",
    opening: "Begin.",
    returning: "Continue.",
    examples: |_| Vec::new(),
};

fn uncalled_check() -> Check<'static> {
    Check {
        game: &STAND_IN,
        data: ".local/share/test",
        marker: "Type: ",
        look: Call {
            tool: "look",
            arguments: json!({}),
        },
        wait: Call {
            tool: "wait",
            arguments: json!({}),
        },
        table: &|_, _, _| panic!("table opener must not run when the command skips or refuses"),
        kept: Path::new("/nonexistent/client-check"),
    }
}

fn outcome_named(name: &str) -> Outcome {
    match name {
        "skipped" => Outcome::Skipped,
        "passed" => Outcome::Passed,
        "failed" => Outcome::Failed,
        other => panic!("unexpected outcome name: {other}"),
    }
}

fn run_child(args: &[&str]) -> Output {
    let exe = std::env::current_exe().expect("current test executable");
    Command::new(exe)
        .args(args)
        .output()
        .expect("spawn child test executable")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["__check", rest @ ..] => {
            return uncalled_check()
                .command(rest, |_| {
                    panic!("record must not run when the command skips or refuses")
                })
                .into();
        }
        ["__exit_code", name] => return ExitCode::from(outcome_named(name)),
        ["__terminate", name] => return Termination::report(outcome_named(name)),
        _ => {}
    }

    for (name, test) in [
        (
            "command_skips_with_exit_zero_and_usage_on_stdout",
            command_skips_with_exit_zero_and_usage_on_stdout as fn(),
        ),
        (
            "command_refuses_with_nonzero_exit_and_error_on_stderr",
            command_refuses_with_nonzero_exit_and_error_on_stderr,
        ),
        (
            "outcome_converts_to_expected_process_exit_status",
            outcome_converts_to_expected_process_exit_status,
        ),
    ] {
        test();
        println!("test {name} ... ok");
    }
    ExitCode::SUCCESS
}

fn command_skips_with_exit_zero_and_usage_on_stdout() {
    for words in [
        &[][..],
        &["some_test_name"][..],
        &["claude"][..],
        &["check"][..],
        &["--nocapture"][..],
    ] {
        let mut child_args = vec!["__check"];
        child_args.extend_from_slice(words);
        let output = run_child(&child_args);
        let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
        let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
        assert_eq!(
            output.status.code(),
            Some(0),
            "words {words:?}: stderr={stderr:?}"
        );
        assert!(stdout.contains("skipped"), "words {words:?}: {stdout:?}");
        assert!(
            stdout.contains("check claude codex"),
            "words {words:?}: {stdout:?}"
        );
        assert!(stderr.is_empty(), "words {words:?}: {stderr:?}");
    }
}

fn command_refuses_with_nonzero_exit_and_error_on_stderr() {
    for (words, expected) in [
        (&["check", "claud"][..], "claud"),
        (&["check", "claude", "cloud-tasks"][..], "cloud-tasks"),
        (&["check", "claude", "sitting", "--record"][..], "--record"),
    ] {
        let mut child_args = vec!["__check"];
        child_args.extend_from_slice(words);
        let output = run_child(&child_args);
        let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
        let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
        assert_eq!(
            output.status.code(),
            Some(1),
            "words {words:?}: stdout={stdout:?} stderr={stderr:?}"
        );
        assert!(stdout.is_empty(), "words {words:?}: {stdout:?}");
        assert!(stderr.contains(expected), "words {words:?}: {stderr:?}");
    }
}

fn outcome_converts_to_expected_process_exit_status() {
    for mode in ["__exit_code", "__terminate"] {
        for (name, expected_code) in [("skipped", 0), ("passed", 0), ("failed", 1)] {
            let output = run_child(&[mode, name]);
            assert_eq!(
                output.status.code(),
                Some(expected_code),
                "mode={mode} outcome={name}"
            );
        }
    }
}

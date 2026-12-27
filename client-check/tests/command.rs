//! Seam: [`Check::command`] and [`Part::named`], with no installed client.

use serde_json::json;
use std::path::Path;
use unfolded_client_check::{Call, Check, Outcome, Part, Stop};
use unfolded_client_launch::{Client, Game, Pin};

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
        table: unreachable_opener(),
        kept: Path::new("/nonexistent/client-check"),
    }
}

fn unreachable_opener() -> &'static unfolded_client_check::Opener<'static> {
    &|_, _, _| panic!("table opener must not run when the command skips or refuses")
}

#[test]
fn part_named_matches_every_known_part_and_refuses_unknowns() {
    let expected = [
        ("seats", Part::Seats),
        ("sitting", Part::Sitting),
        ("limit", Part::Stopped(Stop::Limit)),
        ("sign-in", Part::Stopped(Stop::SignIn)),
        ("cloud-tasks", Part::CloudTasks),
        ("left-alone", Part::LeftAlone),
    ];
    for (name, part) in expected {
        assert_eq!(Part::named(name), Some(part));
        assert_eq!(part.name(), name);
    }
    for unknown in [
        "",
        "check",
        "claude",
        "codex",
        "Seat",
        "left_alone",
        "--record",
    ] {
        assert_eq!(Part::named(unknown), None, "{unknown}");
    }
}

#[test]
fn command_skips_without_check_and_for_bare_check_or_cargo_options() {
    let cases: &[&[&str]] = &[
        &[],
        &["some_test_name"],
        &["claude"],
        &["codex"],
        &["claude", "codex"],
        &["claude", "sitting"],
        &["check"],
        &["-q"],
        &["--quiet"],
        &["--nocapture"],
        &["--list"],
        &["--ignored"],
        &["--format", "terse"],
        &["--exact", "check"],
        &["some_filter", "check", "claude"],
    ];
    let check = uncalled_check();
    for words in cases {
        let mut recorded: Vec<Client> = Vec::new();
        let outcome = check.command(*words, |client| {
            recorded.push(client);
            Ok("recorded".to_owned())
        });
        assert_eq!(outcome, Outcome::Skipped, "words: {words:?}");
        assert!(recorded.is_empty(), "words: {words:?}");
    }
}

#[test]
fn command_refuses_bad_words_and_record_with_named_parts_before_running() {
    let cases: &[&[&str]] = &[
        &["check", "claud"],
        &["check", "sitting"],
        &["check", "--record"],
        &["check", "--nocapture"],
        &["check", "claude", "bogus"],
        &["check", "codex", "bogus"],
        &["check", "claude", "--recrod"],
        &["check", "claude", "--nocapture"],
        &["check", "claude", "cloud-tasks"],
        &["check", "claude", "left-alone"],
        &["check", "claude", "seats", "cloud-tasks"],
        &["check", "claude", "claude"],
        &["check", "codex", "sitting", "sitting"],
        &["check", "claude", "sitting", "--record"],
        &["check", "--record", "claude", "sitting"],
        &["check", "claude", "codex", "sitting", "--record"],
        &["check", "claude", "sitting", "codex", "--record"],
        &[
            "check", "claude", "seats", "sitting", "limit", "sign-in", "--record",
        ],
    ];
    let check = uncalled_check();
    for words in cases {
        let mut recorded: Vec<Client> = Vec::new();
        let outcome = check.command(*words, |client| {
            recorded.push(client);
            Ok("recorded".to_owned())
        });
        assert_eq!(outcome, Outcome::Failed, "words: {words:?}");
        assert!(recorded.is_empty(), "words: {words:?}");
    }
}

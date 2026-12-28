//! The shared client-check command: reading the words after any of the game's own,
//! skipping unless asked with `check`, running clients side by side, printing what was
//! seen and any problems, and recording a full pass when `--record` is given.

use crate::{Findings, Part};
use std::io::{self, Write};
use std::process::{ExitCode, Termination};
use unfolded_client_launch::Client;

/// Writes to standard output via `print!` so libtest captures it during tests while
/// `harness = false` binaries still stream directly to stdout.
pub(crate) struct Stdout;

impl Write for Stdout {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        print!("{}", String::from_utf8_lossy(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stdout().flush()
    }
}

/// Writes to standard error via `eprint!` so libtest captures it during tests while
/// `harness = false` binaries still stream directly to stderr.
pub(crate) struct Stderr;

impl Write for Stderr {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        eprint!("{}", String::from_utf8_lossy(buf));
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

/// What [`Check::command`](crate::Check::command) did.
///
/// Implements [`Termination`], so a test's `main` can return it directly, and converts to
/// [`ExitCode`] with [`ExitCode::from`]: [`Skipped`](Self::Skipped) and
/// [`Passed`](Self::Passed) are [`ExitCode::SUCCESS`], and [`Failed`](Self::Failed) is
/// [`ExitCode::FAILURE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The words did not ask for a check, so nothing ran.
    Skipped,
    /// Every requested client passed, and every requested pass was recorded.
    Passed,
    /// The words were refused, a client found problems, or a pass could not be recorded.
    Failed,
}

impl From<Outcome> for ExitCode {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Skipped | Outcome::Passed => Self::SUCCESS,
            Outcome::Failed => Self::FAILURE,
        }
    }
}

impl Termination for Outcome {
    fn report(self) -> ExitCode {
        self.into()
    }
}

const SKIPPED: &str = "client check: skipped. Run with `-- check claude codex` \
    (add `--record` to record a pass, or name parts after a client).";

struct Request {
    asked: Vec<(Client, Vec<Part>)>,
    record: bool,
}

fn client_names() -> String {
    Client::ALL
        .into_iter()
        .map(Client::name)
        .collect::<Vec<_>>()
        .join(", ")
}

fn part_names(client: Client) -> String {
    Part::EVERY
        .into_iter()
        .filter(|part| part.applies_to(client))
        .map(Part::name)
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse(rest: &[&str]) -> Result<Request, String> {
    let mut asked: Vec<(Client, Vec<Part>)> = Vec::new();
    let mut record = false;
    for &word in rest {
        if word == "--record" {
            record = true;
        } else if let Some(client) = Client::named(word) {
            if asked.iter().any(|(seen, _)| *seen == client) {
                return Err(format!("client check: `{word}` was named more than once."));
            }
            asked.push((client, Vec::new()));
        } else if let Some((current, parts)) = asked.last_mut() {
            let Some(part) = Part::named(word) else {
                return Err(format!(
                    "client check: unknown word `{word}`; clients are {}; parts for {} are {}; \
                     option is --record.",
                    client_names(),
                    current.name(),
                    part_names(*current),
                ));
            };
            if !part.applies_to(*current) {
                return Err(format!(
                    "client check: `{word}` is a part of codex's check alone; {} parts are: {}.",
                    current.name(),
                    part_names(*current),
                ));
            }
            if parts.contains(&part) {
                return Err(format!(
                    "client check: part `{word}` was named more than once for {}.",
                    current.name(),
                ));
            }
            parts.push(part);
        } else if Part::named(word).is_some() {
            return Err(format!(
                "client check: name a client before part `{word}`; clients are {}.",
                client_names(),
            ));
        } else {
            return Err(format!(
                "client check: unknown client `{word}`; clients are {} (option: --record).",
                client_names(),
            ));
        }
    }
    if asked.is_empty() {
        return Err(format!(
            "client check: name a client after `check`; clients are {}.",
            client_names(),
        ));
    }
    if record && asked.iter().any(|(_, parts)| !parts.is_empty()) {
        return Err(
            "client check: --record cannot be used when a part is named; run every part to \
             record a pass."
                .to_owned(),
        );
    }
    Ok(Request { asked, record })
}

/// Run the client-check command against `run` and `record`, writing output to `out` and
/// problems/refusals to `err`.
pub(crate) fn run<I, S>(
    words: I,
    run: impl Fn(Client, Option<&[Part]>) -> Findings + Sync,
    mut record: impl FnMut(Client) -> Result<String, String>,
    out: &mut impl Write,
    err: &mut impl Write,
) -> Outcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let words: Vec<String> = words.into_iter().map(|w| w.as_ref().to_owned()).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let rest = match words.as_slice() {
        ["check", rest @ ..] if !rest.is_empty() => rest,
        _ => {
            let _ = writeln!(out, "{SKIPPED}");
            let _ = out.flush();
            return Outcome::Skipped;
        }
    };
    let request = match parse(rest) {
        Ok(request) => request,
        Err(why) => {
            let _ = writeln!(err, "{why}");
            let _ = err.flush();
            return Outcome::Failed;
        }
    };
    let results: Vec<(Client, Vec<Part>, Findings)> = std::thread::scope(|scope| {
        let running: Vec<_> = request
            .asked
            .into_iter()
            .map(|(client, parts)| {
                let run = &run;
                let handle = scope.spawn(move || {
                    let found = if parts.is_empty() {
                        run(client, None)
                    } else {
                        run(client, Some(&parts))
                    };
                    (parts, found)
                });
                (client, handle)
            })
            .collect();
        running
            .into_iter()
            .map(|(client, handle)| {
                let (parts, found) = handle.join().unwrap_or_else(|_| {
                    (
                        Vec::new(),
                        Findings {
                            seen: Vec::new(),
                            problems: vec!["the check panicked, as it says above".to_owned()],
                        },
                    )
                });
                (client, parts, found)
            })
            .collect()
    });
    let mut failed = false;
    for (client, parts, found) in results {
        let name = client.name();
        for seen in &found.seen {
            let _ = writeln!(out, "{name}: {seen}");
        }
        for problem in &found.problems {
            let _ = writeln!(err, "{name} FAILS: {problem}");
        }
        if !found.problems.is_empty() {
            let count = found.problems.len();
            let noun = if count == 1 { "problem" } else { "problems" };
            let _ = writeln!(out, "{name}: {count} {noun}; nothing was recorded.");
            failed = true;
        } else if request.record {
            match record(client) {
                Ok(note) if note.trim().is_empty() => {
                    let _ = writeln!(out, "{name}: 0 problems; recorded.");
                }
                Ok(note) => {
                    let _ = writeln!(out, "{name}: 0 problems.");
                    let _ = writeln!(out, "{name}: {note}");
                }
                Err(why) => {
                    let _ = writeln!(out, "{name}: 0 problems.");
                    let _ = writeln!(err, "{name} FAILS: {why}");
                    failed = true;
                }
            }
        } else if parts.is_empty() {
            let _ = writeln!(
                out,
                "{name}: 0 problems; nothing was recorded (pass --record to record a pass)."
            );
        } else {
            let _ = writeln!(
                out,
                "{name}: 0 problems for the parts named; nothing was recorded."
            );
        }
        let _ = out.flush();
        let _ = err.flush();
    }
    if failed {
        Outcome::Failed
    } else {
        Outcome::Passed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stop;
    use std::sync::{Barrier, Mutex};

    fn capture<I, S>(
        words: I,
        check: impl Fn(Client, Option<&[Part]>) -> Findings + Sync,
        record: impl FnMut(Client) -> Result<String, String>,
    ) -> (Outcome, String, String)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let outcome = run(words, check, record, &mut out, &mut err);
        (
            outcome,
            String::from_utf8(out).expect("utf-8 stdout"),
            String::from_utf8(err).expect("utf-8 stderr"),
        )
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
    fn skips_and_explains_how_to_run_without_running_or_recording() {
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
        for words in cases {
            let (outcome, out, err) = capture(
                *words,
                |_, _| panic!("check must not run on skip for {words:?}"),
                |_| panic!("record must not run on skip for {words:?}"),
            );
            assert_eq!(outcome, Outcome::Skipped, "{words:?}");
            assert!(out.contains("skipped"), "{words:?}: {out}");
            assert!(out.contains("check"), "{words:?}: {out}");
            assert!(out.contains("claude"), "{words:?}: {out}");
            assert!(out.contains("codex"), "{words:?}: {out}");
            assert!(out.contains("--record"), "{words:?}: {out}");
            assert!(err.is_empty(), "{words:?}: {err}");
        }
    }

    #[test]
    fn refuses_unknown_words_and_names_what_exists() {
        let cases: &[(&[&str], &[&str])] = &[
            (&["check", "claud"], &["claud", "claude", "codex"]),
            (&["check", "--foo"], &["--foo", "claude", "codex"]),
            (
                &["check", "--nocapture"],
                &["--nocapture", "claude", "codex"],
            ),
            (&["check", "sitting"], &["sitting", "claude", "codex"]),
            (&["check", "--record"], &["claude", "codex"]),
            (
                &["check", "claude", "bogus"],
                &[
                    "bogus", "claude", "codex", "seats", "sitting", "limit", "sign-in", "--record",
                ],
            ),
            (
                &["check", "codex", "bogus"],
                &[
                    "bogus",
                    "claude",
                    "codex",
                    "seats",
                    "sitting",
                    "limit",
                    "sign-in",
                    "cloud-tasks",
                    "left-alone",
                    "--record",
                ],
            ),
            (
                &["check", "claude", "--recrod"],
                &["--recrod", "claude", "codex", "--record"],
            ),
            (
                &["check", "claude", "--nocapture"],
                &["--nocapture", "claude", "codex", "--record"],
            ),
            (
                &["check", "claude", "cloud-tasks"],
                &[
                    "cloud-tasks",
                    "codex",
                    "seats",
                    "sitting",
                    "limit",
                    "sign-in",
                ],
            ),
            (
                &["check", "claude", "left-alone"],
                &[
                    "left-alone",
                    "codex",
                    "seats",
                    "sitting",
                    "limit",
                    "sign-in",
                ],
            ),
            (
                &["check", "claude", "seats", "cloud-tasks"],
                &[
                    "cloud-tasks",
                    "codex",
                    "seats",
                    "sitting",
                    "limit",
                    "sign-in",
                ],
            ),
            (&["check", "claude", "claude"], &["claude"]),
            (
                &["check", "codex", "sitting", "sitting"],
                &["sitting", "codex"],
            ),
        ];
        for (words, expected) in cases {
            let (outcome, out, err) = capture(
                *words,
                |_, _| panic!("check must not run on refusal for {words:?}"),
                |_| panic!("record must not run on refusal for {words:?}"),
            );
            assert_eq!(outcome, Outcome::Failed, "{words:?}");
            assert!(out.is_empty(), "{words:?}: {out}");
            for token in *expected {
                assert!(
                    err.contains(token),
                    "{words:?}: expected {token:?} in {err:?}"
                );
            }
        }
    }

    #[test]
    fn refuses_record_with_any_named_part_before_running() {
        let cases: &[&[&str]] = &[
            &["check", "claude", "sitting", "--record"],
            &["check", "--record", "claude", "sitting"],
            &["check", "claude", "codex", "sitting", "--record"],
            &["check", "claude", "sitting", "codex", "--record"],
            &[
                "check", "claude", "seats", "sitting", "limit", "sign-in", "--record",
            ],
        ];
        for words in cases {
            let (outcome, out, err) = capture(
                *words,
                |_, _| panic!("check must not run when --record has a named part: {words:?}"),
                |_| panic!("record must not run when --record has a named part: {words:?}"),
            );
            assert_eq!(outcome, Outcome::Failed, "{words:?}");
            assert!(out.is_empty(), "{words:?}: {out}");
            assert!(err.contains("--record"), "{words:?}: {err}");
        }
    }

    #[test]
    fn runs_one_client_for_all_parts_or_named_parts_without_recording() {
        let seen_calls = Mutex::new(Vec::new());
        let (outcome, out, err) = capture(
            ["check", "claude"],
            |client, parts| {
                seen_calls
                    .lock()
                    .unwrap()
                    .push((client, parts.map(<[Part]>::to_vec)));
                Findings {
                    seen: vec!["seats: offered look_around".to_owned()],
                    problems: Vec::new(),
                }
            },
            |_| panic!("record must not run without --record"),
        );
        assert_eq!(outcome, Outcome::Passed);
        assert_eq!(
            *seen_calls.lock().unwrap(),
            vec![(Client::ClaudeCode, None)]
        );
        assert!(out.contains("claude: seats: offered look_around"), "{out}");
        assert!(out.contains("nothing was recorded"), "{out}");
        assert!(err.is_empty(), "{err}");

        let part_calls = Mutex::new(Vec::new());
        let (outcome, out, err) = capture(
            ["check", "codex", "sitting", "cloud-tasks", "left-alone"],
            |client, parts| {
                part_calls
                    .lock()
                    .unwrap()
                    .push((client, parts.map(<[Part]>::to_vec)));
                Findings {
                    seen: vec![
                        "sitting: held wait".to_owned(),
                        "cloud-tasks: refused cloud".to_owned(),
                    ],
                    problems: Vec::new(),
                }
            },
            |_| panic!("record must not run without --record"),
        );
        assert_eq!(outcome, Outcome::Passed);
        assert_eq!(
            *part_calls.lock().unwrap(),
            vec![(
                Client::Codex,
                Some(vec![Part::Sitting, Part::CloudTasks, Part::LeftAlone])
            )]
        );
        assert!(out.contains("codex: sitting: held wait"), "{out}");
        assert!(out.contains("codex: cloud-tasks: refused cloud"), "{out}");
        assert!(out.contains("nothing was recorded"), "{out}");
        assert!(err.is_empty(), "{err}");
    }

    #[test]
    fn runs_both_clients_side_by_side_and_prefixes_each_clients_output() {
        let barrier = Barrier::new(2);
        let calls = Mutex::new(Vec::new());
        let (outcome, out, err) = capture(
            ["check", "codex", "limit", "claude", "seats", "sign-in"],
            |client, parts| {
                // Only finishes if both clients run concurrently.
                barrier.wait();
                calls
                    .lock()
                    .unwrap()
                    .push((client, parts.map(<[Part]>::to_vec)));
                Findings {
                    seen: vec![format!("saw {}", client.name())],
                    problems: Vec::new(),
                }
            },
            |_| panic!("record must not run without --record"),
        );
        assert_eq!(outcome, Outcome::Passed);
        assert!(err.is_empty(), "{err}");
        let mut calls = calls.into_inner().unwrap();
        calls.sort_by_key(|(client, _)| *client);
        assert_eq!(
            calls,
            vec![
                (
                    Client::ClaudeCode,
                    Some(vec![Part::Seats, Part::Stopped(Stop::SignIn)])
                ),
                (Client::Codex, Some(vec![Part::Stopped(Stop::Limit)])),
            ]
        );
        let codex_pos = out.find("codex: saw codex").expect("codex seen");
        let claude_pos = out.find("claude: saw claude").expect("claude seen");
        assert!(codex_pos < claude_pos, "requested order preserved: {out}");
    }

    #[test]
    fn reports_problems_with_client_name_and_fails_exit_status() {
        let (outcome, out, err) = capture(
            ["check", "claude", "codex"],
            |client, _| match client {
                Client::ClaudeCode => Findings {
                    seen: vec!["seats: saw sentry".to_owned()],
                    problems: Vec::new(),
                },
                Client::Codex => Findings {
                    seen: vec!["sitting: saw captain".to_owned()],
                    problems: vec![
                        "sitting: extra turn".to_owned(),
                        "limit: paid route".to_owned(),
                    ],
                },
            },
            |_| panic!("record must not run without --record"),
        );
        assert_eq!(outcome, Outcome::Failed);
        assert!(out.contains("claude: seats: saw sentry"), "{out}");
        assert!(out.contains("codex: sitting: saw captain"), "{out}");
        assert!(out.contains("nothing was recorded"), "{out}");
        assert!(err.contains("codex FAILS: sitting: extra turn"), "{err}");
        assert!(err.contains("codex FAILS: limit: paid route"), "{err}");
        assert!(!err.contains("claude"), "{err}");
    }

    #[test]
    fn catches_panicking_check_thread_as_client_failure() {
        for words in [
            &["check", "claude"][..],
            &["check", "claude", "--record"][..],
        ] {
            let (outcome, out, err) = capture(
                words,
                |_, _| panic!("boom inside check"),
                |_| panic!("record must not run on panic"),
            );
            assert_eq!(outcome, Outcome::Failed, "{words:?}");
            assert!(out.contains("nothing was recorded"), "{words:?}: {out}");
            assert!(err.contains("claude FAILS:"), "{words:?}: {err}");
        }
    }

    #[test]
    fn records_each_passing_client_when_record_is_passed_in_any_position() {
        for words in [
            &["check", "claude", "codex", "--record"][..],
            &["check", "--record", "claude", "codex"][..],
            &["check", "claude", "--record", "codex"][..],
        ] {
            let mut recorded = Vec::new();
            let (outcome, out, err) = capture(
                words,
                |_, _| Findings::default(),
                |client| {
                    recorded.push(client);
                    Ok(format!("recorded {} 1.0", client.name()))
                },
            );
            assert_eq!(outcome, Outcome::Passed, "{words:?}");
            assert_eq!(
                recorded,
                vec![Client::ClaudeCode, Client::Codex],
                "{words:?}"
            );
            assert!(out.contains("claude: recorded claude 1.0"), "{out}");
            assert!(out.contains("codex: recorded codex 1.0"), "{out}");
            assert!(!out.contains("nothing was recorded"), "{out}");
            assert!(err.is_empty(), "{err}");
        }

        // Empty note from the game still confirms recording.
        let mut recorded = Vec::new();
        let (outcome, out, err) = capture(
            ["check", "claude", "--record"],
            |_, _| Findings::default(),
            |client| {
                recorded.push(client);
                Ok(String::new())
            },
        );
        assert_eq!(outcome, Outcome::Passed);
        assert_eq!(recorded, vec![Client::ClaudeCode]);
        assert!(out.contains("claude: 0 problems; recorded."), "{out}");
        assert!(!out.contains("nothing was recorded"), "{out}");
        assert!(err.is_empty(), "{err}");
    }

    #[test]
    fn records_only_the_client_that_passed_every_part() {
        let mut recorded = Vec::new();
        let (outcome, out, err) = capture(
            ["check", "claude", "codex", "--record"],
            |client, _| match client {
                Client::ClaudeCode => Findings::default(),
                Client::Codex => Findings {
                    seen: Vec::new(),
                    problems: vec!["seats: wrong version".to_owned()],
                },
            },
            |client| {
                recorded.push(client);
                Ok("recorded for version 2.1.358".to_owned())
            },
        );
        assert_eq!(outcome, Outcome::Failed);
        assert_eq!(recorded, vec![Client::ClaudeCode]);
        assert!(
            out.contains("claude: recorded for version 2.1.358"),
            "{out}"
        );
        assert!(
            out.contains("codex: 1 problem; nothing was recorded."),
            "{out}"
        );
        assert!(err.contains("codex FAILS: seats: wrong version"), "{err}");
    }

    #[test]
    fn recording_failure_prints_games_words_and_fails_exit_status() {
        let mut attempted = Vec::new();
        let (outcome, out, err) = capture(
            ["check", "claude", "codex", "--record"],
            |_, _| Findings::default(),
            |client| {
                attempted.push(client);
                match client {
                    Client::ClaudeCode => {
                        Err("cannot write client-check.json: read-only".to_owned())
                    }
                    Client::Codex => Ok("Recorded: Codex 0.180.0".to_owned()),
                }
            },
        );
        assert_eq!(outcome, Outcome::Failed);
        assert_eq!(attempted, vec![Client::ClaudeCode, Client::Codex]);
        assert!(
            err.contains("claude FAILS: cannot write client-check.json: read-only"),
            "{err}"
        );
        assert!(!err.contains("codex"), "{err}");
        assert!(out.contains("codex: Recorded: Codex 0.180.0"), "{out}");
    }
}

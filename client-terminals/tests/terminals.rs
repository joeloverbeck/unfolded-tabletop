//! Seam: [`Terminals`], on real `tmux` servers, with a stand-in for a game's launcher and
//! the client that it runs. The stand-in writes the seat's record as `unfolded-tool-server`
//! does, shows the prompt that each client was seen to show, and logs what is typed into it
//! and whether it was ready for that.

use std::cell::Cell;
use std::ffi::OsString;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use unfolded_client_launch::{Client, Start};
use unfolded_client_terminals::{Arriving, Heard, Missing, NotWoken, Terminals, Unopened, Window};

/// What the stand-in shows before the line to type into it.
const MARKER: &str = "It's #1, 100% sure; type: ";

/// Longer than any stand-in takes for what it does.
const PATIENCE: Duration = Duration::from_secs(20);

/// A stand-in for a launcher and its client, whose arguments are its log, its record,
/// its marker and then its part, one step a word:
///
/// - `line=TEXT` shows the marker and the line to type, as a launcher does, and clears the
///   screen, as a client that redraws does;
/// - `list` and `call` add the session's requests to the record; `prompt=GLYPH` shows a
///   prompt; `works` redraws for the rest of its life, and `ticks` a number
///   every 1.1 seconds; `retries` shows once that its turn runs; `end` ends it;
/// - `on-key` calls the table at the first character, before Enter;
///   `wait=NAME` waits for the test to leave a file next to the log;
///   a number waits that many tenths of a second; `busy` takes the next Ctrl-C to end a
///   turn, and `deaf` takes no notice of any.
///
/// Once its part is over it reads what is typed. Ctrl-C twice within a second ends it.
const STAND_IN: &str = r#"#!/usr/bin/env bash
log=$1 record=$2 marker=$3
shift 3
listed='' shown='' last=0 busy='' deaf=''
echo "pid $$" >>"$log"
interrupted() {
  [[ -n $deaf ]] && return
  if [[ -n $busy ]]; then busy=''; echo 'turn ended' >>"$log"; return; fi
  local now=$((${EPOCHREALTIME//[.,]/} / 1000))
  if ((now - last < 1000)); then echo 'closed by Ctrl-C' >>"$log"; exit 0; fi
  last=$now
}
trap interrupted INT
asked() { printf '{"received":{"jsonrpc":"2.0","id":1,"method":"%s"}}\n' "$1" >>"$record"; }
part=''
hear() {
  typed=''
  if ! IFS= read -r -t "$1" typed; then part+=$typed; return; fi
  local state='when ready'
  [[ -n $shown ]] || state='before its prompt'
  [[ -n $listed ]] || state='before its tools'
  echo "typed $state: $part$typed" >>"$log"
  part=''
}
for step; do
  case $step in
    line=*) printf '%s%s\n' "$marker" "${step#line=}"; printf '\033[2J\033[H' ;;
    list) asked tools/list; listed=1 ;;
    call) asked tools/call ;;
    on-key) IFS= read -r -n 1 part && asked tools/call ;;
    wait=*) while [[ ! -e $log.${step#wait=} ]]; do hear 0.1; done ;;
    prompt=*) printf '%s ' "${step#prompt=}"; shown=1 ;;
    busy) busy=1 ;;
    deaf) deaf=1 ;;
    end) exit 3 ;;
    works) while :; do printf '\r%s %s' '❯' "$EPOCHREALTIME"; hear 0.1; done ;;
    retries) printf '%s esc to interrupt' '❯'; echo drew >>"$log" ;;
    ticks) for ((n = 0; ; n++)); do printf '\r%s %s' '❯' "$n"; echo drew >>"$log"; hear 1.1; done ;;
    *) for ((tenth = 0; tenth < step; tenth++)); do hear 0.1; done ;;
  esac
done
while :; do hear 0.1; done
"#;

/// A table of a test's own, whose terminals end with it.
struct Table {
    dir: tempfile::TempDir,
    terminals: Terminals,
}

impl Table {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("stand-in"), STAND_IN).unwrap();
        Self {
            terminals: Terminals::of(&dir.path().join("table.db")),
            dir,
        }
    }

    fn folder(&self, seat: &str) -> PathBuf {
        self.dir.path().join("sessions").join(seat)
    }

    /// Open `seat`'s window on a stand-in for `client` that plays `part`.
    fn opens(
        &self,
        seat: &str,
        client: Client,
        start: Start,
        part: &[&str],
    ) -> Result<Arriving, Unopened> {
        let folder = self.folder(seat);
        std::fs::create_dir_all(&folder).unwrap();
        let mut launcher: Vec<OsString> = vec![
            "bash".into(),
            self.dir.path().join("stand-in").into(),
            self.log_path(seat).into(),
            folder.with_extension("jsonl").into(),
            MARKER.into(),
        ];
        launcher.extend(part.iter().map(OsString::from));
        self.terminals.open(&Window {
            seat,
            client,
            start,
            folder: &folder,
            launcher: &launcher,
            marker: MARKER,
        })
    }

    fn log_path(&self, seat: &str) -> PathBuf {
        self.dir.path().join(format!("{seat}.log"))
    }

    fn log(&self, seat: &str) -> String {
        std::fs::read_to_string(self.log_path(seat)).unwrap_or_default()
    }

    /// Let the stand-in pass its `wait` step.
    fn signal(&self, seat: &str, name: &str) {
        std::fs::write(self.log_path(seat).with_added_extension(name), "").unwrap();
    }

    /// Wait until `seat`'s stand-in has logged `line`.
    fn until_logged(&self, seat: &str, line: &str) {
        let start = Instant::now();
        while !self.log(seat).contains(line) {
            assert!(
                start.elapsed() < PATIENCE,
                "never {line}: {}",
                self.log(seat)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn until_closed(&self, seat: &str) {
        let start = Instant::now();
        while self.terminals.is_open(seat) {
            assert!(start.elapsed() < PATIENCE, "{seat} stays open");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait until `seat`'s stand-in no longer runs.
    fn until_ended(&self, seat: &str) {
        let start = Instant::now();
        while !ended(&self.log(seat)) {
            assert!(start.elapsed() < PATIENCE, "{seat} still runs");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What is heard of `arriving` until it is up or is given up on.
    fn arrives(&self, arriving: &Arriving, patience: Duration) -> Vec<Heard> {
        let mut heard = Vec::new();
        self.terminals
            .arrive(arriving, patience, &|| false, &mut |news| heard.push(news));
        heard
    }

    /// Where its `tmux` server listens, by tmux's manual.
    fn socket(&self) -> PathBuf {
        let owner = std::fs::metadata(self.dir.path()).unwrap().uid();
        let sockets = std::env::var_os("TMUX_TMPDIR").unwrap_or_else(|| "/tmp".into());
        Path::new(&sockets)
            .join(format!("tmux-{owner}"))
            .join(self.terminals.server())
    }

    /// What is heard of `arriving`, which is up, about its first call.
    fn calls(&self, arriving: &Arriving, patience: Duration) -> Vec<Heard> {
        let mut heard = Vec::new();
        self.terminals
            .first_call(arriving, patience, &|| false, &mut |news| heard.push(news));
        heard
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        self.terminals.end();
    }
}

fn typed(log: &str) -> Vec<&str> {
    log.lines()
        .filter(|line| line.starts_with("typed "))
        .collect()
}

fn ended(log: &str) -> bool {
    let pid = log.lines().find_map(|line| line.strip_prefix("pid "));
    !Path::new("/proc").join(pid.expect("a process id")).exists()
}

#[test]
fn a_line_is_typed_once_when_the_tools_are_listed_and_the_prompt_shows() {
    let table = Table::new();
    let prompt_first = ["line=Sit down.", "prompt=❯", "10", "list"];
    let tools_first = ["line=Sit down again.", "list", "10", "prompt=›"];
    let red = table
        .opens("red", Client::ClaudeCode, Start::Fresh, &prompt_first)
        .unwrap();
    let blue = table
        .opens("blue", Client::Codex, Start::Continued, &tools_first)
        .unwrap();

    assert_eq!(
        table.arrives(&red, PATIENCE),
        [Heard::Connected, Heard::Up(Some("Sit down.".to_owned()))]
    );
    assert_eq!(
        table.arrives(&blue, PATIENCE),
        [
            Heard::Connected,
            Heard::Up(Some("Sit down again.".to_owned()))
        ]
    );

    table.until_logged("blue", "typed");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(typed(&table.log("red")), ["typed when ready: Sit down."]);
    assert_eq!(
        typed(&table.log("blue")),
        ["typed when ready: Sit down again."]
    );
}

#[test]
fn a_fresh_codex_session_is_up_with_nothing_typed_and_its_first_call_is_heard() {
    let table = Table::new();
    let part = ["prompt=›", "list", "20", "call"];
    let red = table
        .opens("red", Client::Codex, Start::Fresh, &part)
        .unwrap();

    assert_eq!(
        table.arrives(&red, PATIENCE),
        [Heard::Connected, Heard::Up(None)]
    );
    assert_eq!(table.calls(&red, PATIENCE), [Heard::Called]);
    assert_eq!(typed(&table.log("red")), [""; 0]);
}

#[test]
fn arrival_reports_exit_before_or_after_up_but_a_recorded_call_wins() {
    let table = Table::new();
    let follow = |seat: &str, part: &[&str]| {
        let arriving = table
            .opens(seat, Client::Codex, Start::Fresh, part)
            .unwrap();
        // The first read sees every request together, after exit and the call deadline.
        table.until_closed(seat);
        let mut progress = Vec::new();
        let outcome = table.terminals.arrive_and_wait_for_call(
            &arriving,
            PATIENCE,
            Duration::ZERO,
            &|| false,
            &mut |news| progress.push(news),
        );
        assert!(typed(&table.log(seat)).is_empty());
        (progress, outcome)
    };
    let up = vec![Heard::Connected, Heard::Up(None)];
    assert_eq!(follow("before", &["end"]), (vec![], Some(Heard::Ended)));
    assert_eq!(
        follow("after", &["list", "end"]),
        (up.clone(), Some(Heard::Ended))
    );
    assert_eq!(
        follow("called", &["list", "call", "end"]),
        (up, Some(Heard::Called))
    );
}

#[test]
fn arrival_can_inspect_before_typing_and_wait_longer_for_the_call() {
    let table = Table::new();
    let part = ["line=Sit.", "prompt=❯", "list", "wait=answer", "25", "call"];
    let red = table
        .opens("red", Client::ClaudeCode, Start::Fresh, &part)
        .unwrap();
    let mut progress = Vec::new();
    let outcome = table.terminals.arrive_and_wait_for_call(
        &red,
        Duration::from_secs(2),
        PATIENCE,
        &|| false,
        &mut |news| {
            match news {
                Heard::Connected => assert!(typed(&table.log("red")).is_empty()),
                Heard::Up(_) => {
                    table.until_logged("red", "typed");
                    table.signal("red", "answer");
                }
                _ => panic!("unexpected progress {news:?}"),
            }
            progress.push(news);
        },
    );
    assert_eq!(
        progress,
        [Heard::Connected, Heard::Up(Some("Sit.".to_owned()))]
    );
    assert_eq!(outcome, Some(Heard::Called));
    assert_eq!(typed(&table.log("red")), ["typed when ready: Sit."]);
}

#[test]
fn cancelling_arrival_stops_before_typing_or_before_crediting_an_early_call() {
    let table = Table::new();
    let part = ["line=Sit down.", "prompt=❯", "list", "call"];
    let red = table
        .opens("red", Client::ClaudeCode, Start::Fresh, &part)
        .unwrap();
    assert_eq!(table.calls(&red, PATIENCE), [Heard::Called]);

    // Resume the same arrival after stopping at entry, then at connection.
    let cancel_at = |last: Option<Heard>| {
        let stopped = Cell::new(last.is_none());
        let mut progress = Vec::new();
        let outcome = table.terminals.arrive_and_wait_for_call(
            &red,
            PATIENCE,
            PATIENCE,
            &|| stopped.get(),
            &mut |news| {
                stopped.set(Some(&news) == last.as_ref());
                progress.push(news);
            },
        );
        assert_eq!(outcome, None);
        progress
    };
    assert!(cancel_at(None).is_empty());
    assert_eq!(cancel_at(Some(Heard::Connected)), [Heard::Connected]);
    assert!(typed(&table.log("red")).is_empty());

    let up = Heard::Up(Some("Sit down.".to_owned()));
    assert_eq!(cancel_at(Some(up.clone())), [Heard::Connected, up]);
    table.until_logged("red", "typed");
    assert_eq!(typed(&table.log("red")), ["typed when ready: Sit down."]);
}

#[test]
fn arrival_stops_at_what_is_missing_even_if_a_call_is_on_record() {
    let table = Table::new();
    for (seat, part, missing) in [
        ("tools", ["line=Sit.", "prompt=❯", "call"], Missing::Tools),
        ("line", ["list", "prompt=❯", "call"], Missing::Line),
        ("prompt", ["line=Sit.", "list", "call"], Missing::Prompt),
    ] {
        let arriving = table
            .opens(seat, Client::ClaudeCode, Start::Fresh, &part)
            .unwrap();
        let mut progress = Vec::new();
        let outcome = table.terminals.arrive_and_wait_for_call(
            &arriving,
            Duration::from_secs(1),
            PATIENCE,
            &|| false,
            &mut |news| progress.push(news),
        );
        if missing == Missing::Tools {
            assert!(progress.is_empty());
        } else {
            assert_eq!(progress, [Heard::Connected]);
        }
        assert_eq!(outcome, Some(Heard::NotReady(missing)));
        assert!(table.terminals.is_open(seat));
        assert!(typed(&table.log(seat)).is_empty());
    }
}

#[test]
fn arrival_gets_its_own_wait_but_the_call_is_due_from_opening() {
    let table = Table::new();
    table
        .opens("red", Client::Codex, Start::Fresh, &["list", "call", "end"])
        .unwrap();
    table.until_closed("red");
    let part = [
        "line=Again.",
        "prompt=›",
        "wait=ready",
        "list",
        "wait=answer",
        "10",
        "call",
    ];
    let red = table
        .opens("red", Client::Codex, Start::Continued, &part)
        .unwrap();

    // Both limits would be spent if measured from opening. The new session
    // still has its whole arrival wait in which to ask for its tools.
    let to_arrive = Duration::from_secs(2);
    let from_open = Duration::from_secs(3);
    std::thread::sleep(from_open);
    let mut progress = Vec::new();
    let outcome = std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            table.signal("red", "ready");
        });
        table.terminals.arrive_and_wait_for_call(
            &red,
            to_arrive,
            from_open,
            &|| false,
            &mut |news| {
                if matches!(news, Heard::Up(_)) {
                    // This call would be in time if the clock restarted at Up.
                    table.signal("red", "answer");
                }
                progress.push(news);
            },
        )
    });
    assert_eq!(
        progress,
        [Heard::Connected, Heard::Up(Some("Again.".to_owned()))]
    );
    assert_eq!(outcome, Some(Heard::Silent));
    assert!(table.terminals.is_open("red"));
    assert_eq!(table.calls(&red, PATIENCE), [Heard::Called]);
    assert_eq!(typed(&table.log("red")), ["typed when ready: Again."]);
}

#[test]
fn a_client_that_is_not_up_in_time_is_told_with_what_it_lacks_and_stays_open() {
    let table = Table::new();
    let patience = Duration::from_secs(3);
    let opens = |seat, part: &[&str]| {
        table
            .opens(seat, Client::ClaudeCode, Start::Fresh, part)
            .unwrap()
    };
    let no_tools = opens("no-tools", &["line=Sit down.", "prompt=❯"]);
    let no_line = opens("no-line", &["prompt=❯", "list"]);
    let no_prompt = opens("no-prompt", &["line=Sit down.", "prompt=›", "list"]);

    let heard = |arriving| {
        // Each has its time from here, whichever is looked at first.
        table.arrives(arriving, patience)
    };
    assert_eq!(heard(&no_tools), [Heard::NotReady(Missing::Tools)]);
    assert_eq!(
        heard(&no_line),
        [Heard::Connected, Heard::NotReady(Missing::Line)]
    );
    assert_eq!(
        heard(&no_prompt),
        [Heard::Connected, Heard::NotReady(Missing::Prompt)]
    );
    for seat in ["no-tools", "no-line", "no-prompt"] {
        assert!(table.terminals.is_open(seat), "{seat}");
        assert_eq!(typed(&table.log(seat)), [""; 0], "{seat}");
    }
}

#[test]
fn a_client_that_ends_before_it_calls_the_game_is_told() {
    let table = Table::new();
    let refused = table
        .opens("red", Client::ClaudeCode, Start::Continued, &["end"])
        .unwrap();
    let left = ["list", "10", "end"];
    let left = table
        .opens("blue", Client::Codex, Start::Fresh, &left)
        .unwrap();
    let called_and_left = ["list", "10", "call", "end"];
    let called_and_left = table
        .opens("green", Client::Codex, Start::Fresh, &called_and_left)
        .unwrap();

    assert_eq!(refused.start, Start::Continued);
    assert_eq!(table.arrives(&refused, PATIENCE), [Heard::Ended]);
    assert_eq!(
        table.arrives(&left, PATIENCE),
        [Heard::Connected, Heard::Up(None)]
    );
    assert_eq!(table.calls(&left, PATIENCE), [Heard::Ended]);
    assert_eq!(
        table.arrives(&called_and_left, PATIENCE),
        [Heard::Connected, Heard::Up(None)]
    );
    table.until_closed("green");
    assert_eq!(table.calls(&called_and_left, PATIENCE), [Heard::Called]);
}

#[test]
fn a_session_that_stays_silent_is_told_and_what_an_earlier_one_did_does_not_count() {
    let table = Table::new();
    let earlier = r#"{"session":1}
{"received":{"jsonrpc":"2.0","id":1,"method":"tools/list"}}
{"received":{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"look"}}}
"#;
    std::fs::create_dir_all(table.folder("red")).unwrap();
    std::fs::write(table.folder("red").with_extension("jsonl"), earlier).unwrap();
    let part = ["line=You sit again.", "prompt=›", "10", "list"];
    let red = table
        .opens("red", Client::Codex, Start::Continued, &part)
        .unwrap();

    assert_eq!(
        table.arrives(&red, PATIENCE),
        [
            Heard::Connected,
            Heard::Up(Some("You sit again.".to_owned()))
        ]
    );
    let patience = Duration::from_secs(5);
    assert_eq!(table.calls(&red, patience), [Heard::Silent]);
    assert!(table.terminals.is_open("red"));

    // A record unavailable at opening does not give a new session credit for
    // an earlier one's call when it becomes readable.
    let path = table.folder("blue").with_extension("jsonl");
    std::fs::create_dir(&path).unwrap();
    let blue = table
        .opens("blue", Client::Codex, Start::Continued, &["prompt=›"])
        .unwrap();
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(path, earlier).unwrap();
    assert_eq!(table.calls(&blue, Duration::ZERO), [Heard::Silent]);
}

#[test]
fn a_game_that_gives_up_hears_nothing_more() {
    let table = Table::new();
    let part = ["line=Sit down.", "prompt=❯", "list", "call"];
    let red = table
        .opens("red", Client::ClaudeCode, Start::Fresh, &part)
        .unwrap();
    let mut heard = Vec::new();
    let mut hear = |news| heard.push(news);
    table.terminals.arrive(&red, PATIENCE, &|| true, &mut hear);
    table
        .terminals
        .first_call(&red, PATIENCE, &|| true, &mut hear);
    assert_eq!(heard, []);

    // It gives up as it hears that the client is connected.
    let stopped = Cell::new(false);
    let mut heard = Vec::new();
    table
        .terminals
        .arrive(&red, PATIENCE, &|| stopped.get(), &mut |news| {
            heard.push(news);
            stopped.set(true);
        });
    assert_eq!(heard, [Heard::Connected]);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(typed(&table.log("red")), [""; 0]);

    // Calling `arrive` again later types the line once.
    assert_eq!(
        table.arrives(&red, PATIENCE),
        [Heard::Connected, Heard::Up(Some("Sit down.".to_owned()))]
    );
    table.until_logged("red", "typed");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(typed(&table.log("red")), ["typed when ready: Sit down."]);
    assert_eq!(table.calls(&red, Duration::ZERO), [Heard::Called]);
}

#[test]
fn a_client_whose_window_is_open_goes_on_with_a_line_typed_into_it() {
    let table = Table::new();
    let part = ["list", "call", "prompt=›"];
    let red = table
        .opens("red", Client::Codex, Start::Fresh, &part)
        .unwrap();
    assert_eq!(table.calls(&red, PATIENCE), [Heard::Called]);
    assert_eq!(table.terminals.folder("red"), Some(table.folder("red")));

    let again = table
        .terminals
        .wake("red", Client::Codex, "Go on; wait;")
        .unwrap();
    table.until_logged("red", "typed");
    assert_eq!(typed(&table.log("red")), ["typed when ready: Go on; wait;"]);
    assert_eq!(
        table.calls(&again, Duration::from_secs(1)),
        [Heard::Silent],
        "its earlier call does not count"
    );
    assert_eq!(table.terminals.folder("blue"), None);
    let nobody = table.terminals.wake("blue", Client::Codex, "Go on.");
    assert!(nobody.is_none());
}

#[test]
fn wake_waits_for_idle_and_hears_only_calls_since_the_attempt() {
    let table = Table::new();
    let part = [
        "list",
        "wait=ready",
        "call",
        "prompt=›",
        "wait=answer",
        "call",
    ];
    let red = table
        .opens("red", Client::Codex, Start::Fresh, &part)
        .unwrap();
    table.until_logged("red", "pid ");

    // Let the client finish its turn while Wake is waiting.
    let stopped = || {
        table.signal("red", "ready");
        false
    };
    let again = table
        .terminals
        .wake_when_idle("red", Client::Codex, "Go on.", PATIENCE, &stopped)
        .unwrap();
    table.until_logged("red", "typed");
    assert_eq!(typed(&table.log("red")), ["typed when ready: Go on."]);
    assert_eq!(table.calls(&red, Duration::ZERO), [Heard::Called]);
    assert_eq!(table.calls(&again, Duration::ZERO), [Heard::Silent]);
    table.signal("red", "answer");
    assert_eq!(table.calls(&again, PATIENCE), [Heard::Called]);
}

#[test]
fn wake_finishes_an_idle_observation_past_the_deadline_and_sends_enter_even_if_answered() {
    let table = Table::new();
    let client = Client::Codex;
    let red = table
        .opens("red", client, Start::Fresh, &["prompt=›", "list", "on-key"])
        .unwrap();
    assert_eq!(
        table.arrives(&red, PATIENCE),
        [Heard::Connected, Heard::Up(None)]
    );

    // Patience expires during the two seconds it takes to see that the client
    // is idle. The game gives up on hearing a call, here during the keystrokes.
    let stopped = || table.calls(&red, Duration::ZERO) == [Heard::Called];
    let again = table
        .terminals
        .wake_when_idle("red", client, "Go on.", Duration::from_secs(1), &stopped)
        .unwrap();
    table.until_logged("red", "typed");
    assert_eq!(typed(&table.log("red")), ["typed when ready: Go on."]);
    assert_eq!(table.calls(&again, Duration::ZERO), [Heard::Called]);
}

#[test]
fn wake_distinguishes_a_lost_window_from_a_busy_or_cancelled_wait() {
    let table = Table::new();
    let client = Client::ClaudeCode;
    let part = ["list", "retries", "wait=close", "end"];
    table.opens("red", client, Start::Fresh, &part).unwrap();
    table.until_logged("red", "drew");
    let wake = |stopped: &dyn Fn() -> bool| {
        table
            .terminals
            .wake_when_idle("red", client, "Go on.", Duration::ZERO, stopped)
            .unwrap_err()
    };
    assert_eq!(wake(&|| true), NotWoken::Cancelled);
    assert_eq!(wake(&|| false), NotWoken::Busy);
    let close = || {
        table.signal("red", "close");
        table.until_closed("red");
        false
    };
    assert_eq!(wake(&close), NotWoken::Gone);
    assert_eq!(wake(&|| false), NotWoken::Gone);
    assert!(typed(&table.log("red")).is_empty());
}

#[test]
fn wake_loses_the_window_if_it_closes_just_before_typing() {
    let table = Table::new();
    let client = Client::Codex;
    let part = ["prompt=›", "list", "call", "wait=close", "end"];
    let red = table.opens("red", client, Start::Fresh, &part).unwrap();
    assert_eq!(table.calls(&red, PATIENCE), [Heard::Called]);
    let close = || {
        table.signal("red", "close");
        table.until_closed("red");
        false
    };
    let wake = table
        .terminals
        .wake_when_idle("red", client, "Go on.", PATIENCE, &close);
    assert_eq!(wake.unwrap_err(), NotWoken::Gone);
    assert!(typed(&table.log("red")).is_empty());
}

#[test]
#[cfg(target_os = "linux")]
fn wake_can_be_cancelled_after_reading_the_record_and_before_typing() {
    use inotify::{Inotify, WatchMask};

    let table = Table::new();
    let client = Client::Codex;
    let red = table
        .opens("red", client, Start::Fresh, &["prompt=›", "list", "call"])
        .unwrap();
    assert_eq!(table.calls(&red, PATIENCE), [Heard::Called]);

    // Nothing else reads this record while Wake waits. Cancel only once it
    // has finished finding the starting point for the next call.
    let watch = Inotify::init().unwrap();
    let path = table.folder("red").with_extension("jsonl");
    watch.watches().add(path, WatchMask::CLOSE_NOWRITE).unwrap();
    let watch = std::cell::RefCell::new(watch);
    let stopped = || match watch.borrow_mut().read_events(&mut [0; 1024]) {
        Ok(mut events) => events.next().is_some(),
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(e) => panic!("{e}"),
    };
    let wake = table
        .terminals
        .wake_when_idle("red", client, "Go on.", PATIENCE, &stopped);
    assert_eq!(wake.unwrap_err(), NotWoken::Cancelled);

    // A later line would also reveal any text left waiting for Enter.
    table.terminals.wake("red", client, "Instead.").unwrap();
    table.until_logged("red", "Instead.");
    assert_eq!(typed(&table.log("red")), ["typed when ready: Instead."]);
}

#[test]
fn a_client_is_idle_while_it_shows_its_prompt_and_nothing_moves() {
    let table = Table::new();
    let opens = |seat, part: &[&str]| {
        table
            .opens(seat, Client::ClaudeCode, Start::Fresh, part)
            .unwrap();
    };
    opens("waits", &["prompt=❯"]);
    opens("works", &["works"]);
    opens("starts", &[]);
    std::thread::sleep(Duration::from_secs(1));

    let idle = |seat| table.terminals.is_idle(seat, Client::ClaudeCode);
    assert!(idle("waits"));
    assert!(!idle("works"));
    assert!(!idle("starts"));
    assert!(!idle("nobody"));
}

/// In the middle of a turn, one installed client counts seconds and draws nothing else, and
/// the other stands still while it waits to try its model again (#316).
#[test]
fn a_client_whose_screen_rests_in_the_middle_of_a_turn_is_not_idle() {
    let table = Table::new();
    let seats = ["ticks", "retries"];
    for seat in seats {
        table
            .opens(seat, Client::ClaudeCode, Start::Fresh, &[seat])
            .unwrap();
    }

    for seat in seats {
        table.until_logged(seat, "drew");
        for _ in 0..5 {
            let idle = table.terminals.is_idle(seat, Client::ClaudeCode);
            assert!(!idle, "{seat}");
        }
    }
}

#[test]
fn closing_a_tables_clients_touches_no_other_program() {
    let table = Table::new();
    let another = Table::new();
    let opens = |table: &Table, seat, part: &[&str]| {
        table
            .opens(seat, Client::Codex, Start::Fresh, part)
            .unwrap();
        table.until_logged(seat, "pid ");
    };
    opens(&table, "red", &["prompt=›"]);
    opens(&table, "blue", &["busy", "prompt=›"]);
    opens(&table, "green", &["deaf", "prompt=›"]);
    opens(&table, "white", &["prompt=›"]);
    opens(&another, "red", &["prompt=›"]);
    std::thread::sleep(Duration::from_secs(1));
    let mut open = table.terminals.seats();
    open.sort();
    assert_eq!(open, ["blue", "green", "red", "white"]);

    let seats = ["red", "blue", "green"].map(str::to_owned);
    assert_eq!(table.terminals.close(&seats), ["green"]);

    assert!(table.log("red").contains("closed by Ctrl-C"));
    let blue = table.log("blue");
    assert!(blue.contains("turn ended"), "{blue}");
    assert!(blue.contains("closed by Ctrl-C"), "{blue}");
    table.until_ended("green");
    assert_eq!(table.terminals.seats(), ["white"]);
    assert!(!ended(&table.log("white")));

    assert!(table.socket().exists());
    table.terminals.end();
    table.until_ended("white");
    assert!(!table.socket().exists());
    assert_eq!(table.terminals.seats(), [""; 0]);
    assert_eq!(another.terminals.seats(), ["red"]);
    assert!(!ended(&another.log("red")));
}

#[test]
fn a_seat_has_one_window_with_a_plain_name() {
    let table = Table::new();
    let opens = |seat| table.opens(seat, Client::Codex, Start::Fresh, &["prompt=›"]);
    opens("red").unwrap();
    assert!(matches!(opens("red"), Err(Unopened::Open)));
    for name in ["", "red.1", "red:1", "-red", "red 1"] {
        assert!(matches!(opens(name), Err(Unopened::Name(_))), "{name:?}");
    }
    assert_eq!(table.terminals.seats(), ["red"]);
}

#[test]
fn a_tables_server_is_named_by_its_path_with_links_followed() {
    // `printf %s /data/campaign-unfolded/free-play.sqlite | sha256sum | cut -c1-8`
    assert_eq!(
        Terminals::of(Path::new("/data/campaign-unfolded/free-play.sqlite")).server(),
        "seats-free-play-56c1709d"
    );
    // `printf %s '/data/my table.v2.sqlite' | sha256sum | cut -c1-8`
    assert_eq!(
        Terminals::of(Path::new("/data/my table.v2.sqlite")).server(),
        "seats-my-table-v2-ee090670"
    );

    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("tables")).unwrap();
    std::os::unix::fs::symlink("tables", dir.path().join("mine")).unwrap();
    assert_eq!(
        Terminals::of(&dir.path().join("mine/one.db")),
        Terminals::of(&dir.path().join("tables/one.db"))
    );
    assert_ne!(
        Terminals::of(&dir.path().join("tables/one.db")),
        Terminals::of(&dir.path().join("tables/two.db"))
    );
}

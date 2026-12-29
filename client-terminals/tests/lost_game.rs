//! Seam: [`Terminals::open`], on a real `tmux` server, by a game that is killed as soon as the
//! window is there. The game is this executable, run again by the test, which waits for it: so
//! this test shares its executable with no other.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use unfolded_client_launch::{Client, Start};
use unfolded_client_terminals::{Terminals, Window};

/// Name the folder of the table, and the seat, to the game that is to be lost.
const FOLDER: &str = "LOST_GAMES_FOLDER";
const SEAT: &str = "LOST_GAMES_SEAT";

/// `tmux` as that game meets it: once a window has opened, the program that asked is killed.
const TMUX: &str = r#"#!/usr/bin/env bash
case " $* " in
  *' new-session '* | *' new-window '*) "$REAL_TMUX" "$@" && kill -KILL "$PPID" ;;
  *) exec "$REAL_TMUX" "$@" ;;
esac
"#;

/// The table's terminals, which end with the test.
struct Table(Terminals);

impl Table {
    fn of(dir: &Path) -> Self {
        Self(Terminals::of(&dir.join("table.db")))
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// What the launching program leaves if it runs.
fn ran(dir: &Path, seat: &str) -> PathBuf {
    dir.join(format!("{seat}-ran"))
}

/// Opens a window for `seat`'s client.
fn plays(dir: &Path, seat: &str) {
    let opened = Table::of(dir).0.open(&Window {
        seat,
        client: Client::ClaudeCode,
        start: Start::Fresh,
        folder: &dir.join(format!("{seat}-1")),
        launcher: &["touch".into(), ran(dir, seat).into()],
        marker: "Type: ",
    });
    panic!("the game was to be killed: {:?}", opened.err());
}

/// A window that waits to be let go on closes by itself once its game is lost, and runs
/// nothing. So does one that was sent Ctrl-C, as [`Terminals::close`] sends it.
#[test]
fn a_window_whose_game_is_lost_as_it_opens_closes_by_itself() {
    if let (Some(dir), Ok(seat)) = (std::env::var_os(FOLDER), std::env::var(SEAT)) {
        plays(Path::new(&dir), &seat);
    }
    let dir = tempfile::tempdir().unwrap();
    let tmux = dir.path().join("tmux");
    std::fs::write(&tmux, TMUX).unwrap();
    std::fs::set_permissions(&tmux, std::fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let real = places.iter().map(|place| place.join("tmux"));
    let real = real.into_iter().find(|place| place.is_file()).unwrap();
    places.insert(0, dir.path().to_owned());

    let table = Table::of(dir.path());
    for seat in ["white", "black"] {
        let game = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_window_whose_game_is_lost_as_it_opens_closes_by_itself",
            ])
            .env(FOLDER, dir.path())
            .env(SEAT, seat)
            .env("REAL_TMUX", &real)
            .env("PATH", std::env::join_paths(&places).unwrap())
            .output()
            .unwrap();
        assert_eq!(game.status.signal(), Some(9), "{game:?}");
    }
    // Both windows wait by then.
    std::thread::sleep(Duration::from_secs(1));
    let pressed = Command::new(&real)
        .args([
            "-L",
            table.0.server(),
            "send-keys",
            "-t",
            "=seats:=black",
            "C-c",
        ])
        .status();
    assert!(pressed.unwrap().success());

    let start = Instant::now();
    while !table.0.seats().is_empty() {
        let open = table.0.seats();
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{open:?} stay open"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    for seat in ["white", "black"] {
        assert!(
            !ran(dir.path(), seat).exists(),
            "{seat}'s launching program ran"
        );
    }
}

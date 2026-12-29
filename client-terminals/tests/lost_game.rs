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

/// Names the folder of the table to the game that is to be lost.
const LOST: &str = "LOST_GAMES_FOLDER";

/// `tmux` as that game meets it: once a window has opened, the program that asked is killed.
const TMUX: &str = r#"#!/usr/bin/env bash
"$REAL_TMUX" "$@"
came=$?
for word; do
  if [[ $came == 0 && ($word == new-session || $word == new-window) ]]; then
    kill -KILL "$PPID"
    break
  fi
done
exit "$came"
"#;

fn terminals(dir: &Path) -> Terminals {
    Terminals::of(&dir.join("table.db"))
}

/// Opens a window for a client, whose launching program finds no table and ends at once.
fn plays(dir: &Path) {
    let opened = terminals(dir).open(&Window {
        seat: "white",
        client: Client::ClaudeCode,
        start: Start::Fresh,
        folder: &dir.join("white-1"),
        launcher: &["false".into()],
        marker: "Type: ",
    });
    panic!("the game was to be killed: {:?}", opened.err());
}

/// `tmux` on this computer.
fn real_tmux() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap();
    let mut places = std::env::split_paths(&path).map(|folder| folder.join("tmux"));
    places.find(|place| place.is_file()).expect("tmux on PATH")
}

#[test]
fn a_window_whose_game_is_lost_as_it_opens_closes_by_itself() {
    if let Some(dir) = std::env::var_os(LOST) {
        plays(Path::new(&dir));
    }
    let dir = tempfile::tempdir().unwrap();
    let tmux = dir.path().join("tmux");
    std::fs::write(&tmux, TMUX).unwrap();
    std::fs::set_permissions(&tmux, std::fs::Permissions::from_mode(0o700)).unwrap();
    let real = real_tmux();
    let path = std::env::var_os("PATH").unwrap();
    let path = [dir.path().to_owned()]
        .into_iter()
        .chain(std::env::split_paths(&path));

    let game = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "a_window_whose_game_is_lost_as_it_opens_closes_by_itself",
        ])
        .env(LOST, dir.path())
        .env("REAL_TMUX", real)
        .env("PATH", std::env::join_paths(path).unwrap())
        .output()
        .unwrap();
    assert_eq!(game.status.signal(), Some(9), "{game:?}");

    let terminals = terminals(dir.path());
    let start = Instant::now();
    while terminals.is_open("white") {
        if start.elapsed() > Duration::from_secs(20) {
            terminals.end();
            panic!("the window stays open");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

//! The tool as a game starts it, for the tests: the requests are in the folder that
//! `DRAW_REQUESTS` names.
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let requests = std::env::var_os("DRAW_REQUESTS").expect("DRAW_REQUESTS names a folder");
    unfolded_drawing_requests::run("Chess Unfolded", &PathBuf::from(requests))
}

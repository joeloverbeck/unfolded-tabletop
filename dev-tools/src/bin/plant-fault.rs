//! Plant a fault, run a check and put the code back. `unfolded_dev_tools::planted_fault`
//! holds the command, so that a game can run it from the revision it pins.

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    ExitCode::from(unfolded_dev_tools::planted_fault::run_from(env::args_os()))
}

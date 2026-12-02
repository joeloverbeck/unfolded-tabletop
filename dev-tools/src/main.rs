use std::{env, process::ExitCode};

fn main() -> ExitCode {
    ExitCode::from(unfolded_dev_tools::run_cli(env::args_os()))
}

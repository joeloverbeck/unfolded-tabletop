use std::{env, path::PathBuf, process::Command};

pub fn tool() -> Command {
    Command::new(env!("CARGO_BIN_EXE_unfolded-dev-tools"))
}

/// This test executable, which also serves as the child a recorded check runs.
pub fn executable() -> PathBuf {
    env::current_exe().unwrap()
}

//! Seam: [`Session::run`], in a test executable of its own, since it changes which signals
//! its process answers.

mod support;

use support::TestMachine;
use unfolded_client_launch::{Client, RunError, Start};

/// The stand-in is interrupted and hung up on as a terminal would, with its launcher, and
/// ends as it likes.
#[test]
fn a_client_runs_to_its_own_end_and_takes_its_runtime_folder_with_it() {
    let machine = TestMachine::ready();
    let seat = machine.seat("keeper");
    let start = || {
        machine
            .launcher
            .start(Client::ClaudeCode, &seat, Start::Fresh)
            .unwrap()
    };
    let session = start();
    let runtime = session.runtime().to_owned();
    machine.set(
        "claude-session",
        "PATH=/usr/bin:/bin\n\
         trap 'touch interrupted' INT\n\
         touch \"$XDG_RUNTIME_DIR/left-behind\"\n\
         until grep -q '^SigIgn:.*[0-9a-f]*7$' /proc/$PPID/status; do sleep 0.01; done\n\
         kill -INT $PPID; kill -QUIT $PPID; kill -HUP $PPID; kill -INT $$\n\
         exit 7\n",
    );

    let ended = session.run().unwrap();

    assert_eq!(ended.code(), Some(7));
    assert!(seat.folder.join("interrupted").exists());
    assert!(!runtime.exists());

    let session = start();
    std::fs::remove_file(machine.bin.join("claude")).unwrap();
    assert!(matches!(session.run(), Err(RunError::Start(_))));
    assert!(!runtime.exists());
}

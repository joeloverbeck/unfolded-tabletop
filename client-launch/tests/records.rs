//! The client's part in writing the owner's records, at first and on renewal (#325).

mod support;

use support::{TestMachine, monday};
use unfolded_client_launch::Client;

#[test]
fn each_record_asks_the_client_only_for_its_current_version() {
    let machine = TestMachine::new();
    let launcher = &machine.launcher;
    for client in Client::ALL {
        let calls = machine.bin.join(format!("{}-calls", client.name()));
        let version_only = || {
            assert_eq!(std::fs::read_to_string(&calls).unwrap(), "--version\n");
            std::fs::remove_file(&calls).unwrap();
        };
        for _ in 0..2 {
            launcher.confirm_no_charges(client, monday()).unwrap();
            version_only();

            launcher.record_check(client, monday()).unwrap();
            version_only();
        }
    }
}

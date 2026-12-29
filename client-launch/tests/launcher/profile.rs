//! Seam: the launch profile of each client, whole. The expected texts are those that
//! Campaign Unfolded's own launcher wrote at `3081fcd`, on 2026-12-27, for its PC's and its
//! GM's seat, with every value of Campaign's replaced by the Bell Tower's. Claude Code's
//! has gained a Git repository of the seat's own and `CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS`
//! (#294), and the two settings that keep the account's skills and plugins away (#322),
//! since, each written into its expected text by hand.

use crate::support::BELL_TOWER;
use unfolded_client_launch::{Client, Profile};

#[test]
fn each_clients_profile_is_the_expected_text() {
    for (client, expected) in [
        (
            Client::ClaudeCode,
            include_str!("fixtures/claude-profile.txt"),
        ),
        (Client::Codex, include_str!("fixtures/codex-profile.txt")),
    ] {
        let profile = BELL_TOWER.profile(client).unwrap();

        // Line by line, so that a difference is shown as one line and not as two texts.
        for (number, (found, wanted)) in profile.text.lines().zip(expected.lines()).enumerate() {
            assert_eq!(found, wanted, "{}, line {}", client.title(), number + 1);
        }
        assert_eq!(profile.text, expected, "{}", client.title());
    }
}

/// The first example of FIPS 180-2, appendix B.
#[test]
fn a_profiles_fingerprint_is_the_sha_256_of_its_text() {
    let text = "abc".to_owned();
    assert_eq!(
        Profile { text }.fingerprint(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

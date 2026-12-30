//! Seam: whether a client may play, by [`Launcher::readiness`], and the two records that
//! the owner's confirmation and the game's client check leave. Expected causes come from
//! what Campaign Unfolded's launcher refused at `3081fcd`, and those for Claude Code's
//! settings from what #291 asks to be refused.

use crate::support::{TestMachine, claude_status, monday};
use unfolded_client_launch::{Client, NotRecorded, Refusal, SETTINGS_WRITTEN, Start};

use Client::{ClaudeCode, Codex};

const CLAUDE_SETTINGS: &str = "clients/claude/settings.json";

/// What `change` makes of a machine that is ready: `client` is refused for `causes`, whole
/// and in order. It then starts neither a fresh session nor a continued one, and the seat
/// has no folder.
#[track_caller]
fn refused(client: Client, change: impl FnOnce(&TestMachine), causes: &[&str]) {
    let machine = TestMachine::ready();
    change(&machine);

    let readiness = machine.launcher.readiness(client);

    assert!(!readiness.ready());
    assert_eq!(machine.shown(&readiness.refused), causes);
    let seat = machine.seat("keeper");
    for start in [Start::Fresh, Start::Continued] {
        let refused = machine.launcher.start(client, &seat, start).unwrap_err();
        assert_eq!(machine.shown(&refused.refused), causes, "{start:?}");
    }
    assert!(!seat.folder.exists(), "Something was written for the seat");
}

/// The clients' home's own Claude Code settings, holding `text`, are refused for `faults`,
/// whole and in order.
#[track_caller]
fn home_settings_refused(text: &str, faults: &[&str]) {
    let causes: Vec<String> = faults
        .iter()
        .map(|fault| {
            format!("HomeSettings {{ file: \"<dir>/data/{CLAUDE_SETTINGS}\", fault: {fault} }}")
        })
        .collect();
    let causes: Vec<&str> = causes.iter().map(String::as_str).collect();
    refused(
        ClaudeCode,
        |machine| machine.put(machine.data(CLAUDE_SETTINGS), text),
        &causes,
    );
}

#[test]
fn a_client_that_passes_every_check_is_ready_and_says_what_was_found() {
    let mut machine = TestMachine::ready();
    for (name, value) in [("OPENAI_API_KEY", "sk-x"), ("https_proxy", "http://proxy")] {
        let env = &mut machine.launcher.machine.env;
        env.push((name.into(), value.into()));
    }

    let [claude, codex] = Client::ALL.map(|client| machine.launcher.readiness(client));

    assert!(claude.ready() && codex.ready());
    assert_eq!(claude.version.as_deref(), Some("3.1.4"));
    assert_eq!(codex.version.as_deref(), Some("0.99.1"));
    let left_out = r#"LeftOut { variables: ["OPENAI_API_KEY", "https_proxy"] }"#;
    assert_eq!(
        machine.shown(&claude.found),
        [
            "Version",
            r#"SignedIn { plan: Some("max") }"#,
            left_out,
            "NoFurtherCharges",
            "Checked"
        ]
    );
    assert_eq!(
        machine.shown(&codex.found),
        [
            "Version",
            "SignedIn { plan: None }",
            left_out,
            "NoFurtherCharges",
            "Checked"
        ]
    );
}

#[test]
fn a_client_that_is_not_installed_or_says_no_version_is_refused() {
    for client in Client::ALL {
        let name = client.name();
        let remove = |file: String| {
            move |machine: &TestMachine| std::fs::remove_file(machine.bin.join(file)).unwrap()
        };
        refused(client, remove(name.to_owned()), &["NotInstalled"]);
        refused(
            client,
            remove(format!("{name}-version")),
            &["VersionUnread"],
        );
    }
}

#[test]
fn another_version_than_the_games_is_refused_with_all_that_was_recorded_for_the_games() {
    for (client, said, installed, pinned) in [
        (ClaudeCode, "3.1.5 (Claude Code)", "3.1.5", "3.1.4"),
        (Codex, "codex-cli 0.99.0", "0.99.0", "0.99.1"),
    ] {
        refused(
            client,
            |machine| machine.set(&format!("{}-version", client.name()), said),
            &[
                &format!("OtherVersion {{ installed: {installed:?} }}"),
                "ChargesUnconfirmed",
                &format!("CheckedAtOtherVersion {{ checked: {pinned:?} }}"),
            ],
        );
    }
}

#[test]
fn a_sign_in_that_is_missing_unread_or_not_the_owners_subscription_is_refused() {
    let claude =
        |status: String| move |machine: &TestMachine| machine.set("claude-status", &status);
    refused(
        ClaudeCode,
        claude(claude_status(false, "none", "firstParty", "<home>")),
        &["SignedOut"],
    );
    refused(ClaudeCode, claude("?".to_owned()), &["SignInUnread"]);
    refused(
        ClaudeCode,
        claude(claude_status(true, "api_key", "firstParty", "<home>")),
        &[r#"OtherSignIn { method: "api_key", provider: "firstParty" }"#],
    );
    refused(
        ClaudeCode,
        claude(claude_status(true, "claude.ai", "bedrock", "<home>")),
        &[r#"OtherSignIn { method: "claude.ai", provider: "bedrock" }"#],
    );
    refused(
        ClaudeCode,
        claude(claude_status(
            true,
            "claude.ai",
            "firstParty",
            "/home/owner/.claude",
        )),
        &["OtherHome"],
    );
    // Once it has said its version, this one can't be started any more.
    let gone = "#!/bin/sh\nPATH=/usr/bin:/bin\nhere=${0%/*}\ncat \"$here/codex-version\"\n\
                printf '#!/no/such/shell\\n' > \"$here/next\"; chmod 755 \"$here/next\"\n\
                mv \"$here/next\" \"$0\"\n";
    let machine = TestMachine::ready();
    machine.set("codex", gone);
    let unread = machine.launcher.readiness(Codex);
    assert_eq!(machine.shown(&unread.refused), ["SignInUnread"]);
    drop(machine);
    for (status, cause) in [
        ("Not logged in", "SignedOut"),
        ("Logged in using an API key - sk-proj-***abcd", "ApiKey"),
        ("Logged in using an access token", "NotChatGpt"),
    ] {
        refused(
            Codex,
            |machine| machine.set("codex-status", status),
            &[cause],
        );
    }
}

#[test]
fn machine_wide_claude_code_settings_are_refused_whatever_they_say() {
    let folder = "etc/claude-code";
    for (file, text) in [
        ("managed-settings.json", r#"{"apiKeyHelper": "x"}"#),
        // Nothing in this one bills, routes or runs anything.
        (
            "managed-settings.json",
            r#"{"cleanupPeriodDays": 36500, "forceLoginMethod": "claudeai",
                "env": {"DISABLE_TELEMETRY": "1"}}"#,
        ),
        ("managed-settings.json", "not JSON"),
        ("managed-mcp.json", "{}"),
        ("managed-settings.d/10-telemetry.json", "{}"),
    ] {
        refused(
            ClaudeCode,
            |machine| machine.put(machine.root(folder).join(file), text),
            &[&format!(
                "ClaudeCodeSettings {{ file: \"<dir>/root/{folder}/{file}\" }}"
            )],
        );
    }

    refused(
        ClaudeCode,
        |machine| {
            for file in [
                "managed-settings.d/20-b.json",
                "managed-settings.d/10-a.json",
                "managed-mcp.json",
                "managed-settings.json",
            ] {
                machine.put(machine.root(folder).join(file), "{}");
            }
        },
        &[
            r#"ClaudeCodeSettings { file: "<dir>/root/etc/claude-code/managed-settings.json" }"#,
            r#"ClaudeCodeSettings { file: "<dir>/root/etc/claude-code/managed-mcp.json" }"#,
            r#"ClaudeCodeSettings { file: "<dir>/root/etc/claude-code/managed-settings.d/10-a.json" }"#,
            r#"ClaudeCodeSettings { file: "<dir>/root/etc/claude-code/managed-settings.d/20-b.json" }"#,
        ],
    );
}

#[test]
fn the_clients_own_claude_code_settings_are_refused_every_key_the_launcher_does_not_write() {
    home_settings_refused("not JSON", &["Unreadable"]);
    home_settings_refused(r#"["hooks"]"#, &["Unreadable"]);
    // No version of Claude Code has the last of these.
    home_settings_refused(
        r#"{"cleanupPeriodDays": 7, "theme": "light", "env": {}, "hooks": {},
            "keyNobodyHasListed": null}"#,
        &[
            r#"Sets { key: "env" }"#,
            r#"Sets { key: "hooks" }"#,
            r#"Sets { key: "keyNobodyHasListed" }"#,
        ],
    );
    home_settings_refused(
        r#"{"forceLoginMethod": "console", "verbose": true}"#,
        &[r#"Sets { key: "verbose" }"#, "OtherLogin"],
    );
    home_settings_refused(r#"{"forceLoginMethod": null}"#, &["OtherLogin"]);
}

/// Campaign Unfolded shows them to the owner in this order.
#[test]
fn the_keys_that_the_launcher_writes_are_listed_in_order() {
    assert_eq!(
        SETTINGS_WRITTEN,
        [
            "cleanupPeriodDays",
            "crossSessionInbound",
            "forceLoginMethod",
            "syncClaudeAiPlugins",
            "syncClaudeAiSkills",
            "theme",
        ]
    );
}

#[test]
fn the_clients_own_claude_code_settings_may_hold_what_the_launcher_writes_or_be_none() {
    let machine = TestMachine::ready();
    let settings = machine.data(CLAUDE_SETTINGS);
    assert!(!settings.exists());
    assert!(machine.launcher.readiness(ClaudeCode).ready());

    machine.put(
        settings,
        r#"{"cleanupPeriodDays": 36500, "crossSessionInbound": "refuse",
            "forceLoginMethod": "claudeai", "syncClaudeAiPlugins": false,
            "syncClaudeAiSkills": false, "theme": "dark"}"#,
    );
    let readiness = machine.launcher.readiness(ClaudeCode);
    assert!(readiness.ready(), "{:?}", readiness.refused);
}

#[test]
fn machine_wide_codex_settings_are_refused_whatever_they_say() {
    for file in ["managed_config.toml", "config.toml", "requirements.toml"] {
        refused(
            Codex,
            |machine| machine.put(machine.root("etc/codex").join(file), ""),
            &[&format!(
                "CodexSettings {{ file: \"<dir>/root/etc/codex/{file}\" }}"
            )],
        );
    }
}

#[test]
fn anthropic_profiles_are_refused_in_the_sessions_reach_and_named_out_of_it() {
    refused(
        ClaudeCode,
        |machine| machine.put(machine.data("clients/claude/profiles/work.json"), "{}"),
        &[r#"ProfilesHeld { folder: "<dir>/data/clients/claude/profiles" }"#],
    );

    let machine = TestMachine::ready();
    machine.put(machine.home.join(".config/anthropic/active_config"), "work");
    let readiness = machine.launcher.readiness(ClaudeCode);
    assert!(readiness.ready());
    assert!(
        machine
            .shown(&readiness.found)
            .contains(&"OwnersProfilesOutOfReach".to_owned())
    );
}

#[test]
fn a_seats_codex_home_signed_in_otherwise_than_by_the_owners_one_sign_in_is_refused() {
    let cause = r#"SeatSignIn { home: "<dir>/data/clients/codex/seats/monday.guest", link: "<dir>/data/clients/codex/seats/monday.guest/auth.json", sign_in: "<dir>/data/clients/codex/auth.json" }"#;
    let link = "clients/codex/seats/monday.guest/auth.json";
    refused(
        Codex,
        |machine| machine.put(machine.data(link), "{}"),
        &[cause],
    );
    refused(
        Codex,
        |machine| {
            let link = machine.data(link);
            std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            let owners = machine.home.join(".codex/auth.json");
            std::os::unix::fs::symlink(owners, link).unwrap();
        },
        &[cause],
    );
}

#[test]
fn neither_client_plays_until_the_owner_confirms_no_charges_past_the_plan() {
    for client in Client::ALL {
        let record = format!("clients/{}/no-extra-usage.json", client.name());
        refused(
            client,
            |machine| std::fs::remove_file(machine.data(&record)).unwrap(),
            &["ChargesUnconfirmed"],
        );
    }
}

#[test]
fn neither_client_plays_until_it_passed_the_games_check_at_this_version_with_this_profile() {
    for (client, version) in [(ClaudeCode, "3.1.4"), (Codex, "0.99.1")] {
        let record = format!("clients/{}/client-check.json", client.name());
        let with = |checked: &str, fingerprint: &str| {
            let text = format!(
                r#"{{"version": "{checked}", "fingerprint": "{fingerprint}", "seconds": 1}}"#
            );
            let record = record.clone();
            move |machine: &TestMachine| machine.put(machine.data(&record), &text)
        };
        refused(
            client,
            |machine| std::fs::remove_file(machine.data(&record)).unwrap(),
            &["Unchecked"],
        );
        refused(
            client,
            with("3.1.3", "x"),
            &[r#"CheckedAtOtherVersion { checked: "3.1.3" }"#],
        );
        refused(client, with(version, "x"), &["CheckedWithOtherProfile"]);
    }
}

#[test]
fn a_game_that_changes_what_its_seats_are_given_has_its_clients_checked_again() {
    let mut machine = TestMachine::ready();
    machine.launcher.game.claude_code.effort = "high";
    machine.launcher.game.opening = "Come in quietly: call look.";

    for client in Client::ALL {
        let readiness = machine.launcher.readiness(client);
        assert_eq!(
            machine.shown(&readiness.refused),
            ["CheckedWithOtherProfile"]
        );
    }
}

#[test]
fn a_private_folder_that_cannot_hold_the_clients_homes_is_refused() {
    refused(
        ClaudeCode,
        |machine| {
            std::fs::remove_dir_all(machine.data("clients")).unwrap();
            std::fs::write(machine.data("clients"), "").unwrap();
        },
        &[
            r#"File { doing: Make, path: "<dir>/data/clients/claude", error: Os { code: 20, kind: NotADirectory, message: "Not a directory" } }"#,
        ],
    );

    let mut machine = TestMachine::ready();
    machine.launcher.machine.data = "bell-tower".into();
    let readiness = machine.launcher.readiness(ClaudeCode);
    assert_eq!(
        machine.shown(&readiness.refused),
        [r#"Unusable { what: Data, given: "bell-tower" }"#]
    );
}

#[test]
fn the_owners_records_hold_the_version_and_the_moment_and_are_the_owners_alone() {
    let machine = TestMachine::new();

    let confirmed = machine.launcher.confirm_no_charges(Codex, monday());
    let checked = machine.launcher.record_check(Codex, monday()).unwrap();

    assert_eq!(confirmed.unwrap(), "0.99.1");
    assert_eq!(checked.version, "0.99.1");
    // `sha256sum tests/launcher/fixtures/codex-profile.txt`
    let fingerprint = "60a40cebf34b9bdeb8804758996c3846871e096102c219dafa0647c957947f81";
    assert_eq!(checked.fingerprint, fingerprint);
    for (file, wanted) in [
        (
            "no-extra-usage.json",
            r#"{"version":"0.99.1","seconds":1798000000}"#.to_owned(),
        ),
        (
            "client-check.json",
            format!(r#"{{"version":"0.99.1","fingerprint":"{fingerprint}","seconds":1798000000}}"#),
        ),
    ] {
        use std::os::unix::fs::PermissionsExt;
        let file = machine.data("clients/codex").join(file);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), wanted);
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn nothing_is_recorded_for_a_version_that_the_game_does_not_admit_or_nobody_said() {
    let machine = TestMachine::new();
    machine.set("codex-version", "codex-cli 0.99.2");
    std::fs::remove_file(machine.bin.join("claude")).unwrap();
    let launcher = &machine.launcher;

    for said in [
        launcher.confirm_no_charges(Codex, monday()).map(|_| ()),
        launcher.record_check(Codex, monday()).map(|_| ()),
    ] {
        let Err(NotRecorded::OtherVersion { installed }) = said else {
            panic!("{said:?}");
        };
        assert_eq!(installed, "0.99.2");
    }
    for said in [
        launcher
            .confirm_no_charges(ClaudeCode, monday())
            .map(|_| ()),
        launcher.record_check(ClaudeCode, monday()).map(|_| ()),
    ] {
        let Err(NotRecorded::NoVersion(readiness)) = said else {
            panic!("{said:?}");
        };
        assert!(matches!(readiness.refused[..], [Refusal::NotInstalled]));
    }
    assert!(!machine.data("clients/codex/no-extra-usage.json").exists());
    assert!(!machine.data("clients/codex/client-check.json").exists());
}

#[test]
fn no_check_is_recorded_for_a_profile_that_cannot_be_made() {
    let mut machine = TestMachine::new();
    machine.launcher.game.server = "bell.seat";

    let refused = machine.launcher.record_check(Codex, monday()).unwrap_err();

    let NotRecorded::Refused(cause) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(
        machine.shown(&[cause]),
        [r#"Unusable { what: Server, given: "bell.seat" }"#]
    );
    assert!(!machine.data("clients/codex/client-check.json").exists());
}

/// What the launcher wrote into the clients' homes at the first start is read back.
#[test]
fn codex_that_has_played_is_found_signed_in_at_every_seat_with_api_keys_forced_off() {
    let machine = TestMachine::ready();
    for name in ["keeper", "guest"] {
        let seat = machine.seat(name);
        drop(machine.launcher.start(Codex, &seat, Start::Fresh).unwrap());
    }

    let readiness = machine.launcher.readiness(Codex);

    assert_eq!(
        machine.shown(&readiness.found),
        [
            "Version",
            "SeatsSignedIn { homes: 2 }",
            "SignedIn { plan: None }",
            "ApiKeysForcedOff",
            "NoFurtherCharges",
            "Checked"
        ]
    );
}

//! The settings that the launcher writes in the clients' own Claude Code home, each with its
//! value and what becomes of another one that stands there. This is the one place in
//! code that states them: the check before play, the writing at a start and
//! [`SETTINGS_WRITTEN`](crate::SETTINGS_WRITTEN) all follow from it.

use crate::refusal::SettingsFault;
use serde_json::{Map, Value, json};

struct Setting {
    key: &'static str,
    /// What the launcher writes.
    value: fn() -> Value,
    other: OtherValue,
}

/// What becomes of another value than the launcher's.
enum OtherValue {
    /// It may stand there before play, and a start replaces it.
    Replaced,
    /// It is refused before play, for this fault.
    Refused(SettingsFault),
    /// It is the owner's choice, and stays.
    Kept,
}

const SETTINGS: &[Setting] = &[
    // How long, in days, Claude Code keeps a session's transcript in the clients' home before
    // its retention sweep deletes it: a century. Every Claude Code seat of the game shares
    // that home, and the sweep, run by any one seat's client, covers every seat's transcripts
    // (30 days by default). Claude Code 2.1.346 refuses 0 and suggests a large number to keep
    // transcripts; `--no-session-persistence`, which it names to write none, would leave a
    // seat nothing to continue.
    Setting {
        key: "cleanupPeriodDays",
        value: || json!(36_500),
        other: OtherValue::Replaced,
    },
    // Messages from other Claude Code sessions.
    Setting {
        key: "crossSessionInbound",
        value: || json!("refuse"),
        other: OtherValue::Replaced,
    },
    // A Claude subscription's sign-in alone.
    Setting {
        key: "forceLoginMethod",
        value: || json!("claudeai"),
        other: OtherValue::Refused(SettingsFault::OtherLogin),
    },
    // The download of the plugins and skills of the owner's claude.ai account into the home
    // (#322).
    Setting {
        key: "syncClaudeAiPlugins",
        value: || json!(false),
        other: OtherValue::Replaced,
    },
    Setting {
        key: "syncClaudeAiSkills",
        value: || json!(false),
        other: OtherValue::Replaced,
    },
    // A colour theme, so that the session asks for none.
    Setting {
        key: "theme",
        value: || json!("dark"),
        other: OtherValue::Kept,
    },
];

/// The settings' keys, in order.
pub const fn keys() -> [&'static str; SETTINGS.len()] {
    let mut keys = [""; SETTINGS.len()];
    let mut at = 0;
    while at < keys.len() {
        keys[at] = SETTINGS[at].key;
        at += 1;
    }
    keys
}

/// What is wrong with the `held` settings before play: each key that the launcher does not
/// write, and then each value that it refuses.
pub fn faults(held: &Map<String, Value>) -> Vec<SettingsFault> {
    let unknown = held
        .keys()
        .filter(|key| !SETTINGS.iter().any(|setting| setting.key == key.as_str()))
        .map(|key| SettingsFault::Sets { key: key.clone() });
    let refused = SETTINGS.iter().filter_map(|setting| {
        let OtherValue::Refused(fault) = &setting.other else {
            return None;
        };
        let value = held.get(setting.key)?;
        (*value != (setting.value)()).then(|| fault.clone())
    });
    unknown.chain(refused).collect()
}

/// Write each setting among the `held` ones, which keep any other key as it is.
pub fn write(held: &mut Map<String, Value>) {
    for setting in SETTINGS {
        if matches!(setting.other, OtherValue::Kept) && held.contains_key(setting.key) {
            continue;
        }
        held.insert(setting.key.to_owned(), (setting.value)());
    }
}

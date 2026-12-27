//! The checks before play, and the owner's two records that they read.

use crate::machine::{Machine, ROUTES};
use crate::profile::{KEEP_TRANSCRIPTS_DAYS, absolute, forces_chatgpt};
use crate::refusal::{Found, Readiness, Refusal, Risk, SettingsFault, SettingsOf, Supplied};
use crate::{Checked, Client, Launcher, NotRecorded, private};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// The owner's confirmation that the account allows no charges past the plan, for one
/// version of the client, in the client's home.
const CONFIRMED: &str = "no-extra-usage.json";

/// The record that the game's client check passed: the version it ran and the fingerprint
/// of the launch profile it ran it with, in the client's home.
const CHECKED: &str = "client-check.json";

#[derive(Serialize, Deserialize)]
struct ConfirmedRecord {
    version: String,
    seconds: u64,
}

#[derive(Serialize, Deserialize)]
struct CheckedRecord {
    version: String,
    fingerprint: String,
    seconds: u64,
}

/// Keys of Claude Code's settings that could bill a session, route it elsewhere or run
/// commands in it.
const UNSAFE_SETTINGS: [(&str, Risk); 10] = [
    ("apiKeyHelper", Risk::ApiKey),
    ("awsAuthRefresh", Risk::OtherProvider),
    ("awsCredentialExport", Risk::OtherProvider),
    ("gcpAuthRefresh", Risk::OtherProvider),
    ("otelHeadersHelper", Risk::Commands),
    ("hooks", Risk::Commands),
    ("statusLine", Risk::Commands),
    ("enabledPlugins", Risk::ToolServers),
    ("extraKnownMarketplaces", Risk::Plugins),
    ("forceLoginOrgUUID", Risk::Organization),
];

/// Whether `client` may play the game's seats now.
pub(crate) fn readiness(launcher: &Launcher, client: Client) -> Readiness {
    let mut ready = Readiness {
        client,
        version: None,
        found: Vec::new(),
        refused: Vec::new(),
    };
    // What the first refusal here leaves unknown, the later checks need.
    if let Err(refusal) = installed(launcher, client, &mut ready) {
        ready.refused.push(refusal);
    }
    ready
}

fn installed(launcher: &Launcher, client: Client, ready: &mut Readiness) -> Result<(), Refusal> {
    let machine = &launcher.machine;
    absolute(Supplied::Data, &machine.data)?;
    let program = machine.program(client).ok_or(Refusal::NotInstalled)?;
    // A client home that does not exist is an error to Codex, not a sign-in to report.
    let (home, own) = (machine.home(client), machine.process_home(client));
    private::folder(&home)?;
    private::folder(&own)?;
    let env = machine.session_env(client, &home, &own, &own);
    let run = |args: &[&str]| {
        Command::new(&program)
            .args(args)
            .env_clear()
            .envs(env.iter().map(|(key, value)| (key, value)))
            .current_dir(&machine.data)
            .stdin(Stdio::null())
            .output()
    };
    // Version and sign-in status: neither starts a model turn.
    let said = run(&["--version"])
        .ok()
        .filter(|out| out.status.success())
        .ok_or(Refusal::VersionUnread)?;
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    let version = match client {
        Client::ClaudeCode => said.split_whitespace().next(),
        Client::Codex => said.split_whitespace().last(),
    }
    .unwrap_or("")
    .to_owned();
    ready.version = Some(version.clone());
    if version == launcher.game.pin(client).version {
        ready.found.push(Found::Version);
    } else {
        ready.refused.push(Refusal::OtherVersion {
            installed: version.clone(),
        });
    }
    match client {
        Client::ClaudeCode => claude(ready, machine, &home, run(&["auth", "status"]).ok()),
        Client::Codex => codex(ready, machine, &home, run(&["login", "status"]).ok()),
    }
    let variables = machine.left_out();
    if !variables.is_empty() {
        ready.found.push(Found::LeftOut { variables });
    }
    match read::<ConfirmedRecord>(&home.join(CONFIRMED)) {
        Some(confirmed) if confirmed.version == version => {
            ready.found.push(Found::NoFurtherCharges);
        }
        _ => ready.refused.push(Refusal::ChargesUnconfirmed),
    }
    match read::<CheckedRecord>(&home.join(CHECKED)) {
        None => ready.refused.push(Refusal::Unchecked),
        Some(checked) if checked.version != version => {
            ready.refused.push(Refusal::CheckedAtOtherVersion {
                checked: checked.version,
            });
        }
        Some(checked) => {
            if launcher.game.profile(client)?.fingerprint() == checked.fingerprint {
                ready.found.push(Found::Checked);
            } else {
                ready.refused.push(Refusal::CheckedWithOtherProfile);
            }
        }
    }
    Ok(())
}

/// The record at `path`, if there is one that can be read.
fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// Claude Code's sign-in and settings.
fn claude(ready: &mut Readiness, machine: &Machine, home: &Path, status: Option<Output>) {
    for file in managed_files(&machine.root.join("etc/claude-code")) {
        claude_settings(ready, &file, SettingsOf::Machine);
    }
    // Every session loads the clients' home's own settings (`--setting-sources user`).
    let settings = home.join("settings.json");
    if settings.exists() {
        claude_settings(ready, &settings, SettingsOf::Home);
    }
    match claude_sign_in(home, status) {
        Err(refusal) => return ready.refused.push(refusal),
        Ok(plan) => ready.found.push(Found::SignedIn { plan }),
    }
    let owners = machine
        .var("ANTHROPIC_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            machine
                .var("HOME")
                .map(|home| PathBuf::from(home).join(".config/anthropic"))
        });
    // The session's own profile folder must hold no profile that could sign it in.
    let folder = home.join("profiles");
    if std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some()) {
        ready.refused.push(Refusal::ProfilesHeld { folder });
    } else if owners.is_some_and(|folder| {
        folder.join("configs").exists() || folder.join("active_config").exists()
    }) {
        ready.found.push(Found::OwnersProfilesOutOfReach);
    }
}

/// The plan that `claude auth status` names, once it says that `home` is signed in with a
/// Claude subscription.
fn claude_sign_in(home: &Path, status: Option<Output>) -> Result<Option<String>, Refusal> {
    let status: Value = status
        .and_then(|out| serde_json::from_slice(&out.stdout).ok())
        .ok_or(Refusal::SignInUnread)?;
    if status["loggedIn"] != true {
        return Err(Refusal::SignedOut);
    }
    let method = status["authMethod"].as_str().unwrap_or("unknown");
    let provider = status["apiProvider"].as_str().unwrap_or("unknown");
    if method != "claude.ai" || provider != "firstParty" {
        return Err(Refusal::OtherSignIn {
            method: method.to_owned(),
            provider: provider.to_owned(),
        });
    }
    if status["configDirectory"].as_str().map(Path::new) != Some(home) {
        return Err(Refusal::OtherHome);
    }
    Ok(status["subscriptionType"].as_str().map(str::to_owned))
}

/// Claude Code's machine-wide settings files that exist under `folder`.
fn managed_files(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = ["managed-settings.json", "managed-mcp.json"]
        .iter()
        .map(|name| folder.join(name))
        .filter(|file| file.exists())
        .collect();
    if let Ok(entries) = std::fs::read_dir(folder.join("managed-settings.d")) {
        let mut more: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        more.sort();
        files.extend(more);
    }
    files
}

/// Refuse what `file`, a Claude Code settings file, sets that could bill a session,
/// route it elsewhere or run commands in it.
fn claude_settings(ready: &mut Readiness, file: &Path, whose: SettingsOf) {
    ready.refused.extend(
        settings_faults(file, whose)
            .into_iter()
            .map(|fault| Refusal::Settings {
                file: file.to_owned(),
                whose,
                fault,
            }),
    );
}

fn settings_faults(file: &Path, whose: SettingsOf) -> Vec<SettingsFault> {
    if file
        .file_name()
        .is_some_and(|name| name == "managed-mcp.json")
    {
        return vec![SettingsFault::ToolServers];
    }
    let Some(settings) = read::<Value>(file) else {
        return vec![SettingsFault::Unreadable];
    };
    let mut faults: Vec<SettingsFault> = UNSAFE_SETTINGS
        .into_iter()
        .filter(|(key, _)| settings.get(key).is_some())
        .map(|(key, risk)| SettingsFault::Sets { key, risk })
        .collect();
    // The launcher sets it in the clients' home; the machine's outranks it, so it may only
    // keep transcripts as long or longer.
    if let Some(days) = settings
        .get("cleanupPeriodDays")
        .filter(|_| whose == SettingsOf::Machine)
        && days
            .as_f64()
            .is_none_or(|days| days < KEEP_TRANSCRIPTS_DAYS as f64)
    {
        faults.push(SettingsFault::Retention {
            days: days.to_string(),
            kept: KEEP_TRANSCRIPTS_DAYS,
        });
    }
    if settings
        .get("forceLoginMethod")
        .is_some_and(|method| method != "claudeai")
    {
        faults.push(SettingsFault::OtherLogin);
    }
    // A session takes no variable from the clients' home's settings; the machine's may set
    // only what routes no request.
    if let Some(env) = settings.get("env").and_then(Value::as_object)
        && let Some(name) = env.keys().find(|key| match whose {
            SettingsOf::Machine => ROUTES.contains(&key.as_str()),
            SettingsOf::Home => true,
        })
    {
        faults.push(SettingsFault::Variable { name: name.clone() });
    }
    faults
}

/// Codex's sign-in and machine-wide settings.
fn codex(ready: &mut Readiness, machine: &Machine, home: &Path, status: Option<Output>) {
    // Requirements can also name another model catalog or switch tools back on.
    for file in ["managed_config.toml", "config.toml", "requirements.toml"] {
        let file = machine.root.join("etc/codex").join(file);
        if file.exists() {
            ready.refused.push(Refusal::CodexSettings { file });
        }
    }
    let Some(out) = status else {
        return ready.refused.push(Refusal::SignInUnread);
    };
    seat_sign_ins(ready, home);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if text.contains("Logged in using ChatGPT") && out.status.success() {
        ready.found.push(Found::SignedIn { plan: None });
        // Found only when the home's own configuration says so; the launcher writes it.
        if forces_chatgpt(home) {
            ready.found.push(Found::ApiKeysForcedOff);
        }
    } else if text.contains("Not logged in") {
        ready.refused.push(Refusal::SignedOut);
    } else if text.contains("API key") {
        ready.refused.push(Refusal::ApiKey);
    } else {
        ready.refused.push(Refusal::NotChatGpt);
    }
}

/// Check that every Codex seat's home under `root` is signed in by the owner's one sign-in
/// in `root`, through a link to it, and by nothing else.
fn seat_sign_ins(ready: &mut Readiness, root: &Path) {
    let sign_in = root.join("auth.json");
    let mut homes: Vec<PathBuf> = std::fs::read_dir(root.join("seats"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    homes.sort();
    let seats = homes.len();
    let mut linked = 0;
    for home in homes {
        let link = home.join("auth.json");
        match std::fs::read_link(&link) {
            Ok(target) if target == sign_in => linked += 1,
            // A home whose seat has not started yet holds no sign-in.
            _ if std::fs::symlink_metadata(&link).is_err() => {}
            _ => ready.refused.push(Refusal::SeatSignIn {
                home,
                link,
                sign_in: sign_in.clone(),
            }),
        }
    }
    if linked > 0 && linked == seats {
        ready.found.push(Found::SeatsSignedIn { homes: linked });
    }
}

/// The installed version of `client`, when it is the one that the game admits: no other
/// has anything recorded for it.
fn admitted_version(launcher: &Launcher, client: Client) -> Result<String, NotRecorded> {
    let readiness = readiness(launcher, client);
    match readiness.version.clone() {
        None => Err(NotRecorded::NoVersion(readiness)),
        Some(version) if version == launcher.game.pin(client).version => Ok(version),
        Some(installed) => Err(NotRecorded::OtherVersion { installed }),
    }
}

pub(crate) fn confirm(
    launcher: &Launcher,
    client: Client,
    at: SystemTime,
) -> Result<String, NotRecorded> {
    let version = admitted_version(launcher, client)?;
    let record = ConfirmedRecord {
        version: version.clone(),
        seconds: seconds(at),
    };
    record_in(launcher, client, CONFIRMED, &record)?;
    Ok(version)
}

pub(crate) fn record(
    launcher: &Launcher,
    client: Client,
    at: SystemTime,
) -> Result<Checked, NotRecorded> {
    let version = admitted_version(launcher, client)?;
    let fingerprint = launcher
        .game
        .profile(client)
        .map_err(NotRecorded::Refused)?
        .fingerprint();
    let record = CheckedRecord {
        version: version.clone(),
        fingerprint: fingerprint.clone(),
        seconds: seconds(at),
    };
    record_in(launcher, client, CHECKED, &record)?;
    Ok(Checked {
        version,
        fingerprint,
    })
}

fn record_in(
    launcher: &Launcher,
    client: Client,
    name: &str,
    record: &impl Serialize,
) -> Result<(), NotRecorded> {
    // Reading the version has made the client's home.
    let path = launcher.machine.home(client).join(name);
    let text = serde_json::to_string(record).expect("JSON");
    private::write(&path, &text).map_err(NotRecorded::Refused)
}

/// `at` in whole seconds since the Unix epoch, and 0 for a moment before it.
fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

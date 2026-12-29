//! The launch profile: the arguments, environment and files that start a client's session
//! with the seat's tools and nothing else, and that profile as a text with a fingerprint.

use crate::machine::{INHERITED, Machine};
use crate::refusal::{Doing, Refusal, Supplied};
use crate::{Client, Game, SETTINGS_WRITTEN, Seat, Start, key, private};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// How long a seat's tool call may run: a wait lasts until something reaches the seat.
const TOOL_TIMEOUT_SECONDS: u64 = 24 * 60 * 60;

/// How long, in days, Claude Code keeps a session's transcript in the clients' home before
/// its retention sweep deletes it: a century. Every Claude Code seat of the game shares
/// that home, and the sweep, run by any one seat's client, covers every seat's transcripts
/// (30 days by default). Claude Code 2.1.346 refuses 0 and suggests a large number to keep
/// transcripts; `--no-session-persistence`, which it names to write none, would leave a
/// seat nothing to continue.
const KEEP_TRANSCRIPTS_DAYS: u64 = 36_500;

/// The file in a Claude Code seat's folder that holds its one tool server. The session's
/// command line names it, and [`INSTRUCTIONS_FILE`], from that folder, where the session
/// runs. Measured with `strace` on 2026-12-15: Claude Code 2.1.347, given `--mcp-config` or
/// `--append-system-prompt-file` with a full path and another argument after it, lists
/// every folder from `/` down to that file's, and a seat's folder can lie in the owner's
/// home; given a name from its working folder, it lists none above it.
const MCP_CONFIG_FILE: &str = "mcp.json";

/// The file in a Claude Code seat's folder that holds its instructions: see
/// [`MCP_CONFIG_FILE`].
const INSTRUCTIONS_FILE: &str = "role.md";

/// The folders of a Claude Code seat's own Git repository, in the seat's folder: an empty
/// one, with [`REPOSITORY_HEAD`]. The client looks for a repository from its working folder
/// up, whatever `GIT_CEILING_DIRECTORIES` says, and would read one above the game's data,
/// such as an owner's home that is one. Measured with `strace` on 2026-12-27: with this
/// repository, Claude Code 2.1.358 opened nothing of one above; with an empty `.git` folder
/// it still opened that one's `HEAD`.
const REPOSITORY_FOLDERS: [&str; 4] = [".git", ".git/objects", ".git/refs", ".git/refs/heads"];

/// What `.git/HEAD` of that repository holds: its branch, which has no commit.
const REPOSITORY_HEAD: &str = "ref: refs/heads/main\n";

/// The clients' Codex home's own configuration, after its first line, which says who wrote
/// it: subscription sign-in only, the OpenAI provider, no shell, web, apps, plugins,
/// subagents, skills, recaps or ancestor project discovery, and a read-only sandbox that
/// never asks.
const CODEX_BASE: &str = "forced_login_method = \"chatgpt\"
cli_auth_credentials_store = \"file\"
model_provider = \"openai\"
approval_policy = \"never\"
sandbox_mode = \"read-only\"
web_search = \"disabled\"
project_doc_max_bytes = 0
project_root_markers = []

[skills]
include_instructions = false

[skills.bundled]
enabled = false

[features]
shell_tool = false
unified_exec = false
apps = false
plugins = false
image_generation = false
multi_agent_v2 = false
view_image = false
sleep_tool = false
goals = false
shell_snapshot = false
# The window's task list would otherwise hold the account's Codex Cloud tasks.
tui_multi_backend = false

# With `multi_agent_v2` off, this keeps subagent tools off whatever the model selects.
[agents]
enabled = false

[tools.experimental_request_user_input]
enabled = false

# The window would otherwise ask the model for a recap once its terminal had lost focus for
# 30 minutes, on the plan's quota and unseen by the table.
[tui]
auto_recap = false

# The client's own thread tools take this name. A server of that name, which never runs,
# keeps them from becoming a tool server; the client then offers fewer of them.
[mcp_servers.codex_tui]
command = \"false\"
enabled = false
";

/// The tool server's name that [`CODEX_BASE`] takes.
const CODEX_OWN_SERVER: &str = "codex_tui";

/// The launch profile a game gives a client's seats, as text: for each of the game's
/// [`examples`](Game::examples), the arguments that start a fresh session and a continued
/// one, what is typed into each and the session's environment, and then every file and
/// folder the profile writes. A client check holds for the profile it was run with, named
/// by its fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub text: String,
}

impl Profile {
    /// The SHA-256 of the profile's text, in hex: the same for the same profile, and
    /// another for any change to it.
    pub fn fingerprint(&self) -> String {
        key::digest(self.text.as_bytes())
    }
}

/// The launch profile `game` gives `client`'s seats, written by the launcher's own code for
/// the game's examples in a scratch folder, then removed. Nothing in it depends on the
/// machine or the owner: the folder's path reads `<data>`, each variable the session
/// inherits reads `<the owner's>`, the admission `<admission>`, and Codex's catalog is the
/// pinned model alone with none of the program's own entries, so the launcher's overrides
/// are what it shows.
pub(crate) fn of(game: &Game, client: Client) -> Result<Profile, Refusal> {
    let scratch =
        std::env::temp_dir().join(format!("client-launch-profile-{}", key::fresh::<8>()?));
    private::folder(&scratch)?;
    let canonical = std::fs::canonicalize(&scratch).unwrap_or_else(|_| scratch.clone());
    let made = written_in(game, client, &canonical);
    let _ = std::fs::remove_dir_all(&canonical);
    made
}

fn written_in(game: &Game, client: Client, scratch: &Path) -> Result<Profile, Refusal> {
    let machine = Machine {
        env: INHERITED
            .iter()
            .map(|name| (OsString::from(name), OsString::from("<the owner's>")))
            .collect(),
        root: "/".into(),
        data: scratch.to_owned(),
    };
    let mut text = format!("{} launch profile\n", client.title());
    for example in (game.examples)(scratch) {
        let (name, seat) = (example.name, &example.seat);
        let usable = Usable::of(game, seat)?;
        // A profile is written to be read, never into a folder that a session runs in.
        if !lies_in(&seat.folder, scratch) {
            return Err(Refusal::Unusable {
                what: Supplied::ExampleFolder,
                given: usable.folder.to_owned(),
            });
        }
        private::folder(&seat.folder)?;
        let args = write(client, usable, &machine, "<admission>", || {
            Ok(json!({"models": [{"slug": game.pin(client).model}]}).to_string())
        })?;
        for (start, word) in [(Start::Fresh, "fresh"), (Start::Continued, "resumed")] {
            let mut args = args.clone();
            let typed = started(game, client, start, &mut args);
            text.push_str(&format!("{name} {word}: typed {typed:?}\n"));
            for arg in &args {
                text.push_str(&format!("  {:?}\n", arg.to_string_lossy()));
            }
        }
        text.push_str(&format!("{name} environment:\n"));
        let home = machine.seat_home(client, &seat.key);
        // The runtime folder is named for the seat's folder: see `crate::runtime`.
        for (key, value) in machine.session_env(client, &home, &seat.folder, Path::new("<runtime>"))
        {
            text.push_str(&format!(
                "  {}={}\n",
                key.to_string_lossy(),
                value.to_string_lossy()
            ));
        }
    }
    list(scratch, scratch, &mut text)?;
    let path = scratch.to_string_lossy();
    let quoted = toml_string(&path);
    Ok(Profile {
        text: text
            .replace(&quoted[1..quoted.len() - 1], "<data>")
            .replace(path.as_ref(), "<data>"),
    })
}

/// Whether `path` is inside `folder`, by its spelling alone.
fn lies_in(path: &Path, folder: &Path) -> bool {
    path.strip_prefix(folder).is_ok_and(|inside| {
        inside.components().next().is_some()
            && !inside
                .components()
                .any(|part| part == std::path::Component::ParentDir)
    })
}

/// Each folder, file and link under `folder`, in order, added to `text`: a file with its
/// text, a link with its target. The locks the launcher takes while it changes a file are
/// left out.
fn list(scratch: &Path, folder: &Path, text: &mut String) -> Result<(), Refusal> {
    let failed = Refusal::file(Doing::Read, folder);
    let mut entries = std::fs::read_dir(folder)
        .map_err(&failed)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(&failed)?;
    entries.sort();
    for path in entries {
        let name = path.strip_prefix(scratch).unwrap_or(&path).display();
        let meta = std::fs::symlink_metadata(&path).map_err(&failed)?;
        let mode = meta.permissions().mode() & 0o777;
        if meta.is_symlink() {
            let target = std::fs::read_link(&path).map_err(&failed)?;
            text.push_str(&format!("link {name} -> {}\n", target.display()));
        } else if meta.is_dir() {
            text.push_str(&format!("folder {name} {mode:o}\n"));
            list(scratch, &path, text)?;
        } else if !path
            .file_name()
            .is_some_and(|name| private::is_lock(&name.to_string_lossy()))
        {
            let content = std::fs::read_to_string(&path).map_err(&failed)?;
            text.push_str(&format!("file {name} {mode:o}\n{content}\n"));
        }
    }
    Ok(())
}

/// Change `args` to start the session as `start` says, and give what is to be typed into
/// it. Claude Code 2.1.346 sends a prompt given at launch before the seat's tool server
/// has connected, so that turn would reach the model with no tools: the line is typed once
/// the session shows its prompt. `codex resume --last` could read a prompt as the name of a
/// session, so a continued Codex session is typed its line too.
pub(crate) fn started(
    game: &Game,
    client: Client,
    start: Start,
    args: &mut Vec<OsString>,
) -> Option<&'static str> {
    let line = match start {
        Start::Fresh => game.opening,
        Start::Continued => game.returning,
    };
    match (start, client) {
        (Start::Continued, Client::ClaudeCode) => args.push("--continue".into()),
        (Start::Continued, Client::Codex) => {
            args.splice(0..0, [OsString::from("resume"), "--last".into()]);
        }
        (Start::Fresh, _) => {}
    }
    if client.starts_idle(start) {
        Some(line)
    } else {
        args.push(line.into());
        None
    }
}

/// Write the profile of `usable`'s seat for `client` into its home and folder, and give the
/// arguments that start its session. `bundled` gives the model catalog the Codex program
/// ships.
pub(crate) fn write(
    client: Client,
    usable: Usable,
    machine: &Machine,
    admission: &str,
    bundled: impl FnOnce() -> Result<String, Refusal>,
) -> Result<Vec<OsString>, Refusal> {
    let home = machine.seat_home(client, &usable.seat.key);
    match client {
        Client::ClaudeCode => claude(usable, &home, admission),
        Client::Codex => {
            let models = models(usable.game, &bundled()?)?;
            codex(usable, &machine.home(client), &home, admission, &models)
        }
    }
}

/// What a game supplied for one seat, once every value may stand in a profile: see
/// [`Supplied`]. A line's end or a quote in the wrong place would otherwise write settings
/// of its own, so nothing is written for a seat before this.
#[derive(Clone, Copy)]
pub(crate) struct Usable<'a> {
    game: &'a Game,
    seat: &'a Seat,
    folder: &'a str,
    command: &'a str,
}

impl<'a> Usable<'a> {
    pub(crate) fn of(game: &'a Game, seat: &'a Seat) -> Result<Self, Refusal> {
        let one_line = |text: &str| !text.is_empty() && !text.chars().any(char::is_control);
        let made_of = |text: &str, others: &str| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || others.contains(c))
        };
        for (what, text, usable) in [
            (Supplied::Writer, game.writer, one_line(game.writer)),
            (
                Supplied::Server,
                game.server,
                made_of(game.server, "_-") && game.server != CODEX_OWN_SERVER,
            ),
            (
                Supplied::Admission,
                game.admission,
                made_of(game.admission, "_")
                    && !game.admission.starts_with(|c: char| c.is_ascii_digit()),
            ),
            (
                Supplied::Opening,
                game.opening,
                one_line(game.opening)
                    && game.opening.contains(' ')
                    && !game.opening.starts_with('-'),
            ),
            (
                Supplied::Returning,
                game.returning,
                one_line(game.returning),
            ),
            (
                Supplied::Name,
                &seat.name,
                made_of(&seat.name, "_-") && !seat.name.starts_with('-'),
            ),
            (
                Supplied::Key,
                &seat.key,
                made_of(&seat.key, "._-") && !seat.key.starts_with('.'),
            ),
        ] {
            if !usable {
                return Err(Refusal::Unusable {
                    what,
                    given: text.to_owned(),
                });
            }
        }
        Ok(Self {
            game,
            seat,
            folder: absolute(Supplied::Folder, &seat.folder)?,
            command: text(Supplied::Command, &seat.command)?,
        })
    }
}

/// `path`, given as `what`, as text; a refusal when it is empty or not UTF-8.
fn text(what: Supplied, path: &Path) -> Result<&str, Refusal> {
    path.to_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Refusal::Unusable {
            what,
            given: path.to_string_lossy().into_owned(),
        })
}

/// `path`, given as `what`, as text; a refusal when it is not UTF-8 or not absolute.
pub(crate) fn absolute(what: Supplied, path: &Path) -> Result<&str, Refusal> {
    let text = text(what, path)?;
    if path.is_absolute() {
        Ok(text)
    } else {
        Err(Refusal::Unusable {
            what,
            given: text.to_owned(),
        })
    }
}

/// Claude Code's profile for a seat: its one tool server, its instructions, a Git
/// repository of its own ([`REPOSITORY_FOLDERS`]), and the arguments that start it with
/// nothing else on the pinned model and effort, before its first prompt.
fn claude(usable: Usable, home: &Path, admission: &str) -> Result<Vec<OsString>, Refusal> {
    let Usable {
        game,
        seat,
        folder,
        command,
    } = usable;
    private::folder(&home.join("profiles"))?;
    settings(&home.join("settings.json"))?;
    first_run_answered(home, folder)?;
    for made in REPOSITORY_FOLDERS {
        private::folder(&seat.folder.join(made))?;
    }
    private::write(&seat.folder.join(".git/HEAD"), REPOSITORY_HEAD)?;
    let server = json!({
        "type": "stdio",
        "command": command,
        "args": seat.args,
        "env": {game.admission: admission},
        "timeout": TOOL_TIMEOUT_SECONDS * 1000,
    });
    private::write(
        &seat.folder.join(MCP_CONFIG_FILE),
        &serde_json::to_string_pretty(&json!({"mcpServers": {game.server: server}})).expect("JSON"),
    )?;
    private::write(&seat.folder.join(INSTRUCTIONS_FILE), &seat.instructions)?;
    let pin = game.pin(Client::ClaudeCode);
    Ok([
        "--model",
        pin.model,
        "--effort",
        pin.effort,
        "--strict-mcp-config",
        "--mcp-config",
        MCP_CONFIG_FILE,
        "--tools",
        "",
        "--allowedTools",
        &format!("mcp__{}", game.server),
        "--permission-mode",
        "dontAsk",
        "--setting-sources",
        "user",
        "--disable-slash-commands",
        "--append-system-prompt-file",
        INSTRUCTIONS_FILE,
    ]
    .iter()
    .map(OsString::from)
    .collect())
}

/// Write what the launcher keeps in the Claude Code settings file at `path`, the clients'
/// home's own, which every session loads: a Claude subscription's sign-in alone, messages
/// from other Claude Code sessions refused, transcripts kept for [`KEEP_TRANSCRIPTS_DAYS`],
/// and none of the skills and plugins of the owner's claude.ai account, which the client
/// would otherwise download into the home (#322). A colour theme is chosen unless the owner
/// has, so the session asks for none. Any other key, which the check before play refuses, is
/// left as it is. The file is read and replaced under its lock, so launchers running at once
/// keep each other's changes.
fn settings(path: &Path) -> Result<(), Refusal> {
    let [cleanup, inbound, login, plugins, skills, theme] = SETTINGS_WRITTEN;
    private::update(path, |text| {
        let mut settings = text
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        settings[cleanup] = json!(KEEP_TRANSCRIPTS_DAYS);
        settings[inbound] = json!("refuse");
        settings[login] = json!("claudeai");
        settings[plugins] = json!(false);
        settings[skills] = json!(false);
        if settings.get(theme).is_none() {
            settings[theme] = json!("dark");
        }
        Ok(serde_json::to_string_pretty(&settings).expect("JSON"))
    })
}

/// Answer Claude Code's first-run questions in the clients' home `home`, in its own
/// `.claude.json`: the welcome steps are done, and the seat's `folder` is trusted, so the
/// session starts at its prompt. The file also holds Claude Code's own state and sign-in,
/// which is kept; one that can't be read is left alone and the session is not started. The
/// other seats' clients rewrite the file as they start and play, each from the copy it read,
/// so the change is made under their lock (#314). A client that ends rewrites it without one.
fn first_run_answered(home: &Path, folder: &str) -> Result<(), Refusal> {
    let path = home.join(".claude.json");
    private::update_under_claudes_lock(&path, |text| {
        let mut config = match text {
            None => json!({}),
            Some(text) => serde_json::from_str::<Value>(&text)
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| Refusal::StateUnread { file: path.clone() })?,
        };
        config["hasCompletedOnboarding"] = json!(true);
        if !config["projects"].is_object() {
            config["projects"] = json!({});
        }
        let project = &mut config["projects"][folder];
        if !project.is_object() {
            *project = json!({});
        }
        project["hasTrustDialogAccepted"] = json!(true);
        Ok(serde_json::to_string_pretty(&config).expect("JSON"))
    })
}

/// The seats' model catalog, from `bundled`, the pinned Codex's own: the pinned model
/// alone, whose tools the session calls directly. Codex otherwise runs that model's tools
/// through code mode, whose script runner reaches local files and whose waits poll with
/// model turns, and adds tools of the model's own; the catalog, not the configuration,
/// decides those.
fn models(game: &Game, bundled: &str) -> Result<String, Refusal> {
    let mut model = serde_json::from_str::<Value>(bundled)
        .ok()
        .and_then(|catalog| {
            catalog["models"]
                .as_array()?
                .iter()
                .find(|model| model["slug"] == game.pin(Client::Codex).model)
                .cloned()
        })
        .ok_or(Refusal::ModelMissing)?;
    model["tool_mode"] = json!("direct");
    model["apply_patch_tool_type"] = Value::Null;
    model["supports_search_tool"] = json!(false);
    model["experimental_supported_tools"] = json!([]);
    Ok(serde_json::to_string(&json!({"models": [model]})).expect("JSON"))
}

/// Codex's profile for a seat, layered on the clients' home's own configuration: the pinned
/// model and effort, the seats' model catalog, the seat's instructions and its one tool
/// server.
fn codex(
    usable: Usable,
    root: &Path,
    home: &Path,
    admission: &str,
    models: &str,
) -> Result<Vec<OsString>, Refusal> {
    let Usable {
        game,
        seat,
        command,
        ..
    } = usable;
    let base = format!(
        "# The seats' Codex home, written by {}.\n{CODEX_BASE}",
        game.writer
    );
    // The root is where the owner signs in and readiness reads the sign-in.
    private::folder(root)?;
    private::write(&root.join("config.toml"), &base)?;
    private::folder(&root.join("seats"))?;
    private::folder(home)?;
    share_sign_in(root, home)?;
    private::write(&home.join("config.toml"), &base)?;
    let catalog = home.join("seat-models.json");
    private::write(&catalog, models)?;
    let pin = game.pin(Client::Codex);
    let quoted = |texts: &[String]| {
        let texts: Vec<String> = texts.iter().map(|text| toml_string(text)).collect();
        texts.join(", ")
    };
    // Codex matches `[projects.<path>]` via `normalized_project_trust_keys`, trying the
    // canonicalized path first (and solely, once `cwd` is canonicalized on Linux).
    let trusted = std::fs::canonicalize(&seat.folder).unwrap_or_else(|_| seat.folder.to_path_buf());
    let text = format!(
        "# One seat's session, written by {writer}.\n\
         model = {model}\n\
         model_reasoning_effort = {effort}\n\
         model_catalog_json = {catalog}\n\
         developer_instructions = {instructions}\n\n\
         [projects.{trusted}]\n\
         trust_level = \"trusted\"\n\n\
         [mcp_servers.{server}]\n\
         command = {command}\n\
         args = [{args}]\n\
         env = {{ {variable} = {admission} }}\n\
         required = true\n\
         startup_timeout_sec = 30\n\
         tool_timeout_sec = {TOOL_TIMEOUT_SECONDS}\n\
         default_tools_approval_mode = \"approve\"\n\
         enabled_tools = [{tools}]\n",
        writer = game.writer,
        model = toml_string(pin.model),
        effort = toml_string(pin.effort),
        catalog = toml_string(&catalog.to_string_lossy()),
        instructions = toml_string(&seat.instructions),
        trusted = toml_string(&trusted.to_string_lossy()),
        server = game.server,
        command = toml_string(command),
        args = quoted(&seat.args),
        variable = game.admission,
        admission = toml_string(admission),
        tools = quoted(&seat.tools),
    );
    private::write(&home.join(format!("{}.config.toml", seat.name)), &text)?;
    Ok(vec![
        "--profile".into(),
        seat.name.clone().into(),
        "--cd".into(),
        seat.folder.as_os_str().to_owned(),
    ])
}

/// Sign the Codex home `home` in with the owner's one sign-in in `root`: its `auth.json`
/// is a link to the root's. Codex 0.180.0 reads through the link, saves a refreshed token
/// onto the link's target by rename, so the link stays, and commits a refresh under a lock
/// beside that target, compared with what it read, as for sessions sharing one home
/// (openai/codex `login/src/auth/storage.rs`, `storage_file.rs`, `storage_commit.rs`).
/// It does so only for credentials kept in a file: a keyring entry is keyed by the home's
/// path, hence `cli_auth_credentials_store = "file"`. A home holding anything else there is
/// refused, never replaced.
fn share_sign_in(root: &Path, home: &Path) -> Result<(), Refusal> {
    if signed_in(root, home)? {
        return Ok(());
    }
    let link = home.join("auth.json");
    std::os::unix::fs::symlink(root.join("auth.json"), &link)
        .map_err(Refusal::file(Doing::Link, &link))
}

/// Whether the seat's Codex home `home` is signed in by the owner's one sign-in in `root`,
/// through a link to it; a refusal when it is signed in by anything else. A home whose seat
/// has not started yet holds no sign-in.
pub(crate) fn signed_in(root: &Path, home: &Path) -> Result<bool, Refusal> {
    let link = home.join("auth.json");
    let sign_in = root.join("auth.json");
    match std::fs::read_link(&link) {
        Ok(target) if target == sign_in => Ok(true),
        _ if std::fs::symlink_metadata(&link).is_err() => Ok(false),
        _ => Err(Refusal::SeatSignIn {
            home: home.to_owned(),
            link,
            sign_in,
        }),
    }
}

/// Whether the Codex home `home`'s own configuration forces ChatGPT sign-in, so that no
/// API key signs a session in.
pub(crate) fn forces_chatgpt(home: &Path) -> bool {
    std::fs::read_to_string(home.join("config.toml")).is_ok_and(|text| {
        text.lines()
            .map(str::trim)
            .take_while(|line| !line.starts_with('['))
            .filter_map(|line| line.split_once('='))
            .any(|(key, value)| {
                key.trim() == "forced_login_method" && value.trim() == "\"chatgpt\""
            })
    })
}

/// `text` as a TOML 1.0 basic string. JSON's string escapes match TOML 1.0's except for
/// U+007F (DEL), which JSON leaves unescaped and TOML 1.0 forbids unescaped in basic strings.
fn toml_string(text: &str) -> String {
    serde_json::to_string(text)
        .expect("A string is JSON")
        .replace('\x7f', r"\u007f")
}

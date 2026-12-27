//! The machine a launch happens on: the owner's environment, the machine-wide settings, the
//! game's private folder with the clients' homes, and what a session inherits of it.

use crate::Client;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The owner's environment a session inherits. Everything else is left out: `HOME`, the
/// XDG base folders and the runtime folder are the session's own instead, the session bus
/// is none, and `TMPDIR` falls back to the system's. Neither display is inherited: what
/// the client runs, such as Claude Code's URL-handler setup calling `xprop`, would
/// otherwise reach the owner's desktop.
pub(crate) const INHERITED: [&str; 12] = [
    "USER",
    "LOGNAME",
    "PATH",
    "SHELL",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_MESSAGES",
    "TERM",
    "COLORTERM",
    "TERMINFO",
];

/// The session bus a session is given: a socket in its runtime folder that nothing listens
/// on.
const NO_SESSION_BUS: &str = "no-session-bus";

/// The XDG base folders a client's process gets inside its own home, where the XDG Base
/// Directory specification puts them under `HOME`.
const XDG_FOLDERS: [(&str, &str); 4] = [
    ("XDG_CONFIG_HOME", ".config"),
    ("XDG_DATA_HOME", ".local/share"),
    ("XDG_STATE_HOME", ".local/state"),
    ("XDG_CACHE_HOME", ".cache"),
];

/// Variables that choose who a request bills or where it goes: named when the owner's
/// environment has them, and never inherited.
const ROUTES: [&str; 22] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_BASE_URL",
    "ANTHROPIC_PROFILE",
    "ANTHROPIC_CONFIG_DIR",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CONFIG_DIR",
    "AWS_BEARER_TOKEN_BEDROCK",
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "CODEX_API_KEY",
    "CODEX_HOME",
    "AZURE_OPENAI_API_KEY",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "ALL_PROXY",
    "https_proxy",
    "http_proxy",
    "all_proxy",
];

/// The owner's machine, as the launch sees it.
#[derive(Clone, Debug)]
pub struct Machine {
    /// The owner's environment.
    pub env: Vec<(OsString, OsString)>,
    /// Where machine-wide settings and `tmp` are found: `/` but in tests.
    pub root: PathBuf,
    /// The game's private folder, an absolute path in UTF-8. It holds the clients' homes,
    /// so a game's sign-ins are its own as long as its folder is.
    pub data: PathBuf,
}

/// How the owner signs a client's home in with their subscription: `command`, run with
/// `variable` set to `home`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub variable: &'static str,
    pub home: PathBuf,
    pub command: &'static [&'static str],
}

impl Machine {
    /// This machine, with the game's private folder `data`.
    pub fn this(data: &Path) -> Self {
        Self {
            env: std::env::vars_os().collect(),
            root: PathBuf::from("/"),
            data: data.to_owned(),
        }
    }

    /// The home `client` is signed in at, inside the game's private folder. Claude Code's
    /// seats play from it. For Codex it keeps the owner's one sign-in, and each seat plays
    /// from its own home inside it.
    pub fn home(&self, client: Client) -> PathBuf {
        self.data.join("clients").join(client.name())
    }

    /// The home that the sessions of the seat with [`Seat::key`](crate::Seat::key) `key`
    /// play from.
    ///
    /// Codex gives its model tools that list and read every conversation in its home, so
    /// each Codex seat has a home of its own, which that seat's later Codex sessions share.
    ///
    /// Claude Code's seats share the client's home. Claude Code 2.1.346 replaced a linked
    /// sign-in file with its own at a refresh, and a refreshed token leaves another home's
    /// copy spent, so homes of their own could not share the owner's one sign-in. **A known
    /// limitation follows:** a Claude Code seat's client process can reach the transcripts
    /// of every other Claude Code seat of the game, and the one history of the lines typed
    /// into them. Only its tool list keeps the model from both.
    pub fn seat_home(&self, client: Client, key: &str) -> PathBuf {
        match client {
            Client::ClaudeCode => self.home(client),
            Client::Codex => self.home(client).join("seats").join(key),
        }
    }

    /// How the owner signs `client`'s home in, once for all of the game's seats.
    pub fn sign_in(&self, client: Client) -> SignIn {
        SignIn {
            variable: home_variable(client),
            home: self.home(client),
            command: match client {
                Client::ClaudeCode => &["claude", "auth", "login"],
                Client::Codex => &["codex", "login"],
            },
        }
    }

    /// The home `client` runs from for the launcher's own checks of it, beside the home it
    /// is signed in at. A seat's session runs from its seat's folder instead.
    pub(crate) fn process_home(&self, client: Client) -> PathBuf {
        self.data
            .join("clients")
            .join(format!("{}-home", client.name()))
    }

    pub(crate) fn var(&self, name: &str) -> Option<&OsString> {
        self.env
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// The client's program, found on the owner's `PATH`.
    pub(crate) fn program(&self, client: Client) -> Option<PathBuf> {
        let path = self.var("PATH")?;
        std::env::split_paths(path)
            .map(|folder| folder.join(client.name()))
            .find(|candidate| {
                candidate
                    .metadata()
                    .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            })
    }

    /// The route variables the owner's environment has, which no session inherits.
    pub(crate) fn left_out(&self) -> Vec<&'static str> {
        ROUTES
            .into_iter()
            .filter(|name| self.var(name).is_some())
            .collect()
    }

    /// The environment a process of `client` gets when it plays from the client home
    /// `home` and runs from `own`: the allowlist, and the client's own.
    ///
    /// `own` is the process's `HOME`, with its XDG folders inside it, so neither the
    /// client nor anything it runs reads the owner's shell startup files, Git or GitHub
    /// sign-ins, or other configuration. A seat's session runs from its seat's folder,
    /// which is its working folder too: Claude Code looks for project settings, skills
    /// and ignore files in each folder above its working folder up to `HOME`, so a `HOME`
    /// elsewhere would let it look into the owner's home above the game's data. Git
    /// looks no higher than `own`. Claude Code would, so a seat's folder holds a repository of
    /// the seat's own. The launcher's own checks of the client have none.
    ///
    /// `runtime` is the process's runtime folder, where its session bus address points at
    /// a socket nothing listens on.
    pub(crate) fn session_env(
        &self,
        client: Client,
        home: &Path,
        own: &Path,
        runtime: &Path,
    ) -> Vec<(OsString, OsString)> {
        let mut env: Vec<(OsString, OsString)> = self
            .env
            .iter()
            .filter(|(key, _)| INHERITED.iter().any(|kept| key == kept))
            .cloned()
            .collect();
        env.push((home_variable(client).into(), home.into()));
        env.push(("HOME".into(), own.into()));
        for (variable, folder) in XDG_FOLDERS {
            env.push((variable.into(), own.join(folder).into()));
        }
        if let Some(above) = own.parent() {
            env.push(("GIT_CEILING_DIRECTORIES".into(), above.into()));
        }
        // Not the owner's runtime folder or session bus, through which a process could
        // reach the owner's desktop and other sessions.
        env.push(("XDG_RUNTIME_DIR".into(), runtime.into()));
        env.push((
            "DBUS_SESSION_BUS_ADDRESS".into(),
            format!("unix:path={}", runtime.join(NO_SESSION_BUS).display()).into(),
        ));
        if client == Client::ClaudeCode {
            for (key, value) in [
                // No Anthropic profile can take over the billing of a lapsed sign-in.
                (
                    "ANTHROPIC_CONFIG_DIR",
                    home.join("profiles").into_os_string(),
                ),
                ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1".into()),
                // Not CLAUDE_CODE_SKIP_PROMPT_HISTORY: in 2.1.346 it also stopped the
                // session's transcript, which `--continue` needs. So the seats share one
                // prompt history, which holds only the lines typed into them.
                ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1".into()),
                // No `# gitStatus` block, which would tell the model of the seat's own Git
                // repository.
                ("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1".into()),
                ("ENABLE_CLAUDEAI_MCP_SERVERS", "false".into()),
                ("DISABLE_AUTOUPDATER", "1".into()),
                // A wait stays in the turn that called it, however long it takes.
                ("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS", "0".into()),
                // With tool search on, the client offers the model a placeholder tool of
                // its own beside the seat's.
                ("ENABLE_TOOL_SEARCH", "false".into()),
                // The subscription route's `advisor` tool.
                ("CLAUDE_CODE_DISABLE_ADVISOR_TOOL", "1".into()),
                // No prompt suggestions: each is a model call after the turn, which the
                // game never sees. The variable outranks the `promptSuggestionEnabled`
                // setting.
                ("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION", "false".into()),
                // No name for the session: a model call beside its turns, on the
                // subscription very likely to a small model. The variable also stops the
                // client from setting the terminal's title or reporting its status there.
                ("CLAUDE_CODE_DISABLE_TERMINAL_TITLE", "1".into()),
                // No plugin marketplace registers itself in the clients' home.
                (
                    "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL",
                    "1".into(),
                ),
            ] {
                env.push((key.into(), value));
            }
        }
        env
    }
}

/// The variable that points `client` at its home.
fn home_variable(client: Client) -> &'static str {
    match client {
        Client::ClaudeCode => "CLAUDE_CONFIG_DIR",
        Client::Codex => "CODEX_HOME",
    }
}

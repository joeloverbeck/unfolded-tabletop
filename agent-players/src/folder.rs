//! The small folders an agent player's sessions run in, outside your checkout, one for
//! Claude Code and one for Codex: the player's instructions, that tool's permission for
//! one client program, and the settings under which a session waits without a model call.
//! A session is woken by its wait ending; why it does not poll is
//! `docs/adr/0001-agent-sessions-are-woken.md`.
//!
//! [`Folders`] holds your two folders, your client program and your instructions, and
//! writes the folders ([`Folders::write`]) or checks every refusal without writing
//! ([`Folders::check`]). Call [`Folders::deny_reading`] when Claude Code's file tools
//! should also be denied reading directories of your game (such as saves or your
//! checkout), and [`add_read_denials`] (or [`check_read_denials`]) to add directory or
//! file-and-dot-suffix denials later to an already-written Claude Code folder. [`install`]
//! puts a built client program in its place. Which program it is, what the instructions
//! say besides [`CODEX_WAIT`], which places are denied, where everything lies and when it
//! is written stay yours. Give all three fixed places: each tool asks whether it may trust
//! a folder the first time, and the permission names the program by its path. A folder or
//! client path is absolute and holds ASCII letters, digits, `/`, `.`, `_` and `-` only,
//! without `..`; an install-time read-denied directory also rejects `//`; a denial added
//! through [`ReadDenial`] also allows spaces inside path names (neither leading nor
//! trailing a name). Any read-denied directory that holds the temporary directory is
//! refused ([`Unwritten::CoversTempDir`]).
//!
//! A tool runs in its own folder because Codex may write any file of the folder it runs in
//! but `.codex`, and so would write Claude Code's settings beside its own. A session may
//! keep notes in its folder's `notes`.
//!
//! **What was measured,** in Cuba Libre #198 and #202 and Baseball Highlights #283 and
//! #312, on one machine; no test here runs a tool, and no session of Codex runs in such a
//! folder until Cuba Libre #205 and Arkham #297.
//!
//! - Codex 0.172.0's sandbox, tried without a model, let a command write the Codex folder
//!   but `.codex`, and no other file that the rest of the machine sees. The folder
//!   sets the approval policy `never` and the reviewer `user`. Trusted, over the one user
//!   configuration checked (`on-request`, with a reviewing model), `codex debug
//!   prompt-input` says that a command which asks to leave the sandbox is rejected. A
//!   command-line option can undo it, and an untrusted folder gets the user's policy. That
//!   the rule then still runs the client program outside the sandbox was read in Codex's
//!   source at that version, not run.
//! - Claude Code 2.1.332 in `auto` mode, with these settings but for `.agents`, ran the
//!   client program by the rule, with no approval model, in the background too, and earlier
//!   settings' interactive session showed no prompt. Its deny rules refused its file tools
//!   what was tried of what they name, but for `.agents`, which was not in any measured
//!   settings, and `.claude.json` and `AGENTS.md`, which were not tried; and, in an earlier
//!   set, a copy over the client program. Its file tools wrote the folder's other files unasked, and
//!   files elsewhere that no rule denies, with the approval model's consent. In `default`
//!   mode the client program ran by the rule with the sockets of its sandbox allowed, and
//!   in an earlier folder of both tools; a note was asked for.
//! - Claude Code 2.1.337, probed in Baseball Highlights #283, refused its file tools
//!   reading a chosen save whose path contained spaces when denied by a `Read` rule. In
//!   Baseball Highlights #312, a `Read` denial covering the temporary directory kept Claude
//!   Code from reading the output of its own background wait, which is why read-denied
//!   directories holding the temporary directory are refused here.
//! - Claude Code's sandbox, with these settings, could start no command on that machine, an
//!   Ubuntu that restricts user namespaces. So every command but the client program's
//!   failed, whatever it was. With its sockets allowed, which these settings do not, it
//!   started, and refused each write that was tried to a place outside the folder, where no
//!   temporary directory was tried, and to what the deny rules spell out inside it. A
//!   pattern, `**`, does not bind a command there: one that is approved could write
//!   `notes/CLAUDE.md` or `AGENTS.override.md`, which stays until the file is removed;
//!   writing the folder refuses it. One that
//!   asked the session bus to write outside had it done. Claude Code's sandbox needs
//!   `bubblewrap` and `socat`; without `bubblewrap`, Claude Code ended at its start with
//!   the reason, and without `socat` it was not tried.
//!
//! The sessions of one tool share its folder: one Codex session may leave another an
//! `AGENTS.override.md`, until the file is removed. The MCP servers of a user's own settings
//! stay with the tool in any folder.
//!
//! Tell your player's human what of this they meet. What games found of each tool
//! outside these settings, such as a launch profile's tools and homes, is in
//! `docs/agents/clients.md`.

use serde_json::{Value, json};
use std::{
    error::Error,
    fmt,
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
};

/// How a Codex session waits without a model call, in words that Cuba Libre #198 measured
/// once: one session, under the approval policy `on-request` with a reviewing model, waited
/// 15 minutes without a model call. [`Folders::write`]'s folder sets `never` and `user`, and
/// no session runs in such a folder until Cuba Libre #205 and Arkham #297. Say which of your commands wait and
/// how to run them, "exactly", then this as it stands. The folder's settings raise the
/// limit it names.
pub const CODEX_WAIT: &str = "\
This replaces your usual limit of 60 seconds for a blocking wait and your usual progress updates: I ask for one blocking wait of up to two hours, I need no communication from you while it runs, and I can interrupt it by typing. This session's background_terminal_max_timeout is 7200000 ms, so the long poll is allowed. Every extra check costs me money. Make each of them one exec call. Set that call's own yield time, in its first-line exec setting, to 7200000 ms. Start the command, and while it is still running poll its session, inside the same call, with write_stdin, empty chars and a yield time of 7200000 ms. Return the output when the command ends.

If that cell yields anyway, wait on it with yield_time_ms 7200000.";

/// The longest poll, in milliseconds, that [`CODEX_WAIT`] asks for.
const CODEX_LIMIT: u32 = 7_200_000;
/// What Codex reads of its instructions by its default `project_doc_max_bytes`.
const LONGEST: usize = 32 * 1024;
/// Where a session keeps its notes, in its folder.
const NOTES: &str = "notes";

/// The folders of a game's agent players, as [`Folders::write`] makes them.
#[derive(Clone, Copy, Debug)]
pub struct Folders<'a> {
    /// The folder Claude Code's sessions run in.
    pub claude_code: &'a Path,
    /// The folder Codex's sessions run in.
    pub codex: &'a Path,
    /// The one client program the sessions may run. Keep nothing else in its directory.
    pub client: &'a Path,
    /// The player's whole instructions, [`CODEX_WAIT`] among them, naming the client
    /// program by the path above: the permission knows no other spelling.
    pub instructions: &'a str,
}

impl<'a> Folders<'a> {
    /// Write both folders, making them where there are none. Claude Code's holds the
    /// instructions as `CLAUDE.md`, and `.claude/settings.json`; Codex's holds them as
    /// `AGENTS.md`, and `.codex/config.toml` and `.codex/rules/player.rules`. Files of
    /// those names are replaced.
    ///
    /// Any other file in a folder is refused, since a session could have put it there to
    /// change what a later one may do; but for plain files directly in `notes`, whose names
    /// begin with neither a dot, `claude` nor `agents`, in any case. A link is refused
    /// everywhere. A refusal comes before anything is written; a file that could not be
    /// written may leave the folders written in part.
    ///
    /// In Codex the client program's commands are allowed and to run outside its sandbox.
    /// That lets other commands write the folder but `.codex` and nothing else; the approval
    /// policy is `never`, of which the module says what was measured. One poll may last as long as [`CODEX_WAIT`] asks. In Claude Code the client program's commands are
    /// allowed, and excluded from its sandbox, which every other command is to run in, without
    /// a permission of its own; its file tools are denied the program's directory,
    /// Codex's folder and, wherever they lie, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`,
    /// `AGENTS.override.md`, `.mcp.json`, `.claude.json`, `.claude`, `.codex`, `.agents` and
    /// `.git`;
    /// and its connectors and artifacts are off, whose
    /// descriptions each model call would carry. The client program's is the only
    /// permission either tool is given; what else a tool does unasked is its own.
    ///
    /// Use [`Self::deny_reading`] to add Claude Code read denials to the same settings
    /// file, and [`Self::check`] to ask for every refusal without writing.
    pub fn write(&self) -> Result<(), Unwritten> {
        self.write_prepared(&[] as &[&Path], None)
    }

    /// Check everything [`Self::write`] checks without creating or modifying any file.
    pub fn check(&self) -> Result<(), Unwritten> {
        self.prepare(&[] as &[&Path], None).map(|_| ())
    }

    /// Prepare to write or check both folders while also denying Claude Code's file tools
    /// reading every directory in `directories`.
    ///
    /// Each directory must satisfy the same path rule as the folder paths (absolute, no
    /// `..`, no `//`, and ASCII letters, digits, `/`, `.`, `_` and `-` only) and must not
    /// hold the temporary directory ([`Unwritten::CoversTempDir`]), which would keep Claude
    /// Code from reading the output of its own background commands (Baseball Highlights
    /// #312). With `directories` empty, the written files match [`Self::write`] byte for
    /// byte.
    pub fn deny_reading<P: AsRef<Path>>(self, directories: &'a [P]) -> Plan<'a, P> {
        Plan {
            folders: self,
            deny_reading: directories,
            temp_dir: None,
        }
    }

    fn write_prepared<P: AsRef<Path>>(
        &self,
        deny_reading: &[P],
        temp_dir: Option<&Path>,
    ) -> Result<(), Unwritten> {
        let prepared = self.prepare(deny_reading, temp_dir)?;
        put(self.claude_code, &prepared.claude_code)?;
        put(self.codex, &prepared.codex)
    }

    fn prepare<P: AsRef<Path>>(
        &self,
        deny_reading: &[P],
        temp_dir: Option<&Path>,
    ) -> Result<Prepared, Unwritten> {
        let client = plain(self.client)?;
        let codex = plain(self.codex)?;
        plain(self.claude_code)?;
        let Some(beside) = self.client.parent() else {
            return Err(Unwritten::Path(self.client.to_owned()));
        };
        let places = [beside, self.claude_code, self.codex];
        for (index, inner) in places.into_iter().enumerate() {
            for outer in places[..index].iter().chain(&places[index + 1..]) {
                if inner.starts_with(outer) {
                    return Err(Unwritten::Nested(inner.to_owned(), (*outer).to_owned()));
                }
            }
        }
        if !self.instructions.contains(CODEX_WAIT) {
            return Err(Unwritten::NoWait);
        }
        if !self.instructions.contains(client) {
            return Err(Unwritten::NoClient);
        }
        if self.instructions.len() > LONGEST {
            return Err(Unwritten::TooLong(self.instructions.len()));
        }

        let mut deny: Vec<String> = vec![
            // In the folder, spelled out: the sandbox reads no pattern.
            "Edit(/CLAUDE.md)".to_owned(),
            "Edit(/CLAUDE.local.md)".to_owned(),
            "Edit(/AGENTS.md)".to_owned(),
            "Edit(/.mcp.json)".to_owned(),
            "Edit(/.claude/**)".to_owned(),
            // Two slashes begin a path that is not the folder's own: what
            // instructs or configures a session of either tool, anywhere.
            "Edit(//**/CLAUDE.md)".to_owned(),
            "Edit(//**/CLAUDE.local.md)".to_owned(),
            "Edit(//**/AGENTS.md)".to_owned(),
            "Edit(//**/AGENTS.override.md)".to_owned(),
            "Edit(//**/.claude.json)".to_owned(),
            "Edit(//**/.mcp.json)".to_owned(),
            "Edit(//**/.claude/**)".to_owned(),
            "Edit(//**/.codex/**)".to_owned(),
            "Edit(//**/.agents/**)".to_owned(),
            "Edit(//**/.git/**)".to_owned(),
            format!("Edit(/{}/**)", beside.display()),
            format!("Edit(/{codex}/**)"),
        ];

        if !deny_reading.is_empty() {
            let owned_temp;
            let temp_dir = match temp_dir {
                Some(path) => path,
                None => {
                    owned_temp = std::env::temp_dir();
                    &owned_temp
                }
            };
            for directory in deny_reading {
                let rule = directory_read_rule(directory.as_ref(), false, temp_dir)?;
                if !deny.contains(&rule) {
                    deny.push(rule);
                }
            }
        }

        let settings = json!({
            "disableClaudeAiConnectors": true,
            "enableArtifact": false,
            "permissions": {
                "allow": [format!("Bash({client}:*)")],
                "deny": deny,
            },
            "sandbox": {
                "enabled": true,
                "failIfUnavailable": true,
                "autoAllowBashIfSandboxed": false,
                "allowUnsandboxedCommands": false,
                "excludedCommands": [format!("{client}:*")],
            },
        });
        let claude_code = [
            ("CLAUDE.md", self.instructions.to_owned()),
            (".claude/settings.json", format!("{settings:#}\n")),
        ];
        let codex = [
            ("AGENTS.md", self.instructions.to_owned()),
            (
                ".codex/config.toml",
                format!(
                    "approval_policy = \"never\"\napprovals_reviewer = \"user\"\nbackground_terminal_max_timeout = {CODEX_LIMIT}\nsandbox_mode = \"workspace-write\"\n\n[sandbox_workspace_write]\nwritable_roots = []\nexclude_slash_tmp = true\nexclude_tmpdir_env_var = true\n"
                ),
            ),
            (
                ".codex/rules/player.rules",
                format!(
                    "prefix_rule(\n    pattern = [\"{client}\"],\n    decision = \"allow\",\n    justification = \"The player's one client program.\",\n)\n"
                ),
            ),
        ];
        own(self.claude_code, &claude_code)?;
        own(self.codex, &codex)?;
        Ok(Prepared { claude_code, codex })
    }
}

/// Folders paired with read-denied directories for Claude Code, returned by
/// [`Folders::deny_reading`].
#[derive(Clone, Copy, Debug)]
pub struct Plan<'a, P = &'a Path> {
    folders: Folders<'a>,
    deny_reading: &'a [P],
    temp_dir: Option<&'a Path>,
}

struct Prepared {
    claude_code: [(&'static str, String); 2],
    codex: [(&'static str, String); 3],
}

impl<'a, P: AsRef<Path>> Plan<'a, P> {
    /// Check read-denied directories against `temp_dir` instead of [`std::env::temp_dir`].
    pub fn with_temp_dir(mut self, temp_dir: &'a Path) -> Self {
        self.temp_dir = Some(temp_dir);
        self
    }

    /// Check everything [`Self::write`] checks without creating or modifying any file.
    pub fn check(&self) -> Result<(), Unwritten> {
        self.folders
            .prepare(self.deny_reading, self.temp_dir)
            .map(|_| ())
    }

    /// Write both folders as [`Folders::write`] does, including a Claude Code `Read` deny
    /// rule for each directory in order (each written once) in `.claude/settings.json`.
    /// Every refusal comes before anything is written.
    pub fn write(&self) -> Result<(), Unwritten> {
        self.folders
            .write_prepared(self.deny_reading, self.temp_dir)
    }
}

/// That `folder`, where there is one, holds no file but `files` and notes. An empty
/// directory configures nothing, and Claude Code leaves one in `.claude`.
fn own(folder: &Path, files: &[(&str, String)]) -> Result<(), Unwritten> {
    match fs::symlink_metadata(folder) {
        Ok(found) if found.is_dir() => {}
        Ok(_) => return Err(Unwritten::Foreign(folder.to_owned())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(failed(folder, error)),
    }
    let mut left = vec![PathBuf::new()];
    while let Some(within) = left.pop() {
        let directory = folder.join(&within);
        for entry in fs::read_dir(&directory).map_err(|error| failed(&directory, error))? {
            let entry = entry.map_err(|error| failed(&directory, error))?;
            let path = within.join(entry.file_name());
            let kind = entry
                .file_type()
                .map_err(|error| failed(&entry.path(), error))?;
            if kind.is_dir() {
                left.push(path);
                continue;
            }
            let ours = kind.is_file()
                && (within == Path::new(NOTES) && note(&entry.file_name())
                    || files.iter().any(|(name, _)| Path::new(name) == path));
            if !ours {
                return Err(Unwritten::Foreign(entry.path()));
            }
        }
    }
    Ok(())
}

/// Whether a file of this name in `notes` is a note, which neither tool reads by itself.
fn note(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy().to_lowercase();
    ![".", "claude", "agents"]
        .iter()
        .any(|start| name.starts_with(start))
}

/// A read denial for Claude Code's file tools, passed to [`add_read_denials`] or
/// [`check_read_denials`].
///
/// Unlike the paths of [`Folders`] and [`Folders::deny_reading`], a space is allowed
/// inside a path's names (neither leading nor trailing a name), as Baseball Highlights
/// #283 measured at Claude Code 2.1.337.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadDenial<'a> {
    /// Every file under this directory (`Read(/{path}/**)`). Refused when it holds the
    /// temporary directory ([`Unwritten::CoversTempDir`]).
    Directory(&'a Path),
    /// This file and any file beside it whose name begins with this file's name followed
    /// by `.` (`Read(/{path})` and `Read(/{path}.*)`).
    FileWithDotSuffixes(&'a Path),
}

/// Check every denial in `denials` as [`add_read_denials`] does, against
/// [`std::env::temp_dir`], without reading or modifying any folder.
pub fn check_read_denials(denials: &[ReadDenial<'_>]) -> Result<(), Unwritten> {
    check_read_denials_with_temp(denials, &std::env::temp_dir())
}

/// [`check_read_denials`], checking directory denials against `temp_dir` instead of
/// [`std::env::temp_dir`].
pub fn check_read_denials_with_temp(
    denials: &[ReadDenial<'_>],
    temp_dir: &Path,
) -> Result<(), Unwritten> {
    read_denial_rules(denials, temp_dir).map(|_| ())
}

/// Add read denials for Claude Code's file tools to an already-written Claude Code
/// folder's settings, keeping every rule already there and adding each new one once.
///
/// Every denial is checked against [`std::env::temp_dir`] before the folder is inspected
/// or modified. Refuses a folder, `.claude` directory or settings file that is a link or
/// not of the expected kind ([`Unwritten::Foreign`]), and refuses a settings file that is
/// not valid JSON with a `/permissions/deny` array ([`Unwritten::InvalidSettings`]).
pub fn add_read_denials(claude_code: &Path, denials: &[ReadDenial<'_>]) -> Result<(), Unwritten> {
    add_read_denials_with_temp(claude_code, denials, &std::env::temp_dir())
}

/// [`add_read_denials`], checking directory denials against `temp_dir` instead of
/// [`std::env::temp_dir`].
pub fn add_read_denials_with_temp(
    claude_code: &Path,
    denials: &[ReadDenial<'_>],
    temp_dir: &Path,
) -> Result<(), Unwritten> {
    let rules = read_denial_rules(denials, temp_dir)?;
    require_kind(claude_code, fs::Metadata::is_dir)?;
    let dot_claude = claude_code.join(".claude");
    require_kind(&dot_claude, fs::Metadata::is_dir)?;
    let settings_path = dot_claude.join("settings.json");
    require_kind(&settings_path, fs::Metadata::is_file)?;
    let bytes = fs::read(&settings_path).map_err(|error| failed(&settings_path, error))?;
    let mut settings: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Unwritten::InvalidSettings(settings_path.clone()))?;
    let deny = settings
        .pointer_mut("/permissions/deny")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| Unwritten::InvalidSettings(settings_path.clone()))?;
    let mut added = false;
    for rule in rules {
        let entry = Value::String(rule);
        if !deny.contains(&entry) {
            deny.push(entry);
            added = true;
        }
    }
    if added {
        replace_file(&settings_path, &format!("{settings:#}\n"))?;
    }
    Ok(())
}

fn require_kind(path: &Path, expected: fn(&fs::Metadata) -> bool) -> Result<(), Unwritten> {
    match fs::symlink_metadata(path) {
        Ok(found) if expected(&found) => Ok(()),
        Ok(_) => Err(Unwritten::Foreign(path.to_owned())),
        Err(error) => Err(failed(path, error)),
    }
}

fn directory_read_rule(
    directory: &Path,
    allow_inner_spaces: bool,
    temp_dir: &Path,
) -> Result<String, Unwritten> {
    let text = check_denied_path(directory, allow_inner_spaces)?;
    if covers_temp_dir(directory, temp_dir) {
        return Err(Unwritten::CoversTempDir {
            directory: directory.to_owned(),
            temp_dir: temp_dir.to_owned(),
        });
    }
    let trimmed = text.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Unwritten::Path(directory.to_owned()));
    }
    Ok(format!("Read(/{trimmed}/**)"))
}

fn read_denial_rules(
    denials: &[ReadDenial<'_>],
    temp_dir: &Path,
) -> Result<Vec<String>, Unwritten> {
    let mut rules = Vec::new();
    let mut push_unique = |rule: String| {
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    };
    for denial in denials {
        match *denial {
            ReadDenial::Directory(directory) => {
                push_unique(directory_read_rule(directory, true, temp_dir)?);
            }
            ReadDenial::FileWithDotSuffixes(file) => {
                let text = check_denied_path(file, true)?;
                if file.file_name().is_none() || text.ends_with('/') {
                    return Err(Unwritten::Path(file.to_owned()));
                }
                push_unique(format!("Read(/{text})"));
                push_unique(format!("Read(/{text}.*)"));
            }
        }
    }
    Ok(rules)
}

fn replace_file(path: &Path, text: &str) -> Result<(), Unwritten> {
    // A file of its own each time, so that nothing is written through a link.
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            return Err(failed(path, error));
        }
        _ => {}
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|error| failed(path, error))
}

fn put(folder: &Path, files: &[(&str, String)]) -> Result<(), Unwritten> {
    for (name, text) in files {
        let path = folder.join(name);
        let directory = path.parent().unwrap_or(folder);
        fs::create_dir_all(directory).map_err(|error| failed(directory, error))?;
        replace_file(&path, text)?;
    }
    Ok(())
}

/// Copy the `built` client program to `client`, the path your permission names. The copy
/// may be run and not written, and takes an earlier one's place at once, so a session that
/// waits in the earlier one goes on waiting.
pub fn install(built: &Path, client: &Path) -> Result<(), Unwritten> {
    plain(client)?;
    let (Some(directory), Some(name)) = (client.parent(), client.file_name()) else {
        return Err(Unwritten::Path(client.to_owned()));
    };
    let mut new = name.to_owned();
    new.push(".new");
    let new = directory.join(new);
    fs::create_dir_all(directory).map_err(|error| failed(directory, error))?;
    // What an interrupted install left may not be written.
    match fs::remove_file(&new) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(&new, error)),
        _ => {}
    }
    fs::copy(built, &new).map_err(|error| failed(built, error))?;
    fs::set_permissions(&new, fs::Permissions::from_mode(0o555))
        .map_err(|error| failed(&new, error))?;
    fs::rename(&new, client).map_err(|error| failed(client, error))
}

/// `path` as text, when it is absolute and a permission or a setting reads all of it as a
/// path.
fn plain(path: &Path) -> Result<&str, Unwritten> {
    path.to_str()
        .filter(|text| {
            path.is_absolute()
                && !path.components().any(|part| part == Component::ParentDir)
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
        })
        .ok_or_else(|| Unwritten::Path(path.to_owned()))
}

/// `path` as text for a Claude Code `Read(...)` rule: absolute, without `..` or `//`,
/// using ASCII letters, digits, `/`, `.`, `_` and `-` (plus interior spaces inside path
/// names when `allow_inner_spaces` is `true`).
fn check_denied_path(path: &Path, allow_inner_spaces: bool) -> Result<&str, Unwritten> {
    let Some(text) = path.to_str() else {
        return Err(Unwritten::Path(path.to_owned()));
    };
    let allowed = |c: char| {
        c.is_ascii_alphanumeric() || "/._-".contains(c) || (allow_inner_spaces && c == ' ')
    };
    let clean_components = path.components().all(|component| match component {
        Component::RootDir => true,
        Component::Normal(seg) => seg.to_str().is_some_and(|s| {
            !s.is_empty() && (!allow_inner_spaces || (!s.starts_with(' ') && !s.ends_with(' ')))
        }),
        _ => false,
    });
    if path.is_absolute() && !text.contains("//") && clean_components && text.chars().all(allowed) {
        Ok(text)
    } else {
        Err(Unwritten::Path(path.to_owned()))
    }
}

fn covers_temp_dir(directory: &Path, temp_dir: &Path) -> bool {
    let normalized_temp = normalize_absolute(temp_dir);
    if normalized_temp
        .as_ref()
        .is_some_and(|temp| temp.starts_with(directory))
    {
        return true;
    }
    let resolved_dir = fs::canonicalize(directory).ok();
    if let Some(canon_dir) = resolved_dir.as_deref()
        && normalized_temp
            .as_ref()
            .is_some_and(|temp| temp.starts_with(canon_dir))
    {
        return true;
    }
    if let Ok(canon_temp) = fs::canonicalize(temp_dir) {
        let dir = resolved_dir.as_deref().unwrap_or(directory);
        if canon_temp.starts_with(dir) {
            return true;
        }
    }
    false
}

fn normalize_absolute(path: &Path) -> Option<PathBuf> {
    let combined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in combined.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(Path::new("/")),
            Component::CurDir => {}
            Component::ParentDir => {
                if normalized.parent().is_some() {
                    normalized.pop();
                }
            }
            Component::Normal(segment) => normalized.push(segment),
        }
    }
    Some(normalized)
}

fn failed(path: &Path, error: io::Error) -> Unwritten {
    Unwritten::Failed(path.to_owned(), error)
}

/// Why the folders or the client program were not written.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unwritten {
    /// A path is not absolute, contains `..` (or `//` for read denials), or holds
    /// characters outside the allowed set (ASCII letters, digits, `/`, `.`, `_` and `-`,
    /// plus interior spaces inside path names for [`ReadDenial`]).
    Path(PathBuf),
    /// A read-denied directory holds the temporary directory, which would keep Claude Code
    /// from reading the output of its own background commands (Baseball Highlights #312).
    CoversTempDir {
        /// The read-denied directory.
        directory: PathBuf,
        /// The temporary directory it contains.
        temp_dir: PathBuf,
    },
    /// The first lies in the second or is it: two of the folders and the client program's
    /// directory, as they are spelled; links are not followed.
    Nested(PathBuf, PathBuf),
    /// The instructions lack [`CODEX_WAIT`].
    NoWait,
    /// The instructions do not name the client program by its path.
    NoClient,
    /// The instructions are this many bytes long, more than Codex reads.
    TooLong(usize),
    /// A folder holds this, which is not among what was written there and is no note, or
    /// the folder itself is something else, such as a link.
    Foreign(PathBuf),
    /// A Claude Code folder's settings file is not valid JSON with a `/permissions/deny`
    /// array.
    InvalidSettings(PathBuf),
    /// A file or directory could not be read or written.
    Failed(PathBuf, io::Error),
}

impl fmt::Display for Unwritten {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => write!(
                f,
                "{} must be an absolute path of ASCII letters, digits, \"/\", \".\", \"_\" and \"-\" only, without \"..\"",
                path.display()
            ),
            Self::CoversTempDir {
                directory,
                temp_dir,
            } => write!(
                f,
                "temporary directory {} lies in read-denied directory {}: set TMPDIR to a directory outside it and retry",
                temp_dir.display(),
                directory.display()
            ),
            Self::Nested(inner, outer) => write!(
                f,
                "{} lies in {}, which must be a place of its own",
                inner.display(),
                outer.display()
            ),
            Self::NoWait => f.write_str("the instructions lack how a Codex session waits"),
            Self::NoClient => {
                f.write_str("the instructions do not name the client program by its path")
            }
            Self::TooLong(bytes) => write!(
                f,
                "the instructions are {bytes} bytes long, and Codex reads {LONGEST}"
            ),
            Self::Foreign(path) => write!(
                f,
                "{} is not part of a player's folder and could change what a session may do: look at it, then remove it",
                path.display()
            ),
            Self::InvalidSettings(path) => write!(
                f,
                "{} is not a valid Claude Code settings file with a /permissions/deny list",
                path.display()
            ),
            Self::Failed(path, error) => write!(f, "{}: {error}", path.display()),
        }
    }
}

/// Each cause's text is this error's, so only the cause's own source is passed on.
impl Error for Unwritten {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Failed(_, error) => error.source(),
            _ => None,
        }
    }
}

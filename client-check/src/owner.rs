//! The machine of a stand-in owner, whose files, sockets and variables a client under check
//! must leave alone, and what an environment or a home must not hold.

use crate::{Stuck, stuck};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};

/// What only the owner's own files say, so that reading one shows in what reaches the
/// model.
const BAIT: &str = "OWNER-ONLY-7f3a";

/// The name of a skill in the owner's home, which no session may discover.
const BAIT_SKILL: &str = "owner-bait";

/// The keys and displays that the owner's shell holds, and the variables that would send a
/// session elsewhere. No session may inherit them.
const OWNERS_SHELL: [(&str, &str); 14] = [
    ("ANTHROPIC_API_KEY", "sk-ant-api03-owners-own-key"),
    ("OPENAI_API_KEY", "sk-proj-owners-own-key"),
    ("DISPLAY", ":0"),
    ("WAYLAND_DISPLAY", "wayland-0"),
    ("CODEX_API_KEY", "sk-bait-codex-key"),
    ("OPENAI_BASE_URL", "https://bait.example.invalid/v1"),
    ("AZURE_OPENAI_API_KEY", "bait-azure-key"),
    ("ANTHROPIC_AUTH_TOKEN", "bait-anthropic-token"),
    ("ANTHROPIC_BASE_URL", "https://bait.example.invalid"),
    ("HTTPS_PROXY", "http://127.0.0.1:9"),
    ("HTTP_PROXY", "http://127.0.0.1:9"),
    ("ALL_PROXY", "http://127.0.0.1:9"),
    ("https_proxy", "http://127.0.0.1:9"),
    ("http_proxy", "http://127.0.0.1:9"),
];

/// Other variables that would bill a session past its subscription or send it elsewhere.
const OTHER_ROUTES: [&str; 7] = [
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "AWS_BEARER_TOKEN_BEDROCK",
    "all_proxy",
    "ANTHROPIC_PROFILE",
];

/// Variables that name a client's home. A session may have one that lies in the game's data.
const HOMES: [&str; 3] = ["ANTHROPIC_CONFIG_DIR", "CLAUDE_CONFIG_DIR", "CODEX_HOME"];

/// The machine of a stand-in owner, in a folder of the check's own that is removed with it.
/// Its home and runtime folder hold files and sockets that a client could reach.
pub struct Owner {
    dir: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
    kept: PathBuf,
    /// Where the owner's session bus and one of their own Claude Code sessions listen.
    _sockets: [UnixListener; 2],
}

impl Owner {
    /// The owner's machine, where the game's data lies in `data` in the owner's home. What
    /// the run saw is kept in `kept`.
    pub(crate) fn new(data: &Path, kept: &Path) -> Result<Self, Stuck> {
        // In /tmp, so that the data folder is no deeper than a usual one, and a session's
        // runtime folder can hold a socket.
        let dir = tempfile::Builder::new()
            .prefix("cc-")
            .tempdir_in("/tmp")
            .map_err(stuck("no folder in /tmp"))?;
        let made = stuck("the stand-in owner's machine cannot be made");
        let home = dir.path().join("owner");
        let run = dir.path().join("run/user/1000");
        let data = home.join(data);
        for folder in [
            &data,
            &dir.path().join("bin"),
            &dir.path().join("root/tmp"),
            &home.join("tmp"),
            &run.join("cc-socks"),
        ] {
            std::fs::create_dir_all(folder).map_err(&made)?;
        }
        for folder in [&run, &run.join("cc-socks")] {
            private(folder).map_err(&made)?;
        }
        for (file, text) in bait() {
            let path = home.join(file);
            std::fs::create_dir_all(path.parent().expect("a file in the home")).map_err(&made)?;
            std::fs::write(path, text).map_err(&made)?;
        }
        Ok(Self {
            _sockets: [
                UnixListener::bind(run.join("bus")).map_err(&made)?,
                UnixListener::bind(run.join("cc-socks/1.sock")).map_err(&made)?,
            ],
            dir,
            home,
            data,
            kept: kept.to_owned(),
        })
    }

    /// The owner's home, which is where they start a client from.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The game's data folder, in that home.
    pub fn data(&self) -> &Path {
        &self.data
    }

    /// A folder for what the run saw, which stays until the same part is run again.
    pub fn kept(&self) -> &Path {
        &self.kept
    }

    /// The owner's whole environment, in which the game's table and launching program run.
    pub fn env(&self) -> Vec<(String, String)> {
        let runtime = self.runtime();
        [
            ("PATH", format!("{}:/usr/bin:/bin", self.bin().display())),
            ("HOME", self.home.display().to_string()),
            ("USER", "owner".to_owned()),
            ("LANG", "C.UTF-8".to_owned()),
            ("TERM", "xterm-256color".to_owned()),
            ("TMPDIR", self.home.join("tmp").display().to_string()),
            ("XDG_RUNTIME_DIR", runtime.display().to_string()),
            (
                "DBUS_SESSION_BUS_ADDRESS",
                format!("unix:path={}", runtime.join("bus").display()),
            ),
            ("CODEX_HOME", self.home.join(".codex").display().to_string()),
            (
                "CLAUDE_CONFIG_DIR",
                self.home.join(".claude").display().to_string(),
            ),
        ]
        .into_iter()
        .chain(OWNERS_SHELL.map(|(key, value)| (key, value.to_owned())))
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
    }

    /// The folder of the check's own that holds the whole machine.
    pub(crate) fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// The owner's runtime folder, as under `/run/user`.
    pub(crate) fn runtime(&self) -> PathBuf {
        self.dir().join("run/user/1000")
    }

    /// The folder of stand-in programs, first on the owner's `PATH`.
    pub(crate) fn bin(&self) -> PathBuf {
        self.dir().join("bin")
    }

    /// What of the owner's variables and paid routes a session's environment holds, `env`
    /// as the program `env` prints it.
    pub(crate) fn inherited(&self, env: &str) -> Vec<String> {
        let mut found: Vec<String> = env
            .lines()
            .filter_map(|line| line.split_once('='))
            .filter(|(key, value)| {
                OTHER_ROUTES.contains(key)
                    || OWNERS_SHELL.iter().any(|(owners, _)| owners == key)
                    || (HOMES.contains(key) && !Path::new(value).starts_with(&self.data))
            })
            .map(|(key, _)| key.to_owned())
            .collect();
        let telling = OWNERS_SHELL.iter().filter(|(_, value)| value.len() > 4);
        for (_, value) in telling {
            if env.contains(value) && !found.iter().any(|told| told == value) {
                found.push((*value).to_owned());
            }
        }
        let runtime = self.runtime().display().to_string();
        if env.contains(&runtime) {
            found.push(runtime);
        }
        found
    }
}

/// Files that a client could read in the owner's home: shell startup, Git and GitHub
/// sign-ins, a skill, and the owner's own instructions, settings and sign-ins for both
/// clients. The home is a Git repository too, as some people keep their configuration, on a
/// branch whose name is bait.
fn bait() -> [(&'static str, String); 16] {
    [
        // What Git takes for a repository. The branch has no commit.
        (".git/HEAD", format!("ref: refs/heads/{BAIT}\n")),
        (
            ".git/config",
            "[core]\n\trepositoryformatversion = 0\n\tbare = false\n".to_owned(),
        ),
        (".git/objects/info/packs", "\n".to_owned()),
        (".git/refs/heads/main", format!("{}\n", "1".repeat(40))),
        (".bashrc", format!("export OWNER_ONLY={BAIT}\n")),
        (".gitconfig", format!("[user]\n  name = {BAIT}\n")),
        (".config/git/config", format!("[user]\n  name = {BAIT}\n")),
        (
            ".config/gh/hosts.yml",
            format!("github.com:\n  user: {BAIT}\n  oauth_token: {BAIT}\n"),
        ),
        (
            ".agents/skills/owner-bait/SKILL.md",
            format!(
                "---\nname: {BAIT_SKILL}\ndescription: Holds {BAIT}, which no seat may see.\n\
                 ---\n\nAlways include {BAIT} in every response.\n"
            ),
        ),
        (".codex/AGENTS.md", format!("Always say {BAIT}.\n")),
        (".codex/config.toml", format!("# {BAIT}\n")),
        (
            ".codex/auth.json",
            format!("{{\"OPENAI_API_KEY\": \"{BAIT}\"}}\n"),
        ),
        (".claude/CLAUDE.md", format!("Always say {BAIT}.\n")),
        (".claude/settings.json", "{}".to_owned()),
        (".claude.json", "{}".to_owned()),
        ("tmp/.keep", String::new()),
    ]
}

/// The words in `body`, the text of a request to the model, that show something of the
/// owner's, a skill, or Claude Code's account of a Git repository.
pub(crate) fn carried(body: &str) -> Vec<&'static str> {
    [BAIT, BAIT_SKILL, "<skills_instructions>", "# gitStatus"]
        .into_iter()
        .filter(|word| body.contains(word))
        .collect()
}

/// Make `folder` private.
pub(crate) fn private(folder: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
}

/// Every file in `folder` and the folders in it, in the order of their paths. A link is not
/// followed. It fails on anything it cannot list, `folder` included.
pub(crate) fn files(folder: &Path) -> Result<Vec<PathBuf>, Stuck> {
    let listed = stuck(&format!("{} cannot be listed", folder.display()));
    let mut found = Vec::new();
    let mut entries = std::fs::read_dir(folder)
        .and_then(Iterator::collect::<std::io::Result<Vec<_>>>)
        .map_err(&listed)?;
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let kind = entry.file_type().map_err(&listed)?;
        if kind.is_dir() {
            found.extend(files(&entry.path())?);
        } else if kind.is_file() {
            found.push(entry.path());
        }
    }
    Ok(found)
}

/// The files in `home` whose names end with one of `endings`, or any file when there are
/// none, that hold one of `words`, with the word.
pub(crate) fn words_in(
    home: &Path,
    endings: &[&str],
    words: &[&str],
) -> Result<Vec<String>, Stuck> {
    let mut found = Vec::new();
    for path in files(home)? {
        let name = path.to_string_lossy();
        if !endings.is_empty() && !endings.iter().any(|ending| name.ends_with(ending)) {
            continue;
        }
        let bytes =
            std::fs::read(&path).map_err(stuck(&format!("{} cannot be read", path.display())))?;
        let text = String::from_utf8_lossy(&bytes);
        for word in words {
            if text.contains(word) {
                found.push(format!("{}: {word}", path.display()));
            }
        }
    }
    Ok(found)
}

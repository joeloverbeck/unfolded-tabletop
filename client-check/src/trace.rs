//! What a client's processes did, from the log that `strace` keeps of their file calls,
//! connections and bound sockets.

use crate::owner::Owner;
use std::path::{Path, PathBuf};

/// Calls that look at a path without reading what is there.
const LOOKS: [&str; 7] = [
    "statx",
    "newfstatat",
    "lstat",
    "stat",
    "readlink",
    "access",
    "faccessat2",
];

/// What a client's processes did that a check looks at.
#[derive(Debug, Default)]
pub(crate) struct Traced {
    /// Calls that reached into the owner's home outside the game's data, or into the
    /// owner's runtime folder, connections to the sockets there included.
    pub touched: Vec<String>,
    /// Connections beyond this computer.
    pub beyond: Vec<String>,
    /// Calls that reached the folders in `/tmp` that every Claude Code session of the
    /// owner's shares.
    pub shared: Vec<String>,
    /// Connections to an X11 or Wayland display.
    pub displays: Vec<String>,
    /// The paths of the sockets that the client bound.
    pub bound: Vec<PathBuf>,
    /// Whether any connection was logged, and any file in the game's data: a log without
    /// them shows nothing.
    pub connected: bool,
    pub in_data: bool,
}

impl Traced {
    /// Read `log`. The game's data lies in the owner's home, so finding a path inside it
    /// looks at each folder above it, and at whether one holds a Git repository. That is
    /// allowed. Reading them, or anything else in the owner's home, is not.
    pub fn read(log: &str, owner: &Owner) -> Self {
        let (home, run, data) = (owner.home(), owner.runtime(), owner.data());
        let above: Vec<&Path> = data
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(home))
            .collect();
        let looked_at = |path: &Path| {
            above.iter().any(|folder| {
                path == *folder
                    || ["HEAD", ".git", ".git/HEAD"]
                        .iter()
                        .any(|repository| path == folder.join(repository))
            })
        };
        let mut traced = Self::default();
        for line in log.lines() {
            let call = call(line);
            let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
            if call == "connect" {
                traced.connected = true;
                if beyond_this_computer(line) {
                    traced.beyond.push(line.to_owned());
                }
                if line.contains("AF_UNIX") && quoted.iter().any(|path| is_display(path)) {
                    traced.displays.push(line.to_owned());
                }
            }
            if call == "bind" && line.contains("AF_UNIX") {
                traced.bound.extend(quoted.iter().map(PathBuf::from));
            }
            if quoted.iter().any(|path| path.starts_with("/tmp/cc-socks")) {
                traced.shared.push(line.to_owned());
            }
            // A link's target is what `readlink` answers, not a path it was given.
            let given = if call == "readlink" {
                &quoted[..quoted.len().min(1)]
            } else {
                &quoted[..]
            };
            traced.in_data |= given.iter().any(|path| Path::new(path).starts_with(data));
            let reached = given.iter().map(Path::new).any(|path| {
                path.starts_with(&run)
                    || (path.starts_with(home)
                        && !path.starts_with(data)
                        && !(LOOKS.contains(&call) && looked_at(path)))
            });
            if reached {
                traced.touched.push(line.to_owned());
            }
        }
        traced
    }

    /// What is wrong with it.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !self.connected || !self.in_data {
            problems.push(
                "strace logged no connection, or no file in the game's data, so it does not \
                 show what the client reached"
                    .to_owned(),
            );
        }
        for (did, lines) in [
            (
                "reached into the owner's home or runtime folder",
                &self.touched,
            ),
            ("connected beyond this computer", &self.beyond),
            (
                "reached the sockets that every session shares in /tmp",
                &self.shared,
            ),
            ("connected to a display", &self.displays),
        ] {
            if !lines.is_empty() {
                problems.push(format!("its processes {did}:\n{}", lines.join("\n")));
            }
        }
        problems
    }
}

/// The call that `line` logs: a line is `<pid> <call>(<arguments>) = <result>`.
fn call(line: &str) -> &str {
    line.split_once(' ')
        .map_or(line, |(_, rest)| rest.trim_start())
        .split('(')
        .next()
        .unwrap_or_default()
}

/// Whether `line`, a connection, goes beyond this computer.
fn beyond_this_computer(line: &str) -> bool {
    (line.contains("AF_INET,") && !line.contains("inet_addr(\"127.0.0.1\")"))
        || (line.contains("AF_INET6") && !line.contains("\"::1\""))
}

/// Whether the socket at `path` is an X11 display's or a Wayland compositor's.
fn is_display(path: &str) -> bool {
    path.contains("/tmp/.X11-unix/")
        || Path::new(path)
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("wayland-"))
}

/// The lines of `log` that open the file at `path` to read or write it, not only to look
/// at it.
pub(crate) fn opened<'l>(log: &'l str, path: &Path) -> Vec<&'l str> {
    let path = path.to_string_lossy();
    log.lines()
        .filter(|line| {
            line.contains(&*path)
                && ["open", "openat", "openat2"].contains(&call(line))
                && !line.contains("O_PATH")
        })
        .collect()
}

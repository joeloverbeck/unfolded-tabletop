//! What a seat's sessions asked and were told, and how the last of them was started, for
//! the owner and the game to look in.

use crate::Unserved;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The record of the sessions that play one seat from one folder: two files beside that
/// folder, which only the owner can read. The sessions run inside the folder and are not
/// told of them.
///
/// Each session adds to what the ones before it left. Give each hand-over of a seat a folder
/// of its own to keep them apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The sessions' folder, without a slash at its end or a `.` inside it, so that the
    /// files lie beside it.
    folder: PathBuf,
}

/// How a session was started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    /// When, in seconds since the Unix epoch.
    pub at: u64,
    pub program: String,
    pub args: Vec<String>,
    /// The names of the variables it was given, and not their values.
    pub env: Vec<String>,
    /// The folder it was started in.
    pub folder: String,
}

/// Why the record of how a session was started doesn't tell it.
#[derive(Debug)]
#[non_exhaustive]
pub enum StartUnknown {
    /// The file at `path` could not be read.
    Unreadable { path: PathBuf, error: io::Error },
    /// The file at `path` holds something else.
    Malformed {
        path: PathBuf,
        error: serde_json::Error,
    },
}

impl fmt::Display for StartUnknown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable { path, error } => {
                write!(f, "cannot read {}: {error}", path.display())
            }
            Self::Malformed { path, error } => {
                let path = path.display();
                write!(f, "{path} does not say how a session was started: {error}")
            }
        }
    }
}

/// Each cause's text is this error's, so only the cause's own source is passed on.
impl std::error::Error for StartUnknown {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable { error, .. } => error.source(),
            Self::Malformed { error, .. } => error.source(),
        }
    }
}

/// One line of a record.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Its number in the file at [`Record::path`], from 1, to show the owner.
    pub line: usize,
    pub kept: Kept,
}

/// What a line of a record holds.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Kept {
    /// A session's server started `at` this many seconds since the Unix epoch. What follows,
    /// up to the next such line, is that session's, unless two ran at once.
    Session { at: u64 },
    /// A message of the client's, or a string of what it sent that was none.
    Asked(Value),
    /// A message for the client, recorded just before it was sent. A session's last ones may
    /// not have reached it.
    Told(Value),
    /// A line that isn't whole, as when the disk was full.
    Unreadable(String),
}

impl Kept {
    /// Every string value in the message, as the session was given it and not as JSON spells
    /// it. So look for a passage in these and not in the file, where a quotation mark or a
    /// line break is written another way. The names of a message's fields are not among them,
    /// and an [unreadable](Self::Unreadable) line comes as it stands in the file.
    pub fn texts(&self) -> Vec<&str> {
        fn within<'a>(value: &'a Value, texts: &mut Vec<&'a str>) {
            match value {
                Value::String(text) => texts.push(text),
                Value::Array(items) => items.iter().for_each(|item| within(item, texts)),
                Value::Object(fields) => fields.values().for_each(|field| within(field, texts)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        match self {
            Self::Session { .. } => {}
            Self::Asked(message) | Self::Told(message) => within(message, &mut texts),
            Self::Unreadable(line) => texts.push(line),
        }
        texts
    }

    fn read(line: &str) -> Self {
        let kept = serde_json::from_str::<Value>(line).ok().and_then(|line| {
            let session = line["session"].as_u64().map(|at| Self::Session { at });
            session
                .or_else(|| line.get("received").cloned().map(Self::Asked))
                .or_else(|| line.get("sent").cloned().map(Self::Told))
        });
        kept.unwrap_or_else(|| Self::Unreadable(line.to_owned()))
    }
}

impl Record {
    /// The record of the sessions that run in `folder`, whether or not there is one yet.
    pub fn of(folder: &Path) -> Self {
        Self {
            folder: folder.components().collect(),
        }
    }

    /// The file that holds what the sessions asked and were told.
    pub fn path(&self) -> PathBuf {
        self.beside(".jsonl")
    }

    /// The file that holds how the last session was started.
    pub fn started_path(&self) -> PathBuf {
        self.beside(".started.json")
    }

    fn beside(&self, ending: &str) -> PathBuf {
        let mut path = self.folder.clone().into_os_string();
        path.push(ending);
        path.into()
    }

    /// Record, in place of what was recorded before, that a session starts now, as
    /// `command`: the one that `unfolded_client_launch::Session::command` gives, whose
    /// variables are the whole environment of the session. Call it before the session runs.
    pub fn starting(&self, command: &Command, at: SystemTime) -> io::Result<()> {
        let text = |text: &std::ffi::OsStr| text.to_string_lossy().into_owned();
        let started = Started {
            at: seconds(at),
            program: text(command.get_program()),
            args: command.get_args().map(text).collect(),
            env: command.get_envs().map(|(name, _)| text(name)).collect(),
            folder: command
                .get_current_dir()
                .map(|folder| text(folder.as_os_str()))
                .unwrap_or_default(),
        };
        let path = self.started_path();
        let folder = make_folder_of(&path)?;
        // Only its owner can read a temporary file, and it takes the name once it is whole.
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        writeln!(file, "{}", json!(started))?;
        file.persist(&path)?;
        Ok(())
    }

    /// How the last session was started, `None` when none has been.
    pub fn started(&self) -> Result<Option<Started>, StartUnknown> {
        let path = self.started_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|error| StartUnknown::Malformed { path, error }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(StartUnknown::Unreadable { path, error }),
        }
    }

    /// What the sessions asked and were told, in the order it was recorded. Where there is no
    /// record this is an error, [`io::ErrorKind::NotFound`]: a look for a leak in a record
    /// that isn't there shows nothing.
    pub fn read(&self) -> io::Result<Vec<Entry>> {
        let text = std::fs::read(self.path())?;
        Ok(String::from_utf8_lossy(&text)
            .lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(number, line)| Entry {
                line: number + 1,
                kept: Kept::read(line),
            })
            .collect())
    }

    /// Begin a session's part of the record.
    pub(crate) fn begin(&self) -> Result<Recording, Unserved> {
        let path = self.path();
        let opened = make_folder_of(&path).and_then(|_| {
            let mut file = OpenOptions::new()
                .read(true)
                .append(true)
                .create(true)
                .mode(0o600)
                .open(&path)?;
            file.set_permissions(Permissions::from_mode(0o600))?;
            // What a session left torn stays a line by itself.
            let mut last = *b"\n";
            if file.metadata()?.len() > 0 {
                file.seek(SeekFrom::End(-1))?;
                file.read_exact(&mut last)?;
            }
            if last != *b"\n" {
                file.write_all(b"\n")?;
            }
            Ok(file)
        });
        let mut recording = match opened {
            Ok(file) => Recording { file, path },
            Err(error) => return Err(Unserved::Record { path, error }),
        };
        recording.add(&json!({"session": seconds(SystemTime::now())}))?;
        Ok(recording)
    }
}

/// A record that a session is being added to.
pub(crate) struct Recording {
    file: File,
    path: PathBuf,
}

impl Recording {
    /// The client sent `message`.
    pub(crate) fn received(&mut self, message: &Value) -> Result<(), Unserved> {
        self.add(&json!({ "received": message }))
    }

    /// The client is about to be sent `message`.
    pub(crate) fn sending(&mut self, message: &Value) -> Result<(), Unserved> {
        self.add(&json!({ "sent": message }))
    }

    /// Add one line, at once and whole, so that another session's server that adds to the
    /// same record doesn't come between.
    fn add(&mut self, line: &Value) -> Result<(), Unserved> {
        self.file
            .write_all(format!("{line}\n").as_bytes())
            .map_err(|error| Unserved::Record {
                path: self.path.clone(),
                error,
            })
    }
}

/// Make the folder that `path` lies in, and any above it that is missing, for the owner
/// alone. One that is there keeps its permissions.
fn make_folder_of(path: &Path) -> io::Result<&Path> {
    let folder = path.parent().unwrap_or(Path::new("/"));
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    Ok(folder)
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

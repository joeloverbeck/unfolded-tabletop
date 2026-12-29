//! What a seat's sessions asked and were told, for the owner and the game to look in.

use crate::Unserved;
use serde_json::{Value, json};
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, FileExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The record of what the sessions that play one seat from one folder asked and were told:
/// a file beside that folder, which only the owner can read. The sessions run inside the
/// folder and are not told of it.
///
/// Each session adds to what the ones before it left. Give each hand-over of a seat a folder
/// of its own to keep them apart. How the last session was started is recorded separately by
/// `unfolded-client-launch` when it runs the client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The sessions' folder, without a slash at its end or a `.` inside it, so that the
    /// file lies beside it.
    folder: PathBuf,
}

/// A request received by the tool server. It may still be refused or go unanswered.
#[derive(Debug, PartialEq, Eq)]
pub enum ToolRequest {
    /// The client asked for the list of tools.
    List,
    /// The client called a tool, with its name if it supplied one.
    Call(Option<String>),
}

impl ToolRequest {
    fn read(line: &[u8]) -> Option<Self> {
        let Kept::Asked(message) = Kept::read(std::str::from_utf8(line).ok()?) else {
            return None;
        };
        match message["method"].as_str()? {
            "tools/list" => Some(Self::List),
            "tools/call" => Some(Self::Call(
                message["params"]["name"].as_str().map(str::to_owned),
            )),
            _ => None,
        }
    }
}

/// A place in a seat's append-only record from which to follow its tool requests.
#[derive(Debug)]
pub struct Requests {
    path: PathBuf,
    /// Where the next read begins. Initially this can be inside an old, torn line.
    offset: u64,
    /// File length observed so far, including any unfinished line.
    seen: u64,
    /// The first newline will finish a line begun before the wait.
    skip_first: bool,
}

impl Requests {
    fn open(&self) -> io::Result<Option<File>> {
        match File::open(&self.path) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The requests since the previous read, in order. Only a newline completes a
    /// request. An unfinished line is tried again when the record grows. Until the
    /// file appears this returns no requests. A failed read leaves the place unchanged.
    pub fn read(&mut self) -> io::Result<Vec<ToolRequest>> {
        let Some(mut file) = self.open()? else {
            return Ok(Vec::new());
        };
        let length = file.metadata()?.len();
        if length <= self.seen {
            return Ok(Vec::new());
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.take(length - self.offset).read_to_end(&mut bytes)?;
        self.seen = self.offset + bytes.len() as u64;
        let Some(last) = bytes.iter().rposition(|&byte| byte == b'\n') else {
            return Ok(Vec::new());
        };
        let complete = &bytes[..=last];
        self.offset += complete.len() as u64;
        let skip = std::mem::take(&mut self.skip_first);
        Ok(complete
            .split_inclusive(|&byte| byte == b'\n')
            .skip(usize::from(skip))
            .filter_map(ToolRequest::read)
            .collect())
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
        let mut path = self.folder.clone().into_os_string();
        path.push(".jsonl");
        path.into()
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Follow tool requests from the beginning, including calls already recorded.
    pub fn requests(&self) -> Requests {
        Requests {
            path: self.path(),
            offset: 0,
            seen: 0,
            skip_first: false,
        }
    }

    /// Follow requests on lines begun from now on, excluding even a torn last line.
    /// A missing record can appear later. Any other error establishing where it
    /// ends is returned, as an earlier session's requests must stay in the past.
    pub fn requests_from_now(&self) -> io::Result<Requests> {
        let requests = self.requests();
        let Some(file) = requests.open()? else {
            return Ok(requests);
        };
        let offset = file.metadata()?.len();
        let mut last = *b"\n";
        if offset > 0 {
            file.read_exact_at(&mut last, offset - 1)?;
        }
        Ok(Requests {
            offset,
            seen: offset,
            skip_first: last != *b"\n",
            ..requests
        })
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

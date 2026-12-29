//! Notices finished Gemini downloads that arrive while we wait.
use anyhow::Result;
use inotify::{Inotify, WatchMask};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Long enough for a second file from the same click to arrive.
const SETTLE: Duration = Duration::from_millis(700);

pub struct Inbox {
    dir: PathBuf,
    watch: Inotify,
    arrived: BTreeSet<PathBuf>,
    last: Instant,
}

fn from_gemini(name: &str) -> bool {
    let name = name.to_lowercase().replace([' ', '-'], "_");
    name.starts_with("gemini_generated_image")
        && [".png", ".jpg", ".jpeg", ".webp"]
            .iter()
            .any(|e| name.ends_with(e))
}

impl Inbox {
    pub fn open(dir: PathBuf) -> Result<Self> {
        let watch = Inotify::init()?;
        watch
            .watches()
            .add(&dir, WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO)?;
        Ok(Self {
            dir,
            watch,
            arrived: BTreeSet::new(),
            last: Instant::now(),
        })
    }

    /// The new files, once they have stopped arriving. Hands each one over once.
    pub fn settled(&mut self) -> Result<Vec<PathBuf>> {
        let mut buffer = [0; 16384];
        match self.watch.read_events(&mut buffer) {
            Ok(events) => {
                for name in events.filter_map(|e| e.name).filter_map(|n| n.to_str()) {
                    if from_gemini(name) {
                        self.arrived.insert(self.dir.join(name));
                        self.last = Instant::now();
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => (),
            Err(e) => return Err(e.into()),
        }
        if self.last.elapsed() < SETTLE {
            return Ok(Vec::new());
        }
        Ok(std::mem::take(&mut self.arrived)
            .into_iter()
            .filter(|f| f.is_file())
            .collect())
    }

    /// The newest Gemini picture that landed after `since`, for one downloaded while we were closed.
    pub fn latest_since(&self, since: SystemTime) -> Result<Option<PathBuf>> {
        let mut newest = None;
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            let landed = entry.metadata()?.modified()?;
            if entry.file_name().to_str().is_some_and(from_gemini)
                && landed >= since
                && newest.as_ref().is_none_or(|(t, _)| landed > *t)
            {
                newest = Some((landed, entry.path()));
            }
        }
        Ok(newest.map(|(_, file)| file))
    }
}

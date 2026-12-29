//! Notices finished Gemini downloads that arrive while we wait.
use anyhow::Result;
use inotify::{Inotify, WatchMask};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Long enough for a second file from the same click to arrive.
const SETTLE: Duration = Duration::from_millis(700);

pub struct Inbox {
    dir: PathBuf,
    watch: Inotify,
    arrived: Vec<PathBuf>,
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
            arrived: Vec::new(),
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
                        let file = self.dir.join(name);
                        if !self.arrived.contains(&file) {
                            self.arrived.push(file);
                        }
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

    /// The new files, together with whatever is landing at this moment.
    pub fn all_settled(&mut self) -> Result<Vec<PathBuf>> {
        loop {
            let files = self.settled()?;
            if !files.is_empty() || self.arrived.is_empty() {
                return Ok(files);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The Gemini pictures that landed after `since`, oldest first, for those downloaded while
    /// we were closed.
    pub fn landed_since(&self, since: SystemTime) -> Result<Vec<PathBuf>> {
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            let landed = entry.metadata()?.modified()?;
            if entry.file_name().to_str().is_some_and(from_gemini) && landed >= since {
                found.push((landed, entry.path()));
            }
        }
        found.sort();
        Ok(found.into_iter().map(|(_, file)| file).collect())
    }
}

//! Retain the launcher-created stderr file and report what the copy proves.

use anyhow::{Context, Result, ensure};
use std::{
    fmt::Write as _,
    fs::File,
    io::{Read, Write as _},
    os::unix::fs::OpenOptionsExt as _,
    path::Path,
    time::Instant,
};

/// Report the last lines of the bytes successfully saved at `copy`. If closure
/// cannot be confirmed, retain only the bytes available at the time of the copy.
pub(super) fn retain(
    record: &mut String,
    log: &Path,
    copy: &Path,
    confirm_closed: impl FnOnce() -> Result<()>,
) -> bool {
    let mut complete = false;
    let retained = (|| -> Result<Vec<u8>> {
        let log = File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(log)
            .and_then(|file| {
                if file.metadata()?.is_file() {
                    Ok(file)
                } else {
                    Err(std::io::Error::other("not a regular file"))
                }
            })
            .with_context(|| format!("cannot open {}", log.display()))?;
        match confirm_closed() {
            Ok(()) => complete = true,
            Err(error) => {
                let _ = writeln!(record, "seat log incomplete: {error:#}");
            }
        }
        let mut bytes = Vec::new();
        // A writer that is still active must not keep this read chasing EOF.
        let size = log.metadata().context("cannot size the runtime log")?.len();
        log.take(size)
            .read_to_end(&mut bytes)
            .context("cannot read the runtime log")?;
        ensure!(
            bytes.len() as u64 == size,
            "the runtime log shrank while reading it"
        );
        let mut destination =
            File::create_new(copy).with_context(|| format!("cannot save {}", copy.display()))?;
        destination.write_all(&bytes).with_context(|| {
            format!(
                "cannot finish saving {} (copy may be partial)",
                copy.display()
            )
        })?;
        Ok(bytes)
    })();
    let bytes = match retained {
        Ok(bytes) => bytes,
        Err(error) => {
            let _ = writeln!(record, "seat log error: {error:#}");
            return false;
        }
    };
    record.push_str(if complete {
        "seat log, last lines:\n"
    } else {
        "seat log, partial last lines:\n"
    });
    let text = String::from_utf8_lossy(&bytes);
    let last: Vec<_> = text.lines().rev().take(2).collect();
    for line in last.into_iter().rev() {
        let _ = writeln!(record, "  {}", plain(line));
    }
    complete
}

#[cfg(target_os = "linux")]
pub(super) struct CloseWatch(rustix::fd::OwnedFd);

#[cfg(target_os = "linux")]
impl CloseWatch {
    /// Arm before launch so fast exits cannot close the writer before we watch it.
    pub(super) fn arm(directory: &Path) -> Result<Self> {
        use rustix::fs::inotify::{self, CreateFlags, WatchFlags};

        let watch = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)
            .context("cannot open the runtime log watch")?;
        inotify::add_watch(
            &watch,
            directory,
            WatchFlags::CREATE | WatchFlags::CLOSE_WRITE | WatchFlags::DELETE | WatchFlags::MOVE,
        )
        .context("cannot watch the runtime log directory")?;
        Ok(Self(watch))
    }

    pub(super) fn wait(self, log: &Path, deadline: Instant) -> Result<()> {
        use rustix::{
            event::{PollFd, PollFlags, Timespec, poll},
            fs::inotify::{ReadFlags, Reader},
            io::Errno,
        };
        use std::mem::MaybeUninit;

        let name = log
            .file_name()
            .expect("runtime log file name")
            .as_encoded_bytes();
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = Reader::new(&self.0, &mut buffer);
        let mut created = false;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            ensure!(
                !remaining.is_zero(),
                "the runtime log writer did not close within ten seconds"
            );
            match reader.next() {
                Ok(event) => {
                    let flags = event.events();
                    ensure!(
                        !flags.intersects(ReadFlags::QUEUE_OVERFLOW | ReadFlags::IGNORED),
                        "the runtime log watch lost events"
                    );
                    if event.file_name().is_none_or(|file| file.to_bytes() != name) {
                        continue;
                    }
                    // The launcher creates a fresh file and passes one writable
                    // file description to the seat as stderr.
                    if flags.contains(ReadFlags::CREATE) {
                        created = true;
                    } else if flags
                        .intersects(ReadFlags::DELETE | ReadFlags::MOVED_FROM | ReadFlags::MOVED_TO)
                    {
                        created = false;
                    } else if created && flags.contains(ReadFlags::CLOSE_WRITE) {
                        return Ok(());
                    }
                }
                Err(Errno::AGAIN) => {
                    let timeout = Timespec::try_from(remaining).context("invalid log deadline")?;
                    match poll(&mut [PollFd::new(&self.0, PollFlags::IN)], Some(&timeout)) {
                        Ok(_) | Err(Errno::INTR) => {}
                        Err(error) => return Err(error).context("cannot wait for the runtime log"),
                    }
                }
                Err(Errno::INTR) => {}
                Err(error) => return Err(error).context("cannot read runtime log events"),
            }
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) struct CloseWatch;

#[cfg(not(target_os = "linux"))]
impl CloseWatch {
    pub(super) fn arm(_: &Path) -> Result<Self> {
        Ok(Self)
    }

    pub(super) fn wait(self, _: &Path, _: Instant) -> Result<()> {
        anyhow::bail!("runtime log closure requires Linux");
    }
}

/// `line` without the terminal's colour sequences, which Bevy's log writes.
fn plain(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(character) = characters.next() {
        if character == '\x1b' {
            if characters.next() == Some('[') {
                for code in characters.by_ref() {
                    if ('@'..='~').contains(&code) {
                        break;
                    }
                }
            }
        } else {
            text.push(character);
        }
    }
    text
}

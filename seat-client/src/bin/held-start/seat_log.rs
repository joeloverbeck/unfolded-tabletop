//! Retain the launcher-created stderr file and report what the copy proves.

use anyhow::{Context, Result, ensure};
use std::{
    fmt::Write as _,
    fs::File,
    io::{self, Read, Write as _},
    os::unix::fs::{MetadataExt as _, OpenOptionsExt as _},
    path::Path,
    time::Instant,
};

/// Open by descriptor so we can identify the file. Keeping a prior log open
/// across launch prevents its inode from being reused if the launcher replaces it.
pub(super) fn open_runtime(path: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
}

/// Open the current run's log while the launched seat still holds the socket path.
pub(super) fn open_current(log: &Path, previous: Option<File>) -> Result<File> {
    let source = open_runtime(log).with_context(|| format!("cannot open {}", log.display()))?;
    let metadata = source
        .metadata()
        .context("cannot inspect the runtime log")?;
    ensure!(
        metadata.is_file(),
        "{} is not a regular file",
        log.display()
    );
    if let Some(previous) = previous {
        let previous = previous
            .metadata()
            .context("cannot inspect the previous runtime log")?;
        ensure!(
            (metadata.dev(), metadata.ino()) != (previous.dev(), previous.ino()),
            "the launcher did not create a fresh runtime log at {}",
            log.display()
        );
    }
    Ok(source)
}

/// Report the last lines of the bytes successfully saved at the destination.
/// If closure cannot be confirmed, retain a snapshot marked as partial.
pub(super) fn retain(
    record: &mut String,
    source: Result<File>,
    copy: &Path,
    deadline: Option<Instant>,
) -> bool {
    let mut complete = false;
    let retained = (|| -> Result<Vec<u8>> {
        let source = source?;
        match deadline.map_or(Ok(()), |deadline| wait_for_writer(&source, deadline)) {
            Ok(()) => complete = true,
            Err(error) => {
                let _ = writeln!(record, "seat log incomplete: {error:#}");
            }
        }
        let mut bytes = Vec::new();
        // A writer that is still active must not keep this read chasing EOF.
        let size = source
            .metadata()
            .context("cannot size the runtime log")?
            .len();
        source
            .take(size)
            .read_to_end(&mut bytes)
            .context("cannot read the runtime log")?;
        ensure!(
            bytes.len() as u64 == size,
            "the runtime log shrank while reading it"
        );
        let mut destination = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
            .open(copy)
            .and_then(|file| {
                if !file.metadata()?.is_file() {
                    return Err(io::Error::other("not a regular file"));
                }
                file.set_len(0)?;
                Ok(file)
            })
            .with_context(|| format!("cannot save {}", copy.display()))?;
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

/// Linux grants a read lease only when no writer has this regular file open.
/// The lease lasts until the source descriptor closes after the snapshot is read.
#[cfg(target_os = "linux")]
fn wait_for_writer(file: &File, deadline: Instant) -> Result<()> {
    use std::{os::fd::AsRawFd as _, time::Duration};

    // SAFETY: SIGIO is a valid signal and SIG_IGN is its ignored disposition.
    // The launcher has already run. This standalone recorder need not handle
    // notifications from a competing open that will proceed when we close the file.
    if unsafe { libc::signal(libc::SIGIO, libc::SIG_IGN) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error()).context("cannot ignore runtime log lease signals");
    }
    loop {
        ensure!(
            Instant::now() < deadline,
            "could not confirm the runtime log writer closed within ten seconds"
        );
        // SAFETY: the live read-only file owns this descriptor; F_SETLEASE takes an int.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLEASE, libc::F_RDLCK) } != -1 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::EAGAIN) {
            return Err(error).context("cannot confirm runtime log closure with a read lease");
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(remaining.min(Duration::from_millis(50)));
    }
}

#[cfg(not(target_os = "linux"))]
fn wait_for_writer(_: &File, _: Instant) -> Result<()> {
    anyhow::bail!("runtime log closure requires Linux");
}

/// Strip the terminal's colour sequences, which Bevy's log writes.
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

//! Files and folders that only the owner can read.
//!
//! A file is replaced whole, never rewritten in place: its new text goes to a file of its
//! own beside it, which then takes its name. Whoever reads it, such as a client reading its
//! settings, sees the old text or the new. A change that reads the file first holds the
//! file's lock, beside it, until the file is replaced, so two launchers changing one
//! client home's settings make both changes.

use crate::refusal::{Doing, Refusal};
use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Make `folder` and any missing folder above it, each readable only by the owner, and keep
/// `folder` so. A folder above it that already exists keeps its permissions.
pub fn folder(folder: &Path) -> Result<(), Refusal> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)
        .map_err(Refusal::file(Doing::Make, folder))?;
    std::fs::set_permissions(folder, Permissions::from_mode(0o700))
        .map_err(Refusal::file(Doing::KeepPrivate, folder))
}

/// Replace the file at `path` with `text`, readable only by the owner.
pub fn write(path: &Path, text: &str) -> Result<(), Refusal> {
    static WRITTEN: AtomicU64 = AtomicU64::new(0);
    let new = beside(
        path,
        &format!(
            "{}.{}.new",
            std::process::id(),
            WRITTEN.fetch_add(1, Ordering::Relaxed)
        ),
    );
    let written = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&new)?;
        file.set_permissions(Permissions::from_mode(0o600))?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&new, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written.map_err(Refusal::file(Doing::Write, path))
}

/// Change the file at `path` by what `change` makes of its text, `None` when there is no
/// file yet, holding its lock from the reading to the replacing.
pub fn update(
    path: &Path,
    change: impl FnOnce(Option<String>) -> Result<String, Refusal>,
) -> Result<(), Refusal> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(beside(path, "lock"))
        .map_err(Refusal::file(Doing::Change, path))?;
    lock.lock().map_err(Refusal::file(Doing::Change, path))?;
    let changed = match std::fs::read_to_string(path) {
        Ok(text) => change(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => change(None),
        Err(error) => Err(Refusal::file(Doing::Change, path)(error)),
    }
    .and_then(|text| write(path, &text));
    // Let go here and not by closing alone: a child that this process is just starting
    // shares the open file until it runs its program.
    let _ = lock.unlock();
    changed
}

/// Whether `name` is a lock that [`update`] leaves beside a file.
pub fn is_lock(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(".lock")
}

/// A hidden file beside `path`, named for it with `suffix`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    path.with_file_name(format!(".{name}.{suffix}"))
}

//! A seat's runtime folder while its sessions run.

use crate::refusal::{Doing, Refusal};
use crate::{Client, key};
use std::fs::File;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The longest messaging socket Claude Code 2.1.346 keeps in a session's runtime folder: a
/// process number of up to seven digits. When the socket's path would be longer than a
/// socket path may be, it keeps it in a folder in `/tmp` beside every other session's, so a
/// runtime folder whose socket path would be this long or longer is not used.
const MESSAGING_SOCKET: &str = "cc-socks/4194304.sock";
const SOCKET_PATH_MAX: usize = 104;

/// A session's hold on its seat's runtime folder. Sessions of one seat share that folder:
/// when a hold is let go, the folder is removed unless another session still holds it.
/// Holds are `flock` locks on the folder itself, shared while a session runs; removing
/// takes the lock alone.
///
/// A session that starts while the seat's last one is removing the folder waits for the
/// removal, then is refused: it never runs in a folder that is being removed, and the next
/// start makes the folder anew.
#[derive(Debug)]
pub struct Runtime {
    folder: PathBuf,
    open: File,
}

impl Runtime {
    /// Make and hold the runtime folder of the sessions `client` plays the seat whose
    /// folder is `seat` in: a folder in `root`'s `tmp` named for the seat's folder, that
    /// only the owner of `data` can open. For Claude Code it must be short enough that
    /// Claude Code keeps its messaging socket there, which a seat's folder can be too deep
    /// for. Codex keeps no such socket. A folder of that name that is not the owner's alone
    /// is refused, never used.
    pub fn take(client: Client, root: &Path, data: &Path, seat: &Path) -> Result<Self, Refusal> {
        let name = &key::digest(seat.as_os_str().as_encoded_bytes())[..8];
        let folder = root.join("tmp").join(format!("seat-{name}"));
        if client == Client::ClaudeCode
            && folder.join(MESSAGING_SOCKET).as_os_str().len() >= SOCKET_PATH_MAX
        {
            return Err(Refusal::RuntimeTooDeep { folder });
        }
        match std::fs::DirBuilder::new().mode(0o700).create(&folder) {
            Err(error) if error.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(Refusal::file(Doing::Make, &folder)(error));
            }
            _ => {}
        }
        let owner = std::fs::metadata(data)
            .map_err(Refusal::file(Doing::Read, data))?
            .uid();
        let meta =
            std::fs::symlink_metadata(&folder).map_err(Refusal::file(Doing::Read, &folder))?;
        if !meta.is_dir() || meta.uid() != owner || meta.permissions().mode() & 0o777 != 0o700 {
            return Err(Refusal::RuntimeNotPrivate { folder });
        }
        Self::hold(folder)
    }

    fn hold(folder: PathBuf) -> Result<Self, Refusal> {
        let open = match File::open(&folder) {
            Ok(open) => open,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(Refusal::RuntimeRemoved { folder });
            }
            Err(error) => return Err(Refusal::file(Doing::Open, &folder)(error)),
        };
        open.lock_shared()
            .map_err(Refusal::file(Doing::Hold, &folder))?;
        // A session of the same seat that ended meanwhile may have removed the folder.
        let held = open
            .metadata()
            .map_err(Refusal::file(Doing::Read, &folder))?;
        let still = std::fs::symlink_metadata(&folder)
            .is_ok_and(|now| now.ino() == held.ino() && now.dev() == held.dev());
        if !still {
            return Err(Refusal::RuntimeRemoved { folder });
        }
        Ok(Self { folder, open })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

impl Drop for Runtime {
    /// Let the folder go once its session has ended, or was never run: remove it, unless
    /// another session of the seat still holds it.
    fn drop(&mut self) {
        let _ = self.open.unlock();
        if self.open.try_lock().is_ok() {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

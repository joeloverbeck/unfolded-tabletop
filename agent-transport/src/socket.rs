//! A local socket path claimed for one listener, so only its owner reaches it: a dead
//! socket there is replaced, and one that answers is left alone and reported.
//! [`Transport`](crate::Transport) claims its path here, as does the agent seat's held
//! session (`unfolded_tabletop::seat::socket`).
//!
//! Linux only: a socket path holds at most 107 bytes.

use std::{
    fs::{self, File, Metadata, Permissions},
    io::{self, ErrorKind},
    os::unix::{
        fs::{FileTypeExt, MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
};

/// A Unix-domain socket path is at most this many bytes.
const PATH_LIMIT: usize = 107;

/// Which file a path names: its device and inode. A path replaced since is another file.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FileIdentity {
    device: u64,
    inode: u64,
}

impl FileIdentity {
    fn of(file: &Metadata) -> Self {
        Self {
            device: file.dev(),
            inode: file.ino(),
        }
    }
}

/// A socket path one listener listens on, accessible only to its owner. The path is
/// removed when the listener ends, unless something else has replaced it there.
///
/// A game that answers a protocol of its own on such a path claims it here and accepts
/// through [`unix_listener`](Self::unix_listener), as [`Transport`](crate::Transport)
/// does.
pub struct Listener {
    listener: UnixListener,
    path: PathBuf,
    /// The socket file while this listener owns the path.
    file: Option<FileIdentity>,
}

/// Why [`Listener::claim`] refused a path, which it left unchanged. `Display` gives
/// the seat's default wording, `Cannot listen on <path>: ` and then the cause's; a
/// game that words a refusal itself matches [`cause`](Self::cause).
#[derive(Debug)]
pub struct Unclaimed {
    path: PathBuf,
    cause: Unclaimable,
}

impl Unclaimed {
    /// The path that was not claimed.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Why it was not claimed.
    pub fn cause(&self) -> &Unclaimable {
        &self.cause
    }
}

impl std::fmt::Display for Unclaimed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Cannot listen on {}: {}",
            self.path.display(),
            self.cause
        )
    }
}

/// The cause's text is this error's, so only the cause's own source is passed on.
impl std::error::Error for Unclaimed {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause.source()
    }
}

/// The cause of an [`Unclaimed`] path. `Display` gives the seat's default wording of
/// the cause alone.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unclaimable {
    /// The path is longer than a local socket path can be: at most 107 bytes.
    TooLong,
    /// The path names no directory.
    NoDirectory,
    /// Something already answers on the socket there.
    Answered,
    /// The path exists and is not a socket.
    NotSocket,
    /// The path appeared while it was being claimed.
    Exists,
    /// The directory could not be opened or locked, to take turns with other seats.
    Unlocked(io::Error),
    /// Nothing answers on the socket there, and it could not be removed.
    Leftover(io::Error),
    /// Whether something answers on the socket there could not be told.
    Unknown(io::Error),
    /// The filesystem failed.
    Io(io::Error),
}

impl std::fmt::Display for Unclaimable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong => write!(
                f,
                "a local socket path holds at most {PATH_LIMIT} bytes; choose a shorter one"
            ),
            Self::NoDirectory => f.write_str("the path names no directory"),
            Self::Answered => f.write_str(
                "an agent seat already answers there and was left untouched; quit that seat or choose another path",
            ),
            Self::NotSocket => {
                f.write_str("the path exists and is not a socket; it was left unchanged")
            }
            Self::Exists => f.write_str("the path already exists; it was left unchanged"),
            Self::Unlocked(error) => write!(f, "cannot lock its directory: {error}"),
            Self::Leftover(error) => {
                write!(f, "cannot remove the socket a crashed seat left there: {error}")
            }
            Self::Unknown(error) => write!(
                f,
                "cannot tell whether a seat answers on the socket there ({error}); it was left unchanged"
            ),
            Self::Io(error) => error.fmt(f),
        }
    }
}

/// A cause that carries an error already says it, so only that error's own source
/// is passed on.
impl std::error::Error for Unclaimable {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unlocked(error)
            | Self::Leftover(error)
            | Self::Unknown(error)
            | Self::Io(error) => error.source(),
            Self::TooLong | Self::NoDirectory | Self::Answered | Self::NotSocket | Self::Exists => {
                None
            }
        }
    }
}

impl Listener {
    /// `listener`, owning the socket file `socket` found at `path`.
    fn owning(listener: UnixListener, path: &Path, socket: &Metadata) -> Self {
        Self {
            listener,
            path: path.to_owned(),
            file: Some(FileIdentity::of(socket)),
        }
    }

    /// Listen on `path`. The socket is made in a private directory and linked into place
    /// only once owner-only, so the path never exists with wider access. A socket where
    /// nothing answers was left by a crashed seat and is replaced. A socket where a seat
    /// answers, and any other existing path, is refused and left unchanged.
    pub fn claim(path: &Path) -> Result<Self, Unclaimed> {
        let cannot = |cause: Unclaimable| Unclaimed {
            path: path.to_owned(),
            cause,
        };
        if path.as_os_str().len() > PATH_LIMIT {
            return Err(cannot(Unclaimable::TooLong));
        }
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .ok_or_else(|| cannot(Unclaimable::NoDirectory))?;
        let failed = |error: io::Error| cannot(Unclaimable::Io(error));
        let private = tempfile::Builder::new()
            .prefix(".s")
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(parent)
            .map_err(failed)?;
        let made = private.path().join("s");
        let listener = UnixListener::bind(&made).map_err(failed)?;
        fs::set_permissions(&made, Permissions::from_mode(0o600)).map_err(failed)?;
        // Seats claiming paths in one directory take turns, so the leftover found here is
        // the one replaced, never a seat that started meanwhile. A seat removes its own
        // socket while still listening, so a socket where nothing answers is left over.
        let _turn = File::open(parent)
            .and_then(|directory| directory.lock().map(|()| directory))
            .map_err(|error| cannot(Unclaimable::Unlocked(error)))?;
        let replaced = match fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => false,
            Err(error) => return Err(failed(error)),
            Ok(file) if !file.file_type().is_socket() => {
                return Err(cannot(Unclaimable::NotSocket));
            }
            Ok(_) => match UnixStream::connect(path) {
                Ok(_) => return Err(cannot(Unclaimable::Answered)),
                Err(error) if error.kind() == ErrorKind::ConnectionRefused => {
                    match fs::remove_file(path) {
                        Err(error) if error.kind() != ErrorKind::NotFound => {
                            return Err(cannot(Unclaimable::Leftover(error)));
                        }
                        _ => true,
                    }
                }
                Err(error) => return Err(cannot(Unclaimable::Unknown(error))),
            },
        };
        fs::hard_link(&made, path).map_err(|error| match error.kind() {
            ErrorKind::AlreadyExists => cannot(Unclaimable::Exists),
            _ => failed(error),
        })?;
        if replaced {
            eprintln!(
                "Replaced {}: a socket left by a seat that no longer answers.",
                path.display()
            );
        }
        let file = fs::symlink_metadata(path).map_err(failed)?;
        Ok(Self::owning(listener, path, &file))
    }

    /// Take over `path` for `listener`, a socket handed over by the process that claimed
    /// the path, as a launcher hands it to the process it starts. The path is this
    /// listener's from now on, removed when it ends as a claimed path is. Refused, with
    /// nothing changed, when the path is not a socket. Whether that socket is the one
    /// `listener` listens on is not checked.
    pub fn adopt(listener: UnixListener, path: &Path) -> io::Result<Self> {
        let file = fs::symlink_metadata(path)?;
        if !file.file_type().is_socket() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "the path is not a socket",
            ));
        }
        Ok(Self::owning(listener, path, &file))
    }

    /// The listening socket, for a game that accepts and answers connections with a loop
    /// of its own. The path stays claimed while this listener lives and is removed when
    /// it drops.
    pub fn unix_listener(&self) -> &UnixListener {
        &self.listener
    }

    /// The path this listener was claimed or taken over for.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Give up the path, leaving it in place, and close this listener: for a process that
    /// this listener's socket was handed to, and that now owns the path
    /// ([`adopt`](Self::adopt)).
    pub fn disown(mut self) {
        self.file = None;
    }

    fn remove(&mut self) {
        let Some(owned) = self.file.take() else {
            return;
        };
        if fs::symlink_metadata(&self.path).is_ok_and(|file| FileIdentity::of(&file) == owned) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.remove();
    }
}

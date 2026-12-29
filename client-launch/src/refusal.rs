//! What a check found, and why a client may not play. These are causes and nothing else:
//! none has a text, because what the owner reads is the game's to write.

use crate::Client;
use std::io;
use std::path::{Path, PathBuf};

/// Whether a client may play the game's seats now, and what was found on the way.
#[derive(Debug)]
pub struct Readiness {
    pub client: Client,
    /// The installed version, once the client has said it.
    pub version: Option<String>,
    /// What speaks for the client, in the order it was found.
    pub found: Vec<Found>,
    /// Why it may not play, in the order it was found. One cause is enough.
    pub refused: Vec<Refusal>,
}

impl Readiness {
    /// Whether every check passed.
    pub fn ready(&self) -> bool {
        self.refused.is_empty()
    }
}

/// Something a check found that speaks for the client.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Found {
    /// The installed version is the one the game admits.
    Version,
    /// The client's home is signed in with the owner's subscription; `plan` is the one that
    /// Claude Code names, if it names one.
    SignedIn { plan: Option<String> },
    /// The owner has Anthropic profiles, and no session reaches them: the profile folder a
    /// session is given is empty.
    OwnersProfilesOutOfReach,
    /// The clients' Codex home refuses a sign-in with an API key.
    ApiKeysForcedOff,
    /// Each of the seats' Codex homes, `homes` of them, is signed in by the owner's one
    /// sign-in.
    SeatsSignedIn { homes: usize },
    /// The owner's environment has these variables, which choose who a request bills or
    /// where it goes. No session inherits them.
    LeftOut { variables: Vec<&'static str> },
    /// The owner confirmed for this version that the account allows no charges past the plan.
    NoFurtherCharges,
    /// This version passed the game's client check with this launch profile.
    Checked,
}

/// Why a client may not play a seat, or why a record of it was not made.
#[derive(Debug)]
#[non_exhaustive]
pub enum Refusal {
    /// The client's program is not on the owner's `PATH`.
    NotInstalled,
    /// The client did not say its version.
    VersionUnread,
    /// Another version is installed than the one the game admits.
    OtherVersion { installed: String },
    /// The client's sign-in status could not be read.
    SignInUnread,
    /// The client's home is not signed in.
    SignedOut,
    /// Claude Code would sign in by another `method`, or through another `provider`, than
    /// a Claude subscription. That can bill by use.
    OtherSignIn { method: String, provider: String },
    /// Codex is signed in with an API key, which bills by use.
    ApiKey,
    /// Codex is signed in, and not with ChatGPT.
    NotChatGpt,
    /// Claude Code used another home than the one it was given, so a session would not be
    /// kept apart from the owner's own setup.
    OtherHome,
    /// The folder that a session looks for Anthropic profiles in holds some, and a profile
    /// can sign the session in another way.
    ProfilesHeld { folder: PathBuf },
    /// `file`, the clients' home's own Claude Code settings, which every session loads, can't
    /// be read, sets a key that the launcher doesn't write there, or asks for another sign-in
    /// than the launcher does. The values of the other keys that it writes are let be: it
    /// writes them anew at each start, except a colour theme, which the owner may choose.
    HomeSettings { file: PathBuf, fault: SettingsFault },
    /// A machine-wide Claude Code settings file applies to every session, whatever the
    /// session is given. What it does to their route and tools can't be checked, so any is
    /// refused, whatever it says.
    ClaudeCodeSettings { file: PathBuf },
    /// A machine-wide Codex settings file applies to every session. What it does to their
    /// route and tools can't be checked.
    CodexSettings { file: PathBuf },
    /// The seat's Codex home `home` is signed in by something else than a link to the
    /// owner's one sign-in: `link` ought to be a link to `sign_in`.
    SeatSignIn {
        home: PathBuf,
        link: PathBuf,
        sign_in: PathBuf,
    },
    /// The owner has not confirmed for this version that the account allows no charges past
    /// the plan, which no client shows to a program.
    ChargesUnconfirmed,
    /// The client has not passed the game's client check on this machine.
    Unchecked,
    /// The client passed the game's client check at the version `checked`, not at the
    /// installed one.
    CheckedAtOtherVersion { checked: String },
    /// The client passed the game's client check with another launch profile than the one
    /// the game gives its seats now.
    CheckedWithOtherProfile,
    /// A value of the game's can't stand in a client's launch profile. See [`Supplied`] for
    /// what each may hold.
    Unusable { what: Supplied, given: String },
    /// Codex could not be run to give the model catalog that it ships.
    CatalogUnread { error: io::Error },
    /// Codex failed to give the model catalog that it ships.
    CatalogRefused,
    /// Codex's model catalog has no model of the name that the game's seats play on.
    ModelMissing,
    /// Claude Code's own state in `file` can't be read, so it was left alone.
    StateUnread { file: PathBuf },
    /// The seat's runtime folder is too deep for the socket that Claude Code keeps there. In
    /// `/tmp` it never is, so this needs another [`crate::Machine::root`].
    RuntimeTooDeep { folder: PathBuf },
    /// The seat's runtime folder is there already, and is not a folder that only the owner
    /// can open.
    RuntimeNotPrivate { folder: PathBuf },
    /// The seat's runtime folder went away with the seat's last session as this one was
    /// starting. Starting again makes it anew.
    RuntimeRemoved { folder: PathBuf },
    /// The operating system refused something to do with a file or folder, or a running
    /// Claude Code did not let go of its lock on one (`TimedOut`).
    File {
        doing: Doing,
        path: PathBuf,
        error: io::Error,
    },
}

impl Refusal {
    /// What the operating system's refusal of `doing` something to `path` is told as.
    pub(crate) fn file(doing: Doing, path: &Path) -> impl Fn(io::Error) -> Self + use<> {
        let path = path.to_owned();
        move |error| Self::File {
            doing,
            path: path.clone(),
            error,
        }
    }
}

/// What is wrong with the clients' home's own Claude Code settings.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingsFault {
    /// They can't be read as a JSON object, so what they do can't be checked.
    Unreadable,
    /// They set `key`, which is none of [`crate::SETTINGS_WRITTEN`]. Whatever it does is
    /// refused: a key can bill a session, route it elsewhere or run commands in it, and no
    /// list of those that do stays complete. Claude Code itself may have saved it there. The
    /// owner takes it out of the file.
    Sets { key: String },
    /// They ask for another sign-in than a Claude subscription.
    OtherLogin,
}

/// A value that the game supplies and that must keep to a form, since a client's files and
/// arguments would read another as something else. What isn't here is written as it is
/// given: a [`crate::Seat`]'s instructions, arguments and tools may hold any text, and a
/// [`crate::Pin`]'s model and effort go to the client as they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Supplied {
    /// [`crate::Machine::data`]: an absolute path in UTF-8.
    Data,
    /// [`crate::Game::writer`]: one line.
    Writer,
    /// [`crate::Game::server`]: ASCII letters, digits, `_` and `-`, and not `codex_tui`,
    /// which is a name of Codex's own.
    Server,
    /// [`crate::Game::admission`]: ASCII letters, digits and `_`, and no digit first.
    Admission,
    /// [`crate::Game::opening`]: one line of two words or more that does not begin with `-`.
    /// Codex takes a word alone for one of its commands, when it has one of that name.
    Opening,
    /// [`crate::Game::returning`]: one line.
    Returning,
    /// [`crate::Seat::name`]: ASCII letters, digits, `_` and `-`, and no `-` first. Codex
    /// 0.180.0 takes no other name for a profile.
    Name,
    /// [`crate::Seat::key`]: ASCII letters, digits, `.`, `_` and `-`, and no `.` first.
    Key,
    /// [`crate::Seat::folder`]: an absolute path in UTF-8.
    Folder,
    /// [`crate::Seat::command`]: a path in UTF-8 that is not empty. Give the whole path: a
    /// relative one is the client's to find.
    Command,
    /// [`crate::Seat::folder`] of one of the [`crate::Game::examples`]: inside the folder
    /// that they are given.
    ExampleFolder,
}

/// What was being done to a file or folder when the operating system refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Doing {
    Make,
    KeepPrivate,
    Write,
    /// Reading it and replacing it by what was made of it.
    Change,
    Link,
    Read,
    Open,
    Hold,
}

//! The tool server of one player seat, on Unix: the program through which an agent
//! client's session plays that seat, over MCP on standard input and output. It keeps a
//! record of everything the session asked and was told, for the owner. Without Bevy.
//!
//! A game supplies the tools and what they say ([`Offer`]), and how each call is asked of
//! its table and what the table's answer tells the session ([`Protocol`]). A [`Server`]
//! does the rest: it takes the seat with the session's first call, asks the table on its
//! socket, holds a call that the table holds, and leaves the seat when the client ends.
//!
//! ```no_run
//! use serde_json::{Value, json};
//! use std::path::Path;
//! use unfolded_agent_players::client::{self, Unanswered};
//! use unfolded_client_launch::Client;
//! use unfolded_tool_server::{
//!     Answer, Cancelled, Offer, Protocol, Record, Served, Server, Tool, Unserved,
//! };
//!
//! /// Chess, as its table hears and answers it: one JSON object a line.
//! struct Chess {
//!     credential: String,
//! }
//!
//! fn read(answer: &str) -> Value {
//!     serde_json::from_str(answer).unwrap_or_default()
//! }
//!
//! impl Protocol for Chess {
//!     type Call = Value;
//!
//!     fn join(&self) -> String {
//!         json!({"join": self.credential, "session": client::session()}).to_string()
//!     }
//!     fn joined(&self, answer: &str) -> Result<String, String> {
//!         let answer = read(answer);
//!         answer["identity"]
//!             .as_str()
//!             .map(str::to_owned)
//!             .ok_or_else(|| answer["why"].as_str().unwrap_or("Not now.").to_owned())
//!     }
//!     fn leave(&self, identity: &str) -> String {
//!         json!({"leave": identity}).to_string()
//!     }
//!     fn call(&self, tool: &str, arguments: &Value) -> Result<Value, String> {
//!         match (tool, arguments["to"].as_str()) {
//!             ("move", Some(to)) => Ok(json!({"move": to})),
//!             ("move", None) => Err("Say where you move `to`.".to_owned()),
//!             _ => Ok(json!({"look": true})),
//!         }
//!     }
//!     fn request(&self, call: &Value, identity: &str) -> String {
//!         json!({"by": identity, "call": call}).to_string()
//!     }
//!     fn answer(&self, _: &Value, answer: &str) -> Answer {
//!         let answer = read(answer);
//!         let words = answer["words"].as_str().unwrap_or("Not understood.").to_owned();
//!         match answer["status"].as_str() {
//!             Some("told") => Answer::Told(words),
//!             Some("stranger") => Answer::Unseated(words),
//!             _ => Answer::Refused(words),
//!         }
//!     }
//!     fn unanswered(&self, _: &Unanswered<Cancelled>) -> String {
//!         "The board is gone. End your turn.".to_owned()
//!     }
//! }
//!
//! fn tool(name: &str, description: &str, arguments: Value, held: bool) -> Tool {
//!     Tool { name: name.to_owned(), description: description.to_owned(), arguments, held }
//! }
//!
//! /// The program that a chess seat's client starts, with what its seat's launch names.
//! fn chess_seat(socket: &Path, credential: String, folder: &Path) -> Result<(), String> {
//!     let nothing = json!({"type": "object", "properties": {}});
//!     let to = json!({"type": "object", "properties": {"to": {"type": "string"}}});
//!     Server {
//!         offer: Offer {
//!             name: "chess".to_owned(),
//!             version: "1".to_owned(),
//!             instructions: "You play chess.".to_owned(),
//!             tools: vec![
//!                 tool("look", "See the board.", nothing, false),
//!                 tool("move", "Move, and wait for the other's move.", to, true),
//!             ],
//!         },
//!         protocol: Chess { credential },
//!         socket: socket.to_owned(),
//!         record: Record::of(folder),
//!         served: Served::launched(Client::Codex, "CHESS_ADMISSION"),
//!     }
//!     .run()
//!     .map_err(|unserved| match unserved {
//!         Unserved::NotAdmitted => "Start this seat with chess-launch.".to_owned(),
//!         other => other.to_string(),
//!     })
//! }
//! ```
//!
//! # A call
//!
//! - **The seat is the server's, not the model's.** The table's credential for the seat is
//!   the [`Protocol`]'s, from the launch. The identity that the table gave the session goes
//!   into a request beside the call and not from it. So a tool has no use for either, nor
//!   for a seat's name: leave them out of the tools.
//! - **A session that the table doesn't know** joins again and asks once more, as after the
//!   table restarted ([`Answer::Unseated`]). One that has been replaced is refused by the
//!   table, in the game's words, on this server or on one started again.
//! - **One at a time, or held.** Calls go to the table one after another, in the client's
//!   order. While one is out, whatever else the client sends waits, a cancellation of that
//!   call included, so the table has to answer it on its next frame. A tool whose call the
//!   table may keep open is marked [`Tool::held`]: its call goes on by itself while the
//!   session's other calls go on, for as long as the table holds it. That costs no model
//!   call.
//! - **A held call that the client cancels** is over at once, and is answered nothing. The
//!   table's `unfolded_agent_transport::Reply::hung_up` says so within about half a second.
//!
//! # When the client ends
//!
//! The session leaves its seat ([`Protocol::leave`]) and lets go of its held calls, in that
//! order, so the table hears that the client ended before it hears that a call stopped
//! waiting. That holds when the client ends the server with `SIGTERM`, `SIGHUP` or `SIGINT`,
//! and when it closes the server's input, as it does by being killed. What it asked before it
//! closed the input is still answered, for about a second.
//!
//! - **A client that is gone while something else holds the input open** is noticed when the
//!   next answer can't be written.
//! - **A server that is itself killed outright** leaves nothing: its table finds its held
//!   calls hung up, and its seat still held. A client may do that to a server that takes too
//!   long, so answer a join and a leave on the next frame: the server waits for a join that
//!   is out, to leave the seat it takes.
//!
//! # The record
//!
//! A [`Record`] lies beside the folder that the seat's sessions run in, not in it, and only
//! the owner can read it. It holds everything that a session asked, from the moment the
//! server reads it, and everything that it was told. A text is recorded before it goes out.
//! When it can't be recorded it doesn't go out, and the server ends. So a session is told
//! nothing that its record lacks. The game reads it back ([`Record::read`]) and looks in it
//! for what the seat may not know: what that is, only the game can say. How the last session
//! was started is recorded beside it by `unfolded-client-launch` when it runs the client.
//!
//! # Session admission
//!
//! Each [`Server`] says who it serves in [`Server::served`], with no default. For a
//! [launched client](Served::Launched), the server checks the session admission that
//! `unfolded-client-launch` wrote for the seat's folder before it serves or records
//! anything: a session with no admission, an earlier launch's, another seat's or another
//! client's is refused with [`Unserved::NotAdmitted`]. A seat driven by hand is served only
//! where the game names [`Served::ByHand`].
//!
//! # What stays in the game
//!
//! - **The tools, their descriptions and every word** that a call is answered, and the words
//!   for a refusal ([`Unserved::NotAdmitted`]). The server's own words are JSON-RPC's errors:
//!   for a line that is no request, a request whose id a call that is out still uses, a
//!   method that it doesn't have and a tool that the seat doesn't have.
//! - **The table**: who may join, what a seat is shown, when a held call is answered, and
//!   its words for a session that was replaced. `unfolded_agent_players::seats` keeps who
//!   holds each seat. That the credential of an earlier hand-over opens nothing is the
//!   table's to see to.
//! - **What a seat driven by hand refuses**, such as refusing an agent session when a stand-in
//!   seat is for the owner alone.
//! - **A tool that reads the record**: offer none.
//!
//! # What no test here holds
//!
//! - **The real clients**: what they ask of a server, what they show their model of it, and
//!   how they end one. `unfolded-client-check` holds each client to that, with your server,
//!   at the version that you admit.
//! - **A later revision of MCP.** The server speaks 2025-11-25, 2025-06-18 and 2025-03-26. A
//!   client that also speaks a later one, which has no `initialize`, falls back to these. It
//!   refuses a batch of requests in one line, which only 2025-03-26 has.
#![cfg(unix)]

mod record;
mod serving;
mod signals;

pub use record::{Entry, Kept, Record, Requests, ToolRequest};

use serde::Deserialize;
use serde_json::Value;
use signals::Signals;
use std::fmt;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use unfolded_agent_players::client::Unanswered;
use unfolded_client_launch::Client;

/// What a server says of itself as its client connects.
#[derive(Clone, Debug)]
pub struct Offer {
    /// The server's name and version, for the client.
    pub name: String,
    pub version: String,
    /// What the server tells the client's model about playing the seat.
    pub instructions: String,
    pub tools: Vec<Tool>,
}

/// One tool of a seat's.
#[derive(Clone, Debug)]
pub struct Tool {
    pub name: String,
    pub description: String,
    /// The JSON schema of its arguments.
    pub arguments: Value,
    /// Whether the table may keep a call of it open. Such a call goes on beside the
    /// session's others.
    pub held: bool,
}

/// How one seat's tools speak to the game's table, in the game's own protocol and words:
/// one request line and one answer line at a time, each without its line ending.
///
/// Several threads call it at once. None of its methods may panic: the session would not
/// leave its seat, and a signal might no longer end the server.
pub trait Protocol: Send + Sync + 'static {
    /// A call that can be asked of the table.
    type Call: Send + 'static;

    /// The request that takes the seat for this session, by the credential of its launch.
    fn join(&self) -> String;

    /// The identity that the table's `answer` to [`join`](Self::join) gives the session, or
    /// the words that tell the session why it has none.
    fn joined(&self, answer: &str) -> Result<String, String>;

    /// The request that the session known by `identity` leaves its seat with. What the table
    /// answers it goes nowhere.
    fn leave(&self, identity: &str) -> String;

    /// The call of `tool`, one of the [offered](Offer::tools), with the `arguments` that the
    /// model gave, or the words that tell the session what is wrong with it. They are as they
    /// came, unchecked against the tool's schema, and null when there are none.
    fn call(&self, tool: &str, arguments: &Value) -> Result<Self::Call, String>;

    /// The request that asks the table for `call`, by the session known by `identity`.
    fn request(&self, call: &Self::Call, identity: &str) -> String;

    /// What the table's `answer` to that request tells the session.
    fn answer(&self, call: &Self::Call, answer: &str) -> Answer;

    /// The words that tell the session that the table gave no answer, and `why`, which is
    /// never [`Unanswered::Stopped`].
    fn unanswered(&self, why: &Unanswered<Cancelled>) -> String;
}

/// What a call is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Told(String),
    /// The call did nothing. The session is told so as a tool's error.
    Refused(String),
    /// The table doesn't know the session. It joins again and asks once more, and is refused
    /// in these words if the table still doesn't know it.
    Unseated(String),
}

/// The client cancelled a held call, or ended. Nobody is told anything then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

impl fmt::Display for Cancelled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the call was cancelled")
    }
}

/// Who a [`Server`] serves, and how it knows the session may sit there. There is no default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Served {
    /// A session of `client` that `unfolded-client-launch` started, with `given` from the
    /// game's session-admission variable ([`unfolded_client_launch::Game::admission`]). The
    /// server serves only the session that the seat's last launch admitted, and refuses every
    /// other with [`Unserved::NotAdmitted`] before serving or recording anything.
    Launched {
        client: Client,
        given: Option<String>,
    },
    /// A seat driven by hand, such as a stand-in, with no official client launched for it.
    ByHand,
}

impl Served {
    /// A session of `client`, reading its session admission from the environment variable
    /// `variable` ([`unfolded_client_launch::Game::admission`]).
    pub fn launched(client: Client, variable: &str) -> Self {
        Self::Launched {
            client,
            given: std::env::var(variable).ok(),
        }
    }
}

/// What `unfolded-client-launch` wrote into the seat's `.admitted` file.
#[derive(Deserialize)]
struct Admitted {
    client: Client,
    token: String,
}

/// One seat's tool server, for one session.
#[derive(Clone, Debug)]
pub struct Server<P> {
    pub offer: Offer,
    pub protocol: P,
    /// Where the game's table listens, through `unfolded-agent-transport`.
    pub socket: PathBuf,
    pub record: Record,
    /// Whether this seat is for a launched client or driven by hand.
    pub served: Served,
}

impl<P: Protocol> Server<P> {
    /// Serve the session on this process's standard input and output until its client ends,
    /// and leave the seat. A signal that ends the client's session ends this process, once the
    /// session has left.
    ///
    /// Call this last, in a program that only serves, and before it starts any thread: a
    /// thread that is there already would let the signals end the process at once.
    pub fn run(self) -> Result<(), Unserved> {
        self.check_admission()?;
        let signals = Signals::hold().map_err(Unserved::Signals)?;
        serving::serve(self, io::stdin(), io::stdout(), Some(signals))
    }

    /// [`run`](Self::run) on `input` and `output`, with no signal attended to: for a test
    /// that serves within its own process.
    pub fn serve(
        self,
        input: impl Read + Send + 'static,
        output: impl Write + Send + 'static,
    ) -> Result<(), Unserved> {
        self.check_admission()?;
        serving::serve(self, input, output, None)
    }

    fn check_admission(&self) -> Result<(), Unserved> {
        let Served::Launched { client, given } = &self.served else {
            return Ok(());
        };
        let admitted = given.as_deref().is_some_and(|given| {
            !given.is_empty()
                && std::fs::read_to_string(unfolded_client_launch::admission_path(
                    self.record.folder(),
                ))
                .ok()
                .and_then(|text| serde_json::from_str::<Admitted>(&text).ok())
                .is_some_and(|recorded| recorded.client == *client && recorded.token == given)
        });
        if admitted {
            Ok(())
        } else {
            Err(Unserved::NotAdmitted)
        }
    }
}

/// Why a server stopped other than by its client's closing the input or a signal. The session
/// has left its seat.
#[derive(Debug)]
#[non_exhaustive]
pub enum Unserved {
    /// The session was not admitted by the seat's last launch: it had no session admission,
    /// an earlier session's, another seat's, or another client's. Nothing was served or
    /// recorded.
    NotAdmitted,
    /// The signals with which a client ends its server could not be held back. Nothing was
    /// served.
    Signals(io::Error),
    /// The record at `path` could not be kept. What it lacks was not sent.
    Record { path: PathBuf, error: io::Error },
    /// The client's requests could not be read, or an answer could not be written to it.
    Client(io::Error),
}

impl fmt::Display for Unserved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAdmitted => {
                f.write_str("the session was not admitted by the seat's last launch")
            }
            Self::Signals(error) => {
                write!(f, "cannot hold the signals that end a session: {error}")
            }
            Self::Record { path, error } => {
                write!(f, "cannot record to {}: {error}", path.display())
            }
            Self::Client(error) => write!(f, "cannot speak with the client: {error}"),
        }
    }
}

/// Each cause's text is this error's, so only the cause's own source is passed on.
impl std::error::Error for Unserved {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotAdmitted => None,
            Self::Signals(error) | Self::Record { error, .. } | Self::Client(error) => {
                error.source()
            }
        }
    }
}

//! A stand-in for a game's tool server, for the seats that no table plays with. It is the
//! shared tool server with no table behind it, reached through `socat`.

use crate::run::on_path;
use crate::{Stuck, stuck};
use serde_json::{Value, json};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use unfolded_agent_players::client::Unanswered;
use unfolded_client_launch::Seat;
use unfolded_tool_server::{Answer, Cancelled, Offer, Protocol, Record, Served, Server, Tool};

/// A table that is never there.
struct NoTable;

impl Protocol for NoTable {
    type Call = ();

    fn join(&self) -> String {
        String::new()
    }

    fn joined(&self, _: &str) -> Result<String, String> {
        Err("No table is open.".to_owned())
    }

    fn leave(&self, _: &str) -> String {
        String::new()
    }

    fn call(&self, _: &str, _: &Value) -> Result<(), String> {
        Ok(())
    }

    fn request(&self, _: &(), _: &str) -> String {
        String::new()
    }

    fn answer(&self, _: &(), _: &str) -> Answer {
        Answer::Refused("No table is open.".to_owned())
    }

    fn unanswered(&self, _: &Unanswered<Cancelled>) -> String {
        "No table is open.".to_owned()
    }
}

/// The stand-in while it listens, until it is dropped.
pub(crate) struct Listening {
    socket: PathBuf,
    closing: Arc<AtomicBool>,
}

impl Listening {
    /// Serve `tools` to the client of `seat`, whose tool server becomes this one.
    pub fn start(seat: &mut Seat, tools: Vec<String>, dir: &Path) -> Result<Self, Stuck> {
        let socket = dir.join("tools.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(stuck("no stand-in tool server"))?;
        seat.command = on_path("socat").ok_or("socat is not installed")?;
        seat.args = vec![
            "STDIO".to_owned(),
            format!("UNIX-CONNECT:{}", socket.display()),
        ];
        let closing = Arc::new(AtomicBool::new(false));
        let closed = closing.clone();
        let (folder, nobody) = (seat.folder.clone(), dir.join("no-table.sock"));
        thread::spawn(move || {
            for stream in listener.incoming() {
                if closed.load(Ordering::SeqCst) {
                    return;
                }
                let Ok((input, output)) =
                    stream.and_then(|stream| Ok((stream.try_clone()?, stream)))
                else {
                    continue;
                };
                let server = Server {
                    offer: offer(&tools),
                    protocol: NoTable,
                    socket: nobody.clone(),
                    record: Record::of(&folder),
                    served: Served::ByHand,
                };
                thread::spawn(move || server.serve(input, output));
            }
        });
        Ok(Self { socket, closing })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        // The thread that accepts sees it with the next connection.
        let _ = std::os::unix::net::UnixStream::connect(&self.socket);
    }
}

fn offer(tools: &[String]) -> Offer {
    Offer {
        name: "stand-in".to_owned(),
        version: "0".to_owned(),
        instructions: "The stand-in for a seat's tools.".to_owned(),
        tools: tools
            .iter()
            .map(|name| Tool {
                name: name.clone(),
                description: format!("The stand-in's {name}."),
                arguments: json!({"type": "object", "properties": {}}),
                held: false,
            })
            .collect(),
    }
}

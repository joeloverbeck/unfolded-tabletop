//! One session, from its first request to its client's end.

use crate::record::Recording;
use crate::signals::Signals;
use crate::{Answer, Cancelled, Offer, Protocol, Server, Unserved};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use unfolded_agent_players::client::{self, Unanswered};

/// The revision of MCP answered to a client that asks for one the server doesn't speak.
const LATEST: &str = "2025-11-25";
const SPOKEN: [&str; 3] = [LATEST, "2025-06-18", "2025-03-26"];

/// Where the session stands with the table.
enum Standing {
    /// It joins with its next call.
    Apart,
    /// It has joined, and the table knows it by this identity.
    Joined(String),
    /// It has left, as its client ended, and doesn't join again.
    Left,
}

/// Why a call has nothing of the table's to tell.
enum Unasked {
    /// The session is told so in these words.
    Words(String),
    /// The call was cancelled, or the session has left: nobody is told.
    Over,
}

/// What the session's thread is told.
enum Event {
    /// The client sent this line.
    Line(Vec<u8>),
    /// The client closed the input, or it can't be read.
    Closed(io::Result<()>),
    /// A held call's answer could not be told.
    Untold(Unserved),
}

/// What follows from a message of the client's.
enum Next<C> {
    /// It is answered so.
    Tell(Value),
    /// The table may hold this call, which the request with this id makes.
    Hold(Value, C),
}

struct Serving<P> {
    offer: Offer,
    protocol: P,
    socket: PathBuf,
    /// Locked while the session joins or leaves, so that neither overtakes the other.
    standing: Mutex<Standing>,
    /// The held calls that are out, by their requests' ids, each with what ends it.
    /// Whoever takes one from here settles whether the client is answered.
    held: Mutex<HashMap<String, Arc<AtomicBool>>>,
    client: Mutex<Client>,
}

/// Where the client's messages are recorded, and where its answers go once they are.
struct Client {
    recording: Recording,
    output: Box<dyn Write + Send>,
}

/// Serve one session until its client ends, and leave the seat. One of `signals` ends this
/// process.
pub(crate) fn serve<P: Protocol>(
    server: Server<P>,
    input: impl Read + Send + 'static,
    output: impl Write + Send + 'static,
    signals: Option<Signals>,
) -> Result<(), Unserved> {
    let recording = server.record.begin()?;
    let serving = Arc::new(Serving {
        offer: server.offer,
        protocol: server.protocol,
        socket: server.socket,
        standing: Mutex::new(Standing::Apart),
        held: Mutex::default(),
        client: Mutex::new(Client {
            recording,
            output: Box::new(output),
        }),
    });
    let (events, happened) = mpsc::channel();
    if let Some(signals) = signals {
        watch(signals, serving.clone());
    }
    read(input, events.clone());
    let mut holding = Vec::new();
    let ended = loop {
        match happened.recv().expect("this thread keeps a sender") {
            Event::Line(line) => match serving.hear(&line, &events) {
                Ok(held) => holding.extend(held),
                Err(unserved) => break Err(unserved),
            },
            Event::Closed(closed) => break closed.map_err(Unserved::Client),
            Event::Untold(unserved) => break Err(unserved),
        }
        holding.retain(|held: &JoinHandle<()>| !held.is_finished());
    };
    serving.end();
    for held in holding {
        let _ = held.join();
    }
    ended
}

/// Wait on a thread of its own for the signal that ends this process, and end it once the
/// session has left. The other threads may be waiting for the table, or for a client that
/// no longer reads, so nothing is left to them.
fn watch<P: Protocol>(signals: Signals, serving: Arc<Serving<P>>) {
    thread::spawn(move || {
        if let Some(signal) = signals.next() {
            serving.end();
            signals.end_by(signal);
        }
    });
}

/// Read the client's lines on a thread of their own, which ends with the input.
fn read(input: impl Read + Send + 'static, events: Sender<Event>) {
    thread::spawn(move || {
        let mut input = BufReader::new(input);
        loop {
            let mut line = Vec::new();
            let event = match input.read_until(b'\n', &mut line) {
                Ok(0) => Event::Closed(Ok(())),
                Ok(_) => Event::Line(line),
                Err(error) => Event::Closed(Err(error)),
            };
            let last = matches!(event, Event::Closed(_));
            if events.send(event).is_err() || last {
                return;
            }
        }
    });
}

impl<P: Protocol> Serving<P> {
    /// Answer one line of the client's. A call that the table may hold goes on by itself, on
    /// the thread returned.
    fn hear(
        self: &Arc<Self>,
        line: &[u8],
        events: &Sender<Event>,
    ) -> Result<Option<JoinHandle<()>>, Unserved> {
        if line.trim_ascii().is_empty() {
            return Ok(None);
        }
        let Ok(message) = serde_json::from_slice::<Value>(line) else {
            let text = String::from_utf8_lossy(line).trim_end().to_owned();
            self.client().recording.asked(&text.into())?;
            self.tell(&error(&Value::Null, -32700, "Parse error"))?;
            return Ok(None);
        };
        self.client().recording.asked(&message)?;
        let answer = match self.answer(&message) {
            Some(Next::Tell(answer)) => answer,
            Some(Next::Hold(id, call)) => return Ok(Some(self.hold(id, call, events.clone()))),
            None => return Ok(None),
        };
        self.tell(&answer)?;
        Ok(None)
    }

    /// What follows from one message of the client's.
    fn answer(&self, message: &Value) -> Option<Next<P::Call>> {
        if !message.is_object() {
            return Some(Next::Tell(invalid(&Value::Null)));
        }
        let params = &message["params"];
        if message["method"] == "notifications/cancelled" {
            if let Some(over) = self.held().remove(&params["requestId"].to_string()) {
                over.store(true, Ordering::SeqCst);
            }
            return None;
        }
        let id = message.get("id")?;
        let Some(method) = message["method"].as_str() else {
            // An answer, though the server asks nothing.
            if message.get("result").is_some() || message.get("error").is_some() {
                return None;
            }
            return Some(Next::Tell(invalid(id)));
        };
        Some(Next::Tell(match method {
            "initialize" => result(id, &welcome(&self.offer, params)),
            "ping" => result(id, &json!({})),
            "tools/list" => result(id, &tools(&self.offer)),
            "tools/call" => return self.call(id, params),
            _ => error(id, -32601, "Method not found"),
        }))
    }

    fn call(&self, id: &Value, params: &Value) -> Option<Next<P::Call>> {
        let name = params["name"].as_str().unwrap_or("");
        let Some(tool) = self.offer.tools.iter().find(|tool| tool.name == name) else {
            return Some(Next::Tell(error(
                id,
                -32602,
                &format!("Unknown tool: {name}"),
            )));
        };
        let answer = match self.protocol.call(&tool.name, &params["arguments"]) {
            Err(wrong) => told(&wrong, true),
            Ok(_) if tool.held && self.held().contains_key(&id.to_string()) => {
                return Some(Next::Tell(invalid(id)));
            }
            Ok(call) if tool.held => return Some(Next::Hold(id.clone(), call)),
            Ok(call) => self.ask(&call, &AtomicBool::new(false))?,
        };
        Some(Next::Tell(result(id, &answer)))
    }

    /// Ask the table for `call` on a thread of its own, and tell the client the answer unless
    /// it cancels the call first or ends.
    fn hold(self: &Arc<Self>, id: Value, call: P::Call, events: Sender<Event>) -> JoinHandle<()> {
        let over = Arc::new(AtomicBool::new(false));
        self.held().insert(id.to_string(), over.clone());
        let serving = self.clone();
        thread::spawn(move || {
            let answer = serving.ask(&call, &over);
            let awaited = serving.held().remove(&id.to_string()).is_some();
            if let Some(answer) = answer.filter(|_| awaited)
                && let Err(unserved) = serving.tell(&result(&id, &answer))
            {
                let _ = events.send(Event::Untold(unserved));
            }
        })
    }

    /// The client has ended. The session leaves its seat before it lets go of its held
    /// calls, so that the table hears that the client ended, and not first that a call of a
    /// session still at the table stopped waiting.
    fn end(&self) {
        let held = std::mem::take(&mut *self.held());
        self.leave();
        for over in held.into_values() {
            over.store(true, Ordering::SeqCst);
        }
    }

    /// What `call` tells the session, until `over` is set: `None` when nobody is told.
    fn ask(&self, call: &P::Call, over: &AtomicBool) -> Option<Value> {
        match self.asked(call, over) {
            Ok(Answer::Told(words)) => Some(told(&words, false)),
            Ok(Answer::Refused(words) | Answer::Unseated(words)) => Some(told(&words, true)),
            Err(Unasked::Words(words)) => Some(told(&words, true)),
            Err(Unasked::Over) => None,
        }
    }

    /// The table's answer to `call`, joining first if the session has not.
    fn asked(&self, call: &P::Call, over: &AtomicBool) -> Result<Answer, Unasked> {
        let once = |identity: &str| {
            let line = self.table(&self.protocol.request(call, identity), over)?;
            Ok(self.protocol.answer(call, &line))
        };
        let identity = self.join()?;
        match once(&identity)? {
            Answer::Unseated(_) => {
                self.unseated(&identity);
                once(&self.join()?)
            }
            answer => Ok(answer),
        }
    }

    /// The table's answer to the line `request`, until `over` is set.
    fn table(&self, request: &str, over: &AtomicBool) -> Result<String, Unasked> {
        let check = || match over.load(Ordering::SeqCst) {
            true => Err(Cancelled),
            false => Ok(()),
        };
        check().map_err(|Cancelled| Unasked::Over)?;
        let mut line = Vec::new();
        client::request(&self.socket, request, check)
            .map_err(|why| match why {
                Unanswered::Stopped(Cancelled) => Unasked::Over,
                why => Unasked::Words(self.protocol.unanswered(&why)),
            })?
            .write_to(&mut line)
            .expect("a vector takes every byte");
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    }

    /// The session's identity, joining the table first if it has not. A join that is out is
    /// waited for, whatever happens: the seat it takes has to be left again.
    fn join(&self) -> Result<String, Unasked> {
        let mut standing = self.standing();
        match &*standing {
            Standing::Joined(identity) => return Ok(identity.clone()),
            Standing::Left => return Err(Unasked::Over),
            Standing::Apart => {}
        }
        let answer = self.table(&self.protocol.join(), &AtomicBool::new(false))?;
        let identity = self.protocol.joined(&answer).map_err(Unasked::Words)?;
        *standing = Standing::Joined(identity.clone());
        Ok(identity)
    }

    /// The table no longer knows the session as `identity`: it is to join again, unless it
    /// has joined again since, or left.
    fn unseated(&self, identity: &str) {
        let mut standing = self.standing();
        if matches!(&*standing, Standing::Joined(joined) if joined == identity) {
            *standing = Standing::Apart;
        }
    }

    /// The session leaves its seat, if it holds one, and doesn't join again.
    fn leave(&self) {
        let mut standing = self.standing();
        if let Standing::Joined(identity) = std::mem::replace(&mut *standing, Standing::Left) {
            let _ = self.table(&self.protocol.leave(&identity), &AtomicBool::new(false));
        }
    }

    fn held(&self) -> MutexGuard<'_, HashMap<String, Arc<AtomicBool>>> {
        self.held.lock().expect("no thread panics holding it")
    }

    fn standing(&self) -> MutexGuard<'_, Standing> {
        self.standing
            .lock()
            .expect("the game's protocol does not panic")
    }

    fn client(&self) -> MutexGuard<'_, Client> {
        self.client.lock().expect("no thread panics holding it")
    }

    /// Send the client one message, once it is recorded.
    fn tell(&self, message: &Value) -> Result<(), Unserved> {
        let mut client = self.client();
        client.recording.telling(message)?;
        let output = &mut client.output;
        output
            .write_all(format!("{message}\n").as_bytes())
            .and_then(|()| output.flush())
            .map_err(Unserved::Client)
    }
}

fn welcome(offer: &Offer, params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str();
    let version = SPOKEN.into_iter().find(|spoken| Some(*spoken) == asked);
    json!({
        "protocolVersion": version.unwrap_or(LATEST),
        "capabilities": {"tools": {}},
        "serverInfo": {"name": offer.name, "version": offer.version},
        "instructions": offer.instructions,
    })
}

fn tools(offer: &Offer) -> Value {
    let tools: Vec<Value> = offer
        .tools
        .iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": tool.arguments,
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// A tool's result, which tells the session `words`.
fn told(words: &str, refused: bool) -> Value {
    json!({"content": [{"type": "text", "text": words}], "isError": refused})
}

fn result(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// The answer to a request that is none, or that uses the id of one still out.
fn invalid(id: &Value) -> Value {
    error(id, -32600, "Invalid request")
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

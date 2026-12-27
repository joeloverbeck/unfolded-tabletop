//! One session, from its first request to its client's end.

use crate::record::Recording;
use crate::signals::Signals;
use crate::{Answer, Cancelled, Offer, Protocol, Server, Unserved};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use unfolded_agent_players::client::{self, Unanswered};

/// The revision of MCP answered to a client that asks for one the server doesn't speak.
const LATEST: &str = "2025-11-25";
const SPOKEN: [&str; 3] = [LATEST, "2025-06-18", "2025-03-26"];

/// How long a client that has closed its input is still answered what it asked before.
const LAST_ANSWERS: Duration = Duration::from_secs(1);

/// Where the session stands with the table.
enum Standing {
    /// It joins with its next call.
    Apart,
    /// It has joined, and the table knows it by this identity.
    Joined(String),
    /// It has left, as its client ended, and doesn't join again.
    Left,
}

/// Whether a call is over before it is answered: its client cancelled it or has ended.
#[derive(Clone, Default)]
struct Over(Arc<AtomicBool>);

impl Over {
    fn set(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    fn check(&self) -> Result<(), Cancelled> {
        match self.0.load(Ordering::SeqCst) {
            true => Err(Cancelled),
            false => Ok(()),
        }
    }
}

/// Why a call has no answer of the table's.
enum NoAnswer {
    /// The session is told so in these words.
    Say(String),
    /// The call is over, or the session has left: nobody is told.
    Over,
}

/// What the session's thread is told.
enum Event {
    /// The client sent this message, or a line that is none.
    Sent(Option<Value>),
    /// The client has ended, or can't be served any longer.
    Ended(Result<(), Unserved>),
}

/// What follows from a message of the client's.
enum Next<C> {
    /// It is answered so.
    Tell(Value),
    /// The table is asked for the call that the request with this id makes, and may hold it.
    Ask { id: Value, call: C, held: bool },
}

struct Serving<P> {
    offer: Offer,
    protocol: P,
    socket: PathBuf,
    /// Locked while the session joins or leaves, so that neither overtakes the other.
    standing: Mutex<Standing>,
    /// The calls that are out, by their requests' ids. Whoever takes one from here settles
    /// whether the client is answered.
    out: Mutex<HashMap<String, Over>>,
    recording: Mutex<Recording>,
    /// Locked before the recording is, so that answers go out in the order it holds them.
    output: Mutex<Box<dyn Write + Send>>,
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
        out: Mutex::default(),
        recording: Mutex::new(recording),
        output: Mutex::new(Box::new(output)),
    });
    let (events, happened) = mpsc::channel();
    // Dropped as this returns, which the reading thread sees.
    let (_serving, served) = mpsc::channel();
    if let Some(signals) = signals {
        watch(signals, serving.clone());
    }
    read(input, events.clone(), served, serving.clone());
    let mut holding = Vec::new();
    let ended = loop {
        match happened.recv().expect("this thread keeps a sender") {
            Event::Sent(message) => match serving.hear(message, &events) {
                Ok(held) => holding.extend(held),
                Err(unserved) => break Err(unserved),
            },
            Event::Ended(ended) => break ended,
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

/// Read the client's messages on a thread of their own, which ends with the input and
/// with the session: its thread drops the sender of `served` as it returns.
fn read<P: Protocol>(
    input: impl Read + Send + 'static,
    events: Sender<Event>,
    served: Receiver<()>,
    serving: Arc<Serving<P>>,
) {
    thread::spawn(move || {
        let ended = serving.listen(input, &events);
        let _ = events.send(Event::Ended(ended));
        // The session's thread answers what was asked before, and then leaves the seat. It
        // may be waiting for the table, or for a client that no longer reads.
        if served.recv_timeout(LAST_ANSWERS) == Err(RecvTimeoutError::Timeout) {
            serving.end();
        }
    });
}

impl<P: Protocol> Serving<P> {
    /// Record each message of the client's and hand it on, until the input ends.
    fn listen(&self, input: impl Read, events: &Sender<Event>) -> Result<(), Unserved> {
        let mut input = BufReader::new(input);
        let mut line = Vec::new();
        while input
            .read_until(b'\n', &mut line)
            .map_err(Unserved::Client)?
            > 0
        {
            if !line.trim_ascii().is_empty() {
                let message = serde_json::from_slice::<Value>(&line).ok();
                match &message {
                    Some(message) => self.recording().received(message)?,
                    None => {
                        let text = String::from_utf8_lossy(&line).trim_end().to_owned();
                        self.recording().received(&text.into())?;
                    }
                }
                if events.send(Event::Sent(message)).is_err() {
                    return Ok(());
                }
            }
            line.clear();
        }
        Ok(())
    }

    /// Answer one message of the client's. A call that the table may hold goes on by itself,
    /// on the thread returned.
    fn hear(
        self: &Arc<Self>,
        message: Option<Value>,
        events: &Sender<Event>,
    ) -> Result<Option<JoinHandle<()>>, Unserved> {
        let next = match message {
            Some(message) => self.follow(&message),
            None => Some(Next::Tell(error(&Value::Null, -32700, "Parse error"))),
        };
        match next {
            Some(Next::Tell(answer)) => self.tell(&answer)?,
            Some(Next::Ask { id, call, held }) => {
                let over = Over::default();
                self.out().insert(id.to_string(), over.clone());
                if held {
                    let (serving, events) = (self.clone(), events.clone());
                    return Ok(Some(thread::spawn(move || {
                        if let Err(unserved) = serving.serve(&id, &call, &over) {
                            let _ = events.send(Event::Ended(Err(unserved)));
                        }
                    })));
                }
                self.serve(&id, &call, &over)?;
            }
            None => {}
        }
        Ok(None)
    }

    /// What follows from one message of the client's.
    fn follow(&self, message: &Value) -> Option<Next<P::Call>> {
        if !message.is_object() {
            return Some(Next::Tell(invalid(&Value::Null)));
        }
        let params = &message["params"];
        if message["method"] == "notifications/cancelled" {
            if let Some(over) = self.out().remove(&params["requestId"].to_string()) {
                over.set();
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
        Some(match method {
            "initialize" => Next::Tell(result(id, &welcome(&self.offer, params))),
            "ping" => Next::Tell(result(id, &json!({}))),
            "tools/list" => Next::Tell(result(id, &tools(&self.offer))),
            "tools/call" => self.call(id, params),
            _ => Next::Tell(error(id, -32601, "Method not found")),
        })
    }

    fn call(&self, id: &Value, params: &Value) -> Next<P::Call> {
        let name = params["name"].as_str().unwrap_or("");
        let Some(tool) = self.offer.tools.iter().find(|tool| tool.name == name) else {
            return Next::Tell(error(id, -32602, &format!("Unknown tool: {name}")));
        };
        if self.out().contains_key(&id.to_string()) {
            return Next::Tell(invalid(id));
        }
        match self.protocol.call(&tool.name, &params["arguments"]) {
            Ok(call) => Next::Ask {
                id: id.clone(),
                call,
                held: tool.held,
            },
            Err(wrong) => Next::Tell(result(id, &told(&wrong, true))),
        }
    }

    /// Ask the table for the `call` that the request `id` makes, and tell the client the
    /// answer unless the call is over first.
    fn serve(&self, id: &Value, call: &P::Call, over: &Over) -> Result<(), Unserved> {
        let answer = match self.ask(call, over) {
            Ok(Answer::Told(words)) => told(&words, false),
            Ok(Answer::Refused(words) | Answer::Unseated(words)) | Err(NoAnswer::Say(words)) => {
                told(&words, true)
            }
            Err(NoAnswer::Over) => return Ok(()),
        };
        if !self.settle(id, over) {
            return Ok(());
        }
        self.tell(&result(id, &answer))
    }

    /// Take the call that is out under `id` and that `over` ends, to answer it: false when
    /// whoever ended it took it first. By then its id may be another call's.
    fn settle(&self, id: &Value, over: &Over) -> bool {
        let (mut out, id) = (self.out(), id.to_string());
        let ours = out
            .get(&id)
            .is_some_and(|other| Arc::ptr_eq(&other.0, &over.0));
        if ours {
            out.remove(&id);
        }
        ours
    }

    /// The client has ended. The session leaves its seat before it lets go of its calls, so
    /// that the table hears that the client ended, and not first that a call of a session
    /// still at the table stopped waiting.
    fn end(&self) {
        let out = std::mem::take(&mut *self.out());
        self.leave();
        out.into_values().for_each(|over| over.set());
    }

    /// The table's answer to `call`, joining first if the session has not.
    fn ask(&self, call: &P::Call, over: &Over) -> Result<Answer, NoAnswer> {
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

    /// The table's answer to the line `request`, until the call is `over`.
    fn table(&self, request: &str, over: &Over) -> Result<String, NoAnswer> {
        over.check().map_err(|Cancelled| NoAnswer::Over)?;
        let mut line = Vec::new();
        client::request(&self.socket, request, || over.check())
            .map_err(|why| match why {
                Unanswered::Stopped(Cancelled) => NoAnswer::Over,
                why => NoAnswer::Say(self.protocol.unanswered(&why)),
            })?
            .write_to(&mut line)
            .expect("a vector takes every byte");
        Ok(String::from_utf8_lossy(&line).trim_end().to_owned())
    }

    /// The session's identity, joining the table first if it has not. A join that is out is
    /// waited for, whatever happens: the seat it takes has to be left again.
    fn join(&self) -> Result<String, NoAnswer> {
        let mut standing = self.standing();
        match &*standing {
            Standing::Joined(identity) => return Ok(identity.clone()),
            Standing::Left => return Err(NoAnswer::Over),
            Standing::Apart => {}
        }
        let answer = self.table(&self.protocol.join(), &Over::default())?;
        let identity = self.protocol.joined(&answer).map_err(NoAnswer::Say)?;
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
            let _ = self.table(&self.protocol.leave(&identity), &Over::default());
        }
    }

    fn out(&self) -> MutexGuard<'_, HashMap<String, Over>> {
        self.out.lock().expect("no thread panics holding it")
    }

    fn standing(&self) -> MutexGuard<'_, Standing> {
        self.standing
            .lock()
            .expect("the game's protocol does not panic")
    }

    fn recording(&self) -> MutexGuard<'_, Recording> {
        self.recording.lock().expect("no thread panics holding it")
    }

    /// Send the client one message, once it is recorded.
    fn tell(&self, message: &Value) -> Result<(), Unserved> {
        let mut output = self.output.lock().expect("no thread panics holding it");
        self.recording().sending(message)?;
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

//! A small quiz, played through a tool server: a game with other tools than Campaign
//! Unfolded's and with a protocol that isn't JSON. Its table answers on the shared
//! transport and keeps its seats in the shared registry, as a game does. Players look at the
//! question, guess, and listen for what the quizmaster says next. A guess stays open until
//! then.
#![allow(dead_code)]

use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, UNIX_EPOCH};
use unfolded_agent_players::client::Unanswered;
use unfolded_agent_players::seats::{Event, Heard, Joining, Pending, Seats, Told, Waiting};
use unfolded_agent_transport::{Protocol as Transported, Reply, Transport};
use unfolded_client_launch::{Client as AgentClient, Example, Game, Launcher, Machine, Pin, Seat};
use unfolded_tool_server::{Answer, Cancelled, Offer, Protocol, Record, Served, Server, Tool};

/// How long a test waits for what is to come. Everything here takes far less.
pub const PATIENCE: Duration = Duration::from_secs(10);

/// Longer than the server and the transport take to notice an ended wait: each looks about
/// five times a second.
pub const A_WHILE: Duration = Duration::from_millis(700);

/// A player's call, read from a tool's arguments.
pub enum Call {
    Look,
    Listen,
    Guess(String),
}

/// How a seat's tools speak to the quiz's table, in lines of plain words.
pub struct Quiz {
    pub credential: String,
}

impl Protocol for Quiz {
    type Call = Call;

    fn join(&self) -> String {
        format!("join {}", self.credential)
    }

    fn joined(&self, answer: &str) -> Result<String, String> {
        match answer.split_once(' ') {
            Some(("seated", identity)) => Ok(identity.to_owned()),
            Some(("no", why)) => Err(why.to_owned()),
            _ => Err("The quizmaster mumbles.".to_owned()),
        }
    }

    fn leave(&self, identity: &str) -> String {
        format!("leave {identity}")
    }

    fn call(&self, tool: &str, arguments: &Value) -> Result<Call, String> {
        match tool {
            "look" => Ok(Call::Look),
            "listen" => Ok(Call::Listen),
            "guess" => arguments["word"]
                .as_str()
                .map(|word| Call::Guess(word.to_owned()))
                .ok_or_else(|| "A guess is one word.".to_owned()),
            other => unreachable!("{other} is not among the quiz's tools"),
        }
    }

    fn request(&self, call: &Call, identity: &str) -> String {
        match call {
            Call::Look => format!("look {identity}"),
            Call::Listen => format!("listen {identity}"),
            Call::Guess(word) => format!("guess {identity} {word}"),
        }
    }

    fn answer(&self, call: &Call, answer: &str) -> Answer {
        match answer.split_once(' ') {
            Some(("say", words)) => Answer::Told(match call {
                Call::Guess(word) => format!("You guessed {word}. {words}"),
                _ => words.to_owned(),
            }),
            Some(("no", why)) => Answer::Refused(why.to_owned()),
            Some(("stranger", why)) => Answer::Unseated(why.to_owned()),
            _ => Answer::Refused("The quizmaster mumbles.".to_owned()),
        }
    }

    fn unanswered(&self, why: &Unanswered<Cancelled>) -> String {
        match why {
            Unanswered::NotListening(_) => "The quiz is over.".to_owned(),
            _ => "The quizmaster stopped in the middle of a word.".to_owned(),
        }
    }
}

/// What the quiz offers a player's session.
pub fn offer() -> Offer {
    let nothing = json!({"type": "object", "properties": {}});
    let tool = |name: &str, description: &str, arguments: &Value, held| Tool {
        name: name.to_owned(),
        description: description.to_owned(),
        arguments: arguments.clone(),
        held,
    };
    Offer {
        name: "quiz".to_owned(),
        version: "7".to_owned(),
        instructions: "You play a quiz. Look, then guess.".to_owned(),
        tools: vec![
            tool("look", "Read the question.", &nothing, false),
            tool(
                "guess",
                "Guess, and hear what comes next.",
                &json!({"type": "object", "properties": {"word": {"type": "string"}},
                    "required": ["word"]}),
                true,
            ),
            tool("listen", "Hear what comes next.", &nothing, true),
        ],
    }
}

/// The tool server of the player who was handed `credential`, whose session runs in
/// `folder`, driven by hand.
pub fn server(socket: &Path, credential: &str, folder: &Path) -> Server<Quiz> {
    Server {
        offer: offer(),
        protocol: Quiz {
            credential: credential.to_owned(),
        },
        socket: socket.to_owned(),
        record: Record::of(folder),
        served: Served::ByHand,
    }
}

/// A quiz in `folder`, with red's credential and the folder of the sessions that play red.
pub fn quiz(folder: &tempfile::TempDir) -> (Table, String, PathBuf) {
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    (table, credential, folder.path().join("red-1"))
}

struct Words;

impl Transported for Words {
    fn players(&self) -> &str {
        "Quiz players"
    }

    fn closed(&self) -> String {
        "no The quiz has closed.".to_owned()
    }
}

/// What the quizmaster knows.
pub struct Quizmaster {
    seats: Seats<&'static str, String, Reply>,
    /// The seat each credential was given for, the latest hand-over of each last.
    credentials: Vec<(String, &'static str)>,
    /// What each seat is still to hear.
    news: HashMap<&'static str, String>,
    /// While set, requests wait at the table's door.
    pub away: bool,
    /// What has happened at the table, in order.
    pub log: Vec<String>,
}

impl Quizmaster {
    fn hear(&mut self, line: &str, reply: Reply) {
        self.log.push(line.to_owned());
        let now = Instant::now();
        let mut words = line.splitn(3, ' ');
        let (verb, who) = (words.next().unwrap(), words.next().unwrap_or(""));
        if verb == "join" {
            let known = self.credentials.iter().find(|(given, _)| given == who);
            let Some(&(_, seat)) = known else {
                return reply.send("no Somebody else sits there now.".to_owned());
            };
            return reply.send(match self.seats.claim(&seat, Joining::default(), now) {
                Ok(identity) => format!("seated {identity}"),
                Err(_) => "no That seat is taken.".to_owned(),
            });
        }
        let seat = match self.seats.hear(who, now) {
            Heard::Seated(seat) => *seat,
            Heard::Ended(why) => return reply.send(format!("no {why}")),
            Heard::Unknown => return reply.send("stranger Who are you?".to_owned()),
        };
        match verb {
            "look" => reply.send(format!("say What barks, {seat}?")),
            "leave" => {
                let waited = self.seats.leave(who).and_then(|ended| ended.wait);
                self.log.push(format!(
                    "{seat} left{}",
                    if waited.is_some() {
                        " while waiting"
                    } else {
                        ""
                    }
                ));
                reply.send("bye".to_owned());
            }
            "listen" | "guess" => match self.seats.wait(who, reply, None, Pending::Other, now) {
                Waiting::Held { replaced } => {
                    if let Some(older) = replaced {
                        older.send("no You listen twice.".to_owned());
                    }
                }
                Waiting::Refused(reply) => reply.send("no Not now.".to_owned()),
            },
            _ => reply.send("no What?".to_owned()),
        }
    }

    fn frame(&mut self) {
        let news = &self.news;
        let frame = self.seats.frame(
            Reply::hung_up,
            |_, seat| news.get(seat).cloned().map(Event::News),
            Instant::now(),
        );
        for (_, seat) in frame.hung_up {
            self.log.push(format!("{seat} hung up"));
        }
        for woken in frame.answers {
            if let Told::News(words) = woken.told {
                self.news.remove(woken.seat);
                woken.reply.send(format!("say {words}"));
            }
        }
    }

    /// Whether the session that holds `seat` waits.
    pub fn waits(&self, seat: &'static str) -> bool {
        match self.seats.holder(&seat) {
            unfolded_agent_players::seats::Holder::Session(id) => self.seats.waits(&id),
            _ => false,
        }
    }
}

/// The running quiz: its table, answering on a socket of its own.
pub struct Table {
    pub socket: PathBuf,
    pub master: Arc<Mutex<Quizmaster>>,
    closing: Arc<AtomicBool>,
    running: Option<JoinHandle<()>>,
}

impl Table {
    pub fn open(folder: &Path) -> Self {
        let socket = folder.join("quiz.sock");
        let transport = Transport::open(&socket, Words, None).unwrap();
        let master = Arc::new(Mutex::new(Quizmaster {
            seats: Seats::new(["red", "blue"]),
            credentials: Vec::new(),
            news: HashMap::new(),
            away: false,
            log: Vec::new(),
        }));
        let closing = Arc::new(AtomicBool::new(false));
        let running = {
            let (master, closing) = (master.clone(), closing.clone());
            thread::spawn(move || {
                while !closing.load(Ordering::SeqCst) {
                    {
                        let mut master = master.lock().unwrap();
                        if !master.away {
                            for request in transport.take() {
                                master.hear(&request.line, request.reply);
                            }
                            master.frame();
                        }
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            })
        };
        Self {
            socket,
            master,
            closing,
            running: Some(running),
        }
    }

    pub fn master(&self) -> MutexGuard<'_, Quizmaster> {
        self.master.lock().unwrap()
    }

    /// Hand `seat` over: the credential for it. Whoever held it is out.
    pub fn hands_over(&self, seat: &'static str) -> String {
        let mut master = self.master();
        if let Some(wait) = master
            .seats
            .take_back(&seat, "Somebody else sits there now.")
            .and_then(|ended| ended.wait)
        {
            wait.send("no Somebody else sits there now.".to_owned());
        }
        master.seats.hand_over(&seat);
        master.credentials.retain(|(_, given)| *given != seat);
        let credential = format!("{seat}-secret-{}", master.log.len());
        master.credentials.push((credential.clone(), seat));
        credential
    }

    /// The table as it is after a restart: it knows its credentials, and no session.
    pub fn forgets_its_sessions(&self) {
        let mut master = self.master();
        master.seats = Seats::new(["red", "blue"]);
        for seat in ["red", "blue"] {
            master.seats.hand_over(&seat);
        }
    }

    /// The quizmaster has `words` for `seat`.
    pub fn says(&self, seat: &'static str, words: &str) {
        self.master().news.insert(seat, words.to_owned());
    }

    /// Wait until `seen` holds of the quizmaster.
    pub fn until(&self, what: &str, seen: impl Fn(&Quizmaster) -> bool) {
        let start = Instant::now();
        while !seen(&self.master()) {
            assert!(
                start.elapsed() < PATIENCE,
                "never {what}: {:?}",
                self.master().log
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    pub fn until_logged(&self, line: &str) {
        self.until(line, |master| master.log.iter().any(|seen| seen == line));
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        if let Some(running) = self.running.take() {
            let _ = running.join();
        }
    }
}

/// An agent client, as far as its tool server can tell: JSON-RPC lines out and in.
pub struct Client<W, R> {
    pub writes: W,
    reads: BufReader<R>,
    next: u64,
    /// The answers that came while another was awaited.
    early: Vec<Value>,
}

impl<W: Write, R: Read> Client<W, R> {
    pub fn new(writes: W, reads: R) -> Self {
        Self {
            writes,
            reads: BufReader::new(reads),
            next: 0,
            early: Vec::new(),
        }
    }

    pub fn sends(&mut self, line: &str) {
        writeln!(self.writes, "{line}").unwrap();
        self.writes.flush().unwrap();
    }

    /// The next line the server sent, `None` once it has ended.
    pub fn reads(&mut self) -> Option<String> {
        let mut line = String::new();
        match self.reads.read_line(&mut line) {
            Ok(0) => None,
            Ok(_) => Some(line.trim_end_matches('\n').to_owned()),
            Err(error) => panic!("no line came: {error}"),
        }
    }

    /// Send a request: its id.
    pub fn starts(&mut self, method: &str, params: &Value) -> u64 {
        self.next += 1;
        let id = self.next;
        self.sends(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
        id
    }

    /// The answer to the request `id`.
    pub fn answer(&mut self, id: u64) -> Value {
        if let Some(at) = self.early.iter().position(|answer| answer["id"] == id) {
            return self.early.remove(at);
        }
        loop {
            let line = self.reads().expect("the server still answers");
            let answer: Value = serde_json::from_str(&line).expect("one message a line");
            if answer["id"] == id {
                return answer;
            }
            self.early.push(answer);
        }
    }

    pub fn asks(&mut self, method: &str, params: &Value) -> Value {
        let id = self.starts(method, params);
        self.answer(id)
    }

    /// Call `tool`: the request's id.
    pub fn starts_call(&mut self, tool: &str, arguments: &Value) -> u64 {
        self.starts("tools/call", &json!({"name": tool, "arguments": arguments}))
    }

    /// What the call `id` told the session, and whether it was refused.
    pub fn told(&mut self, id: u64) -> (String, bool) {
        let answer = self.answer(id);
        let result = &answer["result"];
        assert_eq!(result["content"][0]["type"], "text", "{answer}");
        assert_eq!(result["content"].as_array().unwrap().len(), 1, "{answer}");
        (
            result["content"][0]["text"].as_str().unwrap().to_owned(),
            result["isError"].as_bool().unwrap(),
        )
    }

    /// Call `tool` and wait for what it tells.
    pub fn calls(&mut self, tool: &str, arguments: &Value) -> (String, bool) {
        let id = self.starts_call(tool, arguments);
        self.told(id)
    }

    pub fn cancels(&mut self, id: u64) {
        self.sends(
            &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                "params": {"requestId": id, "reason": "interrupted"}})
            .to_string(),
        );
    }
}

const QUIZ_GAME: Game = Game {
    claude_code: Pin {
        version: "3.1.4",
        model: "claude-of-the-quiz",
        effort: "low",
    },
    codex: Pin {
        version: "0.99.1",
        model: "gpt-of-the-quiz",
        effort: "medium",
    },
    writer: "the quiz",
    server: "quiz-seat",
    admission: "QUIZ_ADMISSION",
    opening: "Step up: call look.",
    returning: "Come back: call look.",
    examples,
};

fn examples(data: &Path) -> Vec<Example> {
    vec![Example {
        name: "red",
        seat: quiz_seat(data, "red"),
    }]
}

fn quiz_seat(data: &Path, name: &str) -> Seat {
    Seat {
        name: format!("quiz-{name}"),
        key: format!("tonight.{name}"),
        folder: data.join("sessions").join(name),
        instructions: format!("You play {name} at the quiz.\n"),
        command: PathBuf::from("/opt/quiz-seat"),
        args: vec!["serve".to_owned(), name.to_owned()],
        tools: vec!["look".to_owned(), "guess".to_owned(), "listen".to_owned()],
    }
}

const CLAUDE_STAND_IN: &str = r#"#!/bin/sh
case "$1" in
  --version) printf '3.1.4 (Claude Code)\n' ;;
  auth) printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","configDirectory":"%s"}\n' "$CLAUDE_CONFIG_DIR" ;;
esac
"#;

const CODEX_STAND_IN: &str = r#"#!/bin/sh
case "$1" in
  --version) printf 'codex-cli 0.99.1\n' ;;
  login) printf 'Logged in using ChatGPT\n' >&2 ;;
  debug) printf '{"models":[{"slug":"gpt-of-the-quiz"}]}\n' ;;
esac
"#;

/// A launcher with stand-in Claude Code and Codex binaries whose checks are recorded, so
/// tests can obtain real session admissions without installed clients.
pub struct ReadyLauncher {
    pub dir: tempfile::TempDir,
    pub launcher: Launcher,
}

impl ReadyLauncher {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let [bin, home, data, root] = ["bin", "home", "data", "root"].map(|name| {
            let path = dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            path
        });
        std::fs::create_dir(root.join("tmp")).unwrap();
        for (name, script) in [("claude", CLAUDE_STAND_IN), ("codex", CODEX_STAND_IN)] {
            let path = bin.join(name);
            std::fs::write(&path, script).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let launcher = Launcher {
            game: QUIZ_GAME,
            machine: Machine {
                env: vec![
                    (OsString::from("PATH"), bin.into_os_string()),
                    (OsString::from("HOME"), home.into_os_string()),
                ],
                root,
                data,
            },
        };
        let at = UNIX_EPOCH + Duration::from_secs(1_798_000_000);
        for client in AgentClient::ALL {
            launcher.confirm_no_charges(client, at).unwrap();
            launcher.record_check(client, at).unwrap();
        }
        Self { dir, launcher }
    }

    pub fn seat(&self, name: &str) -> Seat {
        quiz_seat(&self.launcher.machine.data, name)
    }

    pub fn claude_token(&self, seat: &Seat) -> String {
        let text = std::fs::read_to_string(seat.folder.join("mcp.json")).unwrap();
        let config: Value = serde_json::from_str(&text).unwrap();
        config["mcpServers"]["quiz-seat"]["env"]["QUIZ_ADMISSION"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub fn codex_token(&self, seat: &Seat) -> String {
        let profile = self
            .launcher
            .machine
            .seat_home(AgentClient::Codex, &seat.key)
            .join(format!("{}.config.toml", seat.name));
        let text = std::fs::read_to_string(profile).unwrap();
        let line = text
            .lines()
            .find(|line| line.starts_with("env = "))
            .expect("env line in Codex profile");
        let (_, value) = line.split_once("QUIZ_ADMISSION = ").unwrap();
        let token = value.trim().trim_end_matches('}').trim();
        serde_json::from_str(token).unwrap()
    }
}

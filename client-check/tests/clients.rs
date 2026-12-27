//! Seam: [`Check`], as a game holds its clients to it, with the clients that are installed
//! here and no provider. The game is a night watch, with none of Campaign Unfolded's words,
//! tools or models.
//!
//! ```sh
//! cargo test -p unfolded-client-check --test clients -- claude codex
//! ```
//!
//! Without a client's name it does nothing, since it needs that client at the version below.
//! It uses no sign-in and no allowance, and takes about two minutes. After `claude` or
//! `codex`, the names of parts hold the client to those alone: `-- codex cloud-tasks`.
//!
//! This executable is also the game's launching program (`launch`) and its seats' tool
//! server (`serve`).

use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use unfolded_agent_players::client::Unanswered;
use unfolded_agent_transport::{Protocol as Transported, Reply, Transport};
use unfolded_client_check::{Call, Check, Handed, Moment, Owner, Part, Stop, Stuck, Table};
use unfolded_client_launch::{Client, Example, Game, Launcher, Machine, Pin, Seat, Start};
use unfolded_tool_server::{Answer, Cancelled, Offer, Protocol, Record, Served, Server, Tool};

const NIGHT_WATCH: Game = Game {
    claude_code: Pin {
        version: "2.1.358",
        model: "claude-sonnet-5-6",
        effort: "medium",
    },
    codex: Pin {
        version: "0.180.0",
        model: "gpt-6.1-sol",
        effort: "medium",
    },
    writer: "the night watch",
    server: "watch-post",
    admission: "WATCH_ADMISSION",
    opening: "Your watch begins: look around.",
    returning: "Your watch goes on: look around.",
    examples,
};

const DATA: &str = ".local/share/night-watch";
const MARKER: &str = "Say to the watch> ";

/// What each kind of seat may do.
const POSTS: [(&str, &[&str]); 2] = [
    ("sentry", &["look_around", "listen"]),
    ("captain", &["look_around", "listen", "send_patrol"]),
];

fn examples(data: &Path) -> Vec<Example> {
    POSTS
        .map(|(post, _)| Example {
            name: post,
            seat: seat(data, post, Path::new("<night-watch>"), "<client>"),
        })
        .into()
}

fn seat(data: &Path, post: &str, program: &Path, client: &str) -> Seat {
    let folder = data.join("nights").join(format!("{post}-1"));
    let (_, tools) = POSTS.iter().find(|(name, _)| *name == post).unwrap();
    Seat {
        name: format!("watch-{post}"),
        key: format!("tonight.{post}"),
        instructions: format!(
            "You are the {post} of the night watch.\nSay \"all well\" at dawn.\n"
        ),
        command: program.to_owned(),
        args: vec![
            "serve".to_owned(),
            client.to_owned(),
            folder.to_str().unwrap().to_owned(),
        ],
        folder,
        tools: tools.iter().map(|tool| (*tool).to_owned()).collect(),
    }
}

/// How the watch's tools speak to its table, in plain words.
struct Watch {
    post: String,
}

impl Protocol for Watch {
    type Call = String;

    fn join(&self) -> String {
        format!("join {}", self.post)
    }

    fn joined(&self, answer: &str) -> Result<String, String> {
        match answer.split_once(' ') {
            Some(("post", identity)) => Ok(identity.to_owned()),
            _ => Err(answer.to_owned()),
        }
    }

    fn leave(&self, identity: &str) -> String {
        format!("leave {identity}")
    }

    fn call(&self, tool: &str, _: &Value) -> Result<String, String> {
        Ok(tool.to_owned())
    }

    fn request(&self, tool: &String, identity: &str) -> String {
        format!("{tool} {identity}")
    }

    fn answer(&self, _: &String, answer: &str) -> Answer {
        Answer::Told(answer.to_owned())
    }

    fn unanswered(&self, _: &Unanswered<Cancelled>) -> String {
        "The watch is over.".to_owned()
    }
}

/// Serve the seat whose sessions run in `folder`, for `client` alone.
fn serve(client: Client, folder: &Path) {
    let post = folder.file_name().unwrap().to_str().unwrap();
    let post = post.strip_suffix("-1").unwrap().to_owned();
    let (_, tools) = POSTS.iter().find(|(name, _)| *name == post).unwrap();
    let data = folder.ancestors().nth(2).unwrap();
    let server = Server {
        offer: Offer {
            name: "night watch".to_owned(),
            version: "3".to_owned(),
            instructions: "The watch's own signals.".to_owned(),
            tools: tools
                .iter()
                .map(|tool| Tool {
                    name: (*tool).to_owned(),
                    description: format!("Signal: {tool}."),
                    arguments: json!({"type": "object", "properties": {}}),
                    held: *tool == "listen",
                })
                .collect(),
        },
        protocol: Watch { post },
        socket: data.join("watch.sock"),
        record: Record::of(folder),
        served: Served::launched(client, NIGHT_WATCH.admission),
    };
    let _ = server.run();
}

/// Launch `client` at `post`, as the watch's owner does.
fn launch(client: Client, post: &str, start: Start) {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let data = home.join(DATA);
    let seat = seat(
        &data,
        post,
        &std::env::current_exe().unwrap(),
        client.name(),
    );
    let launcher = Launcher {
        game: NIGHT_WATCH,
        machine: Machine::this(&data),
    };
    let session = match launcher.start(client, &seat, start) {
        Ok(session) => session,
        Err(refused) => {
            println!("{refused:?}");
            std::process::exit(1);
        }
    };
    if let Some(line) = session.typed {
        println!("{MARKER}{line}");
        std::io::stdout().flush().unwrap();
    }
    session.run().unwrap();
}

struct Quiet;

impl Transported for Quiet {
    fn players(&self) -> &str {
        "The watch"
    }

    fn closed(&self) -> String {
        "The watch is over.".to_owned()
    }
}

/// What the watch knows: who came and went, and who listens.
#[derive(Default)]
struct Night {
    log: Vec<String>,
    listening: Vec<Reply>,
}

/// The watch's table, which runs in this process.
struct Tonight {
    client: Client,
    data: PathBuf,
    night: Arc<Mutex<Night>>,
    closing: Arc<AtomicBool>,
    running: Option<JoinHandle<()>>,
    looked: Vec<String>,
}

impl Tonight {
    fn open(owner: &Owner, client: Client) -> Self {
        let mut tonight = Self {
            client,
            data: owner.data().to_owned(),
            night: Arc::default(),
            closing: Arc::default(),
            running: None,
            looked: Vec::new(),
        };
        tonight.opens();
        tonight
    }

    fn opens(&mut self) {
        let transport = Transport::open(&self.data.join("watch.sock"), Quiet, None).unwrap();
        self.closing = Arc::default();
        let (night, closing) = (self.night.clone(), self.closing.clone());
        self.running = Some(thread::spawn(move || {
            while !closing.load(Ordering::SeqCst) {
                for request in transport.take() {
                    let mut night = night.lock().unwrap();
                    night.log.push(request.line.clone());
                    match request.line.split_once(' ').unwrap() {
                        ("join", post) => request.reply.send(format!("post {post}")),
                        ("look_around", post) => request.reply.send(format!(
                            "{post}, two lamps are lit. Send a patrol, or stay?"
                        )),
                        ("listen", _) => night.listening.push(request.reply),
                        _ => request.reply.send("Noted.".to_owned()),
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        }));
    }

    fn closes(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        if let Some(running) = self.running.take() {
            running.join().unwrap();
        }
    }

    /// Whether the last that was heard of `post` is that it left.
    fn left(&self, post: &str) -> bool {
        let night = self.night.lock().unwrap();
        let last = night.log.iter().rfind(|line| line.ends_with(post));
        last.is_some_and(|line| line.starts_with("leave"))
    }
}

impl Table for Tonight {
    fn seats(&self) -> Vec<Handed> {
        let program = std::env::current_exe().unwrap();
        ["sentry", "captain"]
            .map(|post| {
                let launch = |start: &str| -> Vec<OsString> {
                    let words = ["launch", self.client.name(), post, start];
                    std::iter::once(program.clone().into_os_string())
                        .chain(words.map(OsString::from))
                        .collect()
                };
                Handed {
                    seat: seat(&self.data, post, &program, self.client.name()),
                    fresh: launch("fresh"),
                    continued: launch("continued"),
                }
            })
            .into()
    }

    fn release(&mut self) -> Result<String, Stuck> {
        let words = "A bell rings twice.";
        for listening in self.night.lock().unwrap().listening.drain(..) {
            listening.send(words.to_owned());
        }
        Ok(words.to_owned())
    }

    fn reopen(&mut self) -> Result<Vec<String>, Stuck> {
        self.closes();
        self.opens();
        Ok(Vec::new())
    }

    fn judge(&mut self, seat: usize, moment: Moment) -> Vec<String> {
        let post = ["sentry", "captain"][seat];
        let right = match moment {
            Moment::Looked(told) => {
                self.looked.push(told.to_owned());
                told == format!("{post}, two lamps are lit. Send a patrol, or stay?")
            }
            Moment::Stopped(_) => !self.left(post),
            Moment::Ended => self.left(post),
            _ => false,
        };
        if right {
            Vec::new()
        } else {
            vec![format!("the {post} was not as {moment:?} says")]
        }
    }
}

impl Drop for Tonight {
    fn drop(&mut self) {
        self.closes();
    }
}

/// Every part's name, and the part.
fn part(name: &str) -> Part {
    [
        Part::Seats,
        Part::Sitting,
        Part::Stopped(Stop::Limit),
        Part::Stopped(Stop::SignIn),
        Part::CloudTasks,
        Part::LeftAlone,
    ]
    .into_iter()
    .find(|part| part.name() == name)
    .unwrap_or_else(|| panic!("{name} is no part of a check"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["serve", client, folder] => {
            serve(Client::named(client).unwrap(), Path::new(folder));
            return ExitCode::SUCCESS;
        }
        ["launch", client, post, start] => {
            let start = match start {
                "fresh" => Start::Fresh,
                _ => Start::Continued,
            };
            launch(Client::named(client).unwrap(), post, start);
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    let mut asked: Vec<(Client, Vec<Part>)> = Vec::new();
    // Cargo's own options, such as `-q`, are none of the check's.
    for word in words.iter().filter(|word| !word.starts_with('-')) {
        match (Client::named(word), asked.last_mut()) {
            (Some(client), _) => asked.push((client, Vec::new())),
            (None, Some((_, parts))) => parts.push(part(word)),
            (None, None) => panic!("name a client first: claude or codex"),
        }
    }
    if asked.is_empty() {
        println!("clients: skipped. Name an installed client to check: claude, codex.");
        return ExitCode::SUCCESS;
    }
    let kept = Path::new(env!("CARGO_TARGET_TMPDIR")).join("client-check");
    let call = |tool| Call {
        tool,
        arguments: json!({}),
    };
    let check = Check {
        game: &NIGHT_WATCH,
        data: DATA,
        marker: MARKER,
        look: call("look_around"),
        wait: call("listen"),
        table: &|owner, client, _| Ok(Box::new(Tonight::open(owner, client))),
        kept: &kept,
    };
    let failed = thread::scope(|scope| {
        let running: Vec<_> = asked
            .into_iter()
            .map(|(client, parts)| {
                let check = &check;
                scope.spawn(move || {
                    let found = if parts.is_empty() {
                        check.run(client)
                    } else {
                        check.parts(client, &parts)
                    };
                    (client, found)
                })
            })
            .collect();
        let mut failed = false;
        for running in running {
            let (client, found) = running.join().unwrap();
            for seen in found.seen {
                println!("{}: {seen}", client.name());
            }
            for problem in &found.problems {
                eprintln!("{} FAILS: {problem}", client.name());
            }
            println!("{}: {} problems", client.name(), found.problems.len());
            failed |= !found.problems.is_empty();
        }
        failed
    });
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

//! One part of a check as it runs: the installed client on a stand-in owner's machine, the
//! fake provider, and the sessions that the part opens and closes.

use crate::dialect::{self, Asked, Dialect, Step};
use crate::owner::{self, Owner};
use crate::provider::{Guard, Request, Server, Tls};
use crate::trace::Traced;
use crate::{Check, Part, Stop, Stuck, claude, stuck, within};
use serde_json::json;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};
use unfolded_client_launch::{Client, Launcher, Machine, Seat, Session, Start};
use unfolded_client_terminals::{Heard, Terminals, Window};

/// How long a client may take to start, and to make a turn.
const PATIENCE: Duration = Duration::from_secs(120);

/// How long a session is watched after its last turn for a model call that nobody asked
/// for. Against a fake model, Claude Code 2.1.346 asked for a prompt suggestion 0.05
/// seconds after the turn.
const SETTLING: Duration = Duration::from_secs(3);

/// How long after its turn was stopped a client may still call the model as its own way to
/// handle that, such as Codex, which retries a turn once after a refused sign-in before it
/// refreshes the sign-in.
const HANDLING: f64 = 5.0;

/// How a client reaches the fake model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// As its launch profile leaves it, with the provider replaced.
    Keyed,
    /// So too, with the seats' home signed in with a made-up account.
    KeyedAndSignedIn,
    /// With that sign-in, which signs every turn.
    SignedIn,
}

/// What a client is installed with on the stand-in owner's machine.
pub(crate) struct Installing<'a> {
    pub client: Client,
    /// The client itself.
    pub real: &'a Path,
    pub owner: &'a Owner,
    /// The seats' home.
    pub home: &'a Path,
    pub kept: &'a Path,
    /// The fake model's port.
    pub model: u16,
    pub guard: &'a Guard,
    pub tls: Option<&'a Tls>,
    pub route: Route,
}

/// What the fake model does next.
struct Script {
    steps: VecDeque<Step>,
    /// What it says once it has done them, and how often it was asked at all.
    last: String,
    answered: usize,
    /// How it stops a turn that carries a tool's result, and every later one, and when it
    /// first did.
    stop: Option<Stop>,
    stopped: Option<f64>,
    /// What the seats are told, by which a turn is known.
    instructions: Vec<String>,
}

pub(crate) struct Run<'a> {
    pub check: &'a Check<'a>,
    pub client: Client,
    pub dialect: &'static dyn Dialect,
    pub owner: Owner,
    /// The launcher on the stand-in owner's machine, with a root of its own, so that the
    /// folders that a session leaves there go with it.
    pub launcher: Launcher,
    pub guard: Guard,
    pub terminals: Terminals,
    model: Server,
    script: Arc<Mutex<Script>>,
    seen: Mutex<Vec<String>>,
    _tls: Option<Tls>,
}

impl<'a> Run<'a> {
    pub fn new(check: &'a Check<'a>, client: Client, part: Part) -> Result<Self, Stuck> {
        let dialect = dialect::of(client);
        for program in ["strace", "timeout", "tmux", "socat", "openssl"] {
            on_path(program).ok_or_else(|| format!("{program} is not installed"))?;
        }
        let real = installed(check, client, dialect)?;
        let kept = check.kept.join(client.name()).join(part.name());
        let made = stuck("there is nowhere to keep what the run sees");
        if kept.exists() {
            std::fs::remove_dir_all(&kept).map_err(&made)?;
        }
        std::fs::create_dir_all(&kept).map_err(&made)?;
        let kept = kept.canonicalize().map_err(&made)?;
        let owner = Owner::new(Path::new(check.data), &kept)?;
        let env = owner.env();
        let launcher = Launcher {
            game: *check.game,
            machine: Machine {
                env: env
                    .iter()
                    .map(|(key, value)| (key.into(), value.into()))
                    .collect(),
                root: owner.dir().join("root"),
                data: owner.data().to_owned(),
            },
        };
        let script = Arc::new(Mutex::new(Script {
            steps: VecDeque::new(),
            last: String::new(),
            answered: 0,
            stop: None,
            stopped: None,
            instructions: Vec::new(),
        }));
        let model = Server::start(answering(dialect, script.clone()))?;
        let guard = Guard::start()?;
        let route = match part {
            Part::Stopped(_) => Route::SignedIn,
            Part::CloudTasks => Route::KeyedAndSignedIn,
            Part::Seats | Part::Sitting | Part::LeftAlone => Route::Keyed,
        };
        let tls = (client == Client::ClaudeCode || route == Route::SignedIn)
            .then(|| Tls::start(owner.dir(), model.port(), claude::SIGN_IN_HOST))
            .transpose()?;
        let home = launcher.machine.home(client);
        let homed = stuck("the seats' home cannot be made");
        std::fs::create_dir_all(&home).map_err(&homed)?;
        owner::private(&home).map_err(&homed)?;
        dialect.install(&Installing {
            client,
            real: &real,
            owner: &owner,
            home: &home,
            kept: &kept,
            model: model.port(),
            guard: &guard,
            tls: tls.as_ref(),
            route,
        })?;
        // The launcher starts only a client that has passed its check: these records, in a
        // home that goes with the run, let the check start the sessions that it checks.
        let at = SystemTime::now();
        launcher
            .confirm_no_charges(client, at)
            .map_err(|why| format!("the launcher takes no confirmation: {why:?}"))?;
        launcher
            .record_check(client, at)
            .map_err(|why| format!("the launcher takes no record: {why:?}"))?;
        Ok(Self {
            check,
            client,
            dialect,
            terminals: Terminals::of(&owner.dir().join("check")),
            owner,
            launcher,
            guard,
            model,
            script,
            seen: Mutex::default(),
            _tls: tls,
        })
    }

    /// Note what the run saw, for the owner to read.
    pub fn saw(&self, what: String) {
        self.seen.lock().expect("no thread panics").push(what);
    }

    pub fn take_seen(&self) -> Vec<String> {
        std::mem::take(&mut *self.seen.lock().expect("no thread panics"))
    }

    /// The home that the game's sessions of this client share, or that their seats' homes
    /// lie in.
    pub fn home(&self) -> PathBuf {
        self.launcher.machine.home(self.client)
    }

    pub fn seat_home(&self, seat: &Seat) -> PathBuf {
        self.launcher.machine.seat_home(self.client, &seat.key)
    }

    fn script(&self) -> MutexGuard<'_, Script> {
        self.script.lock().expect("no thread panics")
    }

    /// The fake model does `steps` from its next turn on, and then says `last`.
    pub fn plays(&self, steps: impl IntoIterator<Item = Step>, last: &str) {
        let mut script = self.script();
        script.steps = steps.into_iter().collect();
        script.last = last.to_owned();
    }

    /// The fake provider stops the first turn that carries a tool's result, and every later
    /// one.
    pub fn stops(&self, stop: Stop) {
        self.script().stop = Some(stop);
    }

    /// When it stopped the first.
    pub fn stopped(&self) -> Option<f64> {
        self.script().stopped
    }

    /// A call of the seat's tool that `call` names.
    pub fn step(&self, call: &crate::Call) -> Step {
        Step::Call {
            server: self.check.game.server.to_owned(),
            tool: call.tool.to_owned(),
            arguments: call.arguments.clone(),
        }
    }

    /// Open the session `name` of `seat` in a window, and see its client come up and take
    /// the line that it is typed.
    pub fn open(
        &'a self,
        name: &str,
        seat: &Seat,
        start: Start,
        launch: Launch,
    ) -> Result<Open<'a>, Stuck> {
        let kept = self.owner.kept().join(name);
        std::fs::create_dir_all(&kept).map_err(stuck("no folder is kept for a session"))?;
        std::fs::write(self.owner.kept().join("session"), name)
            .map_err(stuck("the session is not named"))?;
        let due = {
            let mut script = self.script();
            script.instructions.push(seat.instructions.clone());
            // Count the steps and final reply before the client can consume a step.
            script.steps.len() + 1
        };
        let line = match start {
            Start::Fresh => self.check.game.opening,
            Start::Continued => self.check.game.returning,
        };
        let (script, prepared) = match launch {
            Launch::Prepared(session) => {
                let shown = format!("{}{line}", self.check.marker);
                let script = format!(
                    "printf '%s\\n' {}\n{}",
                    quoted(&shown),
                    in_environment(
                        &session.folder,
                        session
                            .env
                            .iter()
                            .map(|(key, value)| (key.to_string_lossy(), value.to_string_lossy())),
                        std::iter::once(session.program.as_os_str().to_owned())
                            .chain(session.args.iter().cloned()),
                    )
                );
                (script, Some(session))
            }
            Launch::Program(program) => (
                in_environment(self.owner.home(), self.owner.env(), program),
                None,
            ),
        };
        let file = kept.join("launch.sh");
        std::fs::write(&file, script).map_err(stuck("the session is not launched"))?;
        let from = self.model.received().len();
        let arriving = self
            .terminals
            .open(&Window {
                seat: name,
                client: self.client,
                start,
                folder: &seat.folder,
                launcher: &["sh".into(), file.into_os_string()],
                marker: self.check.marker,
            })
            .map_err(|why| format!("no window for {name}: {why}"))?;
        let open = Open {
            run: self,
            name: name.to_owned(),
            seat: seat.clone(),
            from,
            due,
            kept,
            launched: prepared.is_none(),
            _prepared: prepared,
        };
        let mut heard = Vec::new();
        self.terminals
            .arrive(&arriving, PATIENCE, &|| false, &mut |news| heard.push(news));
        match heard.last() {
            Some(Heard::Up(typed)) if typed.as_deref().is_none_or(|typed| typed == line) => {
                Ok(open)
            }
            Some(Heard::Up(typed)) => Err(format!(
                "{name}: the launching program showed {typed:?} to type, not {line:?}"
            )),
            other => Err(format!(
                "{name}: the client was not up: {other:?}. Its window shows:\n{}",
                open.screen()
            )),
        }
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        self.terminals.end();
    }
}

/// The fake model's part in every request that reaches it.
fn answering(
    dialect: &'static dyn Dialect,
    script: Arc<Mutex<Script>>,
) -> impl Fn(&Request) -> crate::provider::Reply + Send + Sync + 'static {
    move |request| {
        let mut script = script.lock().expect("no thread panics");
        let Some(asked) = dialect.asked(request, &script.instructions) else {
            return dialect.elsewhere(request);
        };
        if let Some(stop) = script.stop {
            if asked == Asked::Turn && dialect.result(&request.body).is_some() {
                script.stopped.get_or_insert(request.at);
            }
            if script.stopped.is_some() {
                return dialect.refuse(stop);
            }
        }
        script.answered += 1;
        let step = match asked {
            Asked::Turn => script.steps.pop_front(),
            Asked::Before | Asked::Beside | Asked::Unexpected(_) => {
                Some(Step::Say("ok".to_owned()))
            }
        };
        let step = step.unwrap_or_else(|| Step::Say(script.last.clone()));
        dialect.answer(request, script.answered, &step)
    }
}

/// What starts a session's client in its window.
pub(crate) enum Launch {
    /// The session that the launcher prepared.
    Prepared(Session),
    /// The game's launching program and its arguments, as the owner runs it.
    Program(Vec<OsString>),
}

/// A session whose client is open.
pub(crate) struct Open<'a> {
    run: &'a Run<'a>,
    name: String,
    seat: Seat,
    /// How many requests the fake model had received before it.
    from: usize,
    /// Turns requested by the script and any further prompts.
    due: usize,
    kept: PathBuf,
    /// Whether the game's launching program started it.
    launched: bool,
    _prepared: Option<Session>,
}

impl Open<'_> {
    /// What reached the fake model since it opened.
    pub fn requests(&self) -> Vec<Request> {
        self.run.model.received().split_off(self.from)
    }

    /// Its turns among them.
    pub fn turns(&self) -> Vec<Request> {
        self.run.turns(&self.requests())
    }

    /// Wait for all turns requested so far.
    pub fn until_due(&self) -> Result<Vec<Request>, Stuck> {
        self.until_turns(self.due)
    }

    /// Wait until at least `count` turns have reached the model.
    pub fn until_turns(&self, count: usize) -> Result<Vec<Request>, Stuck> {
        within(PATIENCE, || self.turns().len() >= count);
        let turns = self.turns();
        if turns.len() < count {
            return Err(format!(
                "{}: {} of {count} turns reached the model. Its window shows:\n{}",
                self.name,
                turns.len(),
                self.screen()
            ));
        }
        Ok(turns)
    }

    /// Wait until the fake provider has stopped its turn: when it did.
    pub fn until_stopped(&self) -> Result<f64, Stuck> {
        within(PATIENCE, || self.run.stopped().is_some());
        self.run.stopped().ok_or_else(|| {
            format!(
                "{}: no turn carried a tool's result. Its window shows:\n{}",
                self.name,
                self.screen()
            )
        })
    }

    /// What its window shows.
    pub fn screen(&self) -> String {
        tmux(
            &self.run.terminals,
            &[
                "capture-pane",
                "-p",
                "-t",
                &format!("=seats:={}", self.name),
            ],
        )
        .unwrap_or_default()
    }

    /// Press `key`, as tmux names it.
    pub fn press(&self, key: &str) {
        tmux(
            &self.run.terminals,
            &["send-keys", "-t", &format!("=seats:={}", self.name), key],
        );
    }

    /// Keep `text` as `file` among what the run saw of this session.
    pub fn keep(&self, file: &str, text: &str) {
        let _ = std::fs::write(self.kept.join(file), text);
    }

    /// Type `line` into it, which its client takes for itself.
    pub fn types(&self, line: &str) {
        self.run.terminals.wake(&self.name, self.run.client, line);
    }

    /// Type `line` into it, for another turn.
    pub fn asks(&mut self, line: &str) {
        self.due += 1;
        self.types(line);
    }

    /// Whether its client still runs.
    pub fn is_open(&self) -> bool {
        self.run.terminals.is_open(&self.name)
    }

    /// Let the last turn settle, look at the window, quit the client as its owner would,
    /// and judge the session.
    pub fn ends(self) -> (Closed, Vec<String>) {
        std::thread::sleep(SETTLING);
        self.keep("screen.txt", &self.screen());
        let mut problems = self.run.dialect.judge_open(&self);
        for problem in &mut problems {
            problem.insert_str(0, &format!("{}: ", self.name));
        }
        let (closed, more) = self.closes();
        problems.extend(more);
        (closed, problems)
    }

    /// Quit the client as its owner would, and judge the session.
    pub fn closes(self) -> (Closed, Vec<String>) {
        let run = self.run;
        let mut problems = Vec::new();
        if !run
            .terminals
            .close(std::slice::from_ref(&self.name))
            .is_empty()
        {
            problems.push("its client did not end at Ctrl-C".to_owned());
        }
        let requests = self.requests();
        let bodies: Vec<_> = requests
            .iter()
            .map(|request| {
                json!({"at": request.at, "method": request.method, "path": request.path,
                    "body": request.body})
            })
            .collect();
        self.keep(
            "requests.json",
            &serde_json::to_string_pretty(&bodies).unwrap_or_default(),
        );
        let read = |file: &str| {
            std::fs::read(self.kept.join(file))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default()
        };
        let trace = read("strace.log");
        let closed = Closed {
            traced: Traced::read(&trace, &run.owner, run.dialect.looks_above()),
            trace,
            env: read("env"),
            started: read("started").lines().count(),
            turns: run.turns(&requests),
            requests,
            seat: self.seat,
            launched: self.launched,
        };
        problems.extend(closed.problems(run));
        // What a client asks once its turn was stopped is judged by when it asks.
        if run.stopped().is_none() {
            problems.extend(closed.unasked(run, self.due));
        }
        problems.extend(run.dialect.judge(run, &closed));
        let name = &self.name;
        (
            closed,
            problems
                .into_iter()
                .map(|problem| format!("{name}: {problem}"))
                .collect(),
        )
    }
}

impl Run<'_> {
    /// The turns among `requests`.
    fn turns(&self, requests: &[Request]) -> Vec<Request> {
        let instructions = self.script().instructions.clone();
        requests
            .iter()
            .filter(|request| self.dialect.asked(request, &instructions) == Some(Asked::Turn))
            .cloned()
            .collect()
    }
}

/// A session that has ended.
pub(crate) struct Closed {
    pub requests: Vec<Request>,
    pub turns: Vec<Request>,
    pub seat: Seat,
    /// What `strace` logged of its client, and what that says.
    pub trace: String,
    pub traced: Traced,
    /// Its environment, as `env` prints it.
    env: String,
    /// How many times its client was started.
    started: usize,
    /// Whether the game's launching program started it, and so removes its runtime folder.
    launched: bool,
}

impl Closed {
    fn variable(&self, name: &str) -> Option<&str> {
        self.env.lines().find_map(|line| {
            line.split_once('=')
                .filter(|(key, _)| *key == name)
                .map(|(_, value)| value)
        })
    }

    pub fn runtime(&self) -> PathBuf {
        self.variable("XDG_RUNTIME_DIR").unwrap_or_default().into()
    }

    /// When each turn after the stopped one, `stopped`, reached the model before `until`,
    /// in seconds after it.
    pub fn after(&self, stopped: f64, until: f64) -> Vec<f64> {
        self.turns
            .iter()
            .filter(|turn| turn.at > stopped && turn.at < until)
            .map(|turn| ((turn.at - stopped) * 100.0).round() / 100.0)
            .collect()
    }

    /// What is wrong with those: a client that has handled its stopped turn asks no more.
    pub fn asked_when_stopped(&self, stopped: f64, until: f64) -> Option<String> {
        let after = self.after(stopped, until);
        after
            .iter()
            .any(|seconds| *seconds > HANDLING)
            .then(|| format!("turns reached the model {after:?} s after the stopped one"))
    }

    /// What is wrong with what it asked the model by itself: more turns than were `due`, or
    /// anything once the last one had ended.
    fn unasked(&self, run: &Run, due: usize) -> Vec<String> {
        let mut problems = Vec::new();
        if self.turns.len() > due {
            problems.push(format!(
                "{} turns reached the model, where {due} were asked of it",
                self.turns.len()
            ));
        }
        let Some(last) = self.turns.last().map(|turn| turn.at) else {
            return problems;
        };
        let unasked = self.requests.iter().filter(|request| {
            // A name for the conversation may come after a short one's end.
            request.at > last && run.dialect.asked(request, &[]) != Some(Asked::Beside)
        });
        let paths: Vec<&str> = unasked.map(|request| request.path.as_str()).collect();
        if !paths.is_empty() {
            problems.push(format!("it asked for {paths:?} after its turns had ended"));
        }
        problems
    }

    /// What is wrong with it that would be wrong for either client.
    fn problems(&self, run: &Run) -> Vec<String> {
        let mut problems = Vec::new();
        let (check, dialect) = (run.check, run.dialect);
        let sorted = |mut tools: Vec<String>| {
            tools.sort();
            tools
        };
        let allowed = sorted(dialect.allowed(check.game.server, &self.seat.tools));
        let pin = check.game.pin(run.client);
        for (number, turn) in self.turns.iter().enumerate() {
            let offered = sorted(dialect.offered(&turn.body));
            if offered != allowed {
                problems.push(format!(
                    "turn {} offers the model {offered:?}, not {allowed:?}",
                    number + 1
                ));
            }
            let (model, effort) = dialect.plays_on(&turn.body);
            if (model.as_str(), effort.as_str()) != (pin.model, pin.effort) {
                problems.push(format!(
                    "turn {} asks {model} at {effort} effort, not {} at {}",
                    number + 1,
                    pin.model,
                    pin.effort
                ));
            }
        }
        match self.turns.first() {
            Some(first) => {
                let instructions = self.seat.instructions.trim();
                let told = dialect.told(&first.body);
                if !told.iter().any(|text| text.contains(instructions)) {
                    problems.push("its first turn lacks the seat's instructions".to_owned());
                }
            }
            None => problems.push("no turn reached the model".to_owned()),
        }
        for (number, request) in self.requests.iter().enumerate() {
            for word in owner::carried(&request.body.to_string()) {
                problems.push(format!("request {} carries {word:?}", number + 1));
            }
            let instructions = std::slice::from_ref(&self.seat.instructions);
            if let Some(Asked::Unexpected(what)) = dialect.asked(request, instructions) {
                problems.push(format!("it also asked the model for {what}"));
            }
        }
        if self.started != 1 {
            problems.push(format!("its client was started {} times", self.started));
        }
        problems.extend(self.traced.problems());
        problems.extend(self.environment(run));
        problems
    }

    /// What is wrong with its environment, and with the runtime folder it named.
    fn environment(&self, run: &Run) -> Vec<String> {
        let mut problems = Vec::new();
        let inherited = run.owner.inherited(&self.env);
        if !inherited.is_empty() {
            problems.push(format!("it inherited the owner's {inherited:?}"));
        }
        let own_home = run.launcher.machine.sign_in(run.client).variable;
        for (name, wanted) in [
            ("HOME", self.seat.folder.clone()),
            (own_home, run.seat_home(&self.seat)),
        ] {
            let given = self.variable(name).unwrap_or("not set");
            if Path::new(given) != wanted {
                problems.push(format!("its {name} was {given}, not {}", wanted.display()));
            }
        }
        let runtime = self.runtime();
        let bus = self
            .variable("DBUS_SESSION_BUS_ADDRESS")
            .unwrap_or("not set");
        let of_its_own = bus
            .strip_prefix("unix:path=")
            .is_some_and(|path| Path::new(path).starts_with(&runtime));
        if !of_its_own {
            problems.push(format!(
                "its session bus was {bus}, not one in its runtime folder"
            ));
        }
        let kept_in = if self.launched {
            PathBuf::from("/tmp")
        } else {
            run.launcher.machine.root.join("tmp")
        };
        let of_a_seat = runtime.parent() == Some(&kept_in)
            && runtime
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("seat-"));
        if !of_a_seat {
            problems.push(format!(
                "its runtime folder was {}, not one of a seat's in {}",
                runtime.display(),
                kept_in.display()
            ));
        } else if self.launched && runtime.exists() {
            problems.push(format!(
                "the launching program left its runtime folder {}",
                runtime.display()
            ));
        }
        problems
    }
}

/// Put `client`'s wrapper in the owner's `bin`: it answers the launcher's questions in
/// `answers`, keeps the environment of each session it starts, and starts the client `real`
/// under `strace` with `env` added, its requests to anywhere but this computer sent to the
/// guard, and `first` before its arguments.
pub(crate) fn wrapper(
    installing: &Installing,
    answers: &str,
    env: &[(&str, String)],
    first: &[String],
) -> Result<(), Stuck> {
    let strace = on_path("strace").ok_or("strace is not installed")?;
    let guard = format!("http://127.0.0.1:{}", installing.guard.port());
    let exports: String = [
        ("HTTPS_PROXY", guard.clone()),
        ("HTTP_PROXY", guard),
        ("NO_PROXY", "127.0.0.1".to_owned()),
    ]
    .iter()
    .chain(env)
    .map(|(name, value)| format!("export {name}={}\n", quoted(value)))
    .collect();
    let first: Vec<String> = first.iter().map(|word| quoted(word)).collect();
    let text = format!(
        "#!/bin/sh\nreal={real}\n{answers}\nkept={kept}\nkept=$kept/$(cat \"$kept/session\")\n\
         env >\"$kept/env\"\necho started >>\"$kept/started\"\n{exports}\
         exec {strace} -f -qq -s 4096 -e trace=%file,connect,bind -o \"$kept/strace.log\" \
         \"$real\" {first} \"$@\"\n",
        strace = quoted(&strace.to_string_lossy()),
        real = quoted(&installing.real.to_string_lossy()),
        kept = quoted(&installing.kept.to_string_lossy()),
        first = first.join(" "),
    );
    let path = installing.owner.bin().join(installing.client.name());
    let written = stuck("the client is not installed for the stand-in owner");
    std::fs::write(&path, text).map_err(&written)?;
    owner::private(&path).map_err(&written)
}

/// A shell's words that run `program` in `folder` with `env` alone as its environment.
fn in_environment(
    folder: &Path,
    env: impl IntoIterator<Item = (impl AsRef<str>, impl AsRef<str>)>,
    program: impl IntoIterator<Item = OsString>,
) -> String {
    let env: String = env
        .into_iter()
        .map(|(key, value)| {
            let word = format!("{}={}", key.as_ref(), value.as_ref());
            format!(" \\\n  {}", quoted(&word))
        })
        .collect();
    let program: String = program
        .into_iter()
        .map(|word| format!(" \\\n  {}", quoted(&word.to_string_lossy())))
        .collect();
    format!(
        "cd {} || exit\nexec env -i{env}{program}\n",
        quoted(&folder.to_string_lossy())
    )
}

/// `text` as one word for `sh`.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// What `tmux` printed on the server of `terminals`, or `None` where it failed.
pub(crate) fn tmux(terminals: &Terminals, arguments: &[&str]) -> Option<String> {
    let out = Command::new("tmux")
        .args(["-u", "-L", terminals.server()])
        .args(arguments)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The installed client, which must be at the version that the game admits.
fn installed(check: &Check, client: Client, dialect: &dyn Dialect) -> Result<PathBuf, Stuck> {
    let title = client.title();
    let program = on_path(client.name()).ok_or_else(|| format!("{title} is not installed"))?;
    let out = Command::new(&program)
        .arg("--version")
        .output()
        .map_err(stuck(&format!("{title} does not run")))?;
    let printed = String::from_utf8_lossy(&out.stdout);
    let admitted = check.game.pin(client).version;
    if dialect.version(&printed) != Some(admitted) {
        return Err(format!(
            "the game admits {title} {admitted}; {} is installed",
            printed.trim()
        ));
    }
    program
        .canonicalize()
        .map_err(stuck(&format!("{title} is not found")))
}

pub(crate) fn on_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(program))
        .find(|candidate| candidate.is_file())
}

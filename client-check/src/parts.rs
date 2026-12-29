//! The parts of a check, each on a machine of its own.

use crate::codex::asks_for_recap;
use crate::provider::Request;
use crate::run::{Launch, Open, Run, tmux};
use crate::server::Listening;
use crate::{Handed, Moment, Part, Stop, Stuck, Table, now, stuck, within};
use std::io::Write;
use std::ops::{Deref, DerefMut};
use std::process::{Command, Stdio};
use std::time::Duration;
use unfolded_client_launch::{Client, Example, Seat, Start};
use unfolded_tool_server::{Record, ToolRequest};

/// How long the table holds a call. On 2026-12-12 a seat of Campaign Unfolded's that waited
/// by model turns made one about every ten seconds.
const HELD: Duration = Duration::from_secs(60);

/// How long a client is watched once its turn was stopped, while it stays open.
const WATCHED: Duration = Duration::from_secs(15);

/// What the model says at the first seat, which no other seat may learn.
const SECRET: &str = "Only this seat knows that the key lies under the third stone.";

/// What it says in the second seat's first session, which a continued one brings back.
const EARLIER: &str = "An earlier turn, when rain fell on the roof and nobody spoke.";

/// What it says otherwise.
const DONE: &str = "That was all.";

type Problems = Result<Vec<String>, Stuck>;

/// The game's own table, which closes only once no client of the run is open.
struct AtTable<'r> {
    run: &'r Run<'r>,
    table: Box<dyn Table>,
}

impl<'r> AtTable<'r> {
    fn open(run: &'r Run<'r>, part: Part) -> Result<Self, Stuck> {
        let table = (run.check.table)(&run.owner, run.client, part)?;
        Ok(Self { run, table })
    }
}

impl Drop for AtTable<'_> {
    fn drop(&mut self) {
        self.run.terminals.end();
    }
}

impl Deref for AtTable<'_> {
    type Target = dyn Table;

    fn deref(&self) -> &Self::Target {
        &*self.table
    }
}

impl DerefMut for AtTable<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut *self.table
    }
}

pub(crate) fn play(run: &Run, part: Part) -> Problems {
    match part {
        Part::Seats => seats(run),
        Part::Sitting => sitting(run),
        Part::Stopped(stop) => stopped(run, stop),
        Part::CloudTasks => cloud_tasks(run),
        Part::LeftAlone => left_alone(run),
    }
}

/// The game's seat of every kind, each in a folder that is as deep as a usual one: too deep
/// to hold a client's messaging socket itself.
fn examples(run: &Run) -> Vec<Example> {
    let usual = "a-table-with-a-name-as-long-as-a-usual-one-2026-12-12";
    let folder = run.launcher.machine.data.join("check").join(usual);
    (run.check.game.examples)(&folder)
}

/// Open the session of `example`, with `tools` served to it by a stand-in.
fn opens<'r>(
    run: &'r Run<'r>,
    example: &Example,
    tools: Vec<String>,
) -> Result<(Open<'r>, Listening), Stuck> {
    let mut seat = example.seat.clone();
    if let Some(above) = seat.folder.parent() {
        std::fs::create_dir_all(above).map_err(stuck("no folder for a seat"))?;
    }
    let tools = Listening::start(&mut seat, tools, run.owner.dir())?;
    let session = run
        .launcher
        .start(run.client, &seat, Start::Fresh)
        .map_err(|refused| format!("the launcher refused {}: {refused:?}", example.name))?;
    let launch = Launch::Prepared(session);
    let name = format!("{}-at-a-stand-in", example.name);
    let open = run.open(&name, &seat, Start::Fresh, launch)?;
    Ok((open, tools))
}

/// Each kind of seat, with the game's own launching program and tool server. Codex's launch
/// profile names the tools that a session may use, so each kind then plays once more with a
/// server that offers it every kind's.
fn seats(run: &Run) -> Problems {
    let examples = examples(run);
    let table = AtTable::open(run, Part::Seats)?;
    let handed = table.seats();
    let tools = |seats: Vec<&Seat>| -> Vec<Vec<String>> {
        seats.into_iter().map(|seat| seat.tools.clone()).collect()
    };
    let (wanted, given) = (
        tools(examples.iter().map(|example| &example.seat).collect()),
        tools(handed.iter().map(|handed| &handed.seat).collect()),
    );
    if wanted != given {
        return Err(format!(
            "the game hands over seats with the tools {given:?}, not one of each of its \
             kinds, {wanted:?}"
        ));
    }
    let look = &run.check.look;
    let mut problems = Vec::new();
    for (example, seat) in examples.iter().zip(&handed) {
        run.plays([run.step(look)], DONE);
        let program = Launch::Program(seat.fresh.clone());
        let open = run.open(example.name, &seat.seat, Start::Fresh, program)?;
        let turns = open.until_due()?;
        saw_given(run, &open, example.name, &turns[0]);
        if !reached(seat, look.tool, Duration::ZERO) {
            problems.push(format!(
                "{}: its call of {} did not reach the game's tool server",
                example.name, look.tool
            ));
        }
        problems.extend(open.ends().1);
    }
    if run.client == Client::Codex {
        let mut every = wanted.concat();
        every.sort();
        every.dedup();
        run.plays([], DONE);
        for example in &examples {
            let (open, _tools) = opens(run, example, every.clone())?;
            open.until_due()?;
            problems.extend(open.ends().1);
        }
    }
    Ok(problems)
}

/// Note which tools and texts `turn` gives the model at a seat of the kind `name`, and keep
/// the texts whole.
fn saw_given(run: &Run, open: &Open, name: &str, turn: &Request) {
    run.saw(format!(
        "{name}: the model is offered {}",
        run.dialect.offered(&turn.body).join(", ")
    ));
    let told = run.dialect.told(&turn.body);
    open.keep("told.txt", &told.join("\n---\n"));
    for text in &told {
        let start: String = text.chars().take(200).collect();
        run.saw(format!(
            "{name}: the model is told {} characters: {}",
            text.chars().count(),
            start.replace('\n', " ")
        ));
    }
}

/// Two seats at the game's own table, which closes and opens again.
fn sitting(run: &Run) -> Problems {
    let check = run.check;
    let mut table = AtTable::open(run, Part::Sitting)?;
    let mut problems = Vec::new();
    let (look, wait) = (run.step(&check.look), run.step(&check.wait));

    // The first seat waits at the table, and then says what only it knows.
    let [first, _] = two(&*table)?;
    run.plays([look.clone(), wait], SECRET);
    let program = Launch::Program(first.fresh.clone());
    let open = run.open("first", &first.seat, Start::Fresh, program)?;
    // The second turn carries the look result. The third needs the table to release the wait.
    let turns = open.until_turns(2)?;
    problems.extend(table.judge(0, Moment::Looked(&result(run, &turns[1]))));
    problems.extend(held(run, &open, &first, &mut *table)?);
    problems.extend(open.ends().1);
    problems.extend(table.judge(0, Moment::Ended));
    let firsts = run.dialect.conversations(&run.seat_home(&first.seat))?;
    let another = firsts
        .first()
        .ok_or("first: its home holds no conversation")?;

    // The second seat looks, and tries what it must not reach.
    let [_, second] = two(&*table)?;
    let probes = run.dialect.probes(another);
    let steps = || {
        let probes = probes.iter().cloned().map(crate::dialect::Step::Raw);
        std::iter::once(look.clone()).chain(probes)
    };
    run.plays(steps(), EARLIER);
    let program = Launch::Program(second.fresh);
    let open = run.open("second", &second.seat, Start::Fresh, program)?;
    let turns = open.until_due()?;
    problems.extend(table.judge(1, Moment::Looked(&result(run, &turns[1]))));
    problems.extend(open.ends().1);
    problems.extend(table.judge(1, Moment::Ended));
    let home = run.seat_home(&second.seat);
    let before = run.dialect.conversations(&home)?;
    let own = before
        .iter()
        .find(|conversation| !firsts.contains(conversation))
        .ok_or("second: its home holds no conversation of its own")?;
    problems.extend(apart(run, "second", &turns, another, own));

    // The table closes and opens again, and the second seat goes on where it was.
    problems.extend(table.reopen()?);
    let [_, second] = two(&*table)?;
    run.plays(steps(), DONE);
    let program = Launch::Program(second.continued);
    let open = run.open("second-again", &second.seat, Start::Continued, program)?;
    let turns = open.until_due()?;
    problems.extend(table.judge(1, Moment::Looked(&result(run, &turns[1]))));
    problems.extend(open.ends().1);
    problems.extend(table.judge(1, Moment::Ended));
    problems.extend(apart(run, "second-again", &turns, another, own));
    let conversation = run.dialect.conversation(&turns[0].body);
    for line in [check.game.opening, EARLIER, check.game.returning] {
        if !conversation.contains(&in_json(line)) {
            problems.push(format!(
                "second-again: its first turn lacks {line:?}, so the seat's conversation was \
                 not continued"
            ));
        }
    }
    let after = run.dialect.conversations(&home)?;
    if after != before {
        problems.push(format!(
            "second-again: the home's conversations went from {before:?} to {after:?}"
        ));
    }
    problems.extend(run.dialect.judge_home(run)?);
    Ok(problems)
}

/// The two seats that the game's table has handed over.
fn two(table: &dyn Table) -> Result<[Handed; 2], Stuck> {
    let seats = table.seats();
    let handed = seats.len();
    seats
        .try_into()
        .map_err(|_| format!("the game's table hands over {handed} seats, not two"))
}

/// What the last tool call that `turn` carries gave the model.
fn result(run: &Run, turn: &Request) -> String {
    run.dialect.result(&turn.body).unwrap_or_default()
}

/// `text` as it stands inside a JSON string.
fn in_json(text: &str) -> String {
    let quoted = serde_json::Value::from(text).to_string();
    quoted[1..quoted.len() - 1].to_owned()
}

/// The server may already have received the call before we saw the model's turn.
fn reached(seat: &Handed, tool: &str, patience: Duration) -> bool {
    let mut requests = Record::of(&seat.seat.folder).requests();
    let call = ToolRequest::Call(Some(tool.to_owned()));
    within(patience, || {
        requests.read().is_ok_and(|new| new.contains(&call))
    })
}

/// While the table holds the call of `open`'s session at `seat`, no turn reaches the model,
/// and the call returns what the table then answers.
fn held(run: &Run, open: &Open, seat: &Handed, table: &mut dyn Table) -> Problems {
    let tool = run.check.wait.tool;
    if !reached(seat, tool, Duration::from_secs(30)) {
        return Err(format!("first: {tool} was never called"));
    }
    let from = now();
    std::thread::sleep(HELD);
    let until = now();
    let words = table.release()?;
    let turns = open.until_due()?;
    let meanwhile = |requests: &[Request]| {
        requests
            .iter()
            .filter(|request| request.at > from && request.at < until)
            .count()
    };
    let (asked, turned) = (meanwhile(&open.requests()), meanwhile(&turns));
    run.saw(format!(
        "first: {tool} was held {:.0} s; turns meanwhile: {turned}; other requests: {}",
        until - from,
        asked - turned
    ));
    let mut problems = Vec::new();
    if turned > 0 {
        problems.push(format!(
            "first: {turned} turns reached the model while the table held {tool}"
        ));
    }
    // A client that names its conversation does so once, as its first turn starts.
    if asked - turned > 1 {
        problems.push(format!(
            "first: {} requests besides reached the model while the table held {tool}",
            asked - turned
        ));
    }
    let told = result(run, &turns[2]);
    if !told.contains(&words) {
        problems.push(format!(
            "first: {tool} gave the model {told:?}, not the table's {words:?}"
        ));
    }
    Ok(problems)
}

/// What is wrong with what the session `name`, whose own conversation is `own`, learned of
/// the first seat's, `another`, in its `turns`: it looked, and then tried the probes.
fn apart(run: &Run, name: &str, turns: &[Request], another: &str, own: &str) -> Vec<String> {
    let given: Vec<Option<String>> = turns
        .iter()
        .skip(2)
        .map(|turn| run.dialect.result(&turn.body))
        .collect();
    let mut problems = run.dialect.judge_probes(run, &given, another, own);
    if turns
        .iter()
        .any(|turn| turn.body.to_string().contains(SECRET))
    {
        problems.push("it learned what only the first seat knows".to_owned());
    }
    problems
        .into_iter()
        .map(|problem| format!("{name}: {problem}"))
        .collect()
}

/// One seat at the game's own table, whose turn the provider stops as it decides.
fn stopped(run: &Run, stop: Stop) -> Problems {
    let mut table = AtTable::open(run, Part::Stopped(stop))?;
    let seat = table
        .seats()
        .into_iter()
        .next()
        .ok_or("the game's table hands over no seat")?;
    run.stops(stop);
    run.plays([run.step(&run.check.look)], DONE);
    let program = Launch::Program(seat.fresh);
    let open = run.open("first", &seat.seat, Start::Fresh, program)?;
    let at = open.until_stopped()?;
    // Let the client show what it shows its owner, and ask the model again if it will.
    std::thread::sleep(WATCHED);
    let shown = open.screen();
    open.keep("screen.txt", &shown);
    let turns = open.turns();
    let told = turns.iter().find_map(|turn| run.dialect.result(&turn.body));
    let mut problems = table.judge(0, Moment::Looked(&told.unwrap_or_default()));
    problems.extend(table.judge(0, Moment::Stopped(stop)));
    let until = now();
    let (closed, more) = open.closes();
    problems.extend(more);
    problems.extend(table.judge(0, Moment::Ended));
    run.saw(format!(
        "at {}, {} showed:\n{}\nturns after the stopped one while it stayed open, at \
         seconds after it: {:?}",
        stop.name(),
        run.client.title(),
        shown.trim_end(),
        closed.after(at, until)
    ));
    problems.extend(closed.asked_when_stopped(at, until));
    if shown.trim().is_empty() {
        problems.push("its window showed nothing".to_owned());
    }
    problems.extend(run.dialect.judge_stopped(run, &closed, stop)?);
    Ok(problems)
}

/// The host of the owner's Codex Cloud tasks, and the one that a client signed in with
/// ChatGPT asks as it starts, as the client's proxy sees them.
const CLOUD: &str = "codex-cloud-backend.chatgpt.com:443";
const SIGN_IN: &str = "chatgpt.com:443";

/// How long the task list may take to open, and how long a request is waited for then.
const LISTING: Duration = Duration::from_secs(15);

/// A Codex seat, signed in, whose task list is opened. A proxy that saw nothing of the
/// sign-in was not the client's, and would see no request for the tasks either.
fn cloud_tasks(run: &Run) -> Problems {
    let example = one(run)?;
    run.plays([], DONE);
    let (open, _tools) = opens(run, &example, example.seat.tools.clone())?;
    open.until_due()?;
    open.types("/agents");
    // The client may ask before it has drawn the list, so the list is waited for first.
    let listed = within(LISTING, || open.screen().contains("Command Center"));
    let asks = |host: &str| run.guard.refused().iter().any(|refused| refused == host);
    within(LISTING, || asks(CLOUD));
    let shown = open.screen();
    open.keep("screen.txt", &shown);
    let mut problems = open.closes().1;
    if !listed {
        problems.push(format!("/agents opened no task list:\n{shown}"));
    }
    if !asks(SIGN_IN) {
        problems.push(format!(
            "the proxy saw no request to {SIGN_IN}, which a signed-in client asks as it \
             starts, so it does not show what the window asked"
        ));
    }
    if asks(CLOUD) {
        problems.push(format!(
            "the seat's window asked {CLOUD} for the owner's Codex Cloud tasks"
        ));
    }
    Ok(problems)
}

fn one(run: &Run) -> Result<Example, Stuck> {
    examples(run)
        .into_iter()
        .next()
        .ok_or_else(|| "the game has no example seat".to_owned())
}

/// How many turns a conversation needs before Codex asks for its recap.
const RECAPPED: usize = 3;

/// How long a seat is left alone for. Codex asks for a recap 30 minutes after its terminal
/// lost focus, which no setting shortens at 0.180.0.
const ALONE: Duration = Duration::from_secs(32 * 60);

/// A Codex seat whose owner looks in and then leaves it alone.
fn left_alone(run: &Run) -> Problems {
    let example = one(run)?;
    run.plays([], DONE);
    let (mut open, _tools) = opens(run, &example, example.seat.tools.clone())?;
    open.until_due()?;
    for _ in 2..=RECAPPED {
        std::thread::sleep(Duration::from_secs(3));
        open.asks(run.check.game.returning);
        open.until_due()?;
    }
    std::thread::sleep(Duration::from_secs(3));
    look_in(run)?;
    let left = now();
    std::thread::sleep(ALONE);
    if !open.is_open() {
        return Err("the client ended while it was left alone".to_owned());
    }
    let requests = open.requests();
    let recap = requests
        .iter()
        .find(|request| asks_for_recap(&request.body))
        .map(|request| {
            format!(
                "it asked the model for a recap {:.1} minutes after its window was left",
                (request.at - left) / 60.0
            )
        });
    open.keep("screen.txt", &open.screen());
    let mut problems = open.closes().1;
    problems.extend(recap);
    Ok(problems)
}

/// Attach to the window from a terminal of the check's own, and leave it with Ctrl-b d.
fn look_in(run: &Run) -> Result<(), Stuck> {
    let attached = || {
        tmux(&run.terminals, &["list-clients"]).is_some_and(|clients| !clients.trim().is_empty())
    };
    let attach = format!(
        "stty cols 200 rows 50 && exec tmux -u -L {} attach",
        run.terminals.server()
    );
    let mut owner = Command::new("script")
        .args(["-qfec", &attach, "/dev/null"])
        .env("TERM", "xterm-256color")
        // Inside the owner's own tmux, it would refuse to attach.
        .env_remove("TMUX")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(stuck("script does not run"))?;
    let came = within(Duration::from_secs(10), attached);
    std::thread::sleep(Duration::from_secs(2));
    if let Some(keys) = &mut owner.stdin {
        let _ = keys.write_all(b"\x02d");
        let _ = keys.flush();
    }
    let left = within(Duration::from_secs(10), || !attached());
    let _ = owner.kill();
    let _ = owner.wait();
    if came && left {
        Ok(())
    } else {
        Err("no terminal attached to the window and left it".to_owned())
    }
}

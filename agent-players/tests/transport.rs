//! Seam: `Seats` over a real `unfolded_agent_transport::Transport` with a stand-in game,
//! exercising client hang-up detection, frame ordering and delivery to the session's next
//! wait (#179).

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use unfolded_agent_players::seats::{Event, Heard, Joining, Pending, Seats, Told, Waiting};
use unfolded_agent_transport::{Protocol, Reply, Transport, Waker};

const RED: &str = "red";
const BLUE: &str = "blue";

struct Words;

impl Protocol for Words {
    fn players(&self) -> &str {
        "Test players"
    }

    fn closed(&self) -> String {
        json!({"status": "closed"}).to_string()
    }
}

struct Position {
    revision: u64,
    turn: &'static str,
    settled: bool,
}

impl Position {
    fn events(&self, seat: &&'static str) -> Option<Event<()>> {
        (*seat == self.turn).then_some(Event::Decision(self.revision))
    }

    fn pending(&self, seat: &'static str) -> Pending {
        if seat == self.turn {
            Pending::Decision(self.revision)
        } else {
            Pending::Nothing
        }
    }
}

fn until(what: &str, mut reached: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !reached() {
        assert!(Instant::now() < deadline, "Timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn send_request(socket: &Path, request: &Value) -> UnixStream {
    let mut stream = UnixStream::connect(socket).unwrap();
    writeln!(stream, "{request}").unwrap();
    stream.flush().unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    stream
}

fn read_answer(stream: UnixStream) -> Value {
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn take_requests(
    seats: &mut Seats<&'static str, &'static str, Reply>,
    transport: &Transport,
    game: &Position,
    now: Instant,
) {
    for incoming in transport.take() {
        let request: Value = serde_json::from_str(&incoming.line).unwrap();
        match request["op"].as_str().unwrap() {
            "join" => {
                let id = seats.claim(&RED, Joining::default(), now).unwrap();
                incoming
                    .reply
                    .send(json!({"status": "joined", "player": id}).to_string());
            }
            "wait" => {
                let id = request["player"].as_str().unwrap();
                let Heard::Seated(&seat) = seats.hear(id, now) else {
                    incoming
                        .reply
                        .send(json!({"status": "refused"}).to_string());
                    continue;
                };
                match seats.wait(id, incoming.reply, None, game.pending(seat), now) {
                    Waiting::Held { replaced } => {
                        if let Some(older) = replaced {
                            older.send(json!({"status": "replaced"}).to_string());
                        }
                    }
                    Waiting::Refused(reply) => {
                        reply.send(json!({"status": "refused"}).to_string());
                    }
                }
            }
            other => panic!("unexpected op {other}"),
        }
    }
}

#[test]
fn hung_up_wait_ends_on_next_frame_and_next_wait_is_told_the_decision() {
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("players.sock");
    let wakes = Arc::new(AtomicUsize::new(0));
    let counted = wakes.clone();
    let waker: Waker = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    let transport = Transport::open(&socket, Words, Some(waker)).unwrap();

    let mut seats: Seats<&'static str, &'static str, Reply> = Seats::new([RED, BLUE]);
    seats.hand_over(&RED);
    let mut game = Position {
        revision: 0,
        turn: BLUE,
        settled: true,
    };
    let now = Instant::now();

    // Join over the real transport.
    let joining = send_request(&socket, &json!({"op": "join"}));
    until("join request", || transport.waiting());
    take_requests(&mut seats, &transport, &game, now);
    let joined = read_answer(joining);
    assert_eq!(joined["status"], "joined");
    let id = joined["player"].as_str().unwrap().to_owned();

    // Start a wait while it is BLUE's turn; the host holds the Reply.
    let dead_client = send_request(&socket, &json!({"op": "wait", "player": id}));
    until("wait request", || transport.waiting());
    take_requests(&mut seats, &transport, &game, now);
    assert!(seats.waits(&id));
    assert!(!seats.due(
        game.revision,
        game.settled,
        Reply::hung_up,
        |_, seat| game.events(seat),
        now,
    ));

    // The client hangs up while its wait is held.
    let wakes_before_hangup = wakes.load(Ordering::SeqCst);
    drop(dead_client);
    until("hang-up wake", || {
        wakes.load(Ordering::SeqCst) > wakes_before_hangup
    });
    assert!(seats.due(
        game.revision,
        game.settled,
        Reply::hung_up,
        |_, seat| game.events(seat),
        now,
    ));

    // RED's decision becomes pending before the frame runs. The frame must end the dead
    // wait first rather than telling it the decision.
    game.revision = 1;
    game.turn = RED;
    let later = now + Duration::from_secs(5);
    let frame = seats.frame(Reply::hung_up, |_, seat| game.events(seat), later);
    assert_eq!(frame.hung_up, [(id.clone(), RED)]);
    assert!(frame.answers.is_empty(), "Dead wait must not be told");
    assert!(!seats.waits(&id));
    assert!(!seats.due(
        game.revision,
        game.settled,
        Reply::hung_up,
        |_, seat| game.events(seat),
        later,
    ));

    // The session's next wait arrives and is told the decision for the first time.
    let next_client = send_request(&socket, &json!({"op": "wait", "player": id}));
    until("next wait request", || transport.waiting());
    take_requests(&mut seats, &transport, &game, later);
    assert!(seats.due(
        game.revision,
        game.settled,
        Reply::hung_up,
        |_, seat| game.events(seat),
        later,
    ));
    let frame = seats.frame(Reply::hung_up, |_, seat| game.events(seat), later);
    assert!(frame.hung_up.is_empty());
    assert_eq!(frame.answers.len(), 1);
    let woken = frame.answers.into_iter().next().unwrap();
    assert_eq!(woken.identity, id);
    assert_eq!(woken.seat, RED);
    assert_eq!(woken.told, Told::Decision { again: false });
    assert_eq!(woken.following, None);
    woken.reply.send(
        json!({
            "status": "decision",
            "revision": game.revision,
            "again": false,
        })
        .to_string(),
    );

    let answer = read_answer(next_client);
    assert_eq!(
        answer,
        json!({"status": "decision", "revision": 1, "again": false})
    );

    let _ = seats.close("done");
    transport.close();
}

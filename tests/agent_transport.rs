//! The table's paths to the agent transport. The transport, its socket's claim and their
//! tests live in `unfolded-agent-transport` (#169); games name them through these paths,
//! so each must be the package's own item, not a copy.
#![cfg(feature = "seat")]

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use unfolded_tabletop::{
    agent_transport::{Incoming, Protocol, Reply, Transport, Unopened, Waker, window_waker},
    seat::socket::{Listener, Unclaimable, Unclaimed},
};

/// A game that answers nothing itself.
struct Game;

impl Protocol for Game {
    fn players(&self) -> &str {
        "Test players"
    }

    fn closed(&self) -> String {
        "closed".into()
    }
}

#[test]
fn the_tables_paths_name_the_transports_own_items() {
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("players.sock");
    let waker: Waker = Arc::new(|| {});
    // A protocol of the table's path opens the package's transport, which is the
    // table's transport.
    let transport: Transport =
        unfolded_agent_transport::Transport::open(&socket, Game, Some(waker)).unwrap();

    // The seat's listener refuses the transport's path with the package's refusal.
    let refused: unfolded_agent_transport::socket::Unclaimed =
        Listener::claim(&socket).err().unwrap();
    assert!(
        matches!(refused.cause(), Unclaimable::Answered),
        "{refused}"
    );
    let refused: unfolded_agent_transport::Unopened =
        Transport::open(&socket, Game, None).err().unwrap();
    let Unopened::Unclaimed(unclaimed) = &refused else {
        panic!("{refused}");
    };
    let unclaimed: &Unclaimed = unclaimed;
    assert!(matches!(
        unclaimed.cause(),
        unfolded_agent_transport::socket::Unclaimable::Answered
    ));

    let client = UnixStream::connect(&socket).unwrap();
    writeln!(&client, "look").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut taken: Vec<unfolded_agent_transport::Incoming> = transport.take();
    while taken.is_empty() {
        assert!(Instant::now() < deadline, "the request never arrived");
        thread::sleep(Duration::from_millis(2));
        taken = transport.take();
    }
    let Incoming { line, reply } = taken.remove(0);
    let reply: unfolded_agent_transport::Reply = reply;
    let send: fn(Reply, String) = unfolded_agent_transport::Reply::send;
    send(reply, format!("seen {line}"));
    let mut answer = String::new();
    BufReader::new(&client).read_line(&mut answer).unwrap();
    assert_eq!(answer, "seen look\n");
}

#[test]
fn the_seats_listener_keeps_its_path_while_it_lives() {
    let directory = tempfile::tempdir().unwrap();
    let socket = directory.path().join("seat.sock");
    let listener = Listener::claim(&socket).unwrap();
    let client = UnixStream::connect(&socket).unwrap();
    listener.unix_listener().accept().unwrap();
    drop(client);
    assert!(
        socket.exists(),
        "the path stays claimed while its listener lives"
    );
    drop(listener);
    assert!(!socket.exists(), "the path goes with its listener");
}

#[test]
fn a_table_without_a_window_has_no_window_to_wake() {
    assert!(window_waker(&bevy::prelude::World::new()).is_none());
}

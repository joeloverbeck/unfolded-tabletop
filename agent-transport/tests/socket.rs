//! Seam: claiming a socket path on the real filesystem. The refusals and their default
//! wording, the replaced leftover and the game's own loop on a claimed path moved here
//! unchanged from `unfolded-tabletop`'s `tests/seat.rs` (#39, #169). A path handed to
//! another listener is the held seat's launch: the launcher claims the path and the seat
//! it starts takes the socket over (`unfolded_tabletop::seat::socket`).

use std::{
    fs::Permissions,
    io::{BufRead, BufReader, ErrorKind, Write},
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
};
use unfolded_agent_transport::socket::{Listener, Unclaimable};

#[test]
fn a_socket_path_is_claimed_only_where_no_seat_answers() {
    let scratch = tempfile::tempdir().unwrap();
    let scratch = scratch.path();

    // Each refusal names its cause as data and keeps the path it concerns; its
    // text is the seat's default wording, which a game may replace.
    let long = scratch.join("s".repeat(120));
    let refused = Listener::claim(&long).err().unwrap();
    assert!(matches!(refused.cause(), Unclaimable::TooLong), "{refused}");
    assert_eq!(refused.path(), long);
    assert_eq!(
        refused.to_string(),
        format!(
            "Cannot listen on {}: a local socket path holds at most 107 bytes; choose a shorter one",
            long.display()
        )
    );

    let file = scratch.join("not-a-socket");
    std::fs::write(&file, "kept").unwrap();
    let refused = Listener::claim(&file).err().unwrap();
    assert!(
        matches!(refused.cause(), Unclaimable::NotSocket),
        "{refused}"
    );
    assert_eq!(
        refused.to_string(),
        format!(
            "Cannot listen on {}: the path exists and is not a socket; it was left unchanged",
            file.display()
        )
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");

    // A directory its owner may write and search but not read can hold the socket,
    // but cannot be opened to take turns in it.
    let unreadable = scratch.join("unreadable");
    std::fs::create_dir(&unreadable).unwrap();
    std::fs::set_permissions(&unreadable, Permissions::from_mode(0o300)).unwrap();
    let refused = Listener::claim(&unreadable.join("s")).err().unwrap();
    std::fs::set_permissions(&unreadable, Permissions::from_mode(0o700)).unwrap();
    assert!(
        matches!(refused.cause(), Unclaimable::Unlocked(cause) if cause.kind() == std::io::ErrorKind::PermissionDenied),
        "{refused}"
    );
    assert!(
        refused
            .to_string()
            .contains(": cannot lock its directory: "),
        "{refused}"
    );
    assert_eq!(std::fs::read_dir(&unreadable).unwrap().count(), 0);

    let socket = scratch.join("seat.sock");
    let answering = Listener::claim(&socket).unwrap();
    let refused = Listener::claim(&socket).err().unwrap();
    assert!(
        matches!(refused.cause(), Unclaimable::Answered),
        "{refused}"
    );
    assert_eq!(
        refused.to_string(),
        format!(
            "Cannot listen on {}: an agent seat already answers there and was left untouched; quit that seat or choose another path",
            socket.display()
        )
    );
    drop(answering);
    assert!(!socket.exists(), "a listener that ends removes its socket");

    // A crashed seat leaves its socket file, where nothing answers: it is replaced.
    let leftover = scratch.join("leftover.sock");
    drop(UnixListener::bind(&leftover).unwrap());
    assert!(leftover.exists());
    let replaced = Listener::claim(&leftover).unwrap();
    assert!(UnixStream::connect(&leftover).is_ok());
    drop(replaced);
}

#[test]
fn a_claimed_path_answers_a_protocol_of_the_games_own_until_its_listener_drops() {
    let scratch = tempfile::tempdir().unwrap();
    let socket = scratch.path().join("own.sock");
    let listener = Listener::claim(&socket).unwrap();
    assert_eq!(listener.path(), socket);

    // The game's own loop, on a thread of its own instead of the seat's serving loop.
    let host = std::thread::spawn(move || {
        let (stream, _) = listener.unix_listener().accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        writeln!(&stream, "heard {}", line.trim_end()).unwrap();
        listener
    });
    let mut stream = UnixStream::connect(&socket).unwrap();
    writeln!(stream, "hello").unwrap();
    let mut answer = String::new();
    BufReader::new(&stream).read_line(&mut answer).unwrap();
    let listener = host.join().unwrap();

    assert_eq!(answer, "heard hello\n");
    assert!(
        socket.exists(),
        "the path stays claimed while its listener lives"
    );
    drop(listener);
    assert!(!socket.exists(), "the path goes with its listener");
}

#[test]
fn a_path_replaced_since_its_claim_is_left_to_what_replaced_it() {
    let scratch = tempfile::tempdir().unwrap();
    let socket = scratch.path().join("replaced.sock");
    let listener = Listener::claim(&socket).unwrap();
    std::fs::remove_file(&socket).unwrap();
    let other = UnixListener::bind(&socket).unwrap();

    drop(listener);

    assert!(
        UnixStream::connect(&socket).is_ok(),
        "the socket that replaced it still answers"
    );
    drop(other);
}

#[test]
fn a_claimed_path_handed_to_another_listener_stays_until_that_one_ends() {
    let scratch = tempfile::tempdir().unwrap();
    let socket = scratch.path().join("handed.sock");
    let claimed = Listener::claim(&socket).unwrap();
    // As a launcher hands its socket to the process it starts, as standard input.
    let handed = claimed.unix_listener().try_clone().unwrap();

    claimed.disown();
    assert!(
        socket.exists(),
        "the claimer gives the path up and leaves it"
    );
    let adopted = Listener::adopt(handed, &socket).unwrap();
    assert_eq!(adopted.path(), socket);
    let client = UnixStream::connect(&socket).unwrap();
    adopted.unix_listener().accept().unwrap();
    drop(client);
    assert!(socket.exists());

    drop(adopted);
    assert!(
        !socket.exists(),
        "the listener that took it over removes it"
    );
}

#[test]
fn only_a_socket_path_is_taken_over() {
    let scratch = tempfile::tempdir().unwrap();
    let listening = UnixListener::bind(scratch.path().join("listening.sock")).unwrap();

    let file = scratch.path().join("not-a-socket");
    std::fs::write(&file, "kept").unwrap();
    let refused = Listener::adopt(listening.try_clone().unwrap(), &file)
        .err()
        .unwrap();
    assert_eq!(refused.to_string(), "the path is not a socket");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");

    let missing = Listener::adopt(listening, &scratch.path().join("missing.sock"))
        .err()
        .unwrap();
    assert_eq!(missing.kind(), ErrorKind::NotFound);
}

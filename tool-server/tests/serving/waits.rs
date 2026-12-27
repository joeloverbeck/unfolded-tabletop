//! Calls that the table holds: beside others, cancelled, and as the client or the table
//! ends the session.

use crate::support::{A_WHILE, quiz};
use crate::tools::{Session, session};
use serde_json::json;
use std::net::Shutdown;
use std::thread;

#[test]
fn a_call_stays_open_until_the_table_answers_it_while_the_others_go_on() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let Session { mut client, .. } = session(&table, &credential, &seat);

    let guess = client.starts_call("guess", &json!({"word": "wood"}));
    table.until("red waits", |master| master.waits("red"));
    let looked = client.calls("look", &json!({}));
    let pinged = client.asks("ping", &json!({}));
    let still_open = table.master().waits("red");
    table.says("red", "No. Try again.");
    let heard = client.told(guess);

    assert_eq!(looked, ("What barks, red?".to_owned(), false));
    assert_eq!(pinged["result"], json!({}));
    assert!(still_open);
    assert_eq!(
        heard,
        ("You guessed wood. No. Try again.".to_owned(), false)
    );
}

#[test]
fn a_cancelled_call_is_over_at_once_and_the_table_learns_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let Session {
        mut client,
        serving,
    } = session(&table, &credential, &seat);

    let cancelled = client.starts_call("listen", &json!({}));
    table.until("red waits", |master| master.waits("red"));
    client.cancels(404);
    client.cancels(cancelled);
    table.until_logged("red hung up");
    table.says("red", "It is a tree.");
    let heard = client.calls("listen", &json!({}));

    assert_eq!(heard, ("It is a tree.".to_owned(), false));
    client.writes.shutdown(Shutdown::Write).unwrap();
    assert_eq!(client.reads(), None, "nothing answers the cancelled call");
    serving.join().unwrap().unwrap();
}

#[test]
fn a_request_id_that_a_held_call_still_uses_is_refused_and_the_call_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let Session { mut client, .. } = session(&table, &credential, &seat);

    let open = client.starts_call("listen", &json!({}));
    table.until("red waits", |master| master.waits("red"));
    client.sends(
        &json!({"id": open, "method": "tools/call", "params": {"name": "listen"}}).to_string(),
    );
    let refused = client.answer(open);
    table.says("red", "It is a tree.");

    assert_eq!(
        refused["error"],
        json!({"code": -32600, "message": "Invalid request"})
    );
    assert_eq!(client.told(open), ("It is a tree.".to_owned(), false));
}

/// MCP rules it out, and a client that does it still gets the new call's answer.
#[test]
fn a_request_id_used_again_after_its_call_was_cancelled_is_the_new_calls() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let Session { mut client, .. } = session(&table, &credential, &seat);
    let listen = |id: u64| {
        json!({"id": id, "method": "tools/call", "params": {"name": "listen"}}).to_string()
    };

    client.sends(&listen(7));
    table.until("red waits", |master| master.waits("red"));
    client.cancels(7);
    client.sends(&listen(7));
    thread::sleep(A_WHILE);
    table.says("red", "It is a tree.");

    assert_eq!(client.told(7), ("It is a tree.".to_owned(), false));
}

#[test]
fn what_was_asked_before_the_input_closed_is_still_answered() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let mut session = session(&table, &credential, &seat);

    let first = session.client.starts_call("look", &json!({}));
    let second = session.client.starts_call("look", &json!({}));
    session.client.writes.shutdown(Shutdown::Write).unwrap();

    for id in [first, second] {
        assert_eq!(
            session.client.told(id),
            ("What barks, red?".to_owned(), false)
        );
    }
    session.serving.join().unwrap().unwrap();
    table.until_logged("red left");
}

/// Cut off, the join would leave a seat held by a session that nobody can name.
#[test]
fn a_call_cancelled_while_the_seat_is_being_taken_leaves_the_seat_to_the_session() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let mut session = session(&table, &credential, &seat);

    table.master().away = true;
    let cancelled = session.client.starts_call("listen", &json!({}));
    session.client.cancels(cancelled);
    assert_eq!(session.client.asks("ping", &json!({}))["result"], json!({}));
    thread::sleep(A_WHILE);
    table.master().away = false;
    let looked = session.client.calls("look", &json!({}));

    assert_eq!(looked, ("What barks, red?".to_owned(), false));
    assert!(
        !table
            .master()
            .log
            .iter()
            .any(|line| line.starts_with("listen")),
        "{:?}",
        table.master().log
    );
}

#[test]
fn a_client_that_closes_its_servers_input_leaves_the_seat_and_its_wait_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let mut first = session(&table, &credential, &seat);
    first.client.starts_call("listen", &json!({}));
    table.until("red waits", |master| master.waits("red"));

    first.client.writes.shutdown(Shutdown::Write).unwrap();
    first.serving.join().unwrap().unwrap();
    thread::sleep(A_WHILE);

    // The table heard that the session left while it still waited, and never that a wait
    // of a session still at the table hung up.
    let log = table.master().log.clone();
    assert_eq!(log.last().unwrap(), "red left while waiting", "{log:?}");
    assert_eq!(first.client.reads(), None);
    let mut second = session(&table, &credential, &seat);
    assert_eq!(
        second.client.calls("look", &json!({})),
        ("What barks, red?".to_owned(), false)
    );
}

#[test]
fn a_session_that_has_been_replaced_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let (table, credential, seat) = quiz(&folder);
    let mut outgoing = session(&table, &credential, &seat);
    let open = outgoing.client.starts_call("listen", &json!({}));
    table.until("red waits", |master| master.waits("red"));

    let next = table.hands_over("red");
    let mut incoming = session(&table, &next, &folder.path().join("red-2"));
    let played = incoming.client.calls("look", &json!({}));

    let refused = ("Somebody else sits there now.".to_owned(), true);
    assert_eq!(outgoing.client.told(open), refused);
    assert_eq!(outgoing.client.calls("look", &json!({})), refused);
    let guessed = outgoing.client.calls("guess", &json!({"word": "dog"}));
    assert_eq!(guessed, refused);
    let mut restarted = session(&table, &credential, &seat);
    assert_eq!(restarted.client.calls("look", &json!({})), refused);
    assert_eq!(played, ("What barks, red?".to_owned(), false));
    outgoing.client.writes.shutdown(Shutdown::Write).unwrap();
    outgoing.serving.join().unwrap().unwrap();
    assert_eq!(incoming.client.calls("look", &json!({})), played);
}

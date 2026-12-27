//! What a session is offered and what its calls are answered.

use crate::support::{Client, PATIENCE, Table, server};
use serde_json::json;
use std::os::unix::net::UnixStream;
use std::thread::{self, JoinHandle};
use unfolded_tool_server::Unserved;

/// A client's session on a server of its own, and that server.
pub struct Session {
    pub client: Client<UnixStream, UnixStream>,
    pub serving: JoinHandle<Result<(), Unserved>>,
}

/// Start the seat server of the player handed `credential`, in this process.
pub fn session(table: &Table, credential: &str, folder: &std::path::Path) -> Session {
    let server = server(&table.socket, credential, folder);
    let (near, far) = UnixStream::pair().unwrap();
    near.set_read_timeout(Some(PATIENCE)).unwrap();
    let (input, output) = (far.try_clone().unwrap(), far);
    Session {
        client: Client::new(near.try_clone().unwrap(), near),
        serving: thread::spawn(move || server.serve(input, output)),
    }
}

/// The lines are those that Campaign Unfolded's server writes at `1842ca1`, with this
/// game's words in them.
#[test]
fn a_session_is_offered_the_games_tools_in_the_games_words() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let mut session = session(&table, &credential, &folder.path().join("red-1"));
    let client = &mut session.client;

    client.sends(
        r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
    );
    let welcomed = client.reads().unwrap();
    client.sends(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    client.sends(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#);
    let listed = client.reads().unwrap();

    assert_eq!(
        welcomed,
        r#"{"id":"a","jsonrpc":"2.0","result":{"capabilities":{"tools":{}},"instructions":"You play a quiz. Look, then guess.","protocolVersion":"2025-06-18","serverInfo":{"name":"quiz","version":"7"}}}"#
    );
    assert_eq!(
        listed,
        r#"{"id":2,"jsonrpc":"2.0","result":{"tools":[{"description":"Read the question.","inputSchema":{"properties":{},"type":"object"},"name":"look"},{"description":"Guess, and hear what comes next.","inputSchema":{"properties":{"word":{"type":"string"}},"required":["word"],"type":"object"},"name":"guess"},{"description":"Hear what comes next.","inputSchema":{"properties":{},"type":"object"},"name":"listen"}]}}"#
    );
    assert_eq!(
        client.asks("initialize", &json!({"protocolVersion": "1999-01-01"}))["result"]["protocolVersion"],
        "2025-11-25"
    );
}

#[test]
fn a_call_is_asked_of_the_table_as_the_session_and_answered_in_the_games_words() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let Session { mut client, .. } = session(&table, &credential, &folder.path().join("red-1"));

    let wrong = client.calls("guess", &json!({"words": ["a", "dog"]}));
    let asked_for_a_wrong_call = table.master().log.len();
    let looked = client.calls("look", &json!({"identity": "blue", "seat": "blue"}));
    let again = client.calls("look", &json!(null));

    assert_eq!(wrong, ("A guess is one word.".to_owned(), true));
    assert_eq!(asked_for_a_wrong_call, 0);
    assert_eq!(looked, ("What barks, red?".to_owned(), false));
    assert_eq!(again, looked);
    let log = table.master().log.clone();
    let identity = log[1].strip_prefix("look ").unwrap();
    assert_eq!(
        log,
        [
            format!("join {credential}"),
            format!("look {identity}"),
            format!("look {identity}"),
        ]
    );
}

#[test]
fn a_seat_that_cannot_be_taken_is_refused_in_the_tables_words_until_it_can() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let mut first = session(&table, &credential, &folder.path().join("red-1"));
    let mut second = session(&table, &credential, &folder.path().join("red-2"));
    first.client.calls("look", &json!({}));

    let held = second.client.calls("look", &json!({}));
    drop(first.client);
    table.until_logged("red left");
    let free = second.client.calls("look", &json!({}));

    assert_eq!(held, ("That seat is taken.".to_owned(), true));
    assert_eq!(free, ("What barks, red?".to_owned(), false));
}

#[test]
fn a_table_that_no_longer_knows_the_session_is_joined_again_and_asked_once_more() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let Session { mut client, .. } = session(&table, &credential, &folder.path().join("red-1"));
    client.calls("look", &json!({}));

    table.forgets_its_sessions();
    let looked = client.calls("look", &json!({}));

    assert_eq!(looked, ("What barks, red?".to_owned(), false));
    let verbs: Vec<String> = table
        .master()
        .log
        .iter()
        .map(|line| line.split(' ').next().unwrap().to_owned())
        .collect();
    assert_eq!(verbs, ["join", "look", "look", "join", "look"]);
}

#[test]
fn a_table_that_is_gone_is_told_in_the_games_words() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let Session { mut client, .. } = session(&table, &credential, &folder.path().join("red-1"));
    client.calls("look", &json!({}));

    drop(table);

    let gone = ("The quiz is over.".to_owned(), true);
    assert_eq!(client.calls("look", &json!({})), gone);
    assert_eq!(client.calls("listen", &json!({})), gone);
}

/// The codes are JSON-RPC 2.0's, and the texts Campaign Unfolded's at `1842ca1`. A client
/// that also speaks a later MCP asks for `server/discover` first, and takes any error for
/// this server's `initialize` (MCP 2026-07-28, stdio, "Backward Compatibility").
#[test]
fn a_message_that_is_no_call_of_the_seats_gets_json_rpcs_own_answer() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let Session { mut client, .. } = session(&table, &credential, &folder.path().join("red-1"));

    for (sent, answered) in [
        (
            "not json",
            r#"{"error":{"code":-32700,"message":"Parse error"},"id":null,"jsonrpc":"2.0"}"#,
        ),
        (
            r#"[{"id":1,"method":"ping"}]"#,
            r#"{"error":{"code":-32600,"message":"Invalid request"},"id":null,"jsonrpc":"2.0"}"#,
        ),
        (
            r#"{"id":1}"#,
            r#"{"error":{"code":-32600,"message":"Invalid request"},"id":1,"jsonrpc":"2.0"}"#,
        ),
        (
            r#"{"id":2,"method":"server/discover"}"#,
            r#"{"error":{"code":-32601,"message":"Method not found"},"id":2,"jsonrpc":"2.0"}"#,
        ),
        (
            r#"{"id":3,"method":"tools/call","params":{"name":"peek"}}"#,
            r#"{"error":{"code":-32602,"message":"Unknown tool: peek"},"id":3,"jsonrpc":"2.0"}"#,
        ),
        (
            r#"{"id":4,"method":"ping"}"#,
            r#"{"id":4,"jsonrpc":"2.0","result":{}}"#,
        ),
    ] {
        // What needs no answer gets none: the next line is the next request's.
        client.sends("");
        client.sends(r#"{"id":9,"result":{}}"#);
        client.sends(r#"{"method":"tools/call","params":{"name":"look"}}"#);
        client.sends(sent);
        assert_eq!(client.reads().unwrap(), answered);
    }
    assert!(table.master().log.is_empty(), "{:?}", table.master().log);
}

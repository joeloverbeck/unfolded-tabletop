//! What a session's record holds as it is served.

use crate::support::{Client, PATIENCE, Table, server};
use crate::tools::session;
use serde_json::{Value, json};
use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use unfolded_tool_server::{Kept, Record, Unserved};

/// A client's side that takes a line only once the record holds it.
struct AfterTheRecord {
    client: UnixStream,
    record: PathBuf,
}

impl Write for AfterTheRecord {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let told: Value = serde_json::from_slice(bytes).expect("a whole message at a time");
        let record = std::fs::read_to_string(&self.record).unwrap();
        let last = record.lines().last().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(last).unwrap(),
            json!({"sent": told})
        );
        self.client.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.client.flush()
    }
}

/// The form is the one that Campaign Unfolded's server keeps at `1842ca1`.
#[test]
fn everything_a_session_asks_and_is_told_is_recorded_before_it_goes_out() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let seat = folder.path().join("seats/red-1");
    let record = folder.path().join("seats/red-1.jsonl");
    let server = server(&table.socket, &credential, &seat);
    let (near, far) = UnixStream::pair().unwrap();
    near.set_read_timeout(Some(PATIENCE)).unwrap();
    let output = AfterTheRecord {
        client: far.try_clone().unwrap(),
        record: record.clone(),
    };
    let before = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let serving = thread::spawn(move || server.serve(far, output));
    let mut client = Client::new(near.try_clone().unwrap(), near);

    client.calls("look", &json!({}));
    let guess = client.starts_call("guess", &json!({"word": "dog"}));
    table.until("red waits", |master| master.waits("red"));
    table.says("red", "\"Yes\", says \u{e9}lise.");
    client.told(guess);
    client.sends("not json");
    client.reads().unwrap();
    client.writes.shutdown(Shutdown::Write).unwrap();
    serving.join().unwrap().unwrap();

    let kept = std::fs::read_to_string(&record).unwrap();
    let (first, rest) = kept.split_once('\n').unwrap();
    let begun = serde_json::from_str::<Value>(first).unwrap()["session"]
        .as_u64()
        .unwrap();
    assert!((before.as_secs()..=before.as_secs() + 60).contains(&begun));
    assert_eq!(
        rest,
        r#"{"received":{"id":1,"jsonrpc":"2.0","method":"tools/call","params":{"arguments":{},"name":"look"}}}
{"sent":{"id":1,"jsonrpc":"2.0","result":{"content":[{"text":"What barks, red?","type":"text"}],"isError":false}}}
{"received":{"id":2,"jsonrpc":"2.0","method":"tools/call","params":{"arguments":{"word":"dog"},"name":"guess"}}}
{"sent":{"id":2,"jsonrpc":"2.0","result":{"content":[{"text":"You guessed dog. \"Yes\", says élise.","type":"text"}],"isError":false}}}
{"received":"not json"}
{"sent":{"error":{"code":-32700,"message":"Parse error"},"id":null,"jsonrpc":"2.0"}}
"#
    );
    assert!(!kept.contains(&credential), "{kept}");
}

#[test]
fn only_the_owner_can_read_a_record_which_lies_outside_the_sessions_folder() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let seat = folder.path().join("seats/red-1");
    let path = folder.path().join("seats/red-1.jsonl");
    let mode = |path: &std::path::Path| path.metadata().unwrap().permissions().mode() & 0o777;
    let play = || {
        let mut session = session(&table, &credential, &seat);
        session.client.calls("look", &json!({}));
        session.client.writes.shutdown(Shutdown::Write).unwrap();
        session.serving.join().unwrap().unwrap();
    };

    play();
    let first = (mode(&path), mode(path.parent().unwrap()));
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    play();

    assert_eq!(Record::of(&seat).path(), path);
    assert_eq!(first, (0o600, 0o700));
    assert_eq!(mode(&path), 0o600);
    assert!(!seat.exists(), "the session's folder is its launcher's");
    let kept = std::fs::read_to_string(&path).unwrap();
    assert_eq!(kept.matches("{\"session\":").count(), 2, "{kept}");
}

#[test]
fn a_session_after_one_whose_last_line_was_torn_is_recorded_on_lines_of_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let seat = folder.path().join("red-1");
    let record = Record::of(&seat);
    std::fs::write(record.path(), "{\"session\":5}\n{\"sent\":{\"id\":1").unwrap();

    let mut session = session(&table, &credential, &seat);
    session.client.sends("hello?");
    session.client.reads().unwrap();

    let kept: Vec<Kept> = record
        .read()
        .unwrap()
        .into_iter()
        .map(|entry| entry.kept)
        .collect();
    assert_eq!(kept[0], Kept::Session { at: 5 });
    assert_eq!(kept[1], Kept::Unreadable("{\"sent\":{\"id\":1".to_owned()));
    assert!(
        matches!(kept[2], Kept::Session { at } if at > 5),
        "{kept:?}"
    );
    assert_eq!(kept[3], Kept::Asked(json!("hello?")));
}

#[test]
fn a_seat_whose_record_cannot_be_kept_is_not_served() {
    let folder = tempfile::tempdir().unwrap();
    let table = Table::open(folder.path());
    let credential = table.hands_over("red");
    let seat = folder.path().join("red-1");
    let path = folder.path().join("red-1.jsonl");
    std::fs::create_dir(&path).unwrap();

    let mut session = session(&table, &credential, &seat);

    let unserved = session.serving.join().unwrap().unwrap_err();
    assert!(
        matches!(&unserved, Unserved::Record { path: named, .. } if *named == path),
        "{unserved:?}"
    );
    assert!(
        unserved
            .to_string()
            .starts_with(&format!("cannot record to {}: ", path.display())),
        "{unserved}"
    );
    assert_eq!(session.client.reads(), None);
}

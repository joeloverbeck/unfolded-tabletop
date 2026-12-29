//! Seam: [`Record`], as a game reads back what a seat's sessions asked and were told.

use serde_json::json;
use std::io::Write;
use unfolded_tool_server::{Kept, Record, ToolRequest};

/// Lines in the form that Campaign Unfolded's own server keeps at `1842ca1`, with one torn
/// as it was written.
const KEPT_THERE: &str = r#"{"session":1766779200}
{"received":{"id":1,"jsonrpc":"2.0","method":"tools/list"}}
{"sent":{"id":1,"jsonrpc":"2.0","result":{"tools":[{"description":"Say \"yes\".","inputSchema":{"type":"object"},"name":"speak"}]}}}
{"received":"hello?"}

{"sent":{"id":2,"jsonrpc":"2.0","result":{"content":[{"text":"Two\nlines","ty
{"session":1766782800}
"#;

#[test]
fn a_record_is_read_back_line_by_line_with_what_its_messages_say() {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::of(&folder.path().join("ilse-1"));
    std::fs::write(folder.path().join("ilse-1.jsonl"), KEPT_THERE).unwrap();

    let entries = record.read().unwrap();

    let found: Vec<(usize, Kept)> = entries
        .iter()
        .map(|entry| (entry.line, entry.kept.clone()))
        .collect();
    let torn = r#"{"sent":{"id":2,"jsonrpc":"2.0","result":{"content":[{"text":"Two\nlines","ty"#;
    assert_eq!(
        found,
        [
            (1, Kept::Session { at: 1_766_779_200 }),
            (
                2,
                Kept::Asked(json!({"id": 1, "jsonrpc": "2.0", "method": "tools/list"}))
            ),
            (
                3,
                Kept::Told(json!({"id": 1, "jsonrpc": "2.0", "result": {"tools": [
                    {"name": "speak", "description": "Say \"yes\".",
                        "inputSchema": {"type": "object"}}]}}))
            ),
            (4, Kept::Asked(json!("hello?"))),
            (6, Kept::Unreadable(torn.to_owned())),
            (7, Kept::Session { at: 1_766_782_800 }),
        ]
    );
    let texts: Vec<Vec<&str>> = entries.iter().map(|entry| entry.kept.texts()).collect();
    assert_eq!(
        texts,
        [
            vec![],
            vec!["2.0", "tools/list"],
            vec!["2.0", "Say \"yes\".", "object", "speak"],
            vec!["hello?"],
            vec![torn],
            vec![],
        ]
    );
}

#[test]
fn a_record_that_is_not_there_is_an_error_and_not_an_empty_one() {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::of(&folder.path().join("ilse-1"));

    let missing = record.read().unwrap_err();

    assert_eq!(missing.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn following_from_the_start_finds_earlier_calls_and_then_only_new_requests() {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::of(&folder.path().join("ilse-1"));
    let mut file = std::fs::File::create(record.path()).unwrap();
    file.write_all(
        br#"{"session":1}
{"received":{"id":1,"method":"tools/call","params":{"name":"look_around"}}}
{"sent":{"method":"tools/call","params":{"name":"look"}}}
{"received":{"id":2,"method":"ping","params":{"name":"look"}}}
{"received":"tools/call look"}
{"received":{"id":3,"method":"tools/list"}}
"#,
    )
    .unwrap();

    let mut requests = record.requests();
    assert_eq!(
        requests.read().unwrap(),
        [
            ToolRequest::Call(Some("look_around".into())),
            ToolRequest::List
        ]
    );
    assert!(requests.read().unwrap().is_empty());

    file.write_all(
        br#"{"received":{"id":4,"method":"tools/call","params":{"name":"look"}}}
"#,
    )
    .unwrap();
    assert_eq!(
        requests.read().unwrap(),
        [ToolRequest::Call(Some("look".into()))]
    );
}

#[test]
fn a_request_counts_once_when_its_line_is_complete() {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::of(&folder.path().join("ilse-1"));
    let mut file = std::fs::File::create(record.path()).unwrap();
    let mut requests = record.requests();
    file.write_all(
        br#"{"received":{"method":"tools/call"
{"received":{"id":1,"method":"tools/list"}}
{"received":{"id":2,"method":"tools/call","params":{"name":"li"#,
    )
    .unwrap();
    assert_eq!(requests.read().unwrap(), [ToolRequest::List]);

    file.write_all(br#"sten"}}}"#).unwrap();
    assert!(requests.read().unwrap().is_empty());
    file.write_all(b"\n").unwrap();
    assert_eq!(
        requests.read().unwrap(),
        [ToolRequest::Call(Some("listen".into()))]
    );
    assert!(requests.read().unwrap().is_empty());
}

#[test]
fn following_from_now_leaves_even_an_unfinished_old_line_behind() {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::of(&folder.path().join("ilse-1"));
    let mut file = std::fs::File::create(record.path()).unwrap();
    file.write_all(
        br#"{"received":{"id":1,"method":"tools/call"}}
{"sent":"#,
    )
    .unwrap();
    let mut requests = record.requests_from_now().unwrap();
    file.write_all(
        br#"{"received":{"id":2,"method":"tools/call"}}
{"received":{"id":3,"method":"tools/list"}}
"#,
    )
    .unwrap();
    assert_eq!(requests.read().unwrap(), [ToolRequest::List]);
}

#[test]
fn a_record_can_first_appear_during_the_wait() {
    let folder = tempfile::tempdir().unwrap();
    let record = Record::of(&folder.path().join("ilse-1"));
    let mut requests = record.requests_from_now().unwrap();
    assert!(requests.read().unwrap().is_empty());
    assert!(!record.path().exists());
    std::fs::write(
        record.path(),
        br#"{"received":{"id":1,"method":"tools/call"}}
"#,
    )
    .unwrap();
    assert_eq!(requests.read().unwrap(), [ToolRequest::Call(None)]);
}

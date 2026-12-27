//! Seam: [`Record`], as a game reads back what a seat's sessions asked and were told.

use serde_json::json;
use unfolded_tool_server::{Kept, Record};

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

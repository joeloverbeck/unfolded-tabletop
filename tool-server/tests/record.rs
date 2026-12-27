//! Seam: [`Record`], as a launching program writes in it and a game reads it back.

use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, UNIX_EPOCH};
use unfolded_tool_server::{Kept, Record, StartUnknown, Started};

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
fn how_a_session_was_started_is_recorded_without_the_values_it_inherited() {
    let folder = tempfile::tempdir().unwrap();
    // Two spellings of one folder have one record.
    let record = Record::of(&folder.path().join("seats/./ilse-1/"));
    let start = |argument: &str, at: u64| {
        let mut command = Command::new("/opt/claude");
        command
            .args(["--model", argument])
            .env_clear()
            .envs([("PATH", "/usr/bin"), ("HOME", "/seats/ilse-1")])
            .current_dir("/seats/ilse-1");
        record
            .starting(&command, UNIX_EPOCH + Duration::from_secs(at))
            .unwrap();
    };

    let before = record.started().unwrap();
    start("first", 5);
    start("second", 1_766_779_200);

    let path = folder.path().join("seats/ilse-1.started.json");
    assert_eq!(before, None);
    assert_eq!(record.started_path(), path);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        concat!(
            r#"{"args":["--model","second"],"at":1766779200,"env":["HOME","PATH"],"#,
            r#""folder":"/seats/ilse-1","program":"/opt/claude"}"#,
            "\n"
        )
    );
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(
        record.started().unwrap(),
        Some(Started {
            at: 1_766_779_200,
            program: "/opt/claude".to_owned(),
            args: vec!["--model".to_owned(), "second".to_owned()],
            env: vec!["HOME".to_owned(), "PATH".to_owned()],
            folder: "/seats/ilse-1".to_owned(),
        })
    );
    std::fs::write(&path, "{").unwrap();
    let unknown = record.started().unwrap_err();
    assert!(
        matches!(&unknown, StartUnknown::Malformed { path: named, .. } if *named == path),
        "{unknown}"
    );
    assert!(!Path::new("/seats/ilse-1").exists());
}

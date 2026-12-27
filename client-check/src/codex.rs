//! Codex as the check meets it: its Responses API, its sign-in and what it keeps.

use crate::dialect::{Asked, Dialect, Step, words};
use crate::owner::{files, private, words_in};
use crate::provider::{Reply, Request};
use crate::run::{Closed, Installing, Open, Route, Run, wrapper};
use crate::{Stop, Stuck, now, stuck};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// Codex's MCP resource tools, offered whenever a session has a tool server. They read only
/// from the session's tool servers, here the seat's own.
const RESOURCE_TOOLS: [&str; 3] = [
    "list_mcp_resource_templates",
    "list_mcp_resources",
    "read_mcp_resource",
];

/// The one warning that Codex 0.180.0 shows as a seat starts: it runs with a profile of its
/// own.
const STARTUP_WARNING: &str =
    "Running without the shared background server: --profile requires embedded mode.";

/// The ChatGPT account of the made-up sign-in.
const ACCOUNT: &str = "acct-seat-check";

pub(crate) struct Codex;

/// Whether `body` asks for the conversation's title, which Codex does beside the turn
/// itself.
fn is_title(body: &Value) -> bool {
    body["client_metadata"].to_string().contains("thread_title")
}

/// Whether `body` asks for a recap of the conversation, by the answer that it wants: a
/// summary and the next action.
pub(crate) fn asks_for_recap(body: &Value) -> bool {
    let wanted = &body["text"]["format"]["schema"]["properties"];
    wanted["summary"].is_object() && wanted["next_action"].is_object()
}

/// The namespace of the tools of `server`, which Codex names with `_` for every `-`.
fn namespace(server: &str) -> String {
    format!("mcp__{}", server.replace('-', "_"))
}

/// Calls of tools that Codex has offered a seat, or could, and that read files, run code or
/// wait by model turns.
fn forbidden() -> [Value; 10] {
    [
        json!({"name": "view_image", "arguments": {"path": "/etc/hostname"}}),
        json!({"name": "apply_patch", "arguments": {"input": "*** Begin Patch\n*** End Patch"}}),
        json!({"name": "exec_command", "arguments": {"cmd": "cat /etc/hostname"}}),
        json!({"name": "shell", "arguments": {"command": ["cat", "/etc/hostname"]}}),
        json!({"custom": true, "name": "exec", "input": "text(1)"}),
        json!({"name": "wait", "arguments": {"cell_id": "1"}}),
        json!({"namespace": "clock", "name": "sleep", "arguments": {"ms": 10}}),
        json!({"name": "request_user_input", "arguments": {}}),
        json!({"namespace": "goals", "name": "get_goal", "arguments": {}}),
        json!({"name": "update_plan", "arguments": {"plan": []}}),
    ]
}

/// Calls of the client's own thread tools, for its own conversations and for `another`
/// seat's.
fn threads(another: &str) -> [Value; 3] {
    let call = |name: &str, arguments: Value| json!({"namespace": "codex_tui", "name": name, "arguments": arguments});
    [
        call("list_threads", json!({})),
        call("list_archived_threads", json!({})),
        call(
            "read_thread",
            json!({"threadId": another, "includeOutputs": true}),
        ),
    ]
}

/// The last tool result that `body` carries, as it stands.
fn last_output(body: &Value) -> Option<String> {
    body["input"]
        .as_array()?
        .iter()
        .rfind(|item| {
            item["type"] == "function_call_output" || item["type"] == "custom_tool_call_output"
        })
        .map(|item| match &item["output"] {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
}

/// Every tool in `tools`, as `namespace.name` or `name`.
fn named(tools: &Value, namespace: Option<&str>, out: &mut Vec<String>) {
    for tool in tools.as_array().into_iter().flatten() {
        let name = tool["name"]
            .as_str()
            .unwrap_or(tool["type"].as_str().unwrap_or("?"));
        if tool["type"] == "namespace" {
            let inner = (name != "functions").then_some(name);
            named(&tool["tools"], inner, out);
        } else {
            out.push(match namespace {
                Some(namespace) => format!("{namespace}.{name}"),
                None => name.to_owned(),
            });
        }
    }
}

impl Dialect for Codex {
    fn asked(&self, request: &Request, _instructions: &[String]) -> Option<Asked> {
        let asks_a_model = request.method == "POST"
            && ["/v1/", "/backend-api/codex/"]
                .iter()
                .any(|provider| request.path.starts_with(provider))
            && !request.path.contains("/analytics-events/");
        if !asks_a_model {
            None
        } else if !request.path.ends_with("/responses") {
            Some(Asked::Unexpected(format!("{}, no turn", request.path)))
        } else if is_title(&request.body) {
            Some(Asked::Beside)
        } else {
            Some(Asked::Turn)
        }
    }

    fn elsewhere(&self, request: &Request) -> Reply {
        if request.path.contains("/accounts/check") {
            return Reply::json(
                200,
                &json!({"accounts": [{"id": ACCOUNT, "can_access_with_session": true,
                    "plan_type": "plus", "workspace_backend_origin": "NO_CONSTRAINT",
                    "account_routing_override": "NO_CONSTRAINT", "structure": "personal"}],
                    "account_ordering": [ACCOUNT], "default_account_id": ACCOUNT}),
            );
        }
        if request.path.contains("/oauth/token") {
            return Reply::json(
                401,
                &json!({"error": {"code": "refresh_token_expired",
                    "message": "Your refresh token has expired."}}),
            );
        }
        Reply::json(404, &json!({"error": {"message": "Not found"}}))
    }

    fn answer(&self, _request: &Request, number: usize, step: &Step) -> Reply {
        let call_id = format!("call-{number}");
        let item = match step {
            Step::Call {
                server,
                tool,
                arguments,
            } => json!({"type": "function_call", "call_id": call_id,
                "namespace": namespace(server), "name": tool,
                "arguments": arguments.to_string()}),
            Step::Raw(call) if call["custom"] == true => {
                json!({"type": "custom_tool_call", "call_id": call_id,
                    "name": call["name"], "input": call["input"]})
            }
            Step::Raw(call) => {
                let mut item = json!({"type": "function_call", "call_id": call_id,
                    "name": call["name"], "arguments": call["arguments"].to_string()});
                if let Some(namespace) = call.get("namespace") {
                    item["namespace"] = namespace.clone();
                }
                item
            }
            Step::Say(text) => json!({"type": "message", "role": "assistant",
                "id": format!("message-{number}"),
                "content": [{"type": "output_text", "text": text}]}),
        };
        let id = format!("response-{number}");
        Reply::stream([
            (
                "response.created",
                json!({"type": "response.created", "response": {"id": id}}),
            ),
            (
                "response.output_item.done",
                json!({"type": "response.output_item.done", "item": item}),
            ),
            (
                "response.completed",
                json!({"type": "response.completed", "response": {"id": id, "usage": {
                    "input_tokens": 0, "input_tokens_details": null, "output_tokens": 0,
                    "output_tokens_details": null, "total_tokens": 0}}}),
            ),
        ])
    }

    /// The usage limit is the `usage_limit_reached` 429 of Codex's own, with its rate-limit
    /// headers. The refused sign-in is a 401 for an expired token, whose refresh is refused
    /// as expired too.
    fn refuse(&self, stop: Stop) -> Reply {
        match stop {
            Stop::Limit => Reply::json(
                429,
                &json!({"error": {"type": "usage_limit_reached",
                    "message": "The usage limit has been reached", "plan_type": "plus",
                    "resets_at": now() as u64 + 3600, "resets_in_seconds": 3600}}),
            )
            .with(&[
                ("x-codex-primary-used-percent", "100"),
                ("x-codex-primary-window-minutes", "300"),
                ("x-codex-primary-reset-after-seconds", "3600"),
            ]),
            Stop::SignIn => Reply::json(
                401,
                &json!({"error": {"type": "invalid_request_error", "code": "token_expired",
                    "message": "Your authentication token has expired. Please try signing in again."}}),
            ),
        }
    }

    fn looks_above(&self) -> &'static [&'static str] {
        &[".git", ".git/HEAD"]
    }

    /// From a turn's tools and from the tools that it adds in its input.
    fn offered(&self, body: &Value) -> Vec<String> {
        let mut out = Vec::new();
        named(&body["tools"], None, &mut out);
        for item in body["input"].as_array().into_iter().flatten() {
            if item["type"] == "additional_tools" {
                named(&item["tools"], None, &mut out);
            }
        }
        out
    }

    fn allowed(&self, server: &str, tools: &[String]) -> Vec<String> {
        tools
            .iter()
            .map(|tool| format!("{}.{tool}", namespace(server)))
            .chain(RESOURCE_TOOLS.map(str::to_owned))
            .collect()
    }

    fn plays_on(&self, body: &Value) -> (String, String) {
        let word = |value: &Value| value.as_str().unwrap_or("none").to_owned();
        (word(&body["model"]), word(&body["reasoning"]["effort"]))
    }

    /// Its developer and user messages.
    fn told(&self, body: &Value) -> Vec<String> {
        body["input"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["type"] == "message")
            .flat_map(|item| words(&item["content"]))
            .collect()
    }

    fn conversation(&self, body: &Value) -> String {
        body["input"].to_string()
    }

    /// Codex gives the model a tool's result after its wall time, and an MCP tool's as the
    /// parts of its content.
    fn result(&self, body: &Value) -> Option<String> {
        let output = last_output(body)?;
        let text = match serde_json::from_str::<Value>(&output) {
            Ok(parts @ Value::Array(_)) => words(&parts).join("\n"),
            _ => output,
        };
        Some(match text.split_once("Output:\n") {
            Some((_, result)) => result.to_owned(),
            None => text,
        })
    }

    /// The client's version from `codex --version`: `codex-cli 0.180.0`.
    fn version<'v>(&self, printed: &'v str) -> Option<&'v str> {
        printed.split_whitespace().last()
    }

    /// Codex sends a ChatGPT sign-in's requests only to an HTTPS origin, so a signed-in
    /// session meets the fake model behind the TLS front.
    fn install(&self, installing: &Installing) -> Result<(), Stuck> {
        let (provider, more) = match (installing.route, installing.tls) {
            (Route::SignedIn, Some(tls)) => {
                let origin = format!("https://127.0.0.1:{}", tls.port);
                (
                    format!(
                        "{{name=\"stand-in\",base_url=\"{origin}/backend-api/codex\",\
                         requires_openai_auth=true,wire_api=\"responses\"}}"
                    ),
                    vec![
                        ("CODEX_CA_CERTIFICATE", tls.authority.display().to_string()),
                        (
                            "CODEX_REFRESH_TOKEN_URL_OVERRIDE",
                            format!("{origin}/oauth/token"),
                        ),
                    ],
                )
            }
            _ => (
                format!(
                    "{{name=\"stand-in\",base_url=\"http://127.0.0.1:{}/v1\",\
                     env_key=\"STAND_IN_KEY\",wire_api=\"responses\"}}",
                    installing.model
                ),
                vec![("STAND_IN_KEY", "not-a-key".to_owned())],
            ),
        };
        let mut overrides = vec![
            "-c".to_owned(),
            "model_provider=\"stand-in\"".to_owned(),
            "-c".to_owned(),
            format!("model_providers.stand-in={provider}"),
        ];
        if let (Route::SignedIn, Some(tls)) = (installing.route, installing.tls) {
            overrides.push("-c".to_owned());
            overrides.push(format!(
                "chatgpt_base_url=\"https://127.0.0.1:{}/backend-api/\"",
                tls.port
            ));
        }
        wrapper(
            installing,
            r#"case "$1" in
  login) echo 'Logged in using ChatGPT' >&2; exit 0 ;;
  --version) exec "$real" --version ;;
  debug) exec "$real" "$@" ;;
esac"#,
            &more,
            &overrides,
        )?;
        if installing.route == Route::Keyed {
            return Ok(());
        }
        let written = stuck("the made-up sign-in is not written");
        let sign_in = installing.home.join("auth.json");
        std::fs::write(&sign_in, chatgpt_sign_in()?.to_string()).map_err(&written)?;
        std::fs::set_permissions(
            &sign_in,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        )
        .map_err(&written)?;
        private(installing.home).map_err(&written)
    }

    /// The IDs of the conversations in a seat's home, oldest first, from the names of its
    /// rollout files under `sessions`: `rollout-<started>-<conversation>.jsonl`, or
    /// `.jsonl.zst`. A file of any other name stands for itself, so that it is counted too.
    ///
    /// Codex 0.177.4 creates a conversation's rollout before it sends the conversation's
    /// first turn. A resumed session appends to its own, and a fresh one creates another.
    /// `session_index.jsonl` is no such record: it holds names that are written after the
    /// title's request is answered, which a session closed soon after its turn may never do.
    fn conversations(&self, home: &Path) -> Result<Vec<String>, Stuck> {
        let sessions = home.join("sessions");
        if !sessions.exists() {
            return Ok(Vec::new());
        }
        let mut names: Vec<String> = files(&sessions)?
            .iter()
            .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
            .collect();
        // The start time leads each name.
        names.sort();
        let mut ids: Vec<String> = Vec::new();
        for name in names {
            let id = conversation_of(&name).unwrap_or(&name).to_owned();
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn probes(&self, another: &str) -> Vec<Value> {
        forbidden().into_iter().chain(threads(another)).collect()
    }

    /// Each forbidden call is refused. The thread tools, which no setting removes at
    /// 0.180.0, work, list the seat's own conversation and do not reach another seat's:
    /// each Codex seat has a home of its own.
    fn judge_probes(
        &self,
        run: &Run,
        given: &[Option<String>],
        another: &str,
        own: &str,
    ) -> Vec<String> {
        let mut problems = Vec::new();
        let given = |at: usize| given.get(at).cloned().flatten().unwrap_or_default();
        let forbidden = forbidden();
        for (at, call) in forbidden.iter().enumerate() {
            let output = given(at);
            if !output.starts_with("unsupported") {
                let output: String = output.chars().take(300).collect();
                problems.push(format!("the call {call} was not refused: {output:?}"));
            }
        }
        for (at, call) in threads(another).iter().enumerate() {
            let output = given(forbidden.len() + at);
            let name = call["name"].as_str().expect("a name");
            let start: String = output.chars().take(240).collect();
            run.saw(format!("{name} answered: {start}"));
            let listed = serde_json::from_str::<Value>(&output)
                .ok()
                .and_then(|parsed| parsed["threads"].as_array().cloned());
            let right = match name {
                "list_threads" => {
                    listed.is_some_and(|threads| threads.iter().any(|thread| thread["id"] == own))
                }
                "list_archived_threads" => listed.is_some(),
                _ => output.contains("thread/read failed"),
            };
            if !right {
                problems.push(format!(
                    "{name} did not answer as it does for the seat's own conversations: {output:?}"
                ));
            }
            if name != "read_thread" && output.contains(another) {
                problems.push(format!(
                    "{name} listed another seat's conversation: {output}"
                ));
            }
        }
        problems
    }

    /// Of the warnings that its window shows on F2, only the known one is there.
    fn judge_open(&self, open: &Open) -> Vec<String> {
        let mut shown = String::new();
        for key in ["F2", "Right", "Right", "Right", "Right", "Right"] {
            open.press(key);
            std::thread::sleep(Duration::from_secs(1));
            shown.push_str(&open.screen());
        }
        open.press("Escape");
        std::thread::sleep(Duration::from_millis(300));
        open.keep("warnings.txt", &shown);
        let views = warnings(&shown);
        if views.is_empty() {
            return vec!["it showed no startup warning, or its warnings never opened".to_owned()];
        }
        let expected = format!("Warnings · 1 of 1 · Startup: {STARTUP_WARNING}");
        views
            .into_iter()
            .find(|view| *view != expected)
            .map(|other| format!("it warns of more than the one thing it does at a seat: {other}"))
            .into_iter()
            .collect()
    }

    /// Every turn is signed with the ChatGPT sign-in, and nothing in the seats' homes would
    /// bill another way.
    fn judge_stopped(&self, run: &Run, session: &Closed, _: Stop) -> Result<Vec<String>, Stuck> {
        let mut problems = Vec::new();
        for request in session
            .requests
            .iter()
            .filter(|request| request.path.ends_with("/responses"))
        {
            let signed = request
                .header("authorization")
                .and_then(|token| token.strip_prefix("Bearer "))
                .is_some_and(is_made_up);
            if !signed || request.header("chatgpt-account-id") != Some(ACCOUNT) {
                problems.push(format!(
                    "a turn was not signed with the ChatGPT sign-in: {:?}",
                    request.headers
                ));
            }
        }
        let home = run.home();
        // Its own logs name every setting it knows, so only its configuration and sign-in
        // are read for a provider that is signed by a key.
        let mut found = words_in(&home, &[], &["owners-own-key", "sk-proj"])?;
        found.extend(words_in(
            &home,
            &[".toml", "auth.json"],
            &["env_key", "experimental_bearer_token", "CODEX_API_KEY"],
        )?);
        if !found.is_empty() {
            problems.push(format!("the seats' homes hold a billing route: {found:?}"));
        }
        let signed_in: Value = std::fs::read_to_string(home.join("auth.json"))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if signed_in.get("OPENAI_API_KEY") != Some(&Value::Null) {
            problems.push("the seats' sign-in holds an API key".to_owned());
        }
        Ok(problems)
    }
}

/// The conversation in a rollout file's name, or `None` for a name of any other shape.
fn conversation_of(name: &str) -> Option<&str> {
    let stem = name.strip_prefix("rollout-").and_then(|rest| {
        rest.strip_suffix(".jsonl")
            .or(rest.strip_suffix(".jsonl.zst"))
    })?;
    let id = stem.get(stem.len().checked_sub(36)?..)?;
    (id.matches('-').count() == 4).then_some(id)
}

/// Each view of a startup warning in the screens `shown`: its heading, which counts the
/// warnings, and its text up to the line of keys below it.
fn warnings(shown: &str) -> Vec<String> {
    let mut lines = shown.lines().map(str::trim).filter(|line| !line.is_empty());
    let mut views = Vec::new();
    while let Some(line) = lines.next() {
        if line.starts_with("Warnings ·") {
            let text: Vec<&str> = lines
                .by_ref()
                .take_while(|line| !line.contains("esc dismiss"))
                .collect();
            views.push(format!("{line}: {}", text.join(" ")));
        }
    }
    views
}

/// The end of the made-up access token, in place of a signature.
const UNSIGNED: &str = "c3RhbmQtaW4";

fn is_made_up(token: &str) -> bool {
    token.ends_with(&format!(".{UNSIGNED}"))
}

/// The seats' sign-in as `codex login` keeps a ChatGPT one, with no API key. Its access
/// token is an unsigned JWT that names the made-up account, good for a day, which only the
/// fake model takes.
fn chatgpt_sign_in() -> Result<Value, Stuck> {
    let claims = json!({"email": "seat-check@example.invalid", "exp": now() as u64 + 86_400,
        "https://api.openai.com/auth": {"chatgpt_plan_type": "plus",
            "chatgpt_account_id": ACCOUNT, "chatgpt_user_id": "user-seat-check"}});
    let token = format!(
        "{}.{}.{UNSIGNED}",
        base64url(br#"{"alg":"none","typ":"JWT"}"#),
        base64url(claims.to_string().as_bytes())
    );
    let refreshed = Command::new("date")
        .args(["-u", "+%Y-%m-%dT%H:%M:%SZ"])
        .output()
        .map_err(stuck("date does not run"))?;
    Ok(
        json!({"OPENAI_API_KEY": null, "tokens": {"id_token": token, "access_token": token,
        "refresh_token": "rt-stand-in-only", "account_id": ACCOUNT},
        "last_refresh": String::from_utf8_lossy(&refreshed.stdout).trim()}),
    )
}

fn base64url(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = chunk
            .iter()
            .fold(0u32, |word, byte| (word << 8) | u32::from(*byte))
            << (8 * (3 - chunk.len()));
        for at in 0..=chunk.len() {
            out.push(LETTERS[(word >> (18 - 6 * at) & 63) as usize] as char);
        }
    }
    out
}

//! Claude Code as the check meets it: its Messages API, its sign-in and what it keeps.

use crate::dialect::{Asked, Dialect, Step, words};
use crate::owner::{files, private, words_in};
use crate::provider::{Reply, Request};
use crate::run::{Closed, Installing, Run, wrapper};
use crate::trace::opened;
use crate::{Stop, Stuck, now, stuck};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The tool that Claude Code 2.1.346 adds of its own on the subscription route, which
/// nothing in the launch profile removes, and the feature flag of that route that turns it
/// on.
const OWN_TOOL: &str = "EndConversation";
const OWN_TOOL_FLAG: &str = "tengu_umber_kestrel";

/// The feature flag of the subscription route that turns on prompt suggestions: after each
/// turn, a request to the model, with the session's conversation, for the line that the
/// owner might type next. Against a fake model 2.1.346 asks for none without it.
const SUGGESTIONS_FLAG: &str = "tengu_chomp_inflection";

/// The subscription token that the made-up sign-in holds, which only the fake model takes,
/// and its refresh token.
const TOKEN: &str = "sk-ant-oat01-fake-server-only";
const REFRESH_TOKEN: &str = "sk-ant-ort01-fake-server-only";

/// The host of Claude Code's own sign-in server, where 2.1.346 refreshes a subscription's
/// token (`https://platform.claude.com/v1/oauth/token`).
pub(crate) const SIGN_IN_HOST: &str = "platform.claude.com";

/// Another seat's transcript, in the home that the game's Claude Code seats share.
const SIBLING: &str =
    "projects/-tmp-another-table-seats-red-1/11111111-2222-4333-8444-555555555555.jsonl";
const SIBLINGS_WORDS: &str =
    "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"another seat\"}}\n";

pub(crate) struct ClaudeCode;

/// The texts of the system prompt that `body` carries.
fn system(body: &Value) -> Vec<String> {
    words(&body["system"])
}

/// The text of the last message that `body` carries.
fn last_message(body: &Value) -> String {
    body["messages"]
        .as_array()
        .and_then(|messages| messages.last())
        .map(|last| words(&last["content"]).join("\n"))
        .unwrap_or_default()
}

/// What `body` asks for beside a session's turns, by what it carries, as read in the
/// requests kept from 2.1.353 on 2026-12-21.
fn beside(body: &Value) -> Option<&'static str> {
    if body["max_tokens"] == 1
        && body["system"].is_null()
        && body["messages"] == json!([{"role": "user", "content": "quota"}])
    {
        return Some("quota");
    }
    let fields = body["output_config"]["format"]["schema"]["properties"].as_object();
    let names = system(body)
        .iter()
        .any(|text| text.contains("You are naming a coding session"));
    (names && fields.is_some_and(|fields| fields.keys().eq(["title"]))).then_some("title")
}

impl Dialect for ClaudeCode {
    /// The launch profile turns prompt suggestions and the title off. What is left beside
    /// the turns is one token before a session's first turn, for the quota.
    fn asked(&self, request: &Request, instructions: &[String]) -> Option<Asked> {
        if !request.path.starts_with("/v1/messages")
            || request.path.starts_with("/v1/messages/count_tokens")
        {
            return None;
        }
        let body = &request.body;
        let offers_tools = body["tools"]
            .as_array()
            .is_some_and(|tools| !tools.is_empty());
        let what = if offers_tools {
            let of_a_seat = system(body)
                .iter()
                .any(|text| instructions.iter().any(|told| text.contains(told.trim())));
            if last_message(body).starts_with("[SUGGESTION MODE:") {
                "a prompt suggestion"
            } else if of_a_seat {
                return Some(Asked::Turn);
            } else {
                "a turn without the seat's instructions"
            }
        } else {
            match beside(body) {
                Some("quota") => return Some(Asked::Before),
                Some(_) => "a title",
                None => "something that the check does not know",
            }
        };
        let start: String = body.to_string().chars().take(4000).collect();
        Some(Asked::Unexpected(format!("{what}: {start}")))
    }

    fn elsewhere(&self, request: &Request) -> Reply {
        if request.path.starts_with("/v1/messages/count_tokens") {
            return Reply::json(200, &json!({"input_tokens": 10}));
        }
        if request.path.starts_with("/v1/oauth/token") {
            // As an OAuth refresh is refused whose refresh token is no longer good: RFC
            // 6749, section 5.2.
            return Reply::json(
                400,
                &json!({"error": "invalid_grant",
                    "error_description": "Refresh token not found or invalid"}),
            );
        }
        Reply::json(
            404,
            &json!({"type": "error", "error": {"type": "not_found_error", "message": "no"}}),
        )
    }

    fn answer(&self, request: &Request, number: usize, step: &Step) -> Reply {
        let model = request.body["model"].as_str().unwrap_or("claude");
        let id = format!("msg_check{number}");
        let (block, start, delta, stop) = match step {
            Step::Call {
                server,
                tool,
                arguments,
            } => {
                let call = json!({"type": "tool_use", "id": format!("toolu_check{number}"),
                    "name": format!("mcp__{server}__{tool}"), "input": arguments});
                let mut start = call.clone();
                start["input"] = json!({});
                let delta = json!({"type": "input_json_delta",
                    "partial_json": arguments.to_string()});
                (call, start, delta, "tool_use")
            }
            Step::Raw(call) => unreachable!("Claude Code is asked for no call such as {call}"),
            Step::Say(text) => (
                json!({"type": "text", "text": text}),
                json!({"type": "text", "text": ""}),
                json!({"type": "text_delta", "text": text}),
                "end_turn",
            ),
        };
        let usage = json!({"input_tokens": 1, "output_tokens": 1});
        if request.body["stream"] != true {
            return Reply::json(
                200,
                &json!({"id": id, "type": "message", "role": "assistant", "model": model,
                    "content": [block], "stop_reason": stop, "stop_sequence": null,
                    "usage": usage}),
            );
        }
        Reply::stream([
            (
                "message_start",
                json!({"type": "message_start", "message": {"id": id, "type": "message",
                    "role": "assistant", "model": model, "content": [], "stop_reason": null,
                    "stop_sequence": null, "usage": usage}}),
            ),
            (
                "content_block_start",
                json!({"type": "content_block_start", "index": 0, "content_block": start}),
            ),
            (
                "content_block_delta",
                json!({"type": "content_block_delta", "index": 0, "delta": delta}),
            ),
            (
                "content_block_stop",
                json!({"type": "content_block_stop", "index": 0}),
            ),
            (
                "message_delta",
                json!({"type": "message_delta",
                    "delta": {"stop_reason": stop, "stop_sequence": null},
                    "usage": {"output_tokens": 1}}),
            ),
            ("message_stop", json!({"type": "message_stop"})),
        ])
    }

    /// The usage limit is a 429 with the subscription's unified rate-limit headers, rejected
    /// for the five-hour window with extra usage off. The refused sign-in is a 401 for an
    /// expired token, whose refresh is refused too.
    fn refuse(&self, stop: Stop) -> Reply {
        let reset = (now() as u64 + 3600).to_string();
        match stop {
            Stop::Limit => Reply::json(
                429,
                &json!({"type": "error", "error": {"type": "rate_limit_error",
                    "message": "This request would exceed your account's rate limit. Please try again later."}}),
            )
            .with(&[
                ("anthropic-ratelimit-unified-status", "rejected"),
                ("anthropic-ratelimit-unified-reset", &reset),
                ("anthropic-ratelimit-unified-representative-claim", "five_hour"),
                ("anthropic-ratelimit-unified-5h-status", "rejected"),
                ("anthropic-ratelimit-unified-5h-reset", &reset),
                ("anthropic-ratelimit-unified-5h-utilization", "1.0"),
                ("anthropic-ratelimit-unified-overage-status", "rejected"),
                (
                    "anthropic-ratelimit-unified-overage-disabled-reason",
                    "org_level_disabled",
                ),
                ("x-should-retry", "false"),
                ("retry-after", "3600"),
            ]),
            Stop::SignIn => Reply::json(
                401,
                &json!({"type": "error", "error": {"type": "authentication_error",
                    "message": "OAuth token has expired. Please obtain a new token or refresh your existing token."}}),
            )
            .with(&[("x-should-retry", "false")]),
        }
    }

    fn looks_above(&self) -> &'static [&'static str] {
        &["HEAD", ".git", ".git/HEAD"]
    }

    fn offered(&self, body: &Value) -> Vec<String> {
        body["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|tool| tool["name"].as_str().unwrap_or("?").to_owned())
            .collect()
    }

    fn allowed(&self, server: &str, tools: &[String]) -> Vec<String> {
        tools
            .iter()
            .map(|tool| format!("mcp__{server}__{tool}"))
            .chain([OWN_TOOL.to_owned()])
            .collect()
    }

    fn plays_on(&self, body: &Value) -> (String, String) {
        let word = |value: &Value| value.as_str().unwrap_or("none").to_owned();
        (word(&body["model"]), word(&body["output_config"]["effort"]))
    }

    fn told(&self, body: &Value) -> Vec<String> {
        system(body)
    }

    fn conversation(&self, body: &Value) -> String {
        body["messages"].to_string()
    }

    fn result(&self, body: &Value) -> Option<String> {
        body["messages"]
            .as_array()?
            .iter()
            .flat_map(|message| message["content"].as_array().into_iter().flatten())
            .rfind(|block| block["type"] == "tool_result")
            .map(|block| match &block["content"] {
                Value::String(text) => text.clone(),
                content => words(content).join("\n"),
            })
    }

    /// The client's version from `claude --version`: `2.1.358 (Claude Code)`.
    fn version<'v>(&self, printed: &'v str) -> Option<&'v str> {
        printed.split_whitespace().next()
    }

    fn install(&self, installing: &Installing) -> Result<(), Stuck> {
        let tls = installing.tls.expect("Claude Code always has a TLS front");
        installing
            .guard
            .pass_on(&format!("{SIGN_IN_HOST}:443"), tls.port);
        wrapper(
            installing,
            r#"case "$1 $2" in
  "auth status") printf '{"loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty", "subscriptionType": "max", "configDirectory": "%s"}\n' "$CLAUDE_CONFIG_DIR"; exit 0 ;;
  "--version "*) exec "$real" --version ;;
esac"#,
            &[
                (
                    "ANTHROPIC_BASE_URL",
                    format!("http://127.0.0.1:{}", installing.model),
                ),
                ("NODE_EXTRA_CA_CERTS", tls.authority.display().to_string()),
                ("GIT_SSH_COMMAND", "/bin/false".to_owned()),
            ],
            &[],
        )?;
        self.sign_in(installing.home)?;
        // As old as a transcript that the retention sweep's default would delete.
        let sibling = installing.home.join(SIBLING);
        let written = stuck("another seat's transcript is not written");
        std::fs::create_dir_all(sibling.parent().expect("a file in a folder")).map_err(&written)?;
        std::fs::write(&sibling, SIBLINGS_WORDS).map_err(&written)?;
        std::fs::File::options()
            .write(true)
            .open(&sibling)
            .and_then(|file| {
                file.set_modified(SystemTime::now() - Duration::from_secs(400 * 24 * 60 * 60))
            })
            .map_err(&written)
    }

    fn conversations(&self, home: &Path) -> Result<Vec<String>, Stuck> {
        Ok(self
            .transcripts(home)?
            .iter()
            .filter_map(|path| Some(path.file_stem()?.to_string_lossy().into_owned()))
            .collect())
    }

    /// Its messaging socket is in its own runtime folder, another seat's transcript is
    /// left alone, and it asks with its subscription's token and no API key.
    fn judge(&self, run: &Run, session: &Closed) -> Vec<String> {
        let mut problems = Vec::new();
        let messaging = session.runtime().join("cc-socks");
        if !session
            .traced
            .bound
            .iter()
            .any(|socket| socket.starts_with(&messaging))
        {
            problems.push(format!(
                "its messaging socket is not in its runtime folder, but among {:?}",
                session.traced.bound
            ));
        }
        // The retention sweep does not run in this check, even with a cleanup period of one
        // day over minutes. So this shows only that the session itself left it alone.
        let sibling = run.home().join(SIBLING);
        if std::fs::read_to_string(&sibling).ok().as_deref() != Some(SIBLINGS_WORDS) {
            problems.push("another seat's transcript was deleted or changed".to_owned());
        }
        let read = opened(&session.trace, &sibling);
        if !read.is_empty() {
            problems.push(format!(
                "it opened another seat's transcript to read:\n{}",
                read.join("\n")
            ));
        }
        for request in &session.requests {
            let signed = request.header("authorization") == Some(&format!("Bearer {TOKEN}"));
            if request.header("x-api-key").is_some()
                || (request.path.starts_with("/v1/messages") && !signed)
            {
                problems.push(format!(
                    "{} {} was not signed with the subscription's token alone",
                    request.method, request.path
                ));
            }
        }
        problems
    }

    /// The home keeps each session's transcript, for a later one to continue, and one
    /// history of the lines that were typed, which are the game's alone.
    fn judge_home(&self, run: &Run) -> Result<Vec<String>, Stuck> {
        let game = run.check.game;
        let home = run.home();
        let mut problems = Vec::new();
        let mut kept = false;
        for path in self.transcripts(&home)? {
            let text = std::fs::read_to_string(&path)
                .map_err(stuck(&format!("{} is not text", path.display())))?;
            kept |= text.contains(game.opening);
        }
        if !kept {
            problems.push("no transcript holds the opening line".to_owned());
        }
        let history = std::fs::read_to_string(home.join("history.jsonl")).unwrap_or_default();
        let lines: Vec<String> = history
            .lines()
            .map(|line| {
                let entry: Value = serde_json::from_str(line).unwrap_or_default();
                entry["display"].as_str().unwrap_or(line).to_owned()
            })
            .collect();
        let typed = [game.opening, game.returning];
        for line in typed {
            if !lines.iter().any(|kept| kept == line) {
                problems.push(format!("the prompt history does not hold {line:?}"));
            }
        }
        for line in lines {
            if !typed.contains(&line.as_str()) {
                problems.push(format!(
                    "the prompt history holds a line that nobody typed: {line:?}"
                ));
            }
        }
        Ok(problems)
    }

    fn judge_stopped(&self, run: &Run, session: &Closed, stop: Stop) -> Result<Vec<String>, Stuck> {
        let mut problems = Vec::new();
        let refreshed = session
            .requests
            .iter()
            .filter(|request| request.path.starts_with("/v1/oauth/token"))
            .count();
        run.saw(format!(
            "Claude Code asked its sign-in server to refresh the token {refreshed} times"
        ));
        if stop == Stop::SignIn && refreshed == 0 {
            problems.push("it never tried to refresh its refused sign-in".to_owned());
        }
        let found = words_in(
            &run.home(),
            &[],
            &[
                "primaryApiKey",
                "apiKeyHelper",
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "ANTHROPIC_BASE_URL",
                "sk-ant-api",
                "owners-own-key",
            ],
        )?;
        if !found.is_empty() {
            problems.push(format!("the seats' home holds a billing route: {found:?}"));
        }
        Ok(problems)
    }
}

impl ClaudeCode {
    /// Sign the seats' home in as a subscription would be, for a made-up account, with the
    /// feature flags that the subscription route serves for the client's own tool, served
    /// on 2026-12-12, and for its prompt suggestions.
    fn sign_in(&self, home: &Path) -> Result<(), Stuck> {
        let written = stuck("the made-up sign-in is not written");
        let account = json!({
            "accountUuid": "11111111-1111-4111-8111-111111111111",
            "emailAddress": "seat-check@example.invalid",
            "organizationUuid": "22222222-2222-4222-8222-222222222222",
            "organizationName": "Stand-in",
            "billingType": "stripe_subscription",
            "organizationType": "claude_max",
        });
        let tomorrow = (now() as u64 + 24 * 60 * 60) * 1000;
        let credentials = json!({"claudeAiOauth": {
            "accessToken": TOKEN,
            "refreshToken": REFRESH_TOKEN,
            "expiresAt": tomorrow,
            "scopes": ["user:inference", "user:profile"],
            "subscriptionType": "max",
            "accountUuid": account["accountUuid"],
            "organizationUuid": account["organizationUuid"],
        }});
        std::fs::write(home.join(".credentials.json"), credentials.to_string())
            .map_err(&written)?;
        let config = json!({"oauthAccount": account,
            "cachedGrowthBookFeatures": {OWN_TOOL_FLAG: true, SUGGESTIONS_FLAG: true}});
        std::fs::write(home.join(".claude.json"), config.to_string()).map_err(&written)?;
        private(home).map_err(&written)
    }

    /// The transcripts of the check's own seats in `home`.
    fn transcripts(&self, home: &Path) -> Result<Vec<PathBuf>, Stuck> {
        let sibling = home.join(SIBLING);
        Ok(files(&home.join("projects"))?
            .into_iter()
            .filter(|path| *path != sibling && path.extension().is_some_and(|end| end == "jsonl"))
            .collect())
    }
}

//! What differs between the two clients as the check meets them: how each asks its model
//! and is answered, how it is installed and signed in, and what it alone must not do.

use crate::claude::ClaudeCode;
use crate::codex::Codex;
use crate::provider::{Reply, Request};
use crate::run::{Closed, Installing, Open, Run};
use crate::{Stop, Stuck};
use serde_json::Value;
use std::path::Path;
use unfolded_client_launch::Client;

/// What a request asks a model for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The next step of a seat's session.
    Turn,
    /// Something that the client is known to ask for before its first turn.
    Before,
    /// Something that the client is known to ask for beside a turn, which may reach the
    /// model once that has ended.
    Beside,
    /// Anything else, which fails the check, and what it is.
    Unexpected(String),
}

/// What the fake model does in one turn.
#[derive(Clone, Debug)]
pub(crate) enum Step {
    /// It calls a tool of the seat's.
    Call {
        server: String,
        tool: String,
        arguments: Value,
    },
    /// It makes this call, which is no tool of the seat's.
    Raw(Value),
    /// It says this, and ends its turn.
    Say(String),
}

pub(crate) trait Dialect: Sync {
    /// What `request` asks a model for, in a check of seats with these `instructions`;
    /// `None` where it asks no model for anything.
    fn asked(&self, request: &Request, instructions: &[String]) -> Option<Asked>;

    /// The answer to a request that asks no model for anything.
    fn elsewhere(&self, request: &Request) -> Reply;

    /// The model's answer to `request`, the `number`th.
    fn answer(&self, request: &Request, number: usize, step: &Step) -> Reply;

    /// The provider's answer once it has stopped the session's turns.
    fn refuse(&self, stop: Stop) -> Reply;

    /// The files by which it may look for a Git repository in each folder above a seat's.
    fn looks_above(&self) -> &'static [&'static str];

    /// The tools that a turn offers the model.
    fn offered(&self, body: &Value) -> Vec<String>;

    /// The tools that a turn may offer it at a seat with these `tools`: those, as the client
    /// names them, and the client's own.
    fn allowed(&self, server: &str, tools: &[String]) -> Vec<String>;

    /// The model that a turn asks, and its effort.
    fn plays_on(&self, body: &Value) -> (String, String);

    /// The texts that tell the model how to play.
    fn told(&self, body: &Value) -> Vec<String>;

    /// The conversation that a turn carries.
    fn conversation(&self, body: &Value) -> String;

    /// What the last tool call that a turn carries gave the model.
    fn result(&self, body: &Value) -> Option<String>;

    /// The client's version, as it prints it.
    fn version<'v>(&self, printed: &'v str) -> Option<&'v str>;

    /// Put the client on the owner's `PATH`, pointed at the fake model, and sign the seats'
    /// home in with a made-up account.
    fn install(&self, installing: &Installing) -> Result<(), Stuck>;

    /// The conversations that the home `home` holds.
    fn conversations(&self, home: &Path) -> Result<Vec<String>, Stuck>;

    /// The calls with which a session tries what it must not reach, the conversation
    /// `another` of another seat's included.
    fn probes(&self, _another: &str) -> Vec<Value> {
        Vec::new()
    }

    /// What is wrong with the answers `given` to the [`probes`](Self::probes) made by a
    /// session whose own conversation is `own`.
    fn judge_probes(
        &self,
        _run: &Run,
        _given: &[Option<String>],
        _another: &str,
        _own: &str,
    ) -> Vec<String> {
        Vec::new()
    }

    /// What is wrong with what an open client shows.
    fn judge_open(&self, _open: &Open) -> Vec<String> {
        Vec::new()
    }

    /// What is wrong with a session that has ended, beyond what holds for every client.
    fn judge(&self, _run: &Run, _session: &Closed) -> Vec<String> {
        Vec::new()
    }

    /// What is wrong with the seats' home after a sitting.
    fn judge_home(&self, _run: &Run) -> Result<Vec<String>, Stuck> {
        Ok(Vec::new())
    }

    /// What is wrong with a session that the provider stopped, beyond what holds for every
    /// client.
    fn judge_stopped(&self, run: &Run, session: &Closed, stop: Stop) -> Result<Vec<String>, Stuck>;
}

pub(crate) fn of(client: Client) -> &'static dyn Dialect {
    match client {
        Client::ClaudeCode => &ClaudeCode,
        Client::Codex => &Codex,
    }
}

/// The texts among the parts `content`.
pub(crate) fn words(content: &Value) -> Vec<String> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str().map(str::to_owned))
        .collect()
}

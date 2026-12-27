# Agent clients

What the games that use this repository have found about Claude Code and Codex, by
client and version. Here a client is the program an agent player's session runs in;
`unfolded_agent_players::folder` calls it a tool. In Campaign Unfolded's words, a seat
is one role at its table, the GM or a PC, played by one session. A home is the folder of
a client's own configuration and sign-in: `CLAUDE_CONFIG_DIR` or `CODEX_HOME`. Read it
before you build or change a client's launch profile, its folder or its instructions, so
you start from what is already known instead of measuring it again. Record a new finding
here, with its source, in the pull request that relies on it.

`unfolded-client-launch` starts a client with a launch profile that rests on these
findings, and on those that Campaign Unfolded still keeps in its own
[account of what each client does](https://github.com/joeloverbeck/campaign-unfolded/blob/3081fcd92579f2bbc12839f03d61da9bbb6722fb/docs/what-clients-do-at-a-seat.md).

Each fact holds for the version it names, on the machine it was found on. After a client
update, check again before relying on it. Each fact says how it was found:

- **Stand-in:** the real client was run against a stand-in model server on
  127.0.0.1, by the named check or a variant of it that the check's notes describe.
- **Live:** the real client was run against its provider.
- **Source:** the client's source was read at the tag of the version the fact is
  listed under, or its documentation was read. Nothing was run.

Campaign Unfolded's sources below are read at
[`f4adad7`](https://github.com/joeloverbeck/campaign-unfolded/tree/f4adad7c4817146b1863b89b39f0da222ac80f26),
its main on 2026-12-13. Its [client sources](https://github.com/joeloverbeck/campaign-unfolded/blob/f4adad7c4817146b1863b89b39f0da222ac80f26/docs/agents/clients.md)
name what counts as authoritative for each client. Its opt-in checks are
[`pinned_claude.rs`](https://github.com/joeloverbeck/campaign-unfolded/blob/f4adad7c4817146b1863b89b39f0da222ac80f26/table/tests/pinned_claude.rs)
and [`codex_live.rs`](https://github.com/joeloverbeck/campaign-unfolded/blob/f4adad7c4817146b1863b89b39f0da222ac80f26/table/tests/codex_live.rs),
and the sources comment of its
[`admission.rs`](https://github.com/joeloverbeck/campaign-unfolded/blob/f4adad7c4817146b1863b89b39f0da222ac80f26/table/src/admission.rs)
names the files it read in each client.

## Claude Code

### 2.1.346: Campaign Unfolded, 2026-12-12

- **A prompt given at launch goes out before the session's MCP servers connect.** That
  first request offers the model no tools, and the session stalls. A prompt typed
  after the servers connect gets their tools. None of these made the client wait:
  `MCP_CONNECTION_NONBLOCKING=0`, `alwaysLoad`, `CLAUDE_CODE_MCP_STARTUP_WAIT_MS`, or
  naming the server's tools. Stand-in, in `pinned_claude.rs`. Live, in the
  [isolation probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646234525),
  before the cause was known. Campaign's
  [decision](https://github.com/joeloverbeck/campaign-unfolded/issues/13#issuecomment-7647071982):
  a seat starts idle, and the owner types one line.
- **Tool search adds a placeholder tool of the client's own.** It sits beside the
  servers' tools, and `ENABLE_TOOL_SEARCH=false` removes it. None of these removes the
  seat server's tools: `--tools ""`, `--permission-mode dontAsk` with a rule for the
  server, `--strict-mcp-config` or `--disable-slash-commands`. Stand-in, in
  `pinned_claude.rs`.
- **The client reads the owner's home when `HOME` is the owner's.** A seat whose
  configuration folder was its own still read the owner's GitHub CLI sign-in and the
  owner's own Claude Code folder. It also cached a list of the owner's GitHub issues in
  the seat's home. Live, under `strace`, in the
  [isolation probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646234525).
  The fix was to make the seat's own folder the session's `HOME`, with
  `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME` and `XDG_CACHE_HOME` inside it.
  With that, `pinned_claude.rs` finds nothing of a stand-in owner's home read, on a
  stand-in. The
  [live boundary check](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7655121193)
  saw no open of the owner's settings or sign-ins. A `HOME` above the session's working
  folder also lets the client look into it: Claude Code looks for project settings,
  skills and ignore files in each folder above its working folder up to `HOME`. Source,
  as `session_env` in Campaign's `admission.rs` records it.
- **The subscription route adds more than an MCP server's tools.** What it adds, why
  Campaign's Claude Code seats share one home, and the client's own messages at a usage
  limit and at a refused sign-in are in the
  [section on playing a seat with a client](https://github.com/joeloverbeck/campaign-unfolded/blob/f4adad7c4817146b1863b89b39f0da222ac80f26/README.md#play-a-seat-with-claude-code-or-codex)
  of Campaign's README, with their evidence.

### Earlier versions: Cuba Libre Unfolded

- **2.1.332:** how it behaves in `auto` and `default` mode under the settings that
  `unfolded_agent_players::folder` writes, and what its sandbox does, are in that
  module's rustdoc, from Cuba Libre #198 and #202. Run
  `cargo doc --open -p unfolded-agent-players`.
- **The background wait:** how a Claude Code session waits in the background and is
  woken when its command ends is in `docs/adr/0001-agent-sessions-are-woken.md`, from
  Cuba Libre #197. The version is not recorded there.

## Codex

### 0.177.3: Campaign Unfolded, 2026-12-12

- **`gpt-6.2-sol` runs its tools through code mode.** The bundled model catalog gives
  it `tool_mode = "code_mode_only"`, and the catalog's `tool_mode` overrides the
  `code_mode` features. Source, at `rust-v0.177.3`: `core/src/tools/mod.rs` and
  `models-manager/models.json`. The
  [isolation probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646234525)
  found the model given one JavaScript `exec`, live. `view_image`, which reads any
  local file by path, `apply_patch`, the MCP resource tools and the seat's tools were all inside it, and
  `enabled_tools` removed none of them.
- **In code mode, a held MCP call costs model turns.** While `wait_for_event` was held,
  the model called `wait` about every 10 s, each a model turn. Live, in the same probe.
- **A static catalog gives direct tool calls.** A configured `model_catalog_json` is a
  static catalog that no refresh replaces, for the OpenAI provider too. Source:
  `model-provider/src/provider.rs`. In Campaign's catalog the model has
  `tool_mode = "direct"`, `apply_patch_tool_type` null, `supports_search_tool` false and
  no `experimental_supported_tools`. With it, a held call made no model request. That
  was 300 s on a stand-in, in the
  [repair](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646741930)
  and in `codex_live.rs`. It was 5 min 38 s live, in the
  [re-probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7647683778).
  The server's `tool_timeout_sec`, which is 24 hours in Campaign's profile, then bounds
  the call. The longest hold in Campaign's records is about 6 minutes.
- **The interactive client always adds its `codex_tui` thread tools.** They come as a
  server of thirteen tools. When a configured server already has the name `codex_tui`,
  they come instead as six deferred tools: `list_threads`, `list_archived_threads`,
  `read_thread`, `wait_threads`, `set_thread_title` and `set_thread_archived`. No setting
  removes them. Source: `tui/src/dynamic_tools_mcp.rs`, `app_server_session.rs` and
  `dynamic_tools.rs`. These tools reach every conversation in the same `CODEX_HOME`. On
  a stand-in with one shared home, a GM's session read a PC's conversation, as the
  [repair](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646741930)
  records. With a home for each seat, a GM's `list_threads` showed only its own
  conversation, on a stand-in, as the
  [re-probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7647683778)
  records.
- **`[features].multi_agent` is deprecated.** Codex warns at startup when the
  configuration sets it. Live, in the
  [re-probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7647683778).
  `[agents] enabled = false` turns subagent tools off unless
  `[features] multi_agent_v2` is on. Source: `codex-rs/config/src/loader/mod.rs` and
  `Config::multi_agent_version_override`. `codex_live.rs` fails on any deprecation
  warning.

### 0.177.4: Campaign Unfolded, 2026-12-13

- **Nothing changed for a client profile from 0.177.3.** `rust-v0.177.3...rust-v0.177.4`
  changes no CLI, configuration, feature, tool, model catalog or MCP behaviour. `--help`
  and `codex debug models --bundled` match 0.177.3. Source, and `codex_live.rs` passes
  on a stand-in.
- **The client looks above the folder it runs in.** By default it walks ancestors of
  its working folder for `.git`. It loads an ancestor `.codex/config.toml`, and scans
  `.agents/skills` up to the root it finds. Skill instructions and bundled
  skills are on by default. Source: `codex-rs/config/src/project_root_markers.rs`,
  `config/src/loader/mod.rs`, `ext/skills/src/host_roots.rs`,
  `config/src/skills_config.rs` and `config/src/config_toml.rs`. Three settings stop it:
  `project_root_markers = []`, `[skills] include_instructions = false` and
  `[skills.bundled] enabled = false`. `codex_live.rs` checks this on a stand-in. It
  plants an ancestor `.git/HEAD`, `.codex/config.toml` and a skill, and a negative
  control without the three settings reads them all.
- **An ancestor Git folder blocks startup on the folder-trust prompt.** It does so even
  with `project_root_markers = []`, unless the working folder's canonical path has
  `[projects.<folder>] trust_level = "trusted"`. Source: `codex-rs/tui/src/config_update.rs`
  and `config/src/loader/mod.rs`. `codex_live.rs` starts its seats under such a folder.
- **Linked homes share one sign-in.** A home whose `auth.json` is a link reads through
  the link. A refreshed token is saved by renaming onto the link's target, so the link
  stays. The refresh is committed under a lock beside that target, after a check that the
  stored sign-in did not change meanwhile. This holds only for credentials kept in a
  file: a keyring entry is keyed by the home's path, hence
  `cli_auth_credentials_store = "file"`. Source: `login/src/auth/storage.rs`,
  `storage_file.rs` and `storage_commit.rs`, first read at `rust-v0.177.3` on 2026-12-12
  and again at `rust-v0.177.4`. Campaign's records show no refresh through a link.

### Earlier versions: Cuba Libre Unfolded

- **0.172.0:** what its sandbox and the approval policy `never` do in a folder that
  `unfolded_agent_players::folder` writes is in that module's rustdoc, from Cuba Libre
  #198 and #202.
- **The long poll, 0.172.0, 2026-11-25:** how a Codex session waits 15 minutes in one
  shell command without a model call is in the rustdoc of `folder::CODEX_WAIT` and
  `docs/adr/0001-agent-sessions-are-woken.md`, from Cuba Libre #198. That wait is a
  shell command's. For a held MCP tool call, see the 0.177.3 entries above.

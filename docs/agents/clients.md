# Agent clients

What Claude Code and Codex were seen to do when they play a seat in the games that use this repository. This is the one home of those findings: a game's own documents keep what its table, its words and its owner decided, and point here.

Read it before you change `unfolded-client-launch`'s launch profile, `unfolded-client-check`, or a player's folder or instructions, so that you start from what is known. Record a new finding here, with its source, in the pull request that relies on it.

Here a client is the program that an agent player's session runs in, a seat is one player seat of a game, and a home is the folder of a client's own configuration and sign-in: `CLAUDE_CONFIG_DIR` or `CODEX_HOME`. "The launch profile" is the one that `unfolded-client-launch` gives a seat.

Each fact holds for the version it names, on the machine it was found on. Each says how it was found:

- **Checked:** `unfolded-client-check` fails when it no longer holds. It passed for Claude Code 2.1.358 and Codex 0.180.0 on 2026-12-29.
- **Stand-in:** the real client was run against a fake provider on 127.0.0.1.
- **Live:** the real client was run against its provider, at a table of Campaign Unfolded's unless it says otherwise.
- **Source:** the client's source was read at the tag of the version named, or its documentation or changelog was read. Nothing was run.

Until 2026-12-27 these findings stood in Campaign Unfolded, which made most of them. Its [`e34e8fc`](https://github.com/joeloverbeck/campaign-unfolded/tree/e34e8fcc3cc980ea05cdebe88fa460baa68c22f0/docs) is the last revision with its own account.

## What counts as a source

Check every flag, setting and environment variable in a launch profile against its client's authoritative sources before you rely on it. A changelog's mention or a string in a program shows that a name exists, not what it does.

| Client | Authoritative sources |
| --- | --- |
| Claude Code | Its documentation: the environment-variable, settings, settings reference, sessions, CLI reference, MCP and authentication pages. Then the installed package and its changelog. |
| Codex | The `openai/codex` source at the version's tag, `rust-v<version>`, then `codex --help`. |

## When a client moves to a new version

1. Read what changed between the two versions for the settings that the launch profile uses. For Codex, also read `tui/src/daemon_startup.rs`: [nothing checks what it does](#codexs-background-server).
2. Move the version in the game's `Game`, and hold the client to `unfolded-client-check`. When it fails because the new version needs another flag, setting or variable, change the launch profile here first.
3. When `auto_recap` or `tui/src/app/recap.rs` changed in Codex, also run the check's part `LeftAlone`, which takes half an hour.
4. Bring this page up to date where the check showed something new. A finding measured on an older version keeps its version and date.

## At a usage limit or a refused sign-in

The fake provider answers with the shapes that each client reads. For Claude Code that is a 429 with the subscription's rate-limit headers, rejected for the five-hour window with extra usage off, or a 401 for an expired token and then `invalid_grant` for its refresh. For Codex it is the `usage_limit_reached` 429, or a 401 and then a refused refresh of the ChatGPT sign-in.

- **Neither client goes on by itself.** Each is watched for 15 seconds after the stop, and asks for no turn later than 5 seconds after it. Checked. In the runs of 2026-12-12 and 2026-12-27, one resend of Codex's was the only turn at all.
- **Neither takes the paid way on that it names**, such as `/usage-credits`, `/upgrade` or buying credits. Checked: its provider's place is the fake one's alone, and every other address that it asks for is refused and listed.
- **Claude Code at the limit** shows `You've hit your 5-hour limit · resets 4:30pm`, `Usage limit reached · set to continue automatically at 4:30pm` and `Continuing automatically at 4:30pm · esc to cancel · /usage-credits to continue now`. It retries by itself when the limit resets, an hour after the stop in these runs, which nobody has watched. The first Ctrl-C cancels that, and then it also offers `/upgrade or /usage-credits to finish what you're working on`. Stand-in, 2.1.346 on 2026-12-12 and 2.1.358 on 2026-12-27.
- **Claude Code with a refused sign-in** shows `Login expired · Please run /login`, then `Once fixed, resend your message`, or `Once fixed, send a message` since 2.1.353. It asks for the refresh once. When the refresh itself can't be reached, it shows `Please run /login · API Error: 401 OAuth token has expired.` instead. Stand-in, on the same days.
- **Codex at the limit** shows `You've hit your usage limit. Upgrade to Pro (https://chatgpt.com/explore/pro), visit https://chatgpt.com/settings/usage to purchase more credits or try again at 4:35 PM.` Stand-in, 0.177.3 on 2026-12-12 and 0.180.0 on 2026-12-27.
- **Codex with a refused sign-in** sends the refused turn once more, 0.06 seconds after the first, before it asks for the refresh. Then it shows `Your access token could not be refreshed because your refresh token has expired. Please log out and sign in again.` Stand-in, on the same days.

Not known: the providers' real answers. No live run has reached a limit or lost a sign-in, so their wording and headers, and whether a client then shows something else, are unknown. The names of the `anthropic-ratelimit-unified-*` headers stand in the 2.1.346 program; which of them it reads was not traced.

## While a client works

Stand-in, Claude Code 2.1.358 and Codex 0.180.0 on 2026-12-29, with a picture of the screen about every 40 milliseconds. `Terminals::is_idle` rests on it.

- **Both show their prompt during a turn,** so a prompt on the screen does not say that a client waits there. Both also show `esc to interrupt` then, and neither does once it waits at its prompt.
- **A screen can rest during a turn.** Codex's `Working (12s • esc to interrupt)` counts seconds, and nothing else moved while its model held the turn: the screen stayed the same for up to 1.06 seconds. Claude Code's animation rested for 0.47 seconds at most.
- **Claude Code gives a model call up after five minutes without an answer.** It then shows `API error · retrying… · attempt 1/10`, its screen stood still for more than two seconds at a time, and `esc to interrupt` stayed on it.

## Claude Code

### How a session starts

- **A prompt given at launch goes out before the session's tool server connects.** That first request offers the model no tools, and the session stalls. A prompt typed after the server connects gets its tools, so a seat starts idle and is typed its line. None of these made the client wait: `MCP_CONNECTION_NONBLOCKING=0`, `alwaysLoad`, `CLAUDE_CODE_MCP_STARTUP_WAIT_MS`, or naming the server's tools in `--allowedTools`. Stand-in, 2.1.346 on 2026-12-12. Live, in the [isolation probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646234525), before the cause was known. A newer version may wait: try it before you rely on it.
- **Tool search adds a placeholder tool of the client's own.** `ENABLE_TOOL_SEARCH=false` removes it. None of these removes the seat's own tools: `--tools ""`, `--permission-mode dontAsk` with a rule for the server, `--strict-mcp-config` or `--disable-slash-commands`. Checked.
- **A session has no way to close itself.** While `--disable-slash-commands` turns the client's commands off, no setting keeps `/exit` or `/quit`. Its owner closes it with Ctrl-C twice. Stand-in, 2.1.346. That Ctrl-C twice ends it: checked.
- **An alias such as `opus` doesn't hold a session to one model.**
  - *Between versions:* 2.1.353 asked the fake model for Opus 5.5, and 2.1.354, 2.1.355 and 2.1.356 for Opus 5.6. Stand-in, 2026-12-21 and 2026-12-22.
  - *Within one version:* in a sitting of 2026-12-22 on 2.1.355 ([Campaign #118](https://github.com/joeloverbeck/campaign-unfolded/issues/118)), two seats started about a second apart by one launch profile. One played on Opus 5.6. The other asked for `claude-opus-5-5`, and got it for all of its 27 replies before the break. Live. The cause isn't known: the [model configuration page](https://code.claude.com/docs/en/model-config) gives cases in which an alias means an earlier version, and none of them fits.
  - *The full name holds.* That page says to use it to pin a version. All 55 replies of three seats came from `claude-opus-5-6` at high effort, by the client's own records. Live, 2.1.358 on 2026-12-27 ([Campaign #222](https://github.com/joeloverbeck/campaign-unfolded/issues/222)). Checked.
- **A resumed session plays on the model that its start asks for**, not on the one that its conversation was saved with. Stand-in, 2.1.355 on 2026-12-22: resumed with Opus 5.5 after a session on Opus 5.6, it asked for Opus 5.5. Live, in the sitting of that day. The check starts and continues a seat on one model, so it doesn't show this.
- **A flag's file named by a full path makes the client look above it.** Given `--mcp-config` or `--append-system-prompt-file` with a full path and another argument after it, every version checked since 2.1.347 lists every folder from `/` down to that file's, the owner's home included. So the launch profile names both files from the seat's folder. Stand-in under `strace`, 2026-12-15. Checked.
- **A first start in a new home once took a minute to take its line.** Live, at a table of Cuba Libre's, 2.1.358 on 2026-12-29 ([#322](https://github.com/joeloverbeck/unfolded-tabletop/issues/322)), read afterwards from the client's log, its transcript and the files' dates:
  - *The tools were not late.* The tool server was connected at 17:11:59.718Z. The transcript has the game's line at 17:12:59.718Z, 60.000 seconds later. The next start in that home took 0.6 seconds for the same step.
  - *Nor was [the download of the account's skills](#what-the-subscription-adds).* Its last file was written by 17:12:00.2Z.
  - *The client probably held the line.* This is inferred, not seen. The game gives up when no prompt shows within 60 seconds, so it had seen one and typed its line by about 17:12:58.8Z, and the client took the line about a second later.
  - *Not every first start does this.* Poker's first start in its home downloaded the same skills, and took its line after 33 seconds. Poker types it only once its club opens, as it had then, so the client may have been ready sooner. None of 50 recorded starts of Campaign's took between 55 and 65 seconds.

  Not known: what the client waited for. The even minute looks like a timeout of its own. Whether the minute is gone without the download has not been seen either.
- **What happens when there is no conversation to continue** was read and not run: the 2.1.358 program holds the words "No conversation found to continue", for `--continue` in a folder with none.

### What it reads of the owner's

- **The client reads the owner's home when `HOME` is the owner's.** A seat whose configuration folder was its own still read the owner's GitHub CLI sign-in and their own Claude Code folder, and kept a list of the owner's GitHub issues in the seat's home. Live, under `strace`, 2.1.346, in the [isolation probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646234525). The fix was to make the seat's own folder the session's `HOME`, with the four `XDG_*_HOME` folders inside it. With that it opens nothing of a stand-in owner's: checked. The [live boundary check](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7655121193) saw no open of the owner's settings or sign-ins either.
- **It looks into each folder above the one it runs in, up to `HOME`**, for project settings, skills and ignore files. Source. With a `HOME` above the seat's folder, it also listed `~/.claude/skills` and `~/.claude/agents` as project folders. Stand-in, 2.1.346.
- **It reads a Git repository above the game's data folder**, as when the owner's home is one, unless it finds one before that. It opened `.git/HEAD`, `config`, `refs` and `packed-refs`, looked for `.claude/settings.local.json` at the repository's root, and told its model the branch in a `# gitStatus` block. `GIT_CEILING_DIRECTORIES` stops the `git` program and not the client. Stand-in, 2.1.358 on 2026-12-27. Two things in the launch profile stop it, and neither is enough alone (#294). What each does by itself: stand-in, on the same day.
  - *An empty Git repository in the seat's own folder* stops the reading: `.git/HEAD`, `.git/objects` and `.git/refs/heads`. The client then only looks whether the one above is there. With an empty `.git` folder it still opened the other's `HEAD`. By itself, the repository left a `# gitStatus` block that told of the seat's own.
  - *`CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS=1`* leaves out that block, by the documentation. By itself, it left the reading as it was.

  With both, a seat opens nothing of the repository above, and its model gets neither its branch nor a `# gitStatus` block: checked.
- **It tells its model whether it runs in a Git repository**, in the line `Is a git repository: true` of its `# Environment` block. For a seat that is its own empty one, and the line says nothing of the owner's. With no repository anywhere it says `false`. Every shape of `.git` that kept the client from the one above gave that line. `CLAUDE_CODE_DISABLE_ENVIRONMENT_INFO=1` took the whole block away, with the working folder, the platform and the model's name in it. The documentation doesn't name that variable, so the launch profile doesn't set it. Stand-in, 2.1.358 on 2026-12-27.
- **`claude auth status` can read that repository once.** The launcher asks it before a seat. Its first run in an empty client home opened the `HEAD` of a repository above, and later runs only looked whether it was there. No model is involved, and the check answers that question itself, so it doesn't show this. Stand-in, under `strace`, 2.1.358 on 2026-12-27.
- **A desktop reached through a helper.** The setup of its URL handler ran `xprop`, which connected to the owner's X display. Live, 2.1.346 on 2026-12-12. So a session inherits no display, and its session bus address names a socket that nothing listens on, since `xdg-mime` calls `dbus-send`. That it connects to no display and no bus: checked. This is enforced only as far as the environment goes: with no sandbox, a process could still open either by its path.
- **Its socket for messages from other sessions** lies in `$XDG_RUNTIME_DIR/cc-socks`. When its path would be longer than about 104 bytes, it lies in the shared `/tmp/cc-socks-UID` instead, beside every other session's. A seat's folder is deep enough for that, as the live run of 2026-12-12 found, so a session gets a short runtime folder in `/tmp`. Checked. Codex keeps no such socket.
- **`crossSessionInbound` set to `refuse`** is a value that 2.1.346 accepts. No check has shown that a seat turns another session's message away.

### What the subscription adds

A fake model sees what the client adds, with its home signed in as a made-up subscription. What the API adds, and what the owner's account holds, only a live run shows.

- **`EndConversation`.** The client adds this tool to every turn that offers any, when a feature flag that the subscription serves is on: `tengu_umber_kestrel`, found by switching the cached flags on and off. Nothing removes it: not `--tools ""`, `--disallowedTools EndConversation`, a `permissions.deny` rule, another system prompt or the client's own flag overrides. Stand-in, 2.1.346. Live, on [2026-12-12](https://github.com/joeloverbeck/campaign-unfolded/issues/13#issuecomment-7651826623). Treat it as a tool that every seat has. That it is the only one: checked.
- **The advisor.** The API adds a deferred `advisor` tool. `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` turns it off, by the client's changelog. Live, 2.1.346: it was there on 2026-12-12, and gone with the variable.
- **Prompt suggestions.** After each turn, the client asks the session's model for the line that the owner might type next, a model call that the game never sees. The flag `tengu_chomp_inflection` turns this on. Live, on [2026-12-13](https://github.com/joeloverbeck/campaign-unfolded/issues/16#issuecomment-7678963251). `CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=false` turns it off, by the documentation. With the flag on in the seats' home, none comes: checked. On a stand-in without the variable, 2.1.346 asked 0.05 seconds after the turn. On the subscription, no seat has yet ended a turn and stayed open long enough to show it.
- **A name for each session.** The client asks a model to name the session, a call beside its turns, on the plan's allowance. `CLAUDE_CODE_DISABLE_TERMINAL_TITLE=1` turns it off, by the documentation. The client then also leaves the terminal's title alone, and reports no status there. Checked, as far as that no name is asked for. On 2.1.353, the seat's turns were the same with the variable as without it. Without the variable, the call goes to the seat's own model at medium effort on a stand-in, and very likely to Haiku 5.5 on the subscription: the documentation names a Haiku-class model, and the client's totals of each conversation showed the same small amount of it. Live, seven conversations of 2.1.346 to 2.1.353. With it, five conversations on 2.1.355 and 2.1.358 show no name asked for and no Haiku. Nobody has seen the request itself. [Campaign #152](https://github.com/joeloverbeck/campaign-unfolded/issues/152) holds the evidence.
- **A quota request.** Before a session's first turn, the client sends a one-token request, which names Haiku 4.5 on every version checked since 2.1.353. The check allows it and no other. The totals of the live runs of 2026-12-21, 2026-12-22 and 2026-12-27 name no Haiku 4.5, so whether it goes out on the subscription is unknown.
- **The account's skills and plugins.** A session signed in with a claude.ai account downloads the skills and plugins that are on for that account into its home, in the background, and loads each plugin with its tools, agents and hooks. Source: the documentation on [skills](https://code.claude.com/docs/en/skills#where-synced-skills-load) and [plugins](https://code.claude.com/docs/en/plugins/loading#synced-plugins), read on 2026-12-29.
  - *What came.* The homes of Campaign, Cuba Libre and Poker each held the same 18 skills on 2026-12-29, about 620 files and 17 MB, and no plugin. In Cuba Libre's, all came within a second, by about two seconds after the first window opened. Live, up to 2.1.358. The first requests of two sessions of Cuba Libre's, which the client keeps, named no skill to the model.
  - *What turns it off.* `syncClaudeAiSkills` and `syncClaudeAiPlugins`, both `false` in the home's settings. The first stops the download of skills, and the second stops the download and the loading of plugins. Source: the settings reference for [skills](https://code.claude.com/docs/en/settings-reference#syncclaudeaiskills) and [plugins](https://code.claude.com/docs/en/settings-reference#syncclaudeaiplugins), read on the same day. The launch profile sets both (#322).
  - *What is there already* the client may move to `skills/.trash/` or `plugins/.trash/` in the home. Source: the same pages.

  That a seat keeps its own tools and its client starts as before with both settings: checked. Not known: whether they keep the download away on the subscription. The check can't show it, since a client whose model is at another address than Anthropic's downloads nothing, by the same page on skills. No live run has had them yet.
- **The owner's email address.** Each session tells its model the account's address, from the sign-in's cached profile, with an instruction to keep it private. `IS_DEMO`, `CLAUDE_CODE_USER_EMAIL` and turning attachments off leave it there. Stand-in, and [live](https://github.com/joeloverbeck/campaign-unfolded/issues/13#issuecomment-7651339050), 2.1.346 on 2026-12-12. Treat it as known to every Claude Code seat. The organization's identifier was found in the session's transcript, in a record with no text for the model, and in no request to a fake model.

### Two things that a seat's window can do

Read in the changelog of 2.1.354 and in the documentation on 2026-12-21, and not tried.

- Shift+Up and Shift+Down set the effort, and a level picked in the session outranks `--effort`.
- In Ghostty or Kitty, the start of a reply may show in a desktop notification. `showNotificationPreviews` turns that off, and the launch profile doesn't set it. None leaves a `tmux` window.

### The home that its seats share

- **Homes of their own can't share one sign-in.** An OAuth server that rotates refresh tokens gives a new one at each refresh and refuses the old one. With a copy of the sign-in in two homes, the second home's refresh was refused with `invalid_grant`, and the client cleared its tokens there. With both `.credentials.json` as links to one file, the client replaced the link with a file of its own at its first refresh, and the other home was refused in the same way. Its refresh lock is one home's. Stand-in sign-in server, 2.1.346 on 2026-12-12. The changelog too treats a refreshed token as spent: an exit before a slow refresh was saved "could sign you out". So a home for each seat would need a sign-in for each.
- **One `.claude.json`, which each client rewrites from the copy it read.** 2.1.358 does so several times as it starts and again after its first turn has begun, each time under a lock of its own, the folder `.claude.json.lock`: it makes the folder, reads the file, replaces it and removes the folder. As it ends it replaces the file twice more without that lock, in every trace of a client that was closed. A folder that the launcher trusted between a client's read and its write was lost 7 ms later, and that seat's session stopped at `Trust this folder?`. Stand-in, in both of two runs with three seats started within 0.3 s on 2026-12-29 ([#314](https://github.com/joeloverbeck/unfolded-tabletop/issues/314)). So the launcher changes that file under the client's lock too. That does not cover the two writes without a lock: a seat that starts in the instant in which another seat's client ends could still lose its trust. Not seen.
- **That lock looks like the npm package `proper-lockfile`'s.** Four of the package's five error messages are in the program, and its code `ECOMPROMISED`; the fifth, about retries, is not. And the first lock of a session is dated to a whole second plus 5 ms, as the package does. By the package's source at [v4.1.2](https://github.com/moxystudio/node-proper-lockfile/blob/v4.1.2/lib/lockfile.js), that date can lie up to a second ahead of the clock, a holder renews the date every 5 seconds, and a lock not renewed for 10 seconds counts as left behind. Claude Code can set other times, and which it sets was not seen: no session held the lock long enough to renew it. The launcher goes by the package's 10 seconds.
- **Transcripts** lie in the home's `projects/`, under the name of the seat's folder, and `--continue` finds them there. Checked. Only a session's list of tools keeps its model from the other seats' transcripts. The client itself listed every seat's transcript folder, other tables' included, in its retention sweep. Live, 2026-12-12.
- **The retention sweep** deletes transcripts older than `cleanupPeriodDays`, 30 days by default. 2.1.346 refuses 0, so the launch profile sets 36500. No check shows that the sweep honours it: 2.1.346 could not be made to sweep on a stand-in, with a period of one day and a transcript 400 days old, over seven minutes on 2026-12-12. That a session neither deletes nor opens another seat's transcript: checked.
- **One prompt history.** Each line typed into a seat's window goes to the home's `history.jsonl`, with the seat's folder, the session's identifier and the time, and up-arrow or Ctrl-R in any seat's window can show it. `CLAUDE_CODE_SKIP_PROMPT_HISTORY` turns it off, and the session's transcript with it, so that nothing is left to continue: live, in the [overnight run of 2026-12-13](https://github.com/joeloverbeck/campaign-unfolded/issues/15#issuecomment-7666133445). No setting of 2.1.346 turns off the history alone. So type nothing but the game's own lines into a window. That the history holds nothing else: checked.

### Earlier findings from Cuba Libre Unfolded

- **2.1.332:** how it behaves in `auto` and `default` mode under the settings that `unfolded_agent_players::folder` writes, and what its sandbox does, are in that module's rustdoc, from Cuba Libre #198 and #202. Run `cargo doc --open -p unfolded-agent-players`.
- **The background wait:** how a Claude Code session waits in the background and is woken when its command ends is in `docs/adr/0001-agent-sessions-are-woken.md`, from Cuba Libre #197. The version isn't recorded there.

## Codex

### A seat's tools, called directly

- **`gpt-6.2-sol` runs its tools through code mode.** The bundled model catalog gives it `tool_mode = "code_mode_only"`, which overrides the `code_mode` features. Source, 0.177.3: `requested_tool_mode` in `core/src/tools/mod.rs`, and `models-manager/models.json`. The model was given one JavaScript `exec`, with `view_image`, which reads any local file by path, `apply_patch`, the MCP resource tools and the seat's tools inside it, and `wait`, `clock.sleep` and the user-message tools beside it. `enabled_tools` removed none of them. Live, in the [isolation probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646234525) of 2026-12-12.
- **In code mode, a held call costs model turns.** While the table held `wait_for_event`, the model called `wait` about every 10 seconds, each a turn. Live, in the same probe.
- **A static catalog gives direct tool calls.** A configured `model_catalog_json` is a catalog that no refresh replaces, for the OpenAI provider too. Source: `model-provider/src/provider.rs`. In a seat's catalog the model has `tool_mode = "direct"`, `apply_patch_tool_type` null, `supports_search_tool` false and no `experimental_supported_tools`. `codex debug models --bundled` prints the one that the program ships.
- **Then a held call makes no turn.** Checked, for a minute. It was 300 seconds on a stand-in, in the [repair](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646741930), and 5 minutes 38 seconds live, in the [re-probe](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7647683778). The server's `tool_timeout_sec`, 24 hours in the launch profile, then bounds the call.
- **Where each tool comes from**, by `core/src/tools/spec_plan.rs` at 0.177.3: `apply_patch` from the catalog's `apply_patch_tool_type`; `clock`, `request_user_input_async` and `send_message_to_user_async` from its `experimental_supported_tools`; tool search, which hides tool servers' tools behind it, from `supports_search_tool`. `view_image`, `sleep_tool`, `goals` and `shell_snapshot` are features, and `request_user_input` is `[tools.experimental_request_user_input]`. The MCP resource tools come with any tool server, and stay. That a seat has those, its own and no other: checked.
- **Subagents.** `[agents] enabled = false` turns their tools off, whatever the model selects, unless `[features] multi_agent_v2` is on. Source, 0.177.3: `Config::multi_agent_version_override` in `core/src/config/mod.rs`. `[features].multi_agent` is deprecated, and Codex warns at startup when the configuration sets it. Live, in the re-probe. That a window shows no such warning: checked.

### Its thread tools, and a home for each seat

- **The interactive client always adds its `codex_tui` thread tools**: a server of thirteen, or, when a configured server already has that name, six deferred ones: `list_threads`, `list_archived_threads`, `read_thread`, `wait_threads`, `set_thread_title` and `set_thread_archived`. No setting removes them. Source, 0.177.3: `tui/src/dynamic_tools_mcp.rs`, `app_server_session.rs` and `dynamic_tools.rs`.
- **They reach every conversation in the same `CODEX_HOME`.** With one home, a GM's session read a PC's conversation. Stand-in, in the [repair](https://github.com/joeloverbeck/campaign-unfolded/issues/14#issuecomment-7646741930). So each seat has a home of its own. That a seat then lists its own conversation alone, and can't read another's: checked.
- **`codex resume --last` finds a seat's conversation in its home.** So a seat keeps its home, and a later Codex session at the same seat can read an earlier one's conversation.
- **`resume --last` with nothing to resume** starts a fresh conversation, and ends only when it can't look. Source, 0.180.0: `tui/src/lib.rs`. Not run.
- **Linked homes share one sign-in.** A home whose `auth.json` is a link reads through it. A refreshed token is saved by renaming onto the link's target, so the link stays, under a lock beside that target, after a check that the stored sign-in didn't change meanwhile. This holds only for credentials kept in a file: a keyring entry is keyed by the home's path, hence `cli_auth_credentials_store = "file"`. Source, 0.177.3 and 0.177.4: `login/src/auth/storage.rs`, `storage_file.rs` and `storage_commit.rs`. No record shows a refresh through a link.

### What it reads above a seat's folder

- **The client walks up from its working folder for `.git`.** It loads an ancestor's `.codex/config.toml`, and scans `.agents/skills` up to the root that it finds. Skill instructions and bundled skills are on by default. Source, 0.177.4: `config/src/project_root_markers.rs`, `discover_project_root` in `config/src/loader/mod.rs`, `ext/skills/src/host_roots.rs`, `config/src/skills_config.rs` and `config/src/config_toml.rs`. Three settings stop it: `project_root_markers = []`, `[skills] include_instructions = false` and `[skills.bundled] enabled = false`. With all three planted above the seat, none is read: checked. Without the settings, all were. Stand-in, 2026-12-13.
- **`include_instructions = false` also keeps `skills.list` and `skills.read` away.** With a skill in its home and `host_skills_read` on, Codex offered both without that setting and neither with it. Stand-in, 0.179.0 on 2026-12-21.
- **An ancestor's Git folder stops the start at the folder-trust prompt**, even with `project_root_markers = []`, unless the working folder's canonical path has `[projects.<folder>] trust_level = "trusted"`. Source, 0.177.4: `read_remote_project_trust` in `tui/src/config_update.rs`, and `project_trust_key` in `config/src/loader/mod.rs`. Trust widens nothing here: `sandbox_mode = "read-only"` and `approval_policy = "never"` stay explicit. That a seat starts under such a folder: checked.

### Codex's background server

A client started with `--profile`, as every seat is, neither starts nor joins the background server. Source: `exclusion` in `tui/src/daemon_startup.rs`. On 2026-12-21, on 0.179.0, a seat's client was one process that left none behind after Ctrl-C twice. The same settings without `--profile` started an `app-server --managed-daemon` and its updater from the seat's home, which outlived the client and served its resume.

**Nothing checks this.** The check reaches its fake model with `-c`, and such an override keeps a client off the server by itself (`config_exclusion`).

A seat's window shows `⚠ 1 warning` for it, which F2 opens: `Running without the shared background server: --profile requires embedded mode.` Live, on [2026-12-21](https://github.com/joeloverbeck/campaign-unfolded/issues/117#issuecomment-7913954319) with 0.179.0. That there is no second warning and no other text: checked.

### The owner's Codex Cloud tasks

`tui_multi_backend` is on by default since `32734e51a9`. A client signed in with ChatGPT then adds the account's Codex Cloud tasks to the list that `/agents` opens, where whoever sits at the window could open one. The model's thread tools stay on the local conversations. Source: `tui/src/app/app_server_events.rs`. Codex 0.179.0 asked `codex-cloud-backend.chatgpt.com` once the list was open, on 2026-12-21. With `tui_multi_backend = false` it doesn't: checked.

### Model calls that Codex makes by itself

- **A title for each conversation.** As a fresh conversation starts, the client sends its first prompt again and asks for a title. No setting stops it. A continued one asks for none. Source, 0.179.0: `handle_active_thread_event` in `tui/src/app/thread_routing.rs`. It goes to `gpt-5.6-luna` only where the client's catalog lists that model (`tui/src/app/thread_title.rs`), and a seat's lists the seat's own alone. So it goes to that, at the seat's effort. Live, on [2026-12-21](https://github.com/joeloverbeck/campaign-unfolded/issues/117#issuecomment-7913954319). The check allows it and no other call.
- **A recap while the owner is away**, which `[tui] auto_recap = false` stops. Left on, Codex asks for one once a conversation has three completed turns and 30 minutes have passed since its terminal lost focus and its last turn ended, unless a turn is running, as one is while a seat holds its wait. `/recap` typed into the window would still ask. A client takes its terminal to have focus until it is told otherwise (`tui/src/tui.rs`), and leaving a `tmux` window with Ctrl-b d tells it so, if that window was also on show when the owner attached. A seat started by hand loses focus in any terminal that reports it. Source, 0.179.0: `tui/src/app/recap.rs`. A seat with the setting asked for none in 32 minutes, and one without it asked after 30. Stand-in, 0.179.0 on 2026-12-21. With the setting, 0.180.0 asked for none in 32 minutes either, on 2026-12-27, in the check's part `LeftAlone`.

### Earlier versions

- **0.177.4 against 0.177.3:** nothing changed for a launch profile. `--help` and `codex debug models --bundled` match. Source, 2026-12-13.
- **0.180.0** turned two features on by default, and neither needs a setting. `statsig_gates` asks OpenAI's service which switches are on for the account. All of `codex-rs` reads one, `codex_linux_pin_sandbox_helpers`, for the helpers of a sandbox that a seat never starts. `incremental_exec_tools` works in code mode alone. Source: `features/src/lib.rs`, `sandboxing/src/linux.rs` and `core/src/tools/spec_plan.rs`. The files that decide the background server, the title, the recap, the tools and the catalog are the same as at 0.179.0.
- **0.172.0, from Cuba Libre Unfolded:** what its sandbox and the approval policy `never` do in a folder that `unfolded_agent_players::folder` writes is in that module's rustdoc, from Cuba Libre #198 and #202. How a session waits 15 minutes in one shell command without a model call is in the rustdoc of `folder::CODEX_WAIT` and `docs/adr/0001-agent-sessions-are-woken.md`. That wait is a shell command's.

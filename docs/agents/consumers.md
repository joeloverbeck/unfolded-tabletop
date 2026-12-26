# Consumers

What each game needs from work that changes it: how it renders at the seat, how to verify it, how its pull requests merge, and its limits. Checked against each game's main on 2026-11-16, Campaign Unfolded's at `080e779` on 2026-12-16, and Poker Unfolded's at `78226e0` on 2026-12-21; each repository's own instructions win where they differ.

Before opening an issue or a branch in a game's repository, read this opening, each affected game's section and the section for the kind of change (`grep '^##' docs/agents/consumers.md` lists them). When a shared mechanism changes, check also [its boundary](../governance.md#which-boundary-covers-each-mechanism), [compatibility checks](#compatibility-checks) and, for adoption, [the merged pin](#adopting-the-merged-pin). For a comparison, see [Public evidence](#public-evidence).

**Setting up Claude Code or Codex for an agent player.** Start from what the games have already found of each client version, in [`clients.md`](clients.md).

To find the consumers' use of an item here, run `scripts/consumers-grep '<regex>'` (`--help`). It reads each consumer's checkout beside this one at its `origin/main` and prints a count for each, the matching lines with `--lines`, or the files with `--files`. A search of a working tree instead reads whatever branch is checked out, and the build output, evidence snapshots and stale worktrees under `target`, `local` and `.claude`.

Put `For #N.` on its own line in commit messages and pull requests in a game (checked on 2026-12-14 at `5b1d952a`: Cuba Libre's `.githooks/commit-msg` required `For #N` or `Part of #N` at the start of a line). Closing an issue is the owner's acceptance, so leave closing keywords out, unless the game's **Closing** bullet below says otherwise. GitHub reads a closing word before an issue number as a closing reference in a pull request body's prose too: on 2026-12-21, in the body of Poker's [#35](https://github.com/joeloverbeck/poker-unfolded/pull/35), "This body closed #34 while…" listed its #34 until the sentence was reworded. After each `gh pr create` or `gh pr edit`, read `gh pr view <n> --json closingIssuesReferences`; for a few seconds after a create it lists nothing. Each game deletes a branch on GitHub when its pull request merges.

## Changing shared text

For each sentence a change rewords, search every game's main for its first three words and its last three words (`scripts/consumers-grep --fixed --lines '<words>'`), since a test may read either end. A changed error type changes text too where a game prints its `Debug`: search for `fn main() -> ` returning a `Result`, whose error Rust prints as `Debug`. Name each match in the pull request.

## Changing a game's test

Search that game's Markdown for the test's name (`scripts/consumers-grep --lines --in '*.md' '<name>'`): its README and art notes describe what some tests check, numbers included. Update each match with the test.

## Adding a protocol request or status

A new `unfolded_seat_protocol::Request` or `Status` variant breaks a game that matches either type exhaustively. List each game's files that name the crate, `scripts/consumers-grep --files unfolded_seat_protocol`, and read each `match` on `Request` or `Status` in them for a `_` arm. Record the search in the CHANGELOG entry.

## Changing a public item's signature or behaviour

A change to a public item's parameters or return type, such as `Seat::respond`'s (#79), breaks each game that calls it. Run `scripts/consumers-grep --lines '\.<item>\('`, and read each match: a game's own method of the same name is no call. For a common name, such as `send`, list the files that name the item's package instead (`scripts/consumers-grep --files unfolded_seat_client`) and read each for calls. Record the callers in the CHANGELOG entry. Each caller's adoption is part of the work, checked against the branch before the change merges.

An item that does something else under the same signature, as `Connection::send` did after #233, reaches the same callers without breaking their build. Find them the same way: a search for the outcome or error that changed leaves out a caller that only unwraps the result. Name them in the pull request, a private game's only as [Public evidence](#public-evidence) allows.

## Rewriting an adapter

List the old file's user-facing strings (`git show main:<file> | grep -oE '"[A-Z][^"]+ [^"]+"'`) and account for each one in the pull request: kept, moved, or changed and why.

## Moving a pin

Run `cargo run --manifest-path …/unfolded-tabletop/Cargo.toml -p unfolded-dev-tools --bin move-pin -- <game checkout> <full commit hash>` (`-- --help`): it moves every manifest's pin together, Arkham's two included, and refreshes the lockfiles that the game's `--locked` checks read. Run it again with the same hash to refresh a lockfile that drifted. When a manifest was left behind at an earlier move, it refuses and names each pin; `--align` moves them all.

## Native inspection

The seat presses keys (`key`), drags a mouse button (`drag`) and turns the wheel (`scroll`) through Bevy's own input messages, so a seat test can drive a game's table camera through its real table: pan and Home by keys, orbit by a right drag and zoom by the wheel (#63). Cuba Libre's `native_right_drag_orbits_and_the_wheel_zooms_the_table_camera` drives a right drag, the wheel and Home through its real table. The seat cannot show that a real window delivers that input. That stays a person's inspection at a window: name it the owner's in a game's issue, and record in its pull request whether it was done.

## Held capture and comparison

Each game's "Held capture" below is run from that game's checkout through `held-start` (`held-start --help`), so the picture sits beside a record of the game's revision, whether its tree is clean, and the SHA-256 of the executable that ran. `compare-captures` reads both records and says when the two captures came from one executable, which cannot show a change:

```sh
cargo run --manifest-path …/unfolded-tabletop/Cargo.toml -p unfolded-seat-client --bin held-start -- \
  --require-success <requests> <short out-dir> <case> -- <game command>
cargo run --manifest-path …/unfolded-tabletop/Cargo.toml -p unfolded-dev-tools --bin compare-captures -- \
  <out-dir>/<before case>.table.png <out-dir>/<after case>.table.png [--threshold 3] [--crop <png>]
```

Record the "before" case with `--clean` from `main`, then the "after" case from the branch. For each case, use the executable from the full check when its build log ties that executable to the captured revision. If the check did not build the game, build it in the same checkout and keep that build log.

From a game's checkout, `cargo run` reads the game's `.cargo/config.toml` and builds both tools again (Arkham, 2026-12-15). Once this checkout has built them, run `target/debug/held-start` and `target/debug/compare-captures` from here instead.

Before rebuilding in the same target directory, copy the baseline executable and verify its SHA-256 against the held-start record. Use that copy for baseline repeats. Set `baseline_executable` to the path that ran and `out_dir` and `baseline_case` to the output directory and case name passed to `held-start`.

```sh
baseline_copy="$out_dir/$baseline_case.executable"
test ! -e "$baseline_copy" && test ! -L "$baseline_copy" &&
  cp -p -- "$baseline_executable" "$baseline_copy" &&
  baseline_sha=$(sed -n 's/^executable: .* sha256 //p' "$out_dir/$baseline_case.record") &&
  printf '%s  %s\n' "$baseline_sha" "$baseline_copy" | sha256sum --check --status
```

Continue after the hash check passes. Pass `--require-success` so a failed exchange still leaves a record and fails the command. Keep the output directory short to fit the 107-byte socket path limit. Each game's held capture below was run on its real inputs on 2026-11-16 (#52).

## Compatibility checks

For each consumer, resolve its current work-item allocation before queuing
verification. A row marked **Constitution default** uses the game's own
constitutional limit and any owner ruling that applies to the selected work.

At activation, name the consumers in scope, their checks and the evidence required before merge in the issue or PR. For adoption PRs, include the [merged-pin verification plan](#adopting-the-merged-pin). Refresh each consumer's `origin/main` before preparing its isolated checkout and use `move-pin` to select the pushed producer head. If a base moves before verification and the result must cover the newer base, inspect the intervening changes and rerun the affected checks there.

**Full checks.** Run each in-scope game's Verify command by default. Use the full route for migrations and changes to existing defaults, public signatures, renderer wiring or other shared behavior. Include every game when the change can affect them all. When both focused and full Cargo checks are planned, use the same workspace selection, features and target directory where possible. Take focused results from the full run when it already exercises the named case.

**Focused trial.** At activation of the next eligible change, the owner may select one trial for an additive, opt-in API whose source audit establishes that existing calls and defaults keep their behavior. Name a real entry point and the expected default behavior for every affected consumer. Require the full producer checks, a regression for the opt-in behavior and an executed check of each named consumer path. Use the full route when compatibility scope is uncertain, a named path cannot provide the expected evidence, or the patch changes any behavior covered by the full route. At closeout, compare elapsed verification time, any gaps and any fallback with the full route before the owner decides whether to keep the trial.

Run the consumer checks in separate recorded sessions, one game at a time. Keep the producer head, consumer base, command, log and terminal result. Use `run.json` where the recorder supplies it, and keep the exit code alongside the log otherwise. For a running record, check that the recorded process is still active and read the log's last completed phase. Report the result and elapsed time when each game finishes. After an interruption, resume with the first incomplete command. Record the results in the producer PR. Consumers without an adoption PR take the change at their next production pin move.

### Verification worktrees and targets

Keep task-private worktrees, Cargo targets and evidence for the owner. For a
compatibility-only checkout whose cleanup the owner approved, retain its check
record outside the worktree and remove the approved worktree and target after
the producer merges.

## Public evidence

Before assembling a public draft or inventory, verify the expected sources with `gh repo view OWNER/REPO --json nameWithOwner,visibility`. Select evidence by exact `owner/repository` from the confirmed `PUBLIC` matches. Omit unverified or conflicting sources. Reordering the inputs or adding an unfamiliar checkout must leave the selection unchanged.

Keep private routes, paths, identifiers and detailed evidence in the owning repository. Before publishing, check the final text, links, attachments and commit messages against the selected sources and the [private consumer rule](../../CODING_STANDARDS.md#consumers). Check for local paths and private details even in excerpts from a public source.

## Cross-repository specs

When a single specification spans this repository and one or more consumers:

- Merge the shared-library PR into `main` first so each adopting consumer pins an immutable merged commit, never an unmerged branch.
- Keep each consumer's pin move and adapter migration in an isolated branch/PR so the pin and adapter remain atomically reversible together, separate from unrelated consumer work.
- Follow each repository's own `CLAUDE.md` and tracker rules for branch layout, merge mechanics, work-item limits and issue closure. Apply [Public evidence](#public-evidence) to anything shared publicly.

## Adopting the merged pin

Plan which checks each consumer can carry forward and which checks and
native probes must run again at the merged pin. For probes that claim
results for a specific executable, record its SHA-256 and repeat them if the
final build produces different bytes.

To read what a pin move brings a consumer, run
`git diff -U0 <its pin>..<the new revision> -- CHANGELOG.md` in this checkout: its
`+` lines are the entries added between the two revisions.

Move each adopting consumer's pins to the producer's merge commit with `move-pin`.
Exact-head consumer CI suffices for rechecking the pin when all three conditions
hold. The consumer's delivery gates still apply, including [Cuba Libre's full
native hardware suite on the reviewed delivery head](https://github.com/joeloverbeck/cuba-libre-unfolded/blob/main/docs/agents/native-tests.md#tickets-and-deliveries)
and [Baseball's equipped-machine delivery checks](#baseball-highlights-unfolded).

- The producer trees match, as checked with `git diff --quiet <verified-producer-head> <producer-merge-commit>`.
- The consumer's current base is the base used for its previous verification.
- The diff from the verified consumer head changes only the shared revision in its manifests and lockfiles.

Otherwise, bring in the current consumer base, review the delta, and rerun the affected consumer checks on the merged producer pin before merging the consumer PR.

### Live base for a final check

Before queueing an expensive consumer delivery check, run
`gh pr list --base main --state open` in the consumer checkout. Inspect the
changed paths of likely overlaps with `gh pr diff <number> --name-only`. If an
incoming merge affects the planned check and is close to landing, schedule the
run after it lands when practical.

Confirm the recorded comparison base is still live before queueing. Recheck it
inside the queued command after slot admission, before the build or native suite
starts. Use the game's live-base check or compare the revision from
`git ls-remote --exit-code origin refs/heads/main` with the recorded base.
When the base moved, inspect the intervening changes and bring in the new base
before running affected checks.

## Arkham Unfolded

- **Seat host:** keeps Bevy's pipelined rendering. A change to the render world is exercised only here.
- **Verify:** Record `scripts/check` with `scripts/tools record-check --output-dir <fresh-dir> -- scripts/check` and retain `run.json` and `check.log`. The check starts its own memory scope and checkout lock through `scripts/dev`. Run it outside another `systemd-run --scope` to avoid a duplicate unit name. For cache maintenance, Arkham’s explicit `scripts/tools target-prune --delete` acts on the owner's target even in a worktree with a private `CARGO_TARGET_DIR`. Its root manifest and `tools/Cargo.toml` both pin unfolded-tabletop; move them together. The real-table seat tests are ignored by default. Run them with `ARKHAM_GATHERING_TEST_ASSETS` set to the `asset_root` in `~/.config/arkham-unfolded/gathering.toml` (README, "Evidence limits", lists the commands). [Recorded checks](https://github.com/joeloverbeck/arkham-unfolded/blob/main/docs/agents/local-builds-and-checks.md)
- **Held capture:** requests `--request '{"op":"settle"}' --request '{"op":"capture","path":"table.png"}'`, game command `target/debug/arkham-tabletop --experiment gathering --agent-seat --save <fresh path>`. Compare with `--threshold 3`. If the comparison exceeds it, repeat with the same baseline executable and record the pixel count, maximum difference and bounds before attributing the change to the code. Batch form, with `capture` and `quit` requests on standard input, still works.
- **One-shot capture:** the ignored art test captures the pouch through `capture::when_ready`. Name the test after `--`, not before it, and set `ARKHAM_POUCH_RENDER_DIR` to a directory that does not exist yet, which the test creates: `ARKHAM_GATHERING_TEST_ASSETS=<collection> ARKHAM_POUCH_RENDER_DIR=<new dir> scripts/dev cargo test --locked --features tabletop --lib -- --ignored --exact gathering_tabletop::art::tests::real_collection_loads_every_verified_image_font_and_pouch`.
- **Merge:** after CI's "Rust checks" passes, use `scripts/tools merge-reviewed --pr <n> --head <sha> --base <main sha>`. Auto-close is off. Close an accepted issue with `scripts/tools publish comment --issue <n> --body-file <f> --close` (`docs/agents/github-administration.md`).
- **Public text:** issues, comments and PR bodies go through `scripts/tools publish` (`issue`, `comment`, `pr-body`), whose preflight refuses private path forms. Name an evidence file by its case or file name, never by a `local/…` path.
- **Tools in a new worktree:** the first `scripts/tools` call builds `arkham-tools` into `target/agent-tools`, which takes about two minutes. Use the shared checkout's `scripts/build-slot -- scripts/tools <arguments>` from Arkham. Checked on 2026-12-14 at `2509f2db`: when `tools/` was unchanged and the owning checkout already held `target/agent-tools/debug/arkham-tools`, invoking that executable directly ran `publish` and `merge-reviewed` without rebuilding in the worktree (leaving worktree `scripts/tools` for checks that build or test the worktree's `tools/` crate).
- **Work-item limit:** Constitution default. Read
  [Arkham's current allocation](https://github.com/joeloverbeck/arkham-unfolded/issues/89#issuecomment-6577345060) and its owner rulings before activation.
- **Pins a whole response:** `gathering_tabletop::seat::tests::nothing_hidden_appears_in_what_the_seat_reports` pins the response's top-level keys. A new response field changes it.
- **Motion captures.** Start from a `gathering_draw_review` save with its recorded revision, view and choice. For the action draw, activate `deck:tony` at that revision to open its menu, then activate the recorded draw choice. Capture during the turn after `{"op":"advance","steps":13}`. Advance by another fixed count long enough to land, then use `{"op":"settle","steps":0}` to confirm the table is settled before capturing the landing. Send the same requests in both runs. A short `settle` can return `unsettled` during motion, which makes `held-start --require-success` fail. [Draw review saves and routes](https://github.com/joeloverbeck/arkham-unfolded/blob/main/docs/experiments/gathering-setup.md#card-draw-review-preparation)

## Netrunner Unfolded

- **Seat host:** pipelined rendering disabled.
- **Verify:** `target/debug/netrunner-dev record local/verification/check-<rev> -- scripts/check`. Build the recorder with `cargo build --locked -p netrunner-dev` (`docs/agents/development.md`).
- **Held capture:** requests `--request '{"op":"activate","revision":0,"component":"play-corp"}' --request '{"op":"settle"}' --request '{"op":"capture","path":"table.png"}'` (or `play-runner`), game command `target/debug/netrunner-tabletop --assets <turns-assets> --agent-seat`. It opens on the seat choice, and the activation and `settle` reach a table with counters. A start without a save deals a fresh HQ hand, so two starts differ there and nowhere else; `--ignore` the hand's box, which `compare-captures` prints, or compare starts from one save. Batch form still works. The ignored `tabletop::tests::actual_renderer_uploads_required_images_and_refuses_changed_pixels`, with `NETRUNNER_ART_ROOT` set to the turns assets and `NETRUNNER_RENDER_CAPTURE` to a new PNG path, captures the real renderer.
- **Merge:** `gh pr merge --merge --match-head-commit <sha>`, after CI's "Rust checks" passes.
- **Work-item limit:** Constitution default.

## Cuba Libre Unfolded

- **Seat host:** pipelined rendering disabled at the seat. Its own admission waits on its render-world pipeline flag.
- **Worktrees:** Checked on 2026-12-14 at `3d2432ca`: Cuba Libre's `docs/agents/parallel-work.md` kept worktrees under `local/worktrees/<branch>` inside its owning checkout (avoiding external-worktree pitfalls such as Cuba Libre #599), and `scripts/heavy` defaulted `CARGO_TARGET_DIR` to `local/target-<branch>` for any non-main worktree when `CARGO_TARGET_DIR` was unset (passing `--setenv="CARGO_TARGET_DIR=..."` to `scripts/detached` overrode it).
- **Verify:** Checked on 2026-12-14 at `5b1d952a`: from a clean candidate checkout, `scripts/detached --setenv="CARGO_TARGET_DIR=$CARGO_TARGET_DIR" scripts/check` followed by `scripts/detached --wait <run-dir>` ran `scripts/check` in a detached service and printed the granted memory allowance and any competing build at admission (`docs/agents/parallel-work.md`); when running `scripts/heavy scripts/check` in the foreground, wrap it in `timeout 900` and inspect the scope-allowance line at the top of its log (in #180 on 2026-12-14, Cuba Libre's `integration` binary stalled in the `6G/7G` scope). CI runs `scripts/check` on every pull request, and `main` requires it.
- **Delivery native suite:** Checked on 2026-12-14 at `3d2432ca` (after Cuba Libre #608): for a standalone native-changing PR to `main`, run `CUBA_TEST_CARDS="${XDG_DATA_HOME:-$HOME/.local/share}/cuba-libre-unfolded/cards" scripts/native-shards --test-threads=4 --check-live-base` from the worktree (confirm `check live base: true` in its `run.log`; fall back to `--test-threads=2` after a capture timeout or renderer out-of-memory exit) and follow it with `scripts/detached --wait <evidence-dir>`.
- **Held capture:** run from its checkout, since its art resolves against the working directory: requests `--request '{"op":"settle"}' --request '{"op":"capture","path":"table.png"}'`, game command `target/debug/cuba-libre --cards <cards> --save <fresh path> --agent-seat`. Two starts of the unchanged table were identical.
- **Its own lock:** checked on 2026-12-16 at `fd146aaf`, `scripts/heavy` and `scripts/detached` waited on Cuba Libre's own lock, not on this repository's `scripts/build-slot`, so they could start beside another session's build. Run `scripts/heavy` through `scripts/build-slot`, and start a detached run only when `scripts/build-slot --status` shows the slot free. Exception, as read on 2026-12-22 at `8b0c6f6f`: `scripts/native --changed-since REV --list`, for a change's native verdict, needs no slot once a passing `scripts/check` of the same checkout, clean head and target has logged `check phase: test build`; one that logged `reused covered phases` built no tests. The command entered `scripts/heavy` itself and, without `--list`, also ran the regressions it listed. At `e7d0f8f9` it had queued for 1,171 s and then run for 5 s beside other Cargo runs ([Cuba Libre #722](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/722)).
- **Hover dwell:** resting on a map space starts its status dwell, and the seat refuses input as busy until it settles. `point` and `settle` before a `drag`, `scroll` or `activate` there.
- **Kidnap die skip:** the die holds the table unsettled until it lands. While it is in the air, its adapter's `Game::interrupts` lets through an activation of the tray, `kidnap-die`, and Enter or Space naming `kidnap-die` in `"focused"`. All other input is refused as busy. `native_seat_skips_the_die_by_enter_space_or_a_click_on_the_tray` sends each of the three (#77).
- **Loops:** `native_controls_hover_camera_finish_and_process_restarts` and `native_terror_bells_loop_seamlessly_out_of_step_and_hover_their_space` cross the water and Terror loops with `advance`, two steps a request, and check that each reply took its steps on a settled table (#62).
- **Native capture.** Use the shared checkout's build slot for `scripts/heavy cargo build --locked --bin cuba-tools`. A warm rebuild after a pin move crossed the Cargo-tree memory threshold (#136). From the planned checkout, run `cuba-tools check-native-assets <cards>` with that tool before compiling the native test target. Use the admitted directory for `CUBA_TEST_CARDS=<cards> scripts/heavy scripts/native --test-threads=1 <name-filter>`. The runner fails when the filter selects no regression. Set `CUBA_NATIVE_EVIDENCE` to a new directory and verify that the named regression ran and passed.
- **Merge:** `gh pr merge --merge --match-head-commit <sha>`, after CI passes. `main` requires the branch to be up to date: when `main` moves, merge it in, run `scripts/check` again and wait for CI. At `655b0c9`, on 2026-12-21, a comment in `.github/workflows/check.yml` said that a change to `Cargo.toml` and `Cargo.lock` had restored only part of CI's cache in #577, whose `scripts/check` then took 1964 s under a 45-minute job timeout. That day the "Rust checks" job took 21 minutes on the head of [#717](https://github.com/joeloverbeck/cuba-libre-unfolded/pull/717), which changed both files. Read the job's steps before treating such a run as hung.
- **Closing:** at `655b0c9`, on 2026-12-21, `docs/agents/issue-tracker.md` asked for `For #N` or `Part of #N` and said that merging closed no issue, GitHub's auto-close being off. An issue closed only once each acceptance criterion was met and no owner acceptance was outstanding, and its native captures were pruned after.
- **Record:** each issue or pull request names the revisions of Arkham, mudsong, Netrunner and this repository that it inspected, the source locations, and a disposition (its foundation 3, "Before every feature"). Its pull request also names the constitution rules consulted.
- **Planted fault:** at `655b0c9`, on 2026-12-21, `scripts/breakage` ran this repository's `plant-fault` through `cuba-dev plant-fault`, with `--receipt` and `--edit-times`, and `scripts/check-breakage`, a phase of `scripts/check`, asserted on its exit statuses and on lines of its receipt. A change to the command's options, exit statuses or receipt needs a change there.
- **Work-item limit:** Constitution default.

## mudsong (private)

- **Seat host:** compiles each pipeline before its frame.
- **Held capture:** `held-start` with a `settle` and a `capture` request, followed by its own seat command.
- **Verify and merge:** its README, "Working here". Its merge command verifies the exact head itself, and refuses when its main has moved.
- **Work-item limit:** set by the owner's newest ruling on its limit issue. Each adoption of a change from this repository needs a slot of its own: read that ruling before opening anything there.
- **Card motion:** its cards move on its fixed screen and turn there and in its scene by narrowing, with its own easing and staging, so it does not use `card_motion` (Cuba Libre #141).

## Baseball Highlights Unfolded

- **Verify.** CI runs `scripts/check` for formatting, tests without the table,
  typechecking every target, tabletop input, label and playback tests, and the
  native smoke harness's tests. Move the pins in the root manifest and
  `tools/Cargo.toml` together. For final manifest or pin changes, run
  `scripts/check --delivery --base REV --list` to identify equipped-machine
  checks, or run the full detached delivery check with
  `scripts/delivery-detached <fresh-record-dir> --base REV --assets <main-checkout>/local/issue-43/assets`.
  In a worktree, set both `CARGO_TARGET_DIR` and `CARGO_BUILD_BUILD_DIR` outside
  the worktree (its `docs/agents/scratch-cargo.md` isolates scratch builds from
  the owning checkout, and an unignored build directory inside the worktree
  fails `delivery-detached`'s clean-tree check). Retain the evidence as
  described in
  [Baseball's delivery verification guide](https://github.com/joeloverbeck/baseball-highlights-unfolded/blob/main/README.md#repository-checks).
- **Merge:** with a merge commit after CI passes on the reviewed head; activating its issue authorizes pushing the branch and opening the pull request (its `CLAUDE.md`).
- **Playback:** its draw and recycle beats and its Press Box transfers play through `card_queue`; the seat reports a transfer in flight as unsettled.
- **Shuffle capture:** the desktop registers the shuffle renderer. Use `scripts/native-routes game-one-late-recycle` under Xvfb for rendered recycle carry and skip evidence. The agent seat serves without the shuffle systems. For the exact rolled carry under the 9× stadium scale, run `cargo test --locked --bin baseball-highlights-unfolded packet_faces_follow_their_scaled_and_rolled_bodies`.
- **Build slot:** at `ec428b3`, on 2026-12-22, `baseball-tools` mounted `unfolded_dev_tools::build_slot` as `build-slot`, and `scripts/delivery-detached` ran `baseball-tools build-slot --cargo-threshold-mib 512 --scope-threshold-mib 2048 -- ...` (forwarding `BUILD_SLOT_MIN_FREE_GIB`) without a sibling checkout of this repository. Its manual host probe `tools/tests/delivery-detached.sh` (not run by `scripts/check` or CI) also passed `--quiet-seconds` and `--poll-seconds` and asserted on `--status` (`build-slot: quiet at this sample.` or `build-slot: busy with `, `build-slot: free disk:`, and `(minimum 20 GiB).`), `BUILD_SLOT_MIN_FREE_GIB` refusals (exits 1 and 2, `build-slot: refusing build:` and `invalid BUILD_SLOT_MIN_FREE_GIB`), `build-slot: queue `, `build-slot: waited .* for run-`, and queue-wait interrupts. A change to those options, the 20 GiB default, exit statuses, or log lines needs a change there.
- **Work-item limit:** Constitution default.

## Between Tides (private)

- **Verify:** `cargo xtask verify`, its one check, which must pass on the new pin.
- **Held capture:** in the Bevy 0.20.1 pass, on 2026-12-15, `held-start` could not drive its seat. Run each executable directly, by the capture route its own instructions give. Name each picture `<case>.<name>` and write a `<case>.record` beside it with the `executable:` line that `held-start` writes, so that `compare-captures` can tell whether two captures came from one executable.
- **Closing:** on 2026-12-16 its instructions asked a pull request that completes an issue to name that issue with a closing keyword. That rule wins over `For #N` above.
- **Merge:** each piece of work reaches its main through its own pull request once its check passes on the exact head and the owner has chosen everything a player sees in it. An extraction's issue there links each pull request here and in the games it migrates, and records the new revision and the rollback, which is reverting the pins.
- **Pins:** every package from this repository and the `wgpu-hal` patch come from one revision, moved together.
- **Planted fault:** on 2026-12-21 it ran this repository's `plant-fault` from its pin, and its check held that use. A change to the command's options, exit statuses or report needs a change there.
- **Work-item limit:** set by the owner for each run of its work.

## Campaign Unfolded

- **Bevy in its window only:** at `080e779`, on 2026-12-16, its window, `campaign-window`, drew with Bevy 0.20.1, which `window/Cargo.toml` required exactly, beside `unfolded-tabletop` with `seat`; its table's package, `campaign-table`, reached no Bevy. It pinned this repository at one revision, `8d470d2`, in `table/Cargo.toml`, `window/Cargo.toml` and its workspace root's `wgpu-hal` patch; the [Campaign Unfolded waiver](../governance.md#campaign-unfolded-waiver) lists the packages its lockfile held from here. With `--agent-seat` the window sat the agent seat instead of a display, where `window/tests/window.rs` drove and pictured it. `scripts/real-window` ran `window/tests/real_window.rs` on an Xvfb display, opt-in and outside CI. It did not use `held-start`.
- **Seats:** at `080e779`, on 2026-12-16, its headless text table held its seats in `Seats` and served them on `Transport`, and its seat's MCP server, `campaign-seat`, reached the table through `client::request`, which asked with `Connection::ask`. `table/tests/running.rs` ran the real `campaign-table` and `campaign-seat` over the table's socket; `an_agent_seat_and_the_owner_play_the_same_running_table_until_the_party_stops` played through all three. Its window played the owner's seat at the same running table through `client::request`, and on a display `agent_transport::window_waker` woke it whenever the table told it something.
- **Verify:** at `080e779`, on 2026-12-16, `scripts/check-workspace` ran formatting, Clippy with warnings denied and the workspace's tests, among them the table's `shared_pins` over its manifests and `bevy_version` over its lockfile, then a check that the table's package reached no Bevy. CI ran it without the window's package, whose tests drew on a GPU. `scripts/check-docs` checked its Markdown's local links with Lychee 0.24.2. CI ran both on every pull request, with the tests of `tools/party-readback`, which kept its own manifest and lock and pinned nothing from here.
- **Adopting a revision:** at `080e779`, on 2026-12-16, [its engineering foundation](https://github.com/joeloverbeck/campaign-unfolded/blob/main/docs/foundation/engineering.md#before-settling-a-spec), step 4, had Campaign pin a mechanism that moved here for it at the merged revision only after the shared and migrating consumers' pull requests merged, each affected local `main` was pulled and its required checks passed there, and had its spec or linked work record those pull requests, revisions and results. An unmerged branch pin did not count.
- **Merge:** on 2026-12-16 its instructions at `080e779` named no merge command, and its `main` had no branch protection. [#19](https://github.com/joeloverbeck/campaign-unfolded/pull/19), its first pin of this repository, merged with a merge commit after CI passed on its head. At `deeaab1`, on 2026-12-21, `docs/agents/merging.md` had the agent merge its own pull request with `gh pr merge --merge` once the hosted checks passed, after commenting the code review's reports and a publication record on it.
- **Closing:** at `deeaab1`, on 2026-12-21, `docs/agents/merging.md` had a pull request carry a closing reference to each ticket it completed, and to its spec when it completed the spec, checked against `closingIssuesReferences`, and `Part of #N` for a ticket resolved elsewhere, such as in another repository.
- **Planted fault:** at `4fe3f71`, on 2026-12-21, `scripts/mutate` ran this repository's `plant-fault` with `--edit-line`, from the example `plant-fault` of `campaign-table`, and passed on its exit statuses 0, 1, 2 and 130. No test of Campaign's held the script, so a change to the command's options or exit statuses needs a run of the script by hand there. On 2026-12-21 Campaign's [#166](https://github.com/joeloverbeck/campaign-unfolded/issues/166) asked for a check to hold it.
- **Work-item limit:** Constitution default. At `080e779`, on 2026-12-16, its constitution, revision 2026-11-28.1, recorded no limit of its own, so `WORK-3`'s three completed work items applied.

## Poker Unfolded

- **`unfolded-random` only:** at `78226e0`, on 2026-12-21, Poker's one manifest, `Cargo.toml`, pinned `unfolded-random`, its only dependency, at `c56ee74`, under the [Poker Unfolded waiver](../governance.md#poker-unfolded-waiver). The game offered a fresh seed and left callers to bring the seeds for a live evening's first button and each live deal; only Poker's tests did either then ([each call](../governance-history.md#randomfresh_seed-and-unfolded-randoms-generator-index-and-shuffle)). Poker was a library without Bevy or a window, so no held capture, native inspection or `wgpu-hal` patch applied to it.
- **Changing the generator's sequence:** at `78226e0`, on 2026-12-21, Poker's tests worked out the expected button and deck with `unfolded-random` itself, so those expectations would not catch a changed sequence. `a_member_cannot_tell_apart_two_seeds_that_deal_them_the_same_cards`, in `tests/game/live_views.rs`, would: a search with the present sequence found the five seeds that it compares with a first one.
- **Verify:** at `78226e0`, on 2026-12-21, `scripts/check` checked its documents, local links, art files and the digests of its accepted rule files, then ran formatting, Clippy with warnings denied and the locked tests. It needed Lychee 0.24.2, and ran offline once `cargo fetch --locked` had fetched the pinned revision. `scripts/test-check-art` exercised some of the check's refusals in a disposable checkout. On every pull request CI ran `cargo fetch --locked`, then both scripts with Cargo offline.
- **Adopting a revision:** at `78226e0`, on 2026-12-21, [its engineering foundation](https://github.com/joeloverbeck/poker-unfolded/blob/main/docs/foundation/engineering.md#when-extraction-is-warranted) had Poker adopt a shared change only after the shared pull request and every affected consumer's had merged and passed their checks on each main, at one merged revision for every package. A branch dependency or a local copy did not count.
- **Merge:** on 2026-12-21 its instructions at `78226e0` named no merge command, and a ruleset on its `main` required the `checkout` check to pass, without requiring an up-to-date branch. [#28](https://github.com/joeloverbeck/poker-unfolded/pull/28), its first pin of this repository, merged with a merge commit after that check passed on its head and the owner accepted that head.
- **Closing:** at `eae951c`, on 2026-12-21, `docs/agents/issue-tracker.md` asked for `For #N` while work or acceptance remained. It allowed a closing reference only where closure was authorized and the merge met every remaining criterion of that issue, and had `closingIssuesReferences` verified against that set before merging.
- **Planted fault:** at `79a6a40`, on 2026-12-24, the example `plant-fault` ran this repository's command at the pin, `6251337`, under the [planted-fault waiver](../governance.md#planted-fault-waiver), and handed it the arguments as they came. Poker's README gave the command with `--require-failed-test`, for one fault with `--edit` or `--edit-line`, and for a list with `--fault`, `--receipt` and `--expect-missed`. No check of Poker's ran the example. A change to the command's options, exit statuses, receipt files or closing lines needs a change to that README.
- **Window:** at `e05499e`, on 2026-12-22, Poker's workspace held the game, `staged-hand` and `window` (package `poker-window`), its first Bevy window, under the [Poker Unfolded window waiver](../governance.md#poker-unfolded-window-waiver). `Cargo.toml` and `window/Cargo.toml` pinned this repository at `46c4a54`. `Cargo.toml` took the `wgpu-hal` patch at that revision, and the lockfile held Bevy 0.20.1 and wgpu 30.0.2 once each. `tests/shared_tools.rs` ran `shared_pins` over those two manifests and `bevy_version` over the lockfile, inside `scripts/check` and so on every pull request. `window/tests/native/desk.rs` read each real X11 window's bounds and pixels with `window_capture`'s `geometry` and `capture`, at 3072×1728 and at 6144×3456 with scale 2. `scripts/check-window` ran that test on Xvfb with xdotool on a developer's machine only. The window's build did not fit hosted CI's five minutes, and the whole run took about 40 minutes. At `79a6a40`, on 2026-12-24, both manifests pinned `6251337`; a run at `576cf18`, which differs in the README alone, took 639 s with its building. A change to those calls, to what `shared_pins` or `bevy_version` accepts, or to the patch needs both of Poker's checks to pass again. Before changing one of them, read the [Poker Unfolded window waiver](../governance.md#poker-unfolded-window-waiver) for what returns to the owner and what needs a reassessment.
- **Live evening:** at `5136587`, on 2026-12-26, `files/` kept the owner's introduction through `unfolded-record-replacement`'s `read` and `replace`, under the [Poker Unfolded live-evening waiver](../governance.md#poker-unfolded-live-evening-waiver). Of the open tickets of its spec [#85](https://github.com/joeloverbeck/poker-unfolded/issues/85), [#99](https://github.com/joeloverbeck/poker-unfolded/issues/99) was to bring in the agent transport, `seats`, `client`, `window_waker` and the shared launch of #279, #280 and #281. Poker used none of those on that day. `scripts/check` tested `files/` on every pull request, and Poker's README named the `.previous` and `.lock` files. A change to what `read`, `replace` or `Error` do needs that check to pass again, and a change to those names needs a change to that README. Before changing any of these mechanisms, read that waiver for what returns to the owner and what needs a reassessment.
- **Work-item limit:** Constitution default. On 2026-12-20 the owner continued past it, in the "Allocation" of its spec [#19](https://github.com/joeloverbeck/poker-unfolded/issues/19), for that spec and the art direction study before it, and nothing else. There a ticket and its retrospective follow-up counted as one item, and the count was to reset only once the owner had played a hand at the window. Spec #19 closed on 2026-12-21, and the count had not reset. Poker #28 recorded ten merged pull requests when its work started. Poker's instructions at `78226e0` required the owner's decision at three or more, so work outside that allocation needed a new one.

Keep this public file to what kind of change each game needs. Leave out mudsong's and Between Tides' paths, identifiers and content.

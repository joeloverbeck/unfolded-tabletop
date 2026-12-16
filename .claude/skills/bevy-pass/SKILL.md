---
name: bevy-pass
description: Move this repository and every game that draws with Bevy to a new stable Bevy release, in one pass. Use when a Bevy release is out, a game's Bevy is behind this repository's, or Jon asks to update Bevy.
---

# The Bevy pass

The rule is [ADR 0001](../../../docs/adr/0001-keep-every-game-on-the-newest-bevy.md): every game that draws with Bevy builds on the newest stable Bevy and its wgpu, all on one version, with one pass for each release. Its consequences say what each game's move must show, which work-item slots a pass takes, and how much of Jon's attention it may take. A question beyond that ceiling stops the pass.

One issue here owns the pass. This repository is public, so mudsong and Between Tides appear in its issue, pull requests and commits by name and link only. Their routes, paths and evidence stay in their own repositories.

## 1. Inventory, before any agent

`scripts/consumers-grep --fetch --in '*Cargo.toml' --files '^bevy = '` lists the consumers that require Bevy. fettle and calipers require Bevy but are not games, so ADR 0001 leaves them out until Jon adds them; calipers is archived.

Write one row per game, each column a lookup:

- **pin:** the revision its manifests pin, and what moving it brings: `git diff -U0 <pin>..<pass head> -- CHANGELOG.md`. An old pin makes the move an adoption too: in the first pass, Netrunner's two-week-old pin brought three breaking changes.
- **check:** whether its verification calls `unfolded_dev_tools::bevy_version` (`scripts/consumers-grep --files bevy_version`). A game whose verification does not call it yet adds the call with its move.
- **written versions:** `git grep -n -F` for the old Bevy and wgpu versions outside its lockfiles. Arkham's renderer gate names `wgpu-hal`'s version, so it moves at every wgpu release.
- **slot:** what ADR 0001 grants the game. A game it does not cover counts the move against its own limit, and one without room is a question for Jon.
- **rules:** read in the game's own checkout:
  - its constitution revision, whose AUTH, OPS and PUB text differs between revisions;
  - the review it requires before merge, and the reviewers that review launches;
  - its merge route and its rule for closing an issue.

  A game's own instructions win over [`consumers.md`](../../../docs/agents/consumers.md). For example, one game requires a closing keyword where `consumers.md` says `For #N`.
- **capture:** its "Held capture" in `consumers.md`, and the real inputs that capture reads.
- **checkout:** whether Jon's checkout is clean and on `main`, so it can be fast-forwarded at the end.

Put the rows in the pass issue. Then ask Jon, in one message, everything the rows leave open. In the same message, list every agent the pass will launch, each with its model and effort: one agent per game, and each game's reviewers. Ask too whether to stop the shared `sccache` server before the merge of the one game whose verification waits while that server holds over 2 GB. The inventory is done when every game has a full row and Jon has answered.

## 2. This repository first

1. Move the `bevy` requirement, and every current mention of the old versions that `git grep -n -F` finds outside `vendor/` (the README names both). Past CHANGELOG entries stay as they are. Run `cargo update -p bevy`, then `cargo update -p` for each `wgpu*` and `naga*` package in `Cargo.lock` except `wgpu-hal`.
2. When the release brings a new `wgpu-hal`, carry the patch as `vendor/wgpu-hal/ARKHAM_PATCH.md` says. First diff the old and new pristine packages: if no patched file changed, the patch applies unchanged. If wgpu's major version changes, take ADR 0001's measurement before porting the patch.
3. Write the CHANGELOG entry as **Breaking**, with a **Moving your pin** list the games follow: the game's own `bevy` line first, since with the old line `move-pin` refuses and puts everything back; then `move-pin`; then the wgpu and naga updates of step 1 in each lockfile that holds Bevy; then `bevy_version`, which names any package left behind.
4. Run `scripts/check`, open the pull request and have it reviewed. Fold in the review's fixes and a merge of `main` **before** any game agent starts, so every game verifies against one head.
5. From then on, leave this repository's tree as it is until it merges. A merge commit whose tree equals the verified head is what lets each game carry its checks forward ("Adopting the merged pin" in `consumers.md`).

For the `PUB-1` record, take the file list from `git diff --stat <main> <head>`. Check a removed vendored file against the pristine package before calling the removal upstream's.

## 3. Each game, against the pushed head

Launch one agent per game, and let only one build at a time: Bevy builds and GPU runs never overlap. Each brief carries ADR 0001, the game's row, the pushed head, the game's row in `consumers.md` and the lessons below.

The agent works from a fresh `origin/main`, in the worktree and target that the game's instructions name:
1. Follow the CHANGELOG entry's **Moving your pin**, to the pushed head.
2. Run the game's full check, and take a held capture from `main` and one from the branch.
3. Open the pull request, and stop before merging.

- **Capture tools:** run `held-start` and `compare-captures` from this checkout's `target/debug`. A `cargo run --manifest-path` from a game's worktree reads the game's `.cargo/config.toml` and builds them again. A capture request takes a plain file name, and the picture is written as `<case>.<name>`.
- **Machine:** other sessions build during a pass, so every heavy command goes through `scripts/build-slot`, with the `timeout` inside it: `build-slot -- timeout N <cmd>`. A `timeout` around it also counts the time spent queueing, and the run can die before it starts. `build-slot` refuses to start with under 20 GiB free, and the games' targets fill the disk (Arkham's alone took 31 GB): check `df` before each heavy run.
- **Cuba Libre:** its heavy runs take their own lock, which `build-slot` does not see. Start them only when no other build runs.
- **Arkham:** `scripts/tools worktree add` builds into Jon's target. Use a plain worktree with a private `CARGO_TARGET_DIR`.
- **Baseball:** `native:glove` can miss its 12 s limit for a window to start on a loaded machine. Keep the failed record, retry that check with `BASEBALL_NATIVE_TIMINGS=1`, then run a fresh full delivery. `--reuse-evidence` from a failed record reuses nothing.
- **A capture difference:** thin geometry, such as card outlines or a sea's wave strokes, can shift by a few levels between two builds. Take each capture twice from one executable. Blame the engine for a shift only when a repeat of the same executable shows it. Judge whether a difference is visible from a histogram of the differences and a crop of the worst pixels at 4×, with the changed pixels marked.
- **No rendering change here:** before a game's pull request says that this repository changed nothing that renders, run `git diff --stat <game's pin> <head> -- . ':!docs' ':!*.md' ':!dev-tools' ':!vendor' ':!Cargo.lock'` in this checkout.

A game is done when its pull request is verified against the pushed head, and the result is recorded in this repository's pull request.

## 4. After this repository merges

1. Each game moves its pins to the merge commit with `move-pin`, in a commit that changes only the revision.
2. The new revision changes the bytes of every game's executable, so every game repeats its captures from its final build. Keep each `before` capture, and the copy of each `before` executable, until the pass ends.
3. On its final head, each game runs again the checks that its rules and "Adopting the merged pin" require.
4. Rewrite each pull request's body around its final head, with a Publication (`PUB-1`) section. Point any link to this repository at the merge commit. A fix made after review goes back to the reviewer that asked for it, as a resumed agent: list that agent for Jon first.
5. Merge each pull request by its game's own route. Remove its worktree and target as soon as it merges. Fast-forward Jon's checkout only when it is clean and on `main`.

## 5. Closeout

When every game has merged, or has kept its pin with an issue in that game:
1. Post the result on the pass issue: each game's pull request, merge commit and issue, what the captures showed, and the burden measured against ADR 0001's ceiling.
2. Name the evidence still kept, so Jon can release it.
3. Add here what this pass taught that the next one should not have to learn again.
4. Close the pass issue.

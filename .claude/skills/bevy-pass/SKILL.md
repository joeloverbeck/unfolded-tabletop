---
name: bevy-pass
description: Move this repository and every game that draws with Bevy to a new stable Bevy release, in one pass. Use when a Bevy release is out, a game's Bevy is behind this repository's, or Jon asks to update Bevy.
---

# The Bevy pass

The rule is [ADR 0001](../../../docs/adr/0001-keep-every-game-on-the-newest-bevy.md): every game that draws with Bevy builds on the newest stable Bevy and its wgpu, all on one version, with one pass for each release. Its consequences say what each game's move must show, which work-item slots a pass takes, and how much of Jon's attention it may take. A decision beyond that ceiling stops the pass until Jon makes it, so the inventory brings every such decision to him at once, before any agent starts.

One issue here owns the pass. This repository is public, so mudsong and Between Tides appear in its issue, pull requests and commits by name and link only. Their routes, paths and evidence stay in their own repositories.

## 1. Inventory, before any agent

`scripts/consumers-grep --fetch --in '*Cargo.toml' --files '^bevy = '` lists the consumers that require Bevy. The list also holds consumers that are not games, which ADR 0001 leaves out until Jon adds them.

Write one row per game, each column a lookup:

- **pin:** the revision its manifests pin, and what moving it brings: `git diff -U0 <pin>..<pass head> -- CHANGELOG.md`. An old pin makes the move an adoption too: in the first pass, Netrunner's two-week-old pin brought three other breaking changes.
- **check:** whether its verification calls `unfolded_dev_tools::bevy_version` (`scripts/consumers-grep --files bevy_version`). A game whose verification does not call it yet adds the call with its move.
- **written versions:** `git grep -n -F` for the old Bevy and wgpu versions outside its lockfiles. A check that names a version moves with every release.
- **slot:** what ADR 0001 grants the game. A game it does not cover counts the move against its own limit, and a game without room is a decision for Jon.
- **rules:** read in the game's own checkout: the review it requires before merge, its merge route and its rule for closing an issue. They win over [`consumers.md`](../../../docs/agents/consumers.md).
- **capture:** how to start its agent seat on a table that draws its real art, and the real inputs that start reads.
- **checkout:** whether Jon's checkout is clean and on `main`, so it can be fast-forwarded at the end.

Put the public games' rows in the pass issue. A private game's row stays in its own repository, in the issue or pull request for its move, and the pass issue links that pull request.

Then ask Jon, in one message, for every decision the rows leave open. In the same message, list every agent the pass will launch, each with its model and effort: one agent per game, and each game's reviewers. Ask too for leave to stop the shared `sccache` server before the merge of a game whose verification waits on it. The inventory is done when every game has a full row and Jon has answered.

## 2. This repository first

1. Move the `bevy` requirement, and every current mention of the old versions that `git grep -n -F` finds outside `vendor/` (the README names both). Past CHANGELOG entries stay as they are. Run `cargo update -p bevy`, then `cargo update -p` for each `wgpu*` and `naga*` package in `Cargo.lock` except `wgpu-hal`.
2. When the release brings a new `wgpu-hal`, carry the patch as `vendor/wgpu-hal/ARKHAM_PATCH.md` says. First diff the old and new pristine packages: if no patched file changed, the patch applies unchanged. If wgpu's major version changes, take ADR 0001's measurement before porting the patch.
3. Write the CHANGELOG entry as **Breaking**, with a **Moving your pin** list for the games to follow:
   - the game's own `bevy` line and every `rev` of this repository, together;
   - then the wgpu and naga updates of step 1, in each lockfile that holds Bevy;
   - then `bevy_version`, which names any package left behind.
4. Run `scripts/check`, open the pull request and have it reviewed. Fold in the review's fixes and a merge of `main` **before** any game agent starts, so every game verifies against one head.

For the `PUB-1` record, take the file list from `git diff --stat <main> <head>`. Check a removed vendored file against the pristine package before calling the removal upstream's.

This repository is ready for the games when its pull request has been reviewed, holds `main`, and `scripts/check` has passed on its head. From then on, leave its tree as it is until it merges. When the merge commit's tree equals the verified head, a game's checks against that head still stand after it moves to the merge commit.

## 3. Each game, against the pushed head

Launch one agent per game, and let only one build at a time: Bevy builds and GPU runs never overlap. Each brief carries ADR 0001, the game's row, the pushed head, the game's row in `consumers.md` and the lessons below.

The agent works from a fresh `origin/main`, in the worktree and target that the game's instructions name:
1. Follow the CHANGELOG entry's **Moving your pin**, to the pushed head.
2. Run the game's full check, and take a capture through its agent seat from `main` and one from the branch.
3. Open the pull request, and stop before merging.

- **Machine:** the games' targets fill the disk (Arkham's alone took 31 GB): check `df` before each heavy run.
- **Arkham:** make a plain worktree with a private `CARGO_TARGET_DIR`. Arkham's `scripts/tools worktree add` builds into Jon's target, which a Bevy move would fill with a second build of every dependency.
- **A capture difference:** thin geometry, such as card outlines or a sea's wave strokes, can shift by a few levels between two builds. Take each capture twice from one executable. Blame the engine for a shift only when a repeat of the same executable shows it. Look at both pictures to judge whether a difference is visible.
- **No rendering change here:** before a game's pull request says that this repository changed nothing that renders, run `git diff --stat <game's pin> <head> -- . ':!docs' ':!*.md' ':!dev-tools' ':!vendor' ':!Cargo.lock'` in this checkout.

A game is ready when its pull request has been verified against the pushed head, and the result is recorded in this repository's pull request.

## 4. After this repository merges

1. Each game moves its pins to the merge commit, in a commit that changes only the revision.
2. On its final head, each game runs again the checks that its rules require.
3. Each game's pull request gets the review its rules require. A fix made after review goes back to the reviewer that asked for it, as a resumed agent: list that agent for Jon first.
4. Rewrite each pull request's body around its final head, with a Publication (`PUB-1`) section. Point any link to this repository at the merge commit.
5. Merge each pull request by its game's own route. Remove its worktree and target as soon as it merges. Fast-forward Jon's checkout only when it is clean and on `main`.

A game is done when its pull request has merged, or when it has kept its pin with an issue in that game.

## 5. Closeout

When every game is done:
1. Post the result on the pass issue: each game's pull request, and the burden measured against ADR 0001's ceiling. For each public game, add its merge commit, its issue and what its captures showed; a private game's pull request holds its own.
2. Close the pass issue.

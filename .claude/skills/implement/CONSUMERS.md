# Consumer work

## Setup and worktrees

When work spans repositories, read the opening of
[`docs/agents/consumers.md`](../../../docs/agents/consumers.md), every affected
game's section and the section for the kind of change.
Before opening a consumer issue, creating a worktree or queuing a build,
resolve `WORK-3` for every affected game from its constitution and current
owner rulings. Record the allocations in the work record and ask for any
required owner decisions together. Read a game's limit issue tail with
`gh issue view <n> --repo <owner>/<repo> --json comments --jq '.comments[-3:] | .[] | {url, createdAt, body}'`
just before recording a ruling there and again afterward to catch concurrent changes.

Open the game's issue before its first commit and format commit references per
`docs/agents/consumers.md`. Work in a worktree of its `origin/main` at the path
its section in `docs/agents/consumers.md` names (or under `~/.cache/agent-tmp/` when
it names none), with a private `CARGO_TARGET_DIR` (outside the worktree when a
consumer's runner checks for a clean tree or sets `CARGO_BUILD_BUILD_DIR`, as
noted in `docs/agents/consumers.md`). This keeps the owner's checkout and other
tasks' test executables separate.

For cold builds, memory scopes, `scripts/build-slot`, and detached checks in that worktree, read [`HEAVY-BUILDS.md`](HEAVY-BUILDS.md).

Run one recorded check command per game, in sequence. Keep its revision,
command, log and terminal result before starting the next. Report each result
as it arrives. After an interruption, resume from the first incomplete
command. For final consumer delivery, [check the live base before queueing
and after admission](../../../docs/agents/consumers.md#live-base-for-a-final-check).
Fetch and bring in each game's `origin/main` before pushing the branch and
again before merging. Rerun its check when main moved.

## Baselines

For a behavior-preserving consumer change, name what the baseline must prove, the existing production test harness, and the Cargo targets, features and capture commands for both revisions. Check which test and executable artifacts each build actually supplies before starting another build. See [Arkham's baseline guide](https://github.com/joeloverbeck/arkham-unfolded/blob/main/docs/agents/measured-and-baseline-checks.md#behavior-preserving-refactor-baselines) for checking dependency inputs and recording temporary probe edits. Keep the worktree's private target as above.

## Pinning and adoption

When a producer change affects consumers, commit and check the producer, then push the candidate so Cargo can fetch its revision. Wait for that check to pass before moving consumer pins, including when Cargo can fetch the candidate locally. Before merging the producer, use `move-pin` to pin each affected consumer's worktree to that revision and pass its checks there. Follow [Compatibility checks](../../../docs/agents/consumers.md#compatibility-checks) for consumers that need no adoption PR. After the producer merges, follow [Adopting the merged pin](../../../docs/agents/consumers.md#adopting-the-merged-pin) for consumer PRs.

## Review

When the work spans repositories, review each repository's pull request before it merges and check its Evidence section against the logs it cites. Each game settles its reviewers' model its own way: read its `implement` and `code-review` skills and its root instructions first, and launch on a standing choice recorded there. Ask Jon only for a game that records none or that asks for every ticket, in one batch for all such games. When launching workspace-scoped read-only review subagents from this checkout for a public consumer PR, export that consumer's diff and repo-specific standards and spec files into your client's own session scratch directory outside this checkout (such as Antigravity's `<appDataDir>/brain/<conversation-id>/scratch/`; keep private consumers' content inside their own repositories) so reviewers can read them directly.

## Closeout

After verification and retries finish, report the absolute path and current
size of each task-private Cargo target with `du -sh -- "$CARGO_TARGET_DIR"`
from its worktree. Follow [verification worktree and target
retention](../../../docs/agents/consumers.md#verification-worktrees-and-targets).
Once adopting consumers merge, update `docs/provenance.md` and `docs/governance.md`
in the retro (`CODING_STANDARDS.md`, "Accurate claims"). In `docs/governance.md`,
add the adopting game's boundary to the mechanism's row and take out of the row each
boundary that the adoption ended, so that the row and each waiver or extension it names
say what is in force now. The dated adoption note goes in `docs/governance-history.md`.

Before the shared issue closes, open an issue in the tracker of each consumer whose
adoption is deferred, saying what it owes and what it waits for, and link it from the
closing comment. Label it `needs-triage`: its `WORK-3` allocation is resolved when
the owner selects it.

---
name: implement
description: "Implement a piece of work based on a spec or set of tickets."
disable-model-invocation: true
---

Implement the work described by the user in the spec or tickets.

If the user passes a ticket reference, fetch it from the issue tracker and state its title before starting. If the reference is ambiguous, ask.

Before activating the work, read the activation rules with
`rule PURP-3 WORK-1 WORK-2 WORK-3 WORK-5 EVID-5 OPS-1 OPS-4 AGENT-5`.
Before the first merge, read the merge rules with
`rule AUTH-1 AUTH-2 AUTH-3 OPS-6 OPS-7 PUB-1`.
If `rule` is unavailable, follow [Constitution rules](../../../CLAUDE.md#constitution-rules).
A list of rule IDs in a ticket is not a reading. The work record names the IDs you read.

Note the start time from `date` before the first substantive step. The ticket's appetite is measured from it, and the work record states it.

When work spans repositories, read every affected game's row in
[`docs/agents/consumers.md`](../../../docs/agents/consumers.md).
Before opening a consumer issue, creating a worktree or queuing a build,
resolve `WORK-3` for every affected game from its constitution and current
owner rulings. Record the allocations in the work record and ask for any
required owner decisions together. Read a game's limit issue just before
recording a ruling there and again afterward to catch concurrent changes.

Open the game's issue before its first commit and cite `For #N` in each
commit. Work in a worktree of its `origin/main` under `~/.cache/agent-tmp/`
with `CARGO_TARGET_DIR` set to that worktree's own `target`. This keeps the
owner's checkout and other tasks' test executables separate.

Run the first cold build and every test in a fresh scope with
`systemd-run --user --scope --collect -q -p MemoryHigh=6G -p MemoryMax=8G -p MemorySwapMax=1G -- <command>`
unless the game's entry point creates its own scope. From the consumer
worktree, run each heavy command through the shared checkout's
`scripts/build-slot -- <command>`. Start long or queued checks with the
[detached check recipe](../../../docs/testing.md#checks-that-can-outlast-the-shell).
Keep queue and execution durations with the check record. During a wait, run
`scripts/build-slot --status` in the same execution context so it can see
the same processes and scopes. If the cold `unfolded-lettering` test from #137
queues again, record the peak sampled Cargo process-tree RSS and the fresh
scope's `memory.peak` during that run. Compare them with the build-slot
thresholds before proposing a change to that command's admission.

Run one recorded check command per game, in sequence. Keep its revision,
command, log and terminal result before starting the next. Report each result
as it arrives. After an interruption, resume from the first incomplete
command. For final consumer delivery, [check the live base before queueing
and after admission](../../../docs/agents/consumers.md#live-base-for-a-final-check).
Fetch and bring in each game's `origin/main` before pushing the branch and
again before merging. Rerun its check when main moved.

Choose evidence before editing or starting a cold build. Name the production entry point each probe exercises. For a behavior-preserving consumer change, name what the baseline must prove, the existing production test harness, and the Cargo targets, features and capture commands for both revisions. Check which test and executable artifacts each build actually supplies before starting another build. See [Arkham's baseline guide](https://github.com/joeloverbeck/arkham-unfolded/blob/main/docs/agents/measured-and-baseline-checks.md#behavior-preserving-refactor-baselines) for checking dependency inputs and recording temporary probe edits. Keep the worktree's private target as above.

Use the [consumer's capture route](../../../docs/agents/consumers.md) for changes to rendering or to input, admission or behavior at the held seat. Otherwise use focused tests at the normal entry point alongside the full repository checks. For checks that need Unix sockets or child tracing, follow the [host requirements](../../../docs/testing.md#what-the-host-needs).

Before editing render scheduling or readiness, name each changed sampler and the command or test that exercises it in the issue. Record where tests inject status and what they prove about downstream handling. Use evidence from the actual renderer for claims about sampler execution or renderer readiness. Record whether windowed acceptance is required and how it will be obtained or deferred. Keep the commands and renderer settings with the results.

Before editing concurrent code or fixtures for queue admission, deadlines,
shutdown or file publication, trace when the operation begins, when its result
becomes visible and which outcome wins when operations race. If the path acquires a resource, name
when it acquires the specific instance, what observation proves completion and
what happens on refusal or failed acquisition. Choose a focused regression for
plausible premature signals or resource replacement. Use a synchronized
fixture or trace to show the tested ordering or collision and its outcome. Run
the focused regression, finish the ordering review and resolve findings that
could invalidate the checks before queuing full producer or consumer checks.

When a producer change affects consumers, commit and check the producer, then push the candidate so Cargo can fetch its revision. Wait for that check to pass before moving consumer pins, including when Cargo can fetch the candidate locally. Before merging the producer, use `move-pin` to pin each affected consumer's worktree to that revision and pass its checks there. Follow [Compatibility checks](../../../docs/agents/consumers.md#compatibility-checks) for consumers that need no adoption PR. After the producer merges, follow [Adopting the merged pin](../../../docs/agents/consumers.md#adopting-the-merged-pin) for consumer PRs.

Call the Skill tool with "tdd" where possible, at pre-agreed seams.

Run typechecking and focused tests during implementation.

For this repository, use the [check recorder](../../../docs/testing.md#record-a-check)
for local checks and probes. Run each acceptance probe in a separate invocation.
Keep its command, tested revision, output and terminal exit status together in
a fresh record. Before publishing, verify each required check against its own completed record. Point
reviewers to the attempt that verifies the criterion.

Before writing a pull request's Evidence section, confirm each test it cites: it shows as `ok`, not `ignored`, in the log it cites, and it constructs the component the change touches (grep the test for it). A test that passes without reaching the changed path is not evidence for it; name what does reach the path, or write a test that does.

Commit your work to the current branch for review. Once the focused checks
pass, call the Skill tool with "code-review". Reuse earlier review for the parts
of the final diff it still covers. When the work spans repositories, review
each repository's pull request before it merges and check its Evidence section
against the logs it cites.

After review, run the full repository check at the final local commit so its log
names the tested revision. Read the exit status, then push or merge in a
separate call.

For GitHub Actions verification, start with
`gh pr view <n> --json headRefOid,statusCheckRollup`. Read the required
check's run ID from its `detailsUrl` and use
`gh run view <id> --json headSha,event,status,conclusion` to confirm that the
pull-request run covers `headRefOid`. If its check has yet to appear, refresh
the PR rollup after propagation. Save the run ID and verified head with the
check record. Use `gh run watch <id> --compact --interval 30 --exit-status`.
If the watcher stops before reporting a terminal result, query that run again
and verify its head and event. Resume watching the same run if it is active.
Record GitHub's terminal conclusion.

Before merging, recheck the live base, the exact reviewed head and the
repository's delivery gates. An owner decision to proceed without a hosted
result leaves GitHub-enforced rules in effect. For this repository, merge with
`gh pr merge <n> --merge --match-head-commit <sha>`.

After verification and retries finish, report the absolute path and current
size of each task-private Cargo target with `du -sh -- "$CARGO_TARGET_DIR"`
from its worktree. Follow [verification worktree and target
retention](../../../docs/agents/consumers.md#verification-worktrees-and-targets).

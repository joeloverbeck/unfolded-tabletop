---
name: implement
description: "Implement a piece of work based on a spec or set of tickets."
disable-model-invocation: true
---

Implement the work described by the user in the spec or tickets.

If the user passes a ticket reference, read [`docs/agents/issue-tracker.md`](../../../docs/agents/issue-tracker.md), fetch the issue, and state its title before starting. If the reference is ambiguous, ask.

Read the rules that "Mandatory reading" in `CLAUDE.md` names for each of these
steps before you take it: activating the work, starting review, using evidence
for completion, and the first merge. Run `rule` in batches of 3–4 IDs (3 when a
batch includes long rules such as `EVID-*` or `AGENT-*`).
If `rule` is unavailable, follow [the constitution reader setup](../../../docs/testing.md#constitution-reader).
A list of rule IDs in a ticket is not a reading. The work record names the IDs you read.

Note the start time from `date` before the first substantive step. The ticket's appetite is measured from it, and the work record states it.

When the work spans repositories or affects a consumer (consumer changes, compatibility checks, pin moves, or adoption PRs), read [`CONSUMERS.md`](CONSUMERS.md).

When running a cold build, a heavy build or test (including in a consumer worktree or fresh memory scope), `scripts/build-slot`, or a detached or queued check, read [`HEAVY-BUILDS.md`](HEAVY-BUILDS.md).

Choose evidence before editing or starting a cold build. Name the production entry point each probe exercises.

Use the [consumer's capture route](../../../docs/agents/consumers.md#held-capture-and-comparison) for changes to rendering or to input, admission or behavior at the held seat. Otherwise use focused tests at the normal entry point alongside the full repository checks. On an unfamiliar host or in a new sandbox, or when a check is refused a socket or child tracing, follow the [host requirements](../../../docs/testing.md#what-the-host-needs).

When the work edits render scheduling or readiness, read [`RENDER-READINESS.md`](RENDER-READINESS.md).

When the work edits concurrent code or fixtures for queue admission, deadlines, shutdown, child processes or file publication, read [`CONCURRENT.md`](CONCURRENT.md).

Call the Skill tool with "tdd" where possible, at pre-agreed seams.

Run typechecking and focused tests during implementation.

For this repository, use the [check recorder](../../../docs/testing.md#record-a-check)
for local checks and probes. Run each acceptance probe in a separate invocation.
Keep its command, tested revision, output and terminal exit status together in
a fresh record. Before publishing, verify each required check against its own completed record. Point
reviewers to the attempt that verifies the criterion.

Before writing a pull request's Evidence section, confirm each test it cites: it shows as `ok`, not `ignored`, in the log it cites, and it constructs the component the change touches (grep the test for it). A test that passes without reaching the changed path is not evidence for it; name what does reach the path, or write a test that does. `scripts/check` runs its tests with `-q`, so its log, local or hosted, only counts the passing tests of Rust's own harness: cite a recorded focused run for a named test, and the full check for the whole.

Commit your work to the current branch for review. Once the focused checks
pass, call the Skill tool with "code-review". Reuse earlier review for the parts
of the final diff it still covers.

The pull request lists each review finding you leave unrepaired, with the reason. When you
ask the owner before the merge, the question names each one that touches a stop of the brief.

Record planted faults, demonstrations and consumer checks after the review's fixes are
committed, so that one run of each covers the final head.

After review, run the repository's check at the final local commit so its log
names the tested revision. Read the exit status, then push or merge in a
separate call. In this repository:

- **Only Markdown changed:** run `scripts/check --docs`, without the build slot. The
  hosted run is the full check, and must pass on the pull request's head before the merge.
- **Anything else changed:** look at `scripts/build-slot --status` when the full check is
  ready to run. If the slot is busy, let the hosted run be the full check at once: it runs
  the same `scripts/check`. Do the same when another build takes the slot first, and stop
  the check that waits for it.

When the hosted run is the full check, push, open the pull request, verify that run as
below and add its result to the pull request's evidence.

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
result leaves GitHub-enforced rules in effect. For this repository,
[its tracker conventions](../../../docs/agents/issue-tracker.md#conventions) say
when to merge without asking.

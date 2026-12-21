---
name: implement-spec
description: "Carry out a ticketed investigation or implement a spec in code."
disable-model-invocation: true
---

Use the [issue tracker](../../../docs/agents/issue-tracker.md) to read the spec, its tickets, comments and blocking relationships. Check what the owner has activated. If the work is inactive, report the next decision and stop.

Choose the path by the deliverable. When the spec ends with evidence or recommendations, follow [Investigation](#investigation) and finish there, even if a comparison needs disposable code. For a change to ship, follow [Code changes](#code-changes).

## Investigation

1. Before each ticket, including on resume, check the spec's order, open blockers, prerequisites, stop conditions and remaining allowance against the recorded results. Track active time across tickets. Reserve time to return the findings.
2. Keep any experiments isolated and disposable. Record the revisions, evidence, decision or unresolved question, time used and time left on the existing issues. For work across repositories, follow [Public evidence](../../../docs/agents/consumers.md#public-evidence).
3. Continue only with an unblocked ticket if the evidence satisfies the spec's conditions and time remains. A closed blocker alone cannot earn an extension. Apply each stop to the scope the spec names. In [#217](https://github.com/joeloverbeck/unfolded-tabletop/issues/217), a supported decision to keep the current checks can unlock more time. An inconclusive first comparison ends the investigation. A missing host prerequisite can stop just the second comparison.
4. At completion or an early stop, return the combined result for owner review. Identify skipped tickets, why they were skipped and what remains unproved. Never report skipped work as completed. Close issues only as authorized. Finish without an integration branch or implementation PR. Adoption needs a separate decision.

## Code changes

Implement the spec on a single **integration branch**. The **frontier** consists of authorized tickets whose blockers and other prerequisites are satisfied.

Start every subagent with a fresh context window.

Communication to and from subagents should be sparse. Communicate primarily through **context pointers**: to the spec, tickets, research notes, and previous commits. Don't duplicate information already available via pointers.

**Implementer subagents** should be run in the background where possible for maximum concurrency.

### Steps

1. Identify the first frontier in the task graph.

2. (optional) Use an **exploration subagent** to conduct any exploration required by the tickets - relevant codebase files or external documentation. Ensure the exploration subagent can save files - it should save its markdown notes in a directory outside the repo, accessible by all future subagents. This lets **implementer subagents** focus on implementation rather than exploration.

3. Create the integration branch. If the issue tracker closes work through PRs, or the user asks for one, open a draft PR after the first merge in step 5 (a branch with no commits ahead of main can't open one), marked as closing the spec and tickets.

4. Use a fresh **implementer subagent** for each ticket, each in its own worktree on its own branch. Each implementer subagent:
   - confirms its worktree is based on the integration branch before starting, and resets onto it if not;
   - calls the Skill tool with `tdd` to build the ticket;
   - merges the integration branch tip into its own branch before reporting done

5. Once an **implementer subagent** completes, merge its work to the integration branch with a **merger subagent**.

6. If this changes the **frontier** of available tickets, kick off more **implementer subagents** to work on the new tickets. This allows for maximum concurrency.

7. Once all tickets are complete, call the Skill tool with `code-review` on the integration branch. Fix all issues raised by the code review in a single fresh **implementer subagent**.

8. If a draft PR exists, mark it ready for review. Otherwise, resolve each ticket the way the issue tracker closes work, and report the integration branch.

9. Clean up all **implementer subagent** worktrees.

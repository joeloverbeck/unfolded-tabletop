---
name: improve-codebase-architecture
description: Scan a codebase for deepening opportunities, present them as a visual HTML report, then grill through whichever one you pick.
disable-model-invocation: true
---

# Improve Codebase Architecture

Surface architectural friction and propose **deepening opportunities**: refactors that turn shallow modules into deep ones. The aim is testability and AI-navigability.

This command is _informed_ by the project's domain model and built on a shared design vocabulary:

- Use the [design vocabulary](../codebase-design/SKILL.md#glossary) and [principles](../codebase-design/SKILL.md#principles) in every suggestion (**module**, **interface**, **depth**, **seam**, **adapter**, **leverage**, **locality**).
- The domain language in `GLOSSARY.md` gives names to good seams; ADRs in `docs/adr/` record decisions this command should not re-litigate.

## Process

### 1. Explore

**Scope before you scan: YAGNI.** Deepening a module pays off by making future changes to it easier, so put extra weight on the parts of the codebase that have recently changed. Decide *where* to look before you look:

- If the user named a direction (a module, a subsystem, a pain point), take it, and skip the inference below.
- Otherwise, walk back a good stretch of the commit history by day (`git log --format='%ad %s' --date=short`) to find the codebase's hot spots, the files and areas that still change weeks after they arrived, and let those paths pull your attention first. A file whose commits all fall in the days it arrived is new, not hot. If the changes are scattered with no clear hot spot, widen the net.

Read the project's domain glossary (`GLOSSARY.md`) and any ADRs in the area you're touching first.

Then spawn a sub-agent with a fresh context window to walk the codebase. Don't follow rigid heuristics; explore organically and note where you experience friction:

- Where does understanding one concept require bouncing between many small modules?
- Where are modules **shallow**, with an interface nearly as complex as the implementation?
- Where have pure functions been extracted just for testability, but the real bugs hide in how they're called (no **locality**)?
- Where do tightly-coupled modules leak across their seams?
- Which parts of the codebase are untested, or hard to test through their current interface?

Apply the **deletion test** to anything you suspect is shallow: would deleting it concentrate complexity, or just move it? A "yes, concentrates" is the signal you want.

### 2. Present candidates as an HTML report

Write a self-contained HTML file to the OS temp directory so nothing lands in the repo. Resolve the temp dir from `$TMPDIR`, falling back to `/tmp` (or `%TEMP%` on Windows), and write to `<tmpdir>/architecture-review-<timestamp>.html` so each run gets a fresh file.

Request a desktop launch. In the first reply, link the file by its absolute path and include the exact command to open it again, with that path quoted for the user's shell (`xdg-open` on Linux, `open` on macOS, `Start-Process -FilePath` in PowerShell). A successful launcher exit confirms the request. Say the report is visible only if that was observed.

The report uses **Tailwind via CDN** for layout and styling, and **Mermaid via CDN** for diagrams where a graph/flow/sequence reliably communicates the structure. Mix Mermaid with hand-crafted CSS/SVG visuals: use Mermaid when relationships are graph-shaped (call graphs, dependencies, sequences), and hand-built divs/SVG when you want something more editorial (mass diagrams, cross-sections, collapse animations). Each candidate gets a **before/after visualisation**. Be visual.

For each candidate, render a card with:

- **Files**: link the relevant symbols or lines at the reviewed commit in each repository
- **Problem**: why the current architecture is causing friction and, if the evidence is incomplete, what question would decide the recommendation
- **Evidence**: what each check in [EVIDENCE.md](EVIDENCE.md) showed, as short dated facts
- **Solution**: plain English description of what would change
- **Benefits**: explained in terms of locality and leverage, and how tests would improve
- **Before / After diagram**: side-by-side, custom-drawn, illustrating the shallowness and the deepening
- **Recommendation strength**: the grade that evidence earns under [EVIDENCE.md](EVIDENCE.md), one of `Strong`, `Worth exploring`, `Speculative`, rendered as a badge

Work one candidate at a time. Read source, callers and tests in focused ranges at named revisions (`git show <revision>:<path>`). Keep long excerpts separate from rule readings. Before grading, answer every check in EVIDENCE.md or say why it does not apply. For disposable probes, use the testing recipe for [this repository](../../../docs/testing.md#probe-this-repository) or [a game's dependencies](../../../docs/testing.md#run-a-disposable-probe-with-a-games-dependencies).

End the report with a **Top recommendation** section: which candidate you'd tackle first and why.

**Use GLOSSARY.md vocabulary for the domain, and the `/codebase-design` vocabulary for the architecture.** If `GLOSSARY.md` defines "Order," talk about "the Order intake module," not "the FooBarHandler," and not "the Order service."

**ADR conflicts**: if a candidate contradicts an existing ADR, only surface it when the friction is real enough to warrant revisiting the ADR. Mark it clearly in the card (e.g. a warning callout: _"contradicts ADR-0007, but worth reopening because…"_). Don't list every theoretical refactor an ADR forbids.

Use [HTML-REPORT.md](HTML-REPORT.md) for the scaffold and diagrams. [Check the report](HTML-REPORT.md#check-and-update) before requesting the launch and after each revision.

Do NOT propose interfaces yet. After the file is written, ask the user: "Which of these would you like to explore?"

### 3. Grilling loop

Resume from the selected card. Compare its linked commits with the revisions now under review. If a revision moved, inspect the diff around the cited symbols. Answer the open question at those named revisions and repeat [the checks for each proposed change](EVIDENCE.md). Date the findings and [update the card](HTML-REPORT.md#check-and-update), giving each distinct discovery a separately titled note. Carry forward applicable rule readings within the repository's reuse conditions. Read newly triggered rules in full before recording their IDs.

Walk through constraints, dependencies, the shape of the deepened module, what sits behind the seam and which tests survive. Put to the user only what `AGENT-5` reserves for a human, such as whether to select the work, its priority and its appetite. Decide the technical design yourself and record it as your recommendations.

Keep the domain model current as decisions crystallize.

- **Naming a deepened module after a concept not in `GLOSSARY.md`?** Add the term to `GLOSSARY.md`. Create the file lazily if it doesn't exist.
- **Sharpening a fuzzy term during the conversation?** Update `GLOSSARY.md` right there.
- **Comparing interfaces?** Use the [design-it-twice pattern](../codebase-design/DESIGN-IT-TWICE.md) with the same callers, constraints and tests.

Record one result per proposed change.

- **Ticket**, when the evidence earns the work. Publish it to the issue tracker as a proposal: label it `needs-triage` and open it with a line saying the owner has not selected it. Give the evidence with [revision-pinned links](../../../docs/agents/issue-tracker.md#source-citations), your design recommendations, what `WORK-1` asks an issue to record and, when the work needs or extends a waiver, everything `ADOPT-2` says the decision must name, including the event or date that ends it. Add the card a [revision note](HTML-REPORT.md#candidate-card), then ask the user one question: whether to select it. On yes, record the selection in the issue and relabel it `ready-for-agent` ([triage-labels.md](../../../docs/agents/triage-labels.md)).
- **Bug ticket**, for each defect reproduced in shipped code, whatever grade the proposal earned. Publish it like any ticket, labelled `bug` as well, and say whether a real run is known to have met it: that sets its priority.
- **Revised card**, when the evidence falls short. Record the grade the checks support and why. Publish nothing for that proposal.
- **ADR**, when the user rejects the candidate with a load-bearing reason. Offer it, framed as: _"Want me to record this as an ADR so future architecture reviews don't re-suggest it?"_ Only offer when the reason would actually be needed by a future explorer to avoid re-suggesting the same thing; skip ephemeral reasons ("not worth it right now") and self-evident ones.

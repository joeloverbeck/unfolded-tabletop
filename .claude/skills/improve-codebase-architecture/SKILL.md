---
name: improve-codebase-architecture
description: Scan a codebase for deepening opportunities, present them as a visual HTML report, then grill through whichever one you pick.
disable-model-invocation: true
---

# Improve Codebase Architecture

Surface architectural friction and propose **deepening opportunities**: refactors that turn shallow modules into deep ones. The aim is testability and AI-navigability.

This command is _informed_ by the project's domain model and built on a shared design vocabulary:

- Call the Skill tool with "codebase-design" for the architecture vocabulary (**module**, **interface**, **depth**, **seam**, **adapter**, **leverage**, **locality**) and its principles (the deletion test, "the interface is the test surface", "one adapter = hypothetical seam, two = real"). Use these terms exactly in every suggestion, and don't drift into "component," "service," "API," or "boundary."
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

Run every check in EVIDENCE.md on each candidate before grading it. The cards are ready when each one's Evidence answers every check, or names the check that does not apply and why.

End the report with a **Top recommendation** section: which candidate you'd tackle first and why.

**Use GLOSSARY.md vocabulary for the domain, and the `/codebase-design` vocabulary for the architecture.** If `GLOSSARY.md` defines "Order," talk about "the Order intake module," not "the FooBarHandler," and not "the Order service."

**ADR conflicts**: if a candidate contradicts an existing ADR, only surface it when the friction is real enough to warrant revisiting the ADR. Mark it clearly in the card (e.g. a warning callout: _"contradicts ADR-0007, but worth reopening because…"_). Don't list every theoretical refactor an ADR forbids.

See [HTML-REPORT.md](HTML-REPORT.md) for the full HTML scaffold, diagram patterns, and styling guidance. Before requesting the launch, run [`scripts/check-report`](scripts/check-report) and the repository's [`scripts/check-source-links`](../../../scripts/check-source-links) on the file, and fix what each reports.

Do NOT propose interfaces yet. After the file is written, ask the user: "Which of these would you like to explore?"

### 3. Grilling loop

When the user picks a candidate, resume from its report card. Compare the linked commits with the revisions now under review. If a revision moved, inspect the diff around the cited symbols and update the evidence. Read the source, callers and tests needed to answer the card's open question, each at a named revision (`git show <revision>:<path>`): another session may switch this checkout's branch. Run the checks in [EVIDENCE.md](EVIDENCE.md) again with what you read, and correct the card's grade and Evidence, with a dated note saying what changed. Carry forward applicable rule readings within the repository's reuse conditions. For newly triggered rules, read the full text in batches small enough to see it before recording the IDs as consulted.

Once the user picks a candidate, call the Skill tool with "grilling" to walk the decision tree with them: constraints, dependencies, the shape of the deepened module, what sits behind the seam, what tests survive. Put to the user only what `AGENT-5` reserves for a human, such as whether to select the work, its priority and its appetite. Decide the technical design yourself and record it as your recommendations.

Side effects happen inline as decisions crystallize; call the Skill tool with "domain-modeling" to keep the domain model current as you go:

- **Naming a deepened module after a concept not in `GLOSSARY.md`?** Add the term to `GLOSSARY.md`. Create the file lazily if it doesn't exist.
- **Sharpening a fuzzy term during the conversation?** Update `GLOSSARY.md` right there.
- **Want to explore alternative interfaces for the deepened module?** Call the Skill tool with "codebase-design" and use its design-it-twice parallel sub-agent pattern.

Each explored candidate ends in one result:

- **Ticket**, when the evidence earns the work. Publish it to the issue tracker as a proposal: label it `needs-triage` and open it with a line saying the owner has not selected it. Give the evidence with [revision-pinned links](../../../docs/agents/issue-tracker.md#source-citations), your design recommendations, and what `WORK-1` asks an issue to record. Add the card a dated note linking the ticket, then ask the user one question: whether to select it. On yes, record the selection in the issue and relabel it `ready-for-agent` ([triage-labels.md](../../../docs/agents/triage-labels.md)).
- **Revised card**, when it does not. Lower the grade, add a dated note saying what the checks showed, and publish nothing. A small true finding goes in that note.
- **ADR**, when the user rejects the candidate with a load-bearing reason. Offer it, framed as: _"Want me to record this as an ADR so future architecture reviews don't re-suggest it?"_ Only offer when the reason would actually be needed by a future explorer to avoid re-suggesting the same thing; skip ephemeral reasons ("not worth it right now") and self-evident ones.

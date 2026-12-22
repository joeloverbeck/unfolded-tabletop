# Evidence for a grade

A grade claims **pressure**: something that makes the deepening pay now. The card's Evidence shows what the claim rests on. Run every check below on each candidate before grading it, and again when the candidate is explored.

## Grades

Grade the change named in the title. If a probe reveals a different fix, keep the original proposal and its evidence together. Give the fix its own scope, evidence, grade and outcome. Change the original grade only for evidence about that proposal. For example, losing a session log on restart can earn a local fix while sharing a last-writer check remains speculative.

- **Strong**: pressure exists now. At least one of: a correction that reached one copy and not the others; a removal or change that an open issue already owes; a defect reproduced on input a consumer really has.
- **Worth exploring**: the friction is in the code of two or more consumers today, and no such pressure is shown.
- **Speculative**: everything else, including one consumer, an input no consumer has, and work that the module's documentation or an accepted issue leaves with the consumer.

The top recommendation is a Strong candidate. With none, that section says no candidate has earned it.

## Checks

1. **Date the commits.** For a "keeps changing" claim, list the commits by day (`git log --format='%ad %h %s' --date=short -- <path>`). A burst in the days a module arrived is its birth. A hot spot still changes weeks later.
2. **Compare the copies.** Read two consumers' copies side by side and estimate how much of each is the consumer's own policy and words. Only the rest can move.
3. **Count the repeated ranges**, in lines, per consumer. A file that holds a repeated range is mostly something else.
4. **Look for a one-sided correction.** Read each copy's commits since it was made. A fix that reached one copy only is the strongest evidence for sharing: name its commit in the card.
5. **Read the issues.** For an open issue that covers the candidate, read its comments: if the owner deferred it, quote the conditions for revisiting it and say whether each is met. For the module's originating issue, open or closed, and its rustdoc, read what they leave with each consumer: a candidate that moves that into the module reopens an accepted scope and needs pressure that arose since.
6. **Count the callers and time the tests.** Count the callers the proposed module would have. Before calling tests costly, time them per test. One caller and fast tests is Speculative.
7. **Tabulate the arguments.** Before proposing one value or one rule for something several call sites supply, list what each consumer passes at each call. A value that differs by use within one consumer cannot be stated once.
8. **Count the adopters.** Count the consumers that would change a call and move a pin for the candidate, and the selected work already queued for the same consumers.
9. **Count real instances of a defect's input.** When a defect needs a particular input, count that input in every consumer. With none, the case is hypothetical: `EVID-5` lets it test mechanics, not authorize the deepening. Grade the deepening Speculative and give the defect its own [bug ticket](SKILL.md#3-grilling-loop). To count in past sessions, whose logs run to gigabytes, list the files that hold the text first (`grep -rlF --include='*.jsonl' -- "$text" ~/.claude/projects`) and parse only those.

Count a consumer's use on its main branch with [`scripts/consumers-grep`](../../../scripts/consumers-grep) (`--help`).

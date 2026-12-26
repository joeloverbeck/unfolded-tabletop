# Consumers

What to know before work here reaches a game. Each game's own instructions win: read its `CLAUDE.md` before you change anything there.

`scripts/consumers-grep '<regex>'` (`--help`) finds the games' use of an item, on each game's `origin/main`.

## Public evidence

This repository is public. Two consumers, `mudsong` and Between Tides, are private. An issue, pull request, commit or file here says of them only which mechanism they use and what kind of change they need, never a path, an identifier, a commit or how their code works. When unsure whether a repository is public, ask `gh repo view OWNER/REPO --json visibility`.

## Changing a public item

A changed signature, a new `Request` or `Status` variant, a changed behaviour or a changed error text can break a game. Find the callers with `scripts/consumers-grep`, name the public ones in the pull request, and say in `CHANGELOG.md` what a game must do.

## Moving a pin

Change the `rev` in every manifest of the game that names this repository, the `wgpu-hal` patch included, then let Cargo refresh each lockfile. `unfolded_dev_tools::shared_pins`, which most games run in their check, names a manifest that was left behind. `git diff -U0 <old rev>..<new rev> -- CHANGELOG.md`, run here, shows what the move brings.

## Compatibility checks

A change that needs a game to change too goes in this order:

1. Push the branch here, and pin the game to it in a worktree of that game's `origin/main`.
2. Run the game's own check there. Fix what fails before merging here.
3. Merge here, then pin the game to the merge commit and merge the game's pull request by its own rules.

Review each repository's pull request. A game with no change of its own takes the new revision when it next moves its pin.

Before opening work in a game, look at its limit on completed work items (`WORK-3`). Where no slot is left, ask Jon.

## The games

| Game | Check | Merging and closing |
| --- | --- | --- |
| Arkham Unfolded, paused | `scripts/check` | `scripts/tools merge-reviewed`. Issues, comments and pull request text go through `scripts/tools publish`. |
| Netrunner Unfolded | `scripts/check` | `gh pr merge --merge --match-head-commit` |
| Cuba Libre Unfolded | `scripts/heavy scripts/check` | `For #N` or `Part of #N`; merging closes no issue |
| Baseball Highlights Unfolded | `scripts/check`, and `scripts/check --delivery` after a pin move | `Refs #N`, no closing keyword |
| Campaign Unfolded | `scripts/check-workspace` | `docs/agents/merging.md`: a closing reference for each ticket the pull request completes |
| Poker Unfolded | `scripts/check`, and `scripts/check-window` after a pin move or a change to its window | `For #N` while acceptance remains |
| `mudsong`, private | its own instructions | its own instructions. Each adoption needs a work-item slot that Jon grants. |
| Between Tides, private | its own instructions | its own instructions |

- **Arkham** is the only game whose agent seat keeps Bevy's pipelined rendering, which moves the render world to its own thread once the app is built. Code that adds to a sub-app must do it before that, and only Arkham's run shows a mistake.
- **Campaign** keeps Bevy in its window package only. Its table must reach no Bevy.
- **Cuba Libre** refuses seat input as busy while a map space's hover dwell runs: `point` and `settle` before a `drag`, `scroll` or `activate`.

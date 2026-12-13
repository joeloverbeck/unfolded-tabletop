---
status: accepted
---

# Each game keeps its host; `Seats` owns only the sequence around it

`unfolded_agent_players::seats::Seats` owns the repeated sequences around player seats —
resolving and hearing a request, submitting and deciding whether to wait or answer,
settling held choices while updating what a held wait follows, running a frame that ends
hung-up waits before telling live ones, and reporting whether a frame is due — while each
game keeps its own **host** for requests, answers and their words, views, who decides,
what a session has pending, and its own news.

The owner chose this boundary on 2026-12-13 ([#179](https://github.com/joeloverbeck/unfolded-tabletop/issues/179))
after an architecture review of the four hosts in Arkham Unfolded (`d528178`), Cuba Libre
Unfolded (`1a603f6`), Baseball Highlights Unfolded (`3fdca9c`), and Campaign Unfolded
(`f4adad7`). Keeping the host in each game avoids introducing a request parser or a trait
through which the shared package asks a game for its words, preserves the gap observed on
2026-12-13 in Arkham's host between recording a submission and answering or holding its
wait (where shared readiness could complete on a poll, a listening wait ended on an
accepted submission, and window-pass choices were held outside `Seats::submit`), and
matches governance (`docs/governance.md`) and #99's condition that `seats` need not
understand a game's decisions.

## Considered options

- **A shared host** that reads JSON request lines, dispatches commands, and asks each game
  for its wording, views, and rules through a trait. Rejected: on 2026-12-13 the four
  games carried distinct request shapes, shared-decision and window-hold lifecycles, reply
  seams, and wording, so a shared host would either leak game policy upstream or push
  adapters into working around a rigid dispatch loop.
- **Leave `Seats` unchanged** and manually align the four hosts' sequences in each game.
  Rejected by the owner: a change to the sequence (as #99's was) would still have to be
  re-implemented in four adapters rather than reaching each game through a pin move.

## Reopening conditions

Revisit this decision if either of the following happens:

1. After all four games adopt the merged `Seats` interface, two or more hosts are left
   with the same dispatch and differ only in their words (judged from the host line counts
   and remaining `Seats` calls recorded in each adoption pull request).
2. The owner decides that the games are to share one agent-player request protocol.

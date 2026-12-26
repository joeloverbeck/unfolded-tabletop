# Governance records

The constitution is `docs/principles/principles-for-repos.md`; `CLAUDE.md` names its revision and adopted modules.

## Sharing waiver

`EVID-6` asks for three materially different real cases and a further holdout before products share code. On 2026-12-26 Jon accepted this text, which an agent had proposed, as one standing waiver of it under `ADOPT-2` ([#286](https://github.com/joeloverbeck/unfolded-tabletop/issues/286)):

> Jon's games may share a concrete, game-neutral mechanism here once one game uses it and a second uses it or has an open ticket that needs it. No waiver or record per adoption. Each game runs its own check when it moves its pin. This ends if the code is published for general use.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6` |
| Scope | Concrete mechanisms that hold no game's rules, owned here and used by Jon's games |
| Reason | The games are the only real products. A waiver, a reading and a history entry for each adoption cost more than they protected |
| Risk | Two games can share a mistaken assumption that a later one exposes, so an interface may have to change or be taken back |
| Appetite | That of the ticket that shares the mechanism |
| Ends | When the code is published for general use, as on crates.io |

Jon accepted the risk and the appetite in a second answer the same day, since the first question had named neither.

It replaces every earlier waiver, extension and reading recorded in this file and in `docs/governance-history.md`, both of which Git holds at `79c55da`. Their time limits and end conditions have lapsed, except where a game's own spec holds them.

The waiver says nothing about whether a mechanism is fit for general use. Each game keeps its policy in its own adapter and can go back to its previous pin (`docs/provenance.md`).

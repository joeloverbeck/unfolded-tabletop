---
status: accepted
---

# Games launch their agent clients

On 28 December 2026 Jon chose [automatic launch for ordinary play](https://github.com/joeloverbeck/unfolded-tabletop/issues/303). After account setup the game should start the chosen agent client, connect it to the table and close it when its role ends. The player should be able to recover a stalled session from the game window without giving up a pending decision.

Hiding the old join commands would save typing while still letting arbitrary sessions reach a seat without passing the game's client checks. Use the shared launcher and tool server to admit one checked session per role. [Each game keeps its host](0002-hosts-stay-in-each-game.md) and decides who may act, what they may see and which assignments survive a restart. Losing a connection alone must never transfer control.

Each game retires manual joins once its replacement has been verified and accepted. This gives up attaching an existing general-purpose terminal session. Keep human play, diagnostic stand-ins and the windowless agent seat. Remove shared manual setup only after the last consumer has stopped using it.

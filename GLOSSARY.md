# unfolded-tabletop

Concrete mechanisms shared by named consumer games, and the terms used for how a game takes and keeps them.

## Language

**Consumer**:
A repository whose build depends on a package from this one. Every current consumer is a game.
_Avoid_: client, user, downstream (say "game" only where the thing really is a game)

**Mechanism**:
One concrete, game-neutral capability owned here, such as seeded randomness or the agent seat.
_Avoid_: feature, component, framework

**Adapter**:
The code in a consumer that connects a mechanism to that consumer's own policy: what it observes and names, its layout, its admission, its wording.
_Avoid_: integration, wrapper, glue

**Pin**:
The one immutable Git `rev` at which a consumer depends on every package it takes from here. It is not the Bevy version, the Bevy release this repository builds on.
_Avoid_: version, release

**Agent seat**:
An agent sitting at a game's real table with no window, through one JSON request and one JSON response per line. Its table still has a logical primary window with nothing behind it (`capture::install`), so code that reads the primary window runs at the seat too.
_Avoid_: bot, harness, driver

**Agent player**:
An external agent that plays at a table someone else is running, by sending requests of the game's own protocol to a socket the running game opens. A game may have its own word for one, as Arkham has agent partner.
_Avoid_: agent seat (the windowless table an agent sits at alone), bot

**Player seat**:
A side or character of a game that one player plays, as Cuba Libre has factions and Arkham has investigators. It is the human's, handed over and unclaimed, or held by one session, the agent player that joined for it.
_Avoid_: agent seat (the windowless table an agent sits at alone)

**Host**:
The part of a game that receives its agent players' requests, drives `Seats`, and constructs its answers, views, and words. Distinct from the "Seat host" rows of `docs/agents/consumers.md`, which describe how a game hosts its windowless agent seat (`unfolded-tabletop::seat`).
_Avoid_: server, seat host, transport

**Player's folder**:
The folder outside a game's checkout where one tool's sessions of an agent player run. It holds the player's instructions, that tool's permission for the one client program, and the session's notes.
_Avoid_: checkout, workspace

**Planted fault**:
A deliberate, temporary change to code, made to show that a check fails when the behaviour it guards is broken, and undone afterwards. A check that fails on it has caught it; one that passes has missed it.
_Avoid_: mutant, breakage

**Held start**:
A start of the agent seat whose session is kept open on a local socket across shell commands, rather than answered on standard input and output.
_Avoid_: daemon, server mode

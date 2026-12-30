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
The one immutable Git `rev` at which a **consumer** takes every package it uses from here.
_Avoid_: version, release, Bevy version (the release this repository builds on), **client pin**

**Adoption**:
A **consumer**'s use of a **mechanism** in its game or tools. A change to an existing call can reach the game through its **pin** alone, while an optional new call needs an **adapter** that makes it.
_Avoid_: pin move (which only identifies a change of revision)

**Agent seat**:
A way for an agent to operate a game's real table without opening a window. The agent can inspect the scene and use the same controls as a human.
_Avoid_: agent player, bot, harness, driver

**Agent player**:
An external agent that joins a running table to play one **player seat**. It may use separate sessions for decisions and public conversation, each limited to what its role may know and do.
_Avoid_: agent seat, bot

**Player seat**:
A side or character that one player plays, such as a faction in Cuba Libre or an investigator in Arkham. A seat may be assigned to an **agent player** even while it waits for a session to join.
_Avoid_: agent seat

**Host**:
The part of a game that receives its agent players' requests, drives `Seats`, and constructs its answers, views, and words. Distinct from how a game hosts its windowless agent seat (`unfolded-tabletop::seat`).
_Avoid_: server, seat host, transport

**Player's folder**:
The working folder outside a game's checkout where an **agent client** runs a player's session. In games with manual joins it holds instructions and permissions and can also hold the player's notes.
_Avoid_: checkout, workspace

**Agent client**:
The official program that an **agent player** runs in, Claude Code or Codex. Its home holds its own configuration and sign-in.
_Avoid_: seat client (the program that drives an agent seat), consumer

**Client pin**:
The version of an **agent client** a game admits, together with the model and reasoning effort it chooses for that client's **player seats**.
_Avoid_: pin (on its own), launch profile

**Automatic launch**:
The game starts the chosen **agent client**, connects its session and closes the client when its part in play ends. The human chooses who plays without having to manage a separate terminal.
_Avoid_: automatic play (which could also describe a built-in opponent)

**Tool server**:
The program that an agent client starts for its session, through which the session plays one player seat. The game's tools are all that it offers.
_Avoid_: host (the part of the game that answers it), agent seat, bridge

**Session record**:
Everything that a player seat's sessions asked their tool server and were told, and how the last one was started, kept for the owner outside the player's folder. The game reads it to look for what the seat may not know.
_Avoid_: log, transcript (the agent client's own file)

**Session admission**:
What a launch gives one session once its client has passed the checks before play, so that the seat's tool server serves that session and no other.
_Avoid_: admission alone (whether a game lets its agent seat's table be played)

**Launch profile**:
Everything that a launch gives an agent client's session: its arguments, its environment and the files written for it. A game's client check holds for one launch profile, named by its fingerprint.
_Avoid_: configuration, settings

**Client check**:
A run of an installed agent client, with one game's launch profile, tool server and table, against a fake model on the same computer. A client may take a seat only at the version and launch profile that passed one.
_Avoid_: live check (nothing reaches the provider), test

**Held start**:
A start of the agent seat whose session is kept open on a local socket across shell commands, rather than answered on standard input and output.
_Avoid_: daemon, server mode

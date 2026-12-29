# unfolded-tabletop

Concrete Rust mechanisms shared by the games that consume them: verified asset
reads, card and token geometry, labels, a table camera, screen capture, seeded
randomness, recoverable file replacement, and an agent seat that lets an agent
play a game's real table with no window. Most of them were extracted from Arkham
Unfolded.

This is a bounded candidate with real consumers, not a general tabletop framework.
It makes no promise of general reuse or API stability, and it is not published to
crates.io. Its current consumers are Arkham Unfolded, Netrunner Unfolded, Cuba
Libre Unfolded, Baseball Highlights Unfolded, Campaign Unfolded, Poker Unfolded,
and two private repositories, `mudsong` and Between Tides.
`GLOSSARY.md` defines the terms used here.

## Mechanisms

| Package | Mechanism | Bevy |
| --- | --- | --- |
| `unfolded-random` | A seeded SplitMix64 generator, its index and shuffle, and a fresh seed from `/dev/urandom` | never |
| `unfolded-hover` | When a pointer-driven reading view opens, switches and closes | never |
| `unfolded-lettering` | How wide text is in a typeface file at a weight and size, and words broken into lines between margins by such a width | never |
| `unfolded-record-replacement` | A game's save record, on a locked, staged replacement that keeps the previous record | never |
| `unfolded-assets` | Bounded and SHA-256-verified reads, bounded PNG crops, and publication of a prepared directory | never |
| `unfolded-seat-protocol` | The agent seat's wire vocabulary: requests, statuses and the `refused` start line | never |
| `unfolded-seat-client` | A client for a held agent seat, on Unix, and the keeping of a held table running | never |
| `unfolded-agent-players` | For a game's agent players, on Unix: the player's side of its socket, one request and one answer, the folders their sessions run in, and the table's record of who holds each seat and of what each session waits for | never |
| `unfolded-agent-transport` | A running game's side of its socket for agent players, on Unix: requests taken by the game's loop, each answered then or later, on a socket path claimed so that only its owner reaches it | never |
| `unfolded-client-launch` | Starting an official Claude Code or Codex client in a game's seat, on Unix, with the owner's subscription: the checks before play, homes and folders apart from the owner's own setup, the launch profile, and a fresh or continued session run to its end | never |
| `unfolded-tool-server` | A player seat's tool server, on Unix: the game's own tools for an agent client's session over MCP, calls that stay open until the game answers them, the seat left when the client ends, and the owner's record of what the session was sent | never |
| `unfolded-client-terminals` | The agent clients of a table's seats in terminals that nobody has to look at, on Unix with `tmux` and `timeout`: opened on a server of the table's own, typed their first line once they are ready, heard as they arrive, end or stay silent, and closed | never |
| `unfolded-client-check` | Holding an installed Claude Code or Codex to what it must do in a game's seats, on Linux, before it may take one: the game's own launch profile, tool server and table against a fake model on the same computer, with no allowance or sign-in used | never |
| `unfolded-drawing-requests` | Handing the owner one drawing request at a time for Gemini's web chat, on a GNOME desktop, and filing what they download under its name with a receipt of what was sent | never |
| `unfolded-dev-tools` | Bounded context readers, a recorder for checks, verified file staging, and X11 client geometry and pixels | never |
| `unfolded-dev-tools::shared_pins` | Verifying that every declaration of this repository across a consumer's Cargo manifests agrees on one 40-character hexadecimal `rev` | never |
| `unfolded-dev-tools::bevy_version` | Verifying that a consumer's `Cargo.lock` holds one Bevy version and one wgpu version, with `wgpu-hal` from this repository's patch | never |
| `unfolded-tabletop::camera`, feature `render` | Table camera orbit, pan, wheel, scene-drag capture and follow, gathering its own input | yes |
| `unfolded-tabletop::capture`, feature `render` | A host's plugins with no window, a surface every marked camera renders to, and one capture that waits until the table is ready | yes |
| `unfolded-tabletop::card`, feature `render` | Rounded physical-card meshes: face, body, pile and outline | yes |
| `unfolded-tabletop::card_marks`, feature `render` | Marks on a card for the pointer on it and for legal to choose: when each shows and how opaque, from picking's hover and the game's flag | yes |
| `unfolded-tabletop::card_motion`, feature `render` | A card's movement to a resting pose, with lift and turn, at a time the game supplies | yes |
| `unfolded-tabletop::card_pile`, feature `render` | A pile of cards with its top card's face lying on it: both meshes and where each lies | yes |
| `unfolded-tabletop::card_queue`, feature `render` | Card moves queued to play one after another, skipped to the end at once, and a report of when the table has settled | yes |
| `unfolded-tabletop::card_shuffle`, feature `render` | Face-down packets that split, interleave, square and settle at the game's presentation time | yes |
| `unfolded-tabletop::token`, feature `render` | Solid token bodies with a textured face | yes |
| `unfolded-tabletop::slab`, feature `render` | Solid slabs with an outward picture face on each side | yes |
| `unfolded-tabletop::loading`, feature `render` | Whether every required asset and its dependencies loaded | yes |
| `unfolded-tabletop::pipeline`, feature `render` | Whether the render pipeline cache is ready when sampled | yes |
| `unfolded-tabletop::image_set`, feature `render` | Render queue acknowledgements for a fixed set of GPU images | yes |
| `unfolded-tabletop::printed`, feature `render` | Text rows printed as ink on flat planes in the world | yes |
| `unfolded-tabletop::drawable_text`, feature `render` | Normalizing externally authored text to printable ASCII for Bevy's built-in default typeface | yes |
| `unfolded-tabletop::label_anchor`, feature `render` | Keeping a UI node of your own over a world point or entity | yes |
| `unfolded-tabletop::window_size`, feature `render` | A log line for each size the primary window settles at | yes |
| `unfolded-tabletop::seat`, feature `seat` | The agent seat, in batch form or held on a local socket; enables `render` | yes |
| `unfolded-tabletop::agent_transport`, feature `waker` | `unfolded-agent-transport`'s items under this path, and a waker for a table in a winit window. `seat` enables it; alone it brings no renderer | yes |

"Never" holds under every feature set, and `scripts/check` fails if Bevy appears
below any of those packages. `unfolded-random` has no dependencies at all.

Each mechanism's contract is in its rustdoc: what it does, what it refuses, what
it leaves to you, and what no test holds. Run `cargo doc --open` in your own
workspace, so that you read the revision you pin.

## Using it

Depend on each package you use at one immutable `rev`. If you build Bevy rendering,
through `unfolded-tabletop`'s `render` feature or `seat`, which enables it, or draw your own
way with `wgpu` beside the `waker` feature, also patch `wgpu-hal` at that `rev`:

```toml
[dependencies]
unfolded-random = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "<sha>" }
unfolded-tabletop = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "<sha>", features = ["seat"] }

[patch.crates-io]
wgpu-hal = { git = "https://github.com/joeloverbeck/unfolded-tabletop", rev = "<sha>" }
```

- **Bevy 0.20.1 and wgpu 30.0.2, exactly.** A package marked "yes" above builds
  on them. Require `bevy = "=0.20.1"` wherever you name Bevy, and run
  `unfolded_dev_tools::bevy_version` on your `Cargo.lock` in your checks. Each new
  Bevy release moves this repository and every game that draws with Bevy together
  (`docs/adr/0001-keep-every-game-on-the-newest-bevy.md`).
- **The patch goes in your workspace's root manifest.** A Git dependency's patch
  does not propagate. `vendor/wgpu-hal` keeps Arkham's narrowly scoped NVIDIA
  Vulkan staging workaround; `vendor/wgpu-hal/ARKHAM_PATCH.md` records it.
- **One `rev` for everything**, including `unfolded-dev-tools` if you pin it. Every
  package here changes revision together; none has a lifecycle of its own.
- **Keep Bevy out of crates without an interface.** A crate with no interface in it
  depends only on the Bevy-free packages it uses, so Cargo can never link Bevy into
  it. The crate that holds your interface also depends on `unfolded-tabletop`, which
  brings none of the other packages except, under `seat`, `unfolded-seat-protocol`, and,
  under `seat` or `waker`, `unfolded-agent-transport`.
- **Name each mechanism by its own package**: `unfolded_random::SeededRandom`, not
  a path through `unfolded_tabletop`.
- **Moving your pin:** read `CHANGELOG.md` for what changed between the two
  revisions, and run your own checks. Rolling back means reverting your adapter and
  your pin together (`docs/provenance.md`).

## What stays in your game

This repository holds mechanisms only. Your game keeps its rules, observations,
layout, materials, resource meanings, required artwork, renderer admission and
native-operation policy; what its randomness decides; what it saves, what identifies
a compatible save and the words for each refused one;
when a capture is taken and what a failed one means; and what an agent observes
and names at its table. You connect each mechanism to that policy in an adapter of
your own, and your checks, not this repository's, show that your game still works:
assets, GPU, native acceptance, a real render through the seat, and saved-game
continuity.

## Failures

A mechanism's failure names its cause as data, and the words are yours:

- **A typed error.** A call that can fail returns `std::io::Error` when the
  operating system is its only cause, as `unfolded_random::fresh_seed` does.
  Otherwise it returns the mechanism's own error, whose variants or `cause()` you
  match, with the path or detail it concerns.
- **Its text is a default.** `Display` gives plain English. To say a failure your
  own way, match its cause. Never edit or parse the text. `unfolded-client-launch`'s
  causes have no text at all: you write each.
- **No error constructors.** A check of yours that runs inside a call, such as
  `replace`'s admission or a seat client's `check`, returns your own error, and
  the mechanism's causes reach it through `From`. Where you supply the words, as
  in `save::Format::validate` or `Admission::Refused`, they come back unchanged.

Some calls still return text:
- the seat's start and serving calls (`seat::start`, `Seat::open`, `Seat::serve`
  and the `socket` launch calls): the `refused` start line's error, or your
  table's exit reason;
- `loading::required_assets`, whose failures and pending assets are lines;
- `unfolded-client-check`, whose problems are for its owner to read.

`unfolded-dev-tools` and `unfolded-drawing-requests` report to the person running a tool.

## Working on this repository

Work is tracked in this repository's GitHub issues. Before publishing a change, run
`scripts/check` as `docs/testing.md` says.

- `CLAUDE.md`: the repository's constitution and the rules it adopts.
- `CODING_STANDARDS.md`: the review rules, including what belongs in this README.
- `docs/testing.md`: how to check this repository, and what the tests need from a host.
- `docs/governance.md`: the waiver under which mechanisms are shared.
- `docs/provenance.md`: where each mechanism came from, and how to roll one back.
- `docs/agents/consumers.md`: what to know before work here reaches a consumer.

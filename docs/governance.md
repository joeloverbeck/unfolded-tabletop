# Governance records

The evidence boundaries under which mechanisms are shared here, and which one covers each mechanism. The constitution is `docs/principles/principles-for-repos.md`; `CLAUDE.md` names its revision and adopted modules.

Before extracting a mechanism, adding a consumer, or anything that could end a boundary below, read this opening, the row of the mechanism, or of its module or package, in the [mechanism table](#which-boundary-covers-each-mechanism), and each boundary that row names, with its scope and end conditions. For a game that already used the mechanism when a newer one took it up, the [continued-use waiver](#continued-use-waiver) says what covers it. A new mechanism has no row: read the boundaries of the games that are to use it. Then check the [affected consumers](agents/consumers.md#compatibility-checks). The [history](governance-history.md) says which game adopted what, and when.

None of these boundaries establishes general library fitness or accepts an untested migration. Each requires every affected consumer's own checks through its actual changed path, the game's policy kept in its adapter, and a coordinated rollback (`docs/provenance.md`).

## Two-consumer specialization

The accepted, task-scoped `EVID-6` specialization lets a mechanism be extracted on its two actual consumers, Arkham Unfolded and Netrunner Unfolded, instead of requiring three contexts. It does not establish broad reuse fitness. Production adoption requires both consumers' checks and the bounded native inspection recorded in [Netrunner issue #1](https://github.com/joeloverbeck/netrunner-unfolded/issues/1), which holds the original coordinated extraction and consumer acceptance. Each consumer keeps independent acceptance authority. For any surface, the specialization ends when a third consumer appears.

## Third-consumer waiver

On 2026-11-11 the owner accepted a further scoped `EVID-6` waiver under `ADOPT-2`, which lets `mudsong` be that third consumer. It does not edit the constitution. Its authoritative text is in that private repository; this is its record here, carried by the first extraction made under it, seeded randomness.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real cases and an independent holdout before cross-product adoption |
| Scope | Concrete mechanisms, not specific to any game, owned in `unfolded-tabletop` and really used by `mudsong` and by at least one of `arkham-unfolded` and `netrunner-unfolded` |
| Reason | These three are the only real products. Duplicating mechanisms or inventing nominal consumers would defeat the intended reuse |
| Accepted risk | Two consumers can miss an incompatible assumption; a later case may force an interface change or a reversal |
| Required evidence | A real path in each consuming application, each repository's own checks, game policy preserved in adapters, and a coordinated rollback |
| Appetite | Two active hours per extraction attempt, then reassess. No extension into a framework project |
| Ends | For a given mechanism: a consumer outside these three games, publication to crates.io or a promise of general reuse, or loss of its second real consumer. There is no milestone or date expiry. After that, further sharing needs the normal evidence or a new waiver |

On 2026-11-13 the owner read the waiver as covering the agent seat as one mechanism: an operation of the seat that one consumer uses, such as `point`, is covered while the seat itself is used by two.

## Cuba Libre extension

On 2026-11-14 the owner accepted a bounded `EVID-6` extension, recorded in [Cuba Libre foundation 3](https://github.com/joeloverbeck/cuba-libre-unfolded/blob/38e988442dfa6ac287baf0a373e77fde5ac77764/docs/foundation/03-engineering-and-reuse.md#accepted-evid-6-waiver), for concrete mechanisms owned here and actually used by Cuba Libre Unfolded and at least one existing game. Reason: avoid duplication and invented consumers. Risk: two cases may miss incompatible assumptions. Appetite: two active hours per extraction attempt. For a given mechanism, it ends on a fifth game, a crates.io or general-framework promise, or the loss of the second real consumer.

On 2026-11-22 the owner read the extension as covering a mechanism whose Cuba Libre consumer is already ticketed in an active, owner-approved spec: card motion, whose consumer is ticket [#145](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/145) of Cuba Libre spec [#137](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/137). If #137 ends without #145 using the mechanism, it moves back to Arkham.

On 2026-11-23 the owner authorized `label_anchor::OtherView` for Cuba Libre's card tray, ticket [#143](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/143) of the same spec: a marker only Cuba Libre is to use, on a mechanism Arkham, Netrunner and Cuba Libre use. If #137 ends without #143 using it, it is removed.

On 2026-11-25 the owner [activated](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/197#issuecomment-7156330255) Cuba Libre spec [#197](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/197), whose shared mechanism includes the transport and client of Arkham's agent partners. The agents' [corrections](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/197#issuecomment-7156606446) to that spec, published later that day, name their Cuba Libre consumer (item 8): ticket [#203](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/203), one of the fifteen the owner activated. The 2026-11-22 reading covers them on that consumer. If #197 ends without #203 using them, they move back to Arkham. The same holds of the seat ownership and waiting that ticket [#201](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/201) moves, which item 8 names with them.

Two items of that spec's ticket [#199](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/199) are in the agents' corrections and not in what the owner activated: `unfolded_seat_client::hosting` (item 3) and `agent_transport::Reply::hung_up` (item 11). The extension, as read on 2026-11-22, covers both under the [owner's decision of 2026-11-25](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/197#issuecomment-7161227757), recorded on cuba-libre-unfolded #197. The history of [`hosting`](governance-history.md#unfolded-seat-clients-hosting) and of [`hung_up`](governance-history.md#agent_transports-replyhung_up) says what each is and when it ends.

Neither spec ended with its mechanisms unused, so nothing moved back or was removed. When #137 closed on 2026-11-23, Cuba Libre's main used card motion and `OtherView`. When #197's work reached that main on 2026-11-26, minutes after #197 closed, it used the transport, the client, the seat ownership and waiting, `hosting` and `hung_up`.

## Baseball Highlights extension

On 2026-11-27 the owner accepted an EVID-6 extension for Baseball Highlights Unfolded as the fifth game. It covers a concrete shared mechanism used by Baseball and at least one existing Unfolded game. Two real consumers let the games share an existing mechanism while preserving their own rules. They can still miss an incompatible assumption. [Baseball’s accepted foundation](https://github.com/joeloverbeck/baseball-highlights-unfolded/blob/9fde8a9ab796eb5da93dfb4902818729e3552a8a/docs/foundation/engineering.md#evid-6-extension-accepted-2026-11-27)

For each extraction, identify the actual consuming paths, keep each game's policy in its adapter, verify every affected application and preserve a coordinated rollback. Merge the shared and affected consumer PRs and pull their main branches before dependent Baseball implementation. Reassess after two active hours per extraction, when another game adopts the mechanism, if the second real consumer disappears, or before general publication. Each migration still needs its own evidence and acceptance.

## Between Tides extension

On 2026-11-30 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2` for Between Tides, a sixth game. It does not edit the constitution. Its authoritative text is in that private repository; this is its record here, carried by the first extraction made under it, `card_pile`. It is also the reassessment of the Baseball Highlights extension that a further game calls for.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real cases and an independent holdout before cross-product adoption |
| Scope | Concrete mechanisms, not specific to any game, owned in `unfolded-tabletop` and really used by Between Tides and by at least one existing Unfolded game |
| Reason | Duplicating mechanisms or inventing nominal consumers would defeat the reuse the owner wants |
| Accepted risk | Two consumers can share an unnoticed assumption; a later case may force an interface change or a reversal |
| Required evidence | A real path in each consuming application, each repository's own checks, game policy kept in adapters, and a coordinated rollback |
| Appetite | Two active hours per extraction attempt, then reassess |
| Ends | For a given mechanism: a seventh game, publication to crates.io or a promise of general reuse, or loss of its second real consumer |

It makes no claim of general framework fitness, and it does not cover a mechanism only Between Tides uses.

## Campaign Unfolded waiver

On 2026-12-11 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2` for Campaign Unfolded, a seventh game. It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/campaign-unfolded/issues/11#issuecomment-7634054091) on Campaign spec [#11](https://github.com/joeloverbeck/campaign-unfolded/issues/11); this is its record here, carried by the first extraction made under it, the agent transport's move out of Bevy (#169).

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real cases and an independent holdout before cross-product adoption |
| Scope | Seat mechanisms only: `unfolded-agent-players`' `seats` and `client`, the agent transport once split out of Bevy, and `unfolded-seat-client`'s `Connection::ask`, used by Campaign Unfolded and at least one existing Unfolded game |
| Reason | Campaign spec #11 requires reusing the shared seat registry and transport; duplicating them would defeat that reuse |
| Accepted risk | Campaign's headless, durable, epoch-bound seats may expose assumptions the existing games share; a later case may force an interface change or a reversal |
| Appetite | Two active hours per extraction attempt, then reassess |
| Ends | For a given mechanism: an eighth game, publication to crates.io or a promise of general reuse, or loss of its second real consumer |

On the same decision the owner chose the focused trial of `docs/agents/consumers.md` to verify the transport's move in the games. Campaign Unfolded adopted all four mechanisms on 2026-12-12, in [Campaign #19](https://github.com/joeloverbeck/campaign-unfolded/pull/19) ([history](governance-history.md#campaign-unfolded-waiver)).

On 2026-12-15 the owner widened this waiver under `ADOPT-2` for Campaign spec [#40](https://github.com/joeloverbeck/campaign-unfolded/issues/40), free play at a table with a first desktop window. The waiver of 2026-12-11 stays as it is, and the widening does not edit the constitution either. The authoritative text of the widening is the [owner's decision](https://github.com/joeloverbeck/campaign-unfolded/issues/40#issuecomment-7729934988) on that spec; this is its record here. It was recorded before any adoption under it, so that Campaign's tickets read it here.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real cases and an independent holdout before cross-product adoption |
| Scope | These mechanisms, as Campaign Unfolded uses them with at least one existing Unfolded game: `unfolded-random`'s fresh seed, generator and index; the agent seat as one mechanism, with `unfolded-seat-protocol` and the rest of `unfolded-seat-client`; `capture`; `agent_transport::window_waker`; `unfolded-dev-tools`' `window_capture`, `compare-captures` and `shared_pins`; the `wgpu-hal` patch; and the change that gives typed text to the agent seat's keys, whose other consumer is Cuba Libre. It does not cover `unfolded-lettering`, `drawable_text`, or any extraction of Campaign's conversation panel, pacing rule or themes |
| Reason | Campaign spec #40 needs dice for its stand-in check and a window that tests can drive, observe and picture. This repository holds each of these, and on 2026-12-15 the owner ruled that Campaign duplicates no behavior it holds |
| Accepted risk | Campaign is the first game whose window is a client of a separate headless table, and the first to type whole paragraphs and scroll a conversation through the agent seat. That may expose assumptions the existing games share, so a later case may force an interface change or a reversal. The typing change may also reach a game whose own text field reads typed text, so its pull request checks every consumer |
| Appetite | Two active hours per extraction attempt, then reassess. One extraction is planned: the typing change |
| Ends | For a given mechanism: an eighth game, publication to crates.io or a promise of general reuse, or loss of its second real consumer. Also, when Campaign spec #40 closes, for any mechanism Campaign does not consume by then |

The owner added the last end because the window's mechanisms are decided before the first step of that spec is accepted. If its pacing proof changes the plan, nothing stays waived unused.

On the same day the owner [read](https://github.com/joeloverbeck/campaign-unfolded/issues/40#issuecomment-7730130156) the widened waiver as the reassessment that the Baseball Highlights extension calls for when another game adopts a mechanism, for `unfolded_dev_tools::window_capture` and `shared_pins`: it names both in its scope and accepts the risk of Campaign adopting them. The Between Tides record above answered the same call in the same way.

On 2026-12-16 the owner widened this waiver again under `ADOPT-2`, adding `unfolded_dev_tools::bevy_version` to the scope of 2026-12-15, for Campaign Unfolded to run on its own lockfile beside the games that run it under [ADR 0001](adr/0001-keep-every-game-on-the-newest-bevy.md). It waives the same rule and does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/campaign-unfolded/issues/40#issuecomment-7760972383) on spec #40; this is its record here. The reason is the ADR's: every game that draws with Bevy runs the check, and without it Campaign's lockfile could drift into mixed Bevy versions unnoticed. The accepted risk, appetite and ends are those of 2026-12-15. The check is consumed, not extracted, so it spends no extraction appetite.

Before its spec #40 closed on 2026-12-16, Campaign adopted each mechanism this widened scope names, `bevy_version` included, except `compare-captures` ([history](governance-history.md#campaign-unfolded-waiver)). That closing ended the widening for `compare-captures`, by the last end above. The scope takes the agent seat as one mechanism: of the rest of `unfolded-seat-client` Campaign had used `Connection` alone, and this record does not say whether the end reached what it had not used.

Poker Unfolded is the eighth game. By the ends above, its adoption of `unfolded-random`'s fresh seed, generator and index under the [Poker Unfolded waiver](#poker-unfolded-waiver), on 2026-12-21, ended this waiver for those three. Earlier that day the owner had extended this waiver under `ADOPT-2` for those three only, which covers Campaign's use of them from that adoption on. The extension waives the same rule and does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/campaign-unfolded/issues/40#issuecomment-7900235220) on spec #40; this is its record here. The owner kept from 2026-12-15 what bears on those three. The reason is that Campaign needs dice for its stand-in check, which this repository holds, and duplicates no behavior it holds. The accepted risk is that Campaign's use may expose assumptions the existing games share, so a later case may force an interface change or a reversal. The appetite is two active hours per extraction attempt, then reassess, and the extension plans no extraction. For a given mechanism, the extension ends at a ninth game, publication to crates.io or a promise of general reuse, or loss of its second real consumer. It does not cover the shuffle, and every other mechanism of this waiver keeps its own ends. The waiver's last end, for what Campaign did not consume when its spec #40 closed on 2026-12-16, had not reached these three: Campaign had consumed them since [Campaign #58](https://github.com/joeloverbeck/campaign-unfolded/pull/58). On 2026-12-21 Campaign's main, at `9665ea3`, called all three in `table/src/check.rs`.

Later on 2026-12-21 the owner extended this waiver for these mechanisms, each from the day Poker adopts it: the `wgpu-hal` patch, `shared_pins`, `bevy_version`, and `window_capture`'s `geometry` and `capture`. Without the extension, Poker's adoption would end this waiver for that mechanism. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/poker-unfolded/issues/36#issuecomment-7923497462) on Poker spec [#36](https://github.com/joeloverbeck/poker-unfolded/issues/36), which holds one reason, risk, allowance and set of ends for every use it covers; the [Poker Unfolded window waiver](#poker-unfolded-window-waiver) records them. Every other mechanism of this waiver, `compare-captures` among them, keeps its own ends. The waiver's last end had not reached these: Campaign had used them all at `080e779`, before its spec #40 closed. On 2026-12-21 Campaign's main, at `f639438`, still did.

On 2026-12-25 the owner decided what follows this waiver for the agent transport with `Reply::hung_up`, `seats`, `client`, `Connection::ask` and `window_waker`: it ends for each of them when Poker adopts it, and the [Poker Unfolded live-evening waiver](#poker-unfolded-live-evening-waiver) then covers Campaign's use.

## Poker Unfolded waiver

On 2026-12-21 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2` for Poker Unfolded, an eighth game. It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/poker-unfolded/issues/19#issuecomment-7898593724) on Poker spec [#19](https://github.com/joeloverbeck/poker-unfolded/issues/19); this is its record here.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and one further holdout before cross-product adoption |
| Scope | `unfolded-random`'s fresh seed, generator, index and shuffle, as Poker uses them beside the existing games. Nothing else shared |
| Reason | The game must shuffle and deal reproducibly from a seed. Existing games already shuffle with this, and a second shuffle would duplicate what the family shares |
| Accepted risk | Poker is the first game to deal concealed cards to opponents played by language models from this generator, which is not cryptographic (the owner corrected "first" the same day, below). A finding about predictability, or about a 52-card case its tests never covered, may force an interface change or a local replacement |
| Appetite | Adoption only. If adopting shows a change is needed upstream, work stops and returns to the owner |
| Ends | For each mechanism: a ninth game, publication to crates.io or a promise of general reuse, or loss of its second real consumer. Also, when Poker spec #19 closes, for anything Poker does not consume by then |

Poker adopted all four mechanisms on 2026-12-21, when [Poker #28](https://github.com/joeloverbeck/poker-unfolded/pull/28) merged at `78226e0` ([history](governance-history.md#poker-unfolded-waiver)).

At `78226e0` Poker was a library without a window, and only Poker's tests started a live evening or drew a fresh seed. Poker spec #19 closed after that merge, on the same day. This record reads "consume", in the waiver's last end, as the game's own code calling the mechanism. Poker's `src/seed.rs` called all four, so on that reading the end reached none of them. On that day no decision of the owner had ruled on this reading. The waiver's other ends stand.

On the same day the owner [read](https://github.com/joeloverbeck/poker-unfolded/issues/19#issuecomment-7900235579) this waiver as the reassessment that the Baseball Highlights extension calls for when another game adopts a mechanism, for `unfolded-random`'s generator, index and shuffle. The owner read the extension of Campaign's waiver as the same reassessment for the generator and index, which Campaign adopted on 2026-12-15. The owner left Baseball Highlights' use of all three as it was at `f675631`, its main that day, and its extension's other terms as they were.

The same decision corrects the accepted risk above. Poker is not the first game to deal concealed cards to such opponents from this generator: at `f675631`, Baseball Highlights' main on 2026-12-21, that game dealt both clubs' hands from it and withheld each from the other club, which Claude Code or Codex could manage. The accepted risk is otherwise unchanged.

## Planted-fault waiver

On 2026-12-21 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2` for one command that plants a fault, runs a check and restores the code (#213). It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/unfolded-tabletop/issues/213#issuecomment-7913128947) on #213, as the [owner's decisions at activation](https://github.com/joeloverbeck/unfolded-tabletop/issues/213#issuecomment-7913264358) the same day widened its scope to Between Tides and replaced its appetite; this is its record here, carried by the extraction made under it.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and one further holdout |
| Scope | One command in `unfolded-dev-tools` that plants a fault, runs a check and restores, as Campaign Unfolded and Cuba Libre Unfolded use it in place of their scripts, as Between Tides uses it, and as Poker Unfolded uses it for its probes |
| Reason | Two games wrote it separately within three days, each lacks what the other learned, and Poker may not write a third |
| Accepted risk | Two designed cases may share an assumption, so a later game may force an interface change or a reversal |
| Appetite | Two active hours for the command and the first comparison against both scripts and, if that comparison holds, up to six more for the four games' adoptions |
| Ends | A ninth game, publication to crates.io or a promise of general reuse, loss of the second real consumer, or either game failing to adopt |

For Poker this is the one decision under `ADOPT-2` that its engineering foundation asks for before it adopts anything outside `unfolded-random`, and it leaves the [Poker Unfolded waiver](#poker-unfolded-waiver) as it was. It calls for no reassessment of another game's boundary, since no game used the command at this record.

All four games adopted the command on 2026-12-21 ([history](governance-history.md#unfolded_dev_toolsplanted_fault-and-the-plant-fault-tool)). Campaign and Cuba Libre both adopted, so the waiver's last end did not occur; its other ends stand.

On 2026-12-24 the owner [read](https://github.com/joeloverbeck/unfolded-tabletop/issues/275#issuecomment-8045451882) this waiver as covering a list of faults that one run of the command plants, each by itself, for one check (#275): it is the same command for the same games. Its other terms and its ends stand.

## Poker Unfolded window waiver

On 2026-12-21 the owner accepted a further scoped `EVID-6` waiver under `ADOPT-2`, for the first illustrated hand of Poker Unfolded, the eighth game. It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/poker-unfolded/issues/36#issuecomment-7923497462) on Poker spec [#36](https://github.com/joeloverbeck/poker-unfolded/issues/36); this is its record here.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and a further holdout unused in design. Still required: a real use in Poker and in at least one other game before any of these mechanisms counts as adopted by Poker |
| Scope | As Poker uses them for that hand: the `wgpu-hal` patch, for its Bevy desktop window; `unfolded-dev-tools`' `shared_pins`, for the Cargo manifests, and `bevy_version`, for the lockfile that window uses; and `window_capture`'s `geometry` and `capture`, for the bounds and pixels of the actual X11 test window. The owner's decision names them as inspected at `f46376e` |
| Reason | Poker needs the family's tested graphics versions and patch, and a way to verify what its owner can click and see. Copies of these tools would be a second version to maintain |
| Accepted risk | The existing uses establish no independent holdout. The games may share a mistaken assumption about a driver, manifest coverage, scaling, focus or pixel format. A check may miss drift, and a capture may differ from the owner's display. The adoption may have to be narrowed or reversed |
| Required evidence | One immutable merged revision across the shared packages and the patch. Checks of the actual manifests, locked build, window, inputs and captured consequences, which verify the intended window and size and fail visibly where capture is unsupported. The owner judges readability. Each affected game keeps its own policy, checks, decision and reversible change, and an adapter and its dependency change are reverted together |
| Appetite | Adoption of the existing interfaces and the necessary records only, inside Poker's allowance for this hand: five tickets, #29 among them, each counted with its retrospective as one item, and at most two owner play sessions of 15 minutes each, retries and inconclusive results included. Work stops after two active hours without an inspectable result, after three failed repair cycles at one boundary, or sooner at any applicable project stop. It returns to the owner if shared code, a consumer migration or another mechanism is needed. No extraction, new framework, shared seat, live client or extra spending |
| Ends | For each mechanism: a ninth game adopting it, publication to crates.io, a promise of general reuse, or loss of the second real consumer. Poker's authority for a mechanism it has not used also ends when spec #36 closes, is abandoned or is parked. A material change in the interface or the accepted risk calls for a reassessment before anyone relies on the waiver again |

On 2026-12-22 Poker's main, at `e10c89c`, had adopted none of these mechanisms, and the ticket that is to use them, [Poker #37](https://github.com/joeloverbeck/poker-unfolded/issues/37), was open ([history](governance-history.md#poker-unfolded-window-waiver)). The decision preserves previous uses outside its scope, and every other waiver keeps its own terms.

Poker adopted all five mechanisms on 2026-12-22, when [Poker #43](https://github.com/joeloverbeck/poker-unfolded/pull/43) merged at `e05499e` ([history](governance-history.md#poker-unfolded-window-waiver)). That merge was the real use in Poker that the exact rule above still required. From that day the extension of the [Campaign Unfolded waiver](#campaign-unfolded-waiver) covers Campaign's use of each of them.

The same decision covers existing uses in other games, for these mechanisms only and on the terms above:

- **Campaign Unfolded:** the owner extended the [Campaign Unfolded waiver](#campaign-unfolded-waiver) for each mechanism as Poker adopts it.
- **Arkham, Netrunner, Cuba Libre and Baseball Highlights:** the owner continued the existing coverage of the patch and `bevy_version` in all four, and of `shared_pins`, `geometry` and `capture` in Arkham and Baseball Highlights. From 2026-12-21 this covers their current uses even where an earlier consumer limit had already passed, and it makes no claim about past compliance. Two such limits are the two-consumer specialization's, at a third consumer, and the Cuba Libre extension's, at a fifth game: Cuba Libre's main carried the patch from 2026-11-15, and Baseball Highlights' main carried it from 2026-11-27 and ran `bevy_version` from 2026-12-16.
- **The reassessment that the Baseball Highlights extension calls for** when another game adopts a mechanism: the owner read this decision as that reassessment for the two checks, `geometry` and `capture`. That sentence does not name the patch, whose coverage in Baseball Highlights the decision continues as above.

## Poker Unfolded live-evening waiver

On 2026-12-25 the owner accepted a further scoped `EVID-6` waiver under `ADOPT-2`, for the first evening in live company of Poker Unfolded, the eighth game. It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/poker-unfolded/issues/85#issuecomment-8060865903) on Poker spec [#85](https://github.com/joeloverbeck/poker-unfolded/issues/85), whose allowance the owner [changed on 2026-12-26](https://github.com/joeloverbeck/poker-unfolded/issues/85#issuecomment-8090016370); this is its record here.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and a further holdout unused in design. Still required: a real use in Poker and in at least one other game before any of these mechanisms counts as adopted by Poker |
| Scope, existing mechanisms | These and no others, as Poker uses them for that evening, inspected at `9b81a5b`: `unfolded-agent-transport` with `Reply::hung_up`; `unfolded-agent-players`' `seats` and `client`, with the `Connection::ask` that `client` uses; `agent_transport::window_waker`; and `unfolded-record-replacement`'s `read` and `replace` |
| Scope, one new mechanism | What starts an official Claude Code or Codex client in a seat, taken from Campaign Unfolded as inspected at `a9668e3`: the checks before play, the separate homes and launch profile, the terminals, the seat's tool server with its held wait, the record of what a seat was sent, and the checks against a fake model. Campaign and Poker use it, and no other game |
| Reason | A client's launch decides what a session can read and what it can cost. Campaign's has been checked against each client version and played with. A second one in Poker would have to be checked again at every update, and could drift from the first |
| Accepted risk | Campaign and Poker are only two cases, and may share a mistaken assumption about a client, its sign-in, its waiting or its isolation. Poker holds concealed cards, so a leak would spoil a hand without anyone noticing. All Claude Code seats share one signed-in home, where only the tool list keeps a session from another's transcript; the owner accepts that for Poker. An interface may have to change, or the adoption be taken back |
| Required evidence | The shared change merges first, then Campaign's change to it, then Poker's. Campaign's launch profiles stay the same, byte for byte, and its own checks pass. Poker uses one full merged revision for every shared package, tool and patch. For each client it checks against a fake model which tools and texts reach a seat, that waiting makes no model call, and that a fresh session gets no other seat's cards. Each game keeps its client versions, models, effort, roles, tools and words, and can take back its own change |
| Appetite | At most three tickets here, three in Campaign and the ten Poker tickets of that spec, #86 to #88 and #94 to #100, each counted with its retrospective as one item. Work stops for reassessment after two active hours without an inspectable result, after three failed repairs at one boundary, or sooner at a stop of the repository concerned. It returns to the owner if another shared mechanism or another game's migration is needed. No live use and no extra spending |
| Ends | For each mechanism: a ninth game adopting it, publication to crates.io, a promise of general reuse, or loss of the second real consumer. Poker's authority for a mechanism it has not used also ends when spec #85 closes, is abandoned or is parked. A material change of an interface or of the accepted risk calls for a reassessment before anyone relies on the waiver again |

Poker uses none of these mechanisms before the waiver is recorded here and noted with Campaign. Its [adoption notes](governance-history.md#poker-unfolded-live-evening-waiver) begin before that use. Every other waiver keeps its own terms.

Poker adopted `unfolded-record-replacement`'s `read` and `replace` on 2026-12-26, when [Poker #102](https://github.com/joeloverbeck/poker-unfolded/pull/102) merged at `5136587`.

The same decision covers existing uses in other games, and makes no claim about past compliance:

- **Campaign Unfolded:** for each existing mechanism above that the [Campaign Unfolded waiver](#campaign-unfolded-waiver) covers, that waiver ends when Poker adopts the mechanism. From then on this boundary covers Campaign's use, under the [continued-use waiver](#continued-use-waiver).
- **The reassessment that the Baseball Highlights extension calls for** when another game adopts a mechanism: this decision is that reassessment for the existing mechanisms above. From Poker's adoption this boundary then also covers, under the continued-use waiver, each game that already used the mechanism.

## Build-slot waiver

On 2026-12-21 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2` for `unfolded_dev_tools::build_slot` and `unfolded-dev-tools build-slot` (#223). It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/unfolded-tabletop/issues/217#issuecomment-7925232315) on #217; this is its record here, carried by the extraction made under it.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and a further holdout before cross-product adoption |
| Scope | `unfolded_dev_tools::build_slot` and `unfolded-dev-tools build-slot` as used by `unfolded-tabletop`'s `scripts/build-slot` and Baseball Highlights Unfolded's `scripts/delivery-detached` (through `baseball-tools build-slot`) |
| Reason | On 2026-12-21 Baseball Highlights Unfolded relied on `unfolded-tabletop/scripts/build-slot` via an unpinned sibling-directory lookup (`../unfolded-tabletop/scripts/build-slot`); sharing the admission logic in `unfolded-dev-tools` replaces that unpinned sibling coupling with a pinned Rust command without adding a crate |
| Accepted risk | Only one consumer game plus the producer exercises the contract today; a later game's admission policy may expose an unnoticed assumption and require an interface change or rollback |
| Required evidence | Passing unit and isolated process/CLI tests and `scripts/check` in `unfolded-tabletop`, plus Baseball Highlights Unfolded adopting the pinned command, passing `scripts/check`, `tools/tests/delivery-detached.sh`, and an equipped-machine delivery check without a sibling lookup |
| Appetite | Two active hours for #223 and two active hours for Baseball Highlights Unfolded's adoption ([Baseball Highlights #354](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/354)), then reassess |
| Ends | A second game adopting `build_slot` (triggering reassessment), publication to crates.io or a promise of general reuse, Baseball Highlights Unfolded dropping `build_slot`, or either repository failing to adopt cleanly |

Baseball Highlights Unfolded adopted `build_slot` on 2026-12-22 ([history](governance-history.md#unfolded_dev_toolsbuild_slot-and-unfolded-dev-tools-build-slot)). Both repositories adopted cleanly and no change was needed here after #225 merged, so the waiver's last end did not occur; its other ends stand.

## Shared-pins waiver

On 2026-12-22 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2`, by which Netrunner Unfolded and Cuba Libre Unfolded may run `unfolded_dev_tools::shared_pins` (#234). It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/unfolded-tabletop/issues/234#issuecomment-7945686079) on #234; this is its record here.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and a further holdout unused in design |
| Scope | `unfolded_dev_tools::shared_pins`, as Netrunner and Cuba Libre run it on their own Cargo manifests. No other mechanism and no other game |
| Reason | On 2026-12-22, at Netrunner `39a2cd2` and Cuba Libre `47eae32`, both games stated that their pins must agree and neither checked it. Three merges, on 2026-11-15 and 2026-11-16, had left Netrunner's main with two revisions while its hosted check passed |
| Accepted risk | The games may share a mistaken assumption about manifest coverage, and the check may miss drift |
| Appetite | One active hour for both games and this record, plus the checks' own running time |
| Ends | A ninth game adopting the check, its publication to crates.io, a promise of general reuse, or loss of its second real consumer |

The issue named no end of its own. The agent that wrote the decision's record carried over the four general ends of the [Poker Unfolded window waiver](#poker-unfolded-window-waiver), and read the decision as the reassessment that the Baseball Highlights extension calls for when another game adopts a mechanism, for this check only. The record marks both as the agent's readings. The owner [confirmed both](https://github.com/joeloverbeck/unfolded-tabletop/issues/234#issuecomment-7963180059) on 2026-12-22.

Both games adopted the check on 2026-12-22 ([history](governance-history.md#unfolded_dev_toolsshared_pins)).

## Continued-use waiver

On 2026-12-23 the owner accepted a scoped `EVID-6` waiver under `ADOPT-2`, one standing rule for a game that goes on using a mechanism after a newer game has taken it up (#240):

> The boundary of the newest game that uses a mechanism also covers every game that already used it, for as long as that boundary stands.

It does not edit the constitution. Its authoritative text is the [owner's decision](https://github.com/joeloverbeck/unfolded-tabletop/issues/240#issuecomment-7985333334) on #240; this is its record here.

| Field | Accepted boundary |
| --- | --- |
| Exact rule | `EVID-6`: three materially different real design cases and a further holdout not used in design |
| Scope | The continued use of a shared mechanism by a game that already used it, where a newer game uses the same mechanism under a boundary of its own that still stands. A part that only one game uses, such as `label_anchor::OtherView`, goes with its mechanism |
| Not covered | A game taking up a mechanism it does not use yet. That stays the owner's decision each time |
| Reason | Without cover, games would have to copy or drop code they already share |
| Accepted risk | The games may share a mistaken assumption that a later one exposes |
| Appetite | One documentation pull request in this repository, at most one active hour. No change to code or to a game's repository |
| Ends | For a given mechanism: when the newest game's boundary ends, or when a ninth game takes the mechanism up |

A newer game's boundary for a mechanism also counts as the reassessment that the [Baseball Highlights extension](#baseball-highlights-extension) calls for when another game adopts it.

The decision's record marks four readings as the agent's. The owner [accepted all four](https://github.com/joeloverbeck/unfolded-tabletop/issues/240#issuecomment-7986057263) on 2026-12-23:

- "Already used it" covers the uses that existed on 2026-12-23 and, later, those that exist when a newer game takes the mechanism up.
- When one of the eight games takes a mechanism up under a new boundary, and that ends the older one, the cover passes to the new boundary without a gap.
- The rule holds from 2026-12-23 on, and makes no claim about past compliance.
- Every other waiver keeps its own terms.

## Which boundary covers each mechanism

Each row names the boundary of the newest game that uses its mechanism, which under the [continued-use waiver](#continued-use-waiver) also covers the games that already used it. A row may name others that stand, and names none that has ended. It links to its section of [docs/governance-history.md](governance-history.md) where it has one. For which consumers call a mechanism today, run `scripts/consumers-grep` ([consumers.md](agents/consumers.md)).

| Mechanism | Boundary | Record |
| --- | --- | --- |
| `unfolded-assets`, `card`, `loading` | [Between Tides extension](#between-tides-extension) | [Netrunner #1](https://github.com/joeloverbeck/netrunner-unfolded/issues/1) |
| `token` | [Cuba Libre extension](#cuba-libre-extension) | [Netrunner #1](https://github.com/joeloverbeck/netrunner-unfolded/issues/1) |
| The `wgpu-hal` patch | [Poker Unfolded window waiver](#poker-unfolded-window-waiver); [Campaign Unfolded waiver](#campaign-unfolded-waiver) as extended on 2026-12-21 | [Netrunner #1](https://github.com/joeloverbeck/netrunner-unfolded/issues/1) |
| `card::pile` | [Between Tides extension](#between-tides-extension), through `card_pile`, which calls it | #92, [Cuba Libre #140](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/140) |
| `card_pile` | Between Tides extension, for Arkham's decks and Netrunner's board piles, from which it was lifted, and Between Tides' deck and Wave, a face-down pile whose top card lies face up | #123 |
| `card_queue` | Between Tides extension, for Baseball Highlights' draw and recycle beats and its Press Box transfers, from which it was lifted, and Between Tides' Shelter of several cards, which travel to the Cache one at a time | #127 |
| `card_marks` | Between Tides extension, for Arkham's hover frame and its breathing outline on an available choice, from which it was lifted, and Between Tides' mark on the card under the pointer | #125 |
| `card::face_with_corners`, `card::pile_with_corners` | [Between Tides extension](#between-tides-extension) ([history](governance-history.md#cardface_with_corners-and-cardpile_with_corners)) | #92, [Cuba Libre #140](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/140) |
| `unfolded-record-replacement` | [Baseball Highlights extension](#baseball-highlights-extension); for `read` and `replace`, the [Poker Unfolded live-evening waiver](#poker-unfolded-live-evening-waiver) ([history](governance-history.md#poker-unfolded-live-evening-waiver)) | [Netrunner #9](https://github.com/joeloverbeck/netrunner-unfolded/issues/9), #13, #36 |
| `camera` | [Between Tides extension](#between-tides-extension); [Baseball Highlights extension](#baseball-highlights-extension) ([history](governance-history.md#camera)) | [Netrunner #11](https://github.com/joeloverbeck/netrunner-unfolded/issues/11), #37, #181 |
| `printed` | [Between Tides extension](#between-tides-extension) | #25 |
| `random::fresh_seed` | [Poker Unfolded waiver](#poker-unfolded-waiver); for Campaign Unfolded, also the [Campaign Unfolded waiver](#campaign-unfolded-waiver) as extended on 2026-12-21 ([history](governance-history.md#randomfresh_seed-and-unfolded-randoms-generator-index-and-shuffle)) | #21 |
| `seat::ui_target` | [Campaign Unfolded waiver](#campaign-unfolded-waiver) as widened on 2026-12-15, which names the agent seat as one mechanism ([history](governance-history.md#continued-use-waiver)) | #15 |
| `unfolded-dev-tools` | [Baseball Highlights extension](#baseball-highlights-extension), for the parts without a row of their own, read together as one mechanism. `compare-captures` widens no boundary, since it is run from a checkout of this repository ([README](../README.md)) and not from a game's pin. On 2026-12-23 Cuba Libre's main, at `f91e18e`, and mudsong's both pinned the package ([history](governance-history.md#continued-use-waiver)) | #27, #52 |
| `unfolded_dev_tools::source_analysis` | Baseball Highlights extension for changed-test selection in Cuba Libre and Baseball Highlights ([history](governance-history.md#unfolded_dev_toolssource_analysis)) | #151, #180 |
| `unfolded_dev_tools::copy_verified` | Baseball Highlights extension for native executable retention in Arkham and Baseball Highlights | #152 |
| `unfolded_dev_tools::window_capture::geometry` | Baseball Highlights extension for the real X11 client bounds read by Arkham's native capture and session and by Baseball Highlights' native harness and Start Game report; [Campaign Unfolded waiver](#campaign-unfolded-waiver); [Poker Unfolded window waiver](#poker-unfolded-window-waiver) | #153 |
| `drawable_text` | Baseball Highlights extension for normalizing externally authored UTF-8 talk text to printable ASCII for Bevy's built-in default typeface in Arkham Unfolded's table talk and Baseball Highlights' Combined Press Box | [Baseball Highlights #264](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/264) |
| `unfolded_dev_tools::shared_pins` | Baseball Highlights extension; [Campaign Unfolded waiver](#campaign-unfolded-waiver); [Poker Unfolded window waiver](#poker-unfolded-window-waiver); [Shared-pins waiver](#shared-pins-waiver), for Netrunner Unfolded and Cuba Libre Unfolded ([history](governance-history.md#unfolded_dev_toolsshared_pins)) | [Baseball Highlights #273](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/273), #234 |
| `unfolded_dev_tools::bevy_version` | Written here for #197 under [ADR 0001](adr/0001-keep-every-game-on-the-newest-bevy.md): [Poker Unfolded window waiver](#poker-unfolded-window-waiver); [Campaign Unfolded waiver](#campaign-unfolded-waiver); [Baseball Highlights extension](#baseball-highlights-extension) ([history](governance-history.md#unfolded_dev_toolsbevy_version)) | #197 |
| `unfolded_dev_tools::planted_fault` and the `plant-fault` tool | [Planted-fault waiver](#planted-fault-waiver), for Campaign Unfolded, Cuba Libre Unfolded, Between Tides and Poker Unfolded, which all adopted it on 2026-12-21 ([history](governance-history.md#unfolded_dev_toolsplanted_fault-and-the-plant-fault-tool)) | #213 |
| `unfolded_dev_tools::build_slot` and `unfolded-dev-tools build-slot` | [Build-slot waiver](#build-slot-waiver), for `unfolded-tabletop` and Baseball Highlights Unfolded, which adopted it on 2026-12-22 in [Baseball Highlights #355](https://github.com/joeloverbeck/baseball-highlights-unfolded/pull/355) (`ec428b3`) ([history](governance-history.md#unfolded_dev_toolsbuild_slot-and-unfolded-dev-tools-build-slot)) | #217, #219, #223 |
| `unfolded-random`'s generator, index and shuffle | [Poker Unfolded waiver](#poker-unfolded-waiver); for Campaign Unfolded's use of the generator and index, also the [Campaign Unfolded waiver](#campaign-unfolded-waiver) as extended on 2026-12-21 ([history](governance-history.md#randomfresh_seed-and-unfolded-randoms-generator-index-and-shuffle)) | this file |
| `capture` | [Campaign Unfolded waiver](#campaign-unfolded-waiver) as widened on 2026-12-15 | this file |
| `pipeline::is_ready` | [Cuba Libre extension accepted 2026-11-14](https://github.com/joeloverbeck/cuba-libre-unfolded/blob/38e988442dfa6ac287baf0a373e77fde5ac77764/docs/foundation/03-engineering-and-reuse.md#accepted-evid-6-waiver), for the render-cache checks in Arkham and Cuba Libre | #103 |
| `image_set::Completion` | Cuba Libre extension for the image-set submissions observed by Netrunner throughout play and by Cuba Libre at startup | #136 |
| `slab` | Third-consumer waiver | #89 |
| `seat`, `unfolded-seat-protocol` | [Campaign Unfolded waiver](#campaign-unfolded-waiver) as widened on 2026-12-15, which names the agent seat as one mechanism with `unfolded-seat-protocol` | this file, #34 |
| The text a printable key carries through `seat`, and `seat::TYPED_KEYS` | [Campaign Unfolded waiver](#campaign-unfolded-waiver) as widened on 2026-12-15, with Cuba Libre as its other consumer ([history](governance-history.md#seat-typed-text-and-seattyped_keys)) | #200 |
| `unfolded-hover` | [Baseball Highlights extension](#baseball-highlights-extension) | #18 |
| `unfolded-lettering` | [Between Tides extension](#between-tides-extension) ([history](governance-history.md#unfolded-lettering)) | #119 |
| `unfolded_lettering::pieces`, `Piece`, `filled` and `line` | [Between Tides extension](#between-tides-extension), with `unfolded-lettering`, of which they are a part ([history](governance-history.md#unfolded_letteringpieces-piece-filled-and-line)) | [Cuba Libre #356](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/356) |
| `Hover::dismiss` and `Hover::rearm` | [Baseball Highlights extension](#baseball-highlights-extension), for dismissal shared by Cuba Libre’s card tags and Baseball Highlights' card reading view. On 2026-12-23 the mains of Cuba Libre (`f91e18e`) and Baseball Highlights (`c2895bf`) both called `dismiss`, and only Cuba Libre's called `rearm` ([history](governance-history.md#continued-use-waiver)) | [Baseball Highlights #29](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/29) |
| `unfolded-seat-client` | [Campaign Unfolded waiver](#campaign-unfolded-waiver): of 2026-12-11 for `Connection::ask` (its row below), and as widened on 2026-12-15 for the rest, which it names with the agent seat as one mechanism | #17, [Arkham #241](https://github.com/joeloverbeck/arkham-unfolded/issues/241) |
| `unfolded_seat_client::stdio` | Baseball Highlights extension and Between Tides extension, for Baseball Highlights' manager-seat session over standard input and output ([Baseball Highlights #213](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/213)) and Between Tides' live stdio seat session (private), coordinated under spec #143, which closed on 2026-12-03. On 2026-12-22 the mains of both called it, Baseball Highlights' at `512c3f4` | #144 |
| `label_anchor` | [Baseball Highlights extension](#baseball-highlights-extension) | #35 |
| `label_anchor::OtherView` | [Baseball Highlights extension](#baseball-highlights-extension), with `label_anchor`, of which it is a part. The owner authorized it on 2026-11-23, when only Cuba Libre was to use it ([history](governance-history.md#continued-use-waiver)) | [Cuba Libre #143](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/143) |
| `window_size` | Cuba Libre extension, for its adoption by Cuba Libre beside Arkham ([history](governance-history.md#window_size)) | #83, [Arkham #279](https://github.com/joeloverbeck/arkham-unfolded/issues/279), [Cuba Libre #111](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/111) |
| `card_motion` | [Between Tides extension](#between-tides-extension) ([history](governance-history.md#card_motion)) | [Cuba Libre #141](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/141) |
| `card_shuffle` | Baseball Highlights extension for the Gathering deck and the Expert Lineup. The Gathering supplies the choreography and its migration precedes the Expert Lineup in Baseball's first-game spec. Return the choreography to Arkham if the Baseball consumer is dropped. | [Baseball Highlights #42](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/42) |
| `unfolded_dev_tools::window_capture` | Baseball Highlights extension; [Campaign Unfolded waiver](#campaign-unfolded-waiver); for `geometry` and `capture`, the [Poker Unfolded window waiver](#poker-unfolded-window-waiver) ([history](governance-history.md#unfolded_dev_toolswindow_capture)) | [Baseball Highlights #116](https://github.com/joeloverbeck/baseball-highlights-unfolded/issues/116) |
| `unfolded-agent-transport` | [Campaign Unfolded waiver](#campaign-unfolded-waiver); for Poker Unfolded, the [Poker Unfolded live-evening waiver](#poker-unfolded-live-evening-waiver) ([history](governance-history.md#unfolded-agent-transport)) | #169 |
| `agent_transport` but for `Reply::hung_up`, `unfolded-agent-players`' `client` but for `session` and `session_in`, and `unfolded-seat-client`'s `Connection::ask` with its `AskError` | [Campaign Unfolded waiver](#campaign-unfolded-waiver): of 2026-12-11, and as widened on 2026-12-15 for `window_waker`; for Poker Unfolded, the [Poker Unfolded live-evening waiver](#poker-unfolded-live-evening-waiver), which names `window_waker`, `client` and `Connection::ask` ([history](governance-history.md#agent_transport-except-replyhung_up-unfolded-agent-players-client-and-connectionask)) | [Cuba Libre #199](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/199) |
| `unfolded-seat-client`'s `hosting` | Cuba Libre extension ([history](governance-history.md#unfolded-seat-clients-hosting)) | [Cuba Libre #199](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/199) |
| `agent_transport`'s `Reply::hung_up`, with the watch for a hang-up that ends the connection and runs the waker | [Campaign Unfolded waiver](#campaign-unfolded-waiver); for Poker Unfolded, the [Poker Unfolded live-evening waiver](#poker-unfolded-live-evening-waiver) ([history](governance-history.md#agent_transports-replyhung_up)) | [Cuba Libre #199](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/199) |
| `unfolded-agent-players`' `seats`, and `client::session` with `session_in` | [Campaign Unfolded waiver](#campaign-unfolded-waiver); [Baseball Highlights extension](#baseball-highlights-extension); for Poker Unfolded, the [Poker Unfolded live-evening waiver](#poker-unfolded-live-evening-waiver) ([history](governance-history.md#unfolded-agent-players-seats-and-clientsession-with-session_in)) | [Cuba Libre #201](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/201), #179 |
| `unfolded-agent-players`' `folder` | [Baseball Highlights extension](#baseball-highlights-extension) ([history](governance-history.md#unfolded-agent-players-folder)) | [Cuba Libre #202](https://github.com/joeloverbeck/cuba-libre-unfolded/issues/202), #182 |

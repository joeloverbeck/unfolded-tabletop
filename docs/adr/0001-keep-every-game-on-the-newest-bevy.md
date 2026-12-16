# Keep every game on the newest Bevy, on one version

Status: accepted on 2026-12-15 by the owner, in the interview recorded on #197.

This repository and every game that draws with Bevy build on the newest stable Bevy release and its wgpu, all on the same version. Each stable release, minor or patch, is taken in one pass. This repository moves first. Then each game moves its pin and its own `bevy` requirement together, in one pull request of its own. Release candidates are skipped. The owner watches Bevy's GitHub releases, and a release starts a pass.

The owner wants to keep up with Bevy rather than fall behind and migrate across several releases at once. For Arkham Unfolded, this replaces "Stay pinned. Upgrade only as bounded work for a specific needed fix or feature." in [Arkham's ADR 0006](https://github.com/joeloverbeck/arkham-unfolded/blob/2509f2db617c854a9f1e13829a5b07256aa2ae93/docs/adr/0006-keep-bevy-and-keep-its-slice-narrow.md#L30-L31). Through this repository's exact requirement, that choice had in practice held every game on Bevy 0.20.0.

## Considered options

- **Hold Bevy where it is, and move only for a needed fix.** This was Arkham's rule until now. Bevy 0.20.1 had been out for seven weeks without anyone noticing, and the drift below went unseen.
- **Loosen this repository's requirement to `bevy = "0.20"`**, so that each game takes patch releases on its own. Rejected: this repository's tests would then run on a Bevy that some games do not run, and the owner wants every game on the version tested here.

## Consequences

- An exact `bevy = "=…"` requirement holds only the `bevy` crate. Bevy's other crates, and wgpu's, follow each lockfile. On 2026-12-15 one game's lockfile already held Bevy's other crates at 0.20.1 under a `bevy` at 0.20.0. `unfolded_dev_tools::bevy_version` checks a lockfile for one Bevy version and one wgpu version, with `wgpu-hal` from this repository's patch. This repository runs it on its own lockfile, and each game is to run it in its own verification.
- Each game's move needs its own checks, plus a held capture from its main and one from the branch, compared with `compare-captures`. A difference is explained in the pull request, and a visible one goes to the owner.
- A game that cannot follow within a bounded effort keeps its current pin, with an issue in that game. This repository does not roll back. Until that game catches up, it takes no new mechanism from here.
- A pass's move takes no work-item slot in Arkham Unfolded, Netrunner Unfolded, Cuba Libre Unfolded or Baseball Highlights Unfolded, and Arkham moves in a pass even while its development is paused. That is the [owner's ruling of 2026-12-15](https://github.com/joeloverbeck/unfolded-tabletop/issues/197#issuecomment-7741421476), made when the first pass's Arkham move stopped at Arkham's limit; each of these games records it where it keeps its allocation. mudsong's move takes the slot its standing grant gives each pass. Any other game's move counts against that game's own limit.
- Of the owner's attention, a pass may take only:
  - the merges each repository reserves to him;
  - mudsong's work-item ruling, now a standing grant of one slot for each pass;
  - one look for each game whose captures show a visible difference;
  - for a minor release, one decision for each game whose migration outgrows a session.
  Anything more stops the pass.
- At the first pass that changes wgpu's major version, the NVIDIA `wgpu-hal` patch is measured again without the patch, on the current driver, before it is ported. It is dropped if it is no longer needed (`vendor/wgpu-hal/ARKHAM_PATCH.md`).

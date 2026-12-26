# Coding standards

These are the review rules for this repository. They are judgement calls that no automated check holds; read `scripts/check` for what it enforces.

## Tests

- **Independent oracles.** A test's expected values come from recorded consumer values, published test vectors, source invariants or hand calculation. Constitution `EVID-4`, revision 2026-11-15.1: "Expectations MAY use source examples, calculations, invariants or justified models; implementation MUST NOT supply its own expected answer." Flag an expectation produced by calling the code under test, or by calling the same library that code uses to compute it.
- **Disclosed host requirements.** `docs/testing.md` promises no graphics adapter, desktop, game assets or sibling checkout. Flag a new requirement of a test on its host that `docs/testing.md` does not name.
- **Isolated process tests.** A test that forks, traces with ptrace or waits on any child gets a test executable of its own. Threads in one executable share open file descriptions and children: a fork can inherit another test's lock, and a wait can reap another test's child.
- **Accurate claims.** Rustdoc, README and the files under `docs/` say exactly what the code does and the tests hold. Counts, "every" and "all" claims, and statements about what a consumer keeps must match the code at this revision, not after a consumer's pending pull request.

## Documentation

- **README is a consumer's front door.** It changes only when what a consumer does to adopt, pin or run something changes. A new mechanism adds one row to its Mechanisms table. Everything else has one home: a mechanism's contract, what it leaves to the consumer and what no test holds go in its rustdoc; what a consumer must do when moving its pin goes in `CHANGELOG.md`; a mechanism's origin and coordinating issues go in `docs/provenance.md`; its evidence boundary goes in `docs/governance.md`; a test's host requirements go in `docs/testing.md`; a tool's full behaviour goes in its `--help`. Flag a README passage that explains how a mechanism works, records history, or lists what tests hold.
- **Changelog entries.** A change a consumer can see (a new or changed public item, a deprecation, a changed wire, number or wording) adds one entry under `CHANGELOG.md`'s "Unreleased", naming its issue, and marks it **Breaking** when it can stop a consumer building or change what its game does.

## Consumers

- **Private consumers in public text.** This repository is public, and `docs/agents/consumers.md` marks the consumers that are private. The commit messages, the pull request and the diff say of a private consumer only which mechanism it uses and what kind of change it needs. Flag a path, an identifier, a commit hash, a command or a description of how its code or checks work, even where the text leaves the game unnamed.

# Heavy, scoped, and queued builds

Run the first cold build and every test in a fresh scope with
`systemd-run --user --scope --collect -q -p MemoryHigh=6G -p MemoryMax=8G -p MemorySwapMax=1G -- <command>`
unless a consumer game's entry point creates its own scope.
Only `unfolded-dev-tools` is exempt, which builds in seconds without Bevy: run its
builds and tests under `timeout`, without a scope or the slot. Before you name a scope with `--unit`, read the naming rule under the
[detached check recipe](../../../docs/testing.md#checks-that-can-outlast-the-shell).
From a consumer worktree (or when sessions share a machine), run each heavy
command through this checkout's `scripts/build-slot -- <command>`. Start long or
queued checks with that recipe. Limit the time of a
non-detached heavy check inside the slot: `scripts/build-slot -- timeout <seconds>
<command>`. When
checking on a long-running build or test, read both the top of its log (lock
wait, competing builds, or memory-scope allowance) and its tail before continuing
to wait.
Keep queue and execution durations with the check record. During a wait, run
`scripts/build-slot --status` in the same execution context so it can see
the same processes and scopes. If the cold `unfolded-lettering` test from #137
queues again, record the peak sampled Cargo process-tree RSS and the fresh
scope's `memory.peak` during that run. Compare them with the build-slot
thresholds before proposing a change to that command's admission.

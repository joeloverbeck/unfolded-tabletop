# Heavy, scoped, and queued builds

Run the first cold build and every test in a fresh scope with
`systemd-run --user --scope --collect -q -p MemoryHigh=6G -p MemoryMax=8G -p MemorySwapMax=1G -- <command>`
unless a consumer game's entry point creates its own scope. If you name it with
`--unit`, start the name with `run-`: of the scopes, `build-slot` sees only
`run-*.scope`, and other sessions do not wait for one it cannot see. From a consumer
worktree (or when sessions share a machine), run each heavy command through this
checkout's `scripts/build-slot -- <command>`. Start long or queued checks with
the [detached check recipe](../../../docs/testing.md#checks-that-can-outlast-the-shell).
Wrap non-detached heavy checks in `timeout`. When checking on a long-running
build or test, read both the top of its log (lock wait, competing builds, or
memory-scope allowance) and its tail before continuing to wait.
Keep queue and execution durations with the check record. During a wait, run
`scripts/build-slot --status` in the same execution context so it can see
the same processes and scopes. If the cold `unfolded-lettering` test from #137
queues again, record the peak sampled Cargo process-tree RSS and the fresh
scope's `memory.peak` during that run. Compare them with the build-slot
thresholds before proposing a change to that command's admission.

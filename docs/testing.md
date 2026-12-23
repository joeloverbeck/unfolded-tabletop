# Testing this repository

Run `scripts/check` from a clean clone before publication. CI runs the same entry point on Ubuntu, without game assets or a desktop. A focused command is only partial evidence. Cargo applies a positional test-name filter to every named target and exits `0` when all tests are filtered out, so run `--lib <mod>::` and `--test <bin>` as separate commands rather than combining them.

For a change to Markdown alone, run `scripts/check --docs` instead, directly rather than through `scripts/build-slot`: it takes seconds and refuses any other change. The full check of that change is the hosted run, which must pass on the pull request's head before you merge.

When a step of `scripts/check` fails, or you add one, read the script, and any it runs, for what each step holds and why. The steps in `scripts/check-text` run before anything compiles, so a broken link, a script that ShellCheck faults, a deprecation note without its issue, or a test's host requirement missing from this file fails early.

These checks do not replace any consumer's own: assets, GPU, native acceptance, a real render through the seat, and saved-game continuity stay with each consumer (`docs/agents/consumers.md`).

Build each copy of this repository, a worktree included, into a Cargo target of its own: a copy that shares one can [run the other's programs](#run-a-disposable-probe-with-a-games-dependencies) and pass on the wrong code.

Each section below serves one case. Read the one your work needs.

## Record a check

Run the recorder from the checkout being tested. Build `unfolded-dev-tools`
once, then invoke the built binary directly so recorded checks do not nest
Cargo invocations. Choose an existing evidence directory outside the worktree
and a fresh name for each attempt. Keep it where it outlives the session, such
as `~/.cache/<repository>-<issue>/`: a client's session scratch folder can be
cleared before a reviewer or the owner reads the record. The recorder refuses a
directory whose parent is missing and says so on its standard error: in a
foreground run, keep the launcher's own output, where that refusal appears. For
example, with `evidence_dir` set to that directory, record a full check as
follows.

```sh
cargo build --locked -p unfolded-dev-tools --bin unfolded-dev-tools
target/debug/unfolded-dev-tools record-check \
  --output-dir "$evidence_dir/full" -- sh -c 'git rev-parse HEAD && exec scripts/check'
```

When a build slot or memory scope is required, run the command in that
environment. The recorder writes the command's output to `check.log` and its
arguments, source fingerprints and terminal outcome to `run.json`. Check the
record for `finished` and the expected exit code before citing the result.

### Checks that can outlast the shell

Start long or queued checks in a detached user service. Use the consumer's own
detached entry point when it supports the check. Otherwise, give the service
the tested checkout, its private Cargo target, and the same slot and memory
scope as a foreground run.

From the tested checkout, set `recorder` to the absolute path of the built
`unfolded-dev-tools` executable and `shared_checkout` to the absolute path of
the producer checkout. Set `CARGO_TARGET_DIR` to the absolute private target
path and choose a fresh service name `unit` and absolute record path
`record_dir`. When expanding `--setenv="PATH=..."` literally instead of passing
`$PATH`, preserve the caller's full `PATH` (including `~/.local/bin` alongside
`~/.cargo/bin` where `Xvfb` or `xvfb-run` are user-installed).

```bash
systemd-run --user --wait --collect --property=Type=exec \
  --expand-environment=no --unit="$unit" --working-directory="$PWD" \
  --setenv="PATH=$PATH" --setenv="CARGO_TARGET_DIR=$CARGO_TARGET_DIR" -- \
  "$recorder" record-check --output-dir "$record_dir" -- \
  "$shared_checkout/scripts/build-slot" -- \
  systemd-run --user --scope --collect -q -p MemoryHigh=6G -p MemoryMax=8G \
  -p MemorySwapMax=1G -- sh -c 'git rev-parse HEAD && exec scripts/check'
```

If a consumer names the nested scope with `--unit`, the name must start with
`run-` (for example `--unit="run-$unit"`) so `scripts/build-slot` still sees
its memory after Cargo exits, and the scope must set
`-p "BindsTo=$unit.service" -p "After=$unit.service"` so stopping the service
also stops its process-group grandchildren, such as `timeout` and `Xvfb`.

The command waits until the service ends, its time in the build slot's queue
included. Run it as a background task where your client has them, so it does not
hold the shell. Follow `check.log` for progress.

Its exit status is the recorder's own: 0 only when the recorded command passed on
unchanged source. Otherwise it is that command's exit code, 130 after a stop,
128 plus the number of the signal that ended the command, or 1 for another
failure. The build slot is part of the recorded command and can refuse to start
the check: `check.log` says so. Read `run.json` for the terminal result, and cite
it rather than the status. With no `run.json`, nothing ran: the command's output
says why the service did not start, and `journalctl --user -u "$unit.service"`
shows a record directory the recorder refused.

At the end `systemd-run` prints `Finished with result` and the service's own
figures. `Service runtime` includes the queue, and `Memory peak` leaves out the
nested scope, so neither measures the check.

If the command started the service and ended without that line, only the waiting
was cut off. Its exit status then says nothing about the check, which goes on.
Check `systemctl --user is-active "$unit.service"` and resume observing the same
record while it is active.

If the service has ended and `run.json` still says `running`, the recorder was
killed or could not save the result: treat that attempt as incomplete, whatever
the exit status. For a retry, retain the earlier record and choose a fresh
directory.

### One test many times

This recipe is for tests of Rust's own harness. Some targets with `harness = false` in
their manifest, such as `held_start`, ignore the name and run all their tests.

Run the built test program directly. Take its path from the build that made it:
Cargo 1.100 does not put it in `target/debug/deps`, and the same build also lists
ordinary programs, so keep `.profile.test`. Build it at the revision under test,
because the record names the checkout's revision and not the program's.

```bash
test_program=$(cargo test --locked -p unfolded-seat-client --test seat_client \
  --no-run --message-format=json |
  jq -r 'select(.executable != null and .profile.test) | .executable')
```

Then record the runs, with `test_name` set to the test's full name and
`record_dir` to a fresh directory:

```bash
target/debug/unfolded-dev-tools record-check --output-dir "$record_dir" -- bash -c '
  set -euo pipefail
  git rev-parse HEAD
  for _ in $(seq "$3"); do
    "$1" -q --exact "$2" 2>&1 | awk "{print} / 1 passed/ {ok = 1} END {exit !ok}"
  done
  echo "$3 of $3 runs passed: $2"' repeat "$test_program" "$test_name" 1000
```

It stops at the first run that fails, with that run's output in `check.log`. The
`awk` also fails a run that passed no test, which a mistyped name gives with
status 0.

## Run a disposable probe with a game's dependencies

Before queuing a heavy run, check any lightweight standalone probe in its temporary directory. Use `bash -n probe.sh` for Bash, `python3 -m py_compile probe.py` for Python or `rustc --edition 2024 --emit=metadata probe.rs` for a standalone Rust program. Fix any errors before queuing. These checks do not run the probe.

For a probe that needs game dependencies, add a Cargo example in a temporary copy at the revision under review. Building there uses the game's lockfile, workspace patches and features. The clone below also works across filesystems. Start in a Cuba Libre checkout with `revision` set to the full commit under review and `shared_checkout` set to this repository's absolute path. See the [game's build controls](agents/consumers.md#cuba-libre-unfolded).

```bash
(
  set -eu
  probe_dir=$(mktemp -d)
  git clone --quiet --no-hardlinks --no-checkout . "$probe_dir/game"
  cd "$probe_dir/game"
  git switch --quiet --detach "$revision"
  test "$(git rev-parse HEAD)" = "$revision"
  echo "$revision"
  mkdir -p examples
  cat > examples/mesh_probe.rs <<'RS'
use bevy::picking::mesh_picking::ray_cast::{MeshRayCastSettings, RayCastVisibility};

fn main() -> std::io::Result<()> {
    let settings = MeshRayCastSettings::default();
    assert!(matches!(settings.visibility, RayCastVisibility::VisibleInView));
    eprintln!("Executable: {}", std::env::current_exe()?.display());
    Ok(())
}
RS
  "$shared_checkout/scripts/build-slot" -- scripts/heavy cargo run --locked --features tabletop --example mesh_probe
)
```

Replace the body with the operation under investigation. The example prints the executable that actually ran. Use `sha256sum` on that path when recording a binary comparison. For a warm build, set `CARGO_TARGET_DIR` to a suitable absolute cache path before the run. The temporary clone can be discarded after inspecting the result.

Rebuild an ordinary program before relying on its answer: one left from an earlier revision answers for that revision.

Give each copy a target of its own: a worktree, a new clone and a `git archive` alike. Cargo 1.100 tells the copies' files apart by age: a copy whose files are older than the other's build finished without an error and ran the other copy's program. So a clone made after this checkout's last build gets its own answers from this checkout's target, and then this checkout gets the clone's. `scripts/check` refuses a target inside another Git checkout of this repository, through `scripts/check-target`; a plain Cargo command does not. One clone, in a target only it uses, can be switched between builds.

### Probe this repository

Probe `unfolded-tabletop` itself in the one fixed clone, `~/.cache/unfolded-tabletop-probe/clone`, and build into the `target` beside it. The root `Cargo.toml` patches `wgpu-hal` by relative path (`vendor/wgpu-hal`), so a clone at a new path recompiles `wgpu-hal` through `bevy` each time, and building into the main checkout's `target/` invalidates the main checkout's cache.

Write the whole probe as one script outside the checkout, `probe.sh` here, that starts by making or resetting the clone:

```bash
set -euo pipefail
checkout=$(git rev-parse --show-toplevel)
revision=$(git rev-parse --verify "$1^{commit}")
probe=~/.cache/unfolded-tabletop-probe
[[ -d $probe/clone ]] || git clone --quiet --no-checkout "$checkout" "$probe/clone"
cd "$probe/clone"
git fetch --quiet "$checkout" "$revision"
git switch --quiet --detach --discard-changes "$revision"
git clean -fdxq
export CARGO_TARGET_DIR=$probe/target
git apply /absolute/path/to/fault.patch
cargo test --locked -p unfolded-agent-players --test client
```

Run it from the checkout that holds the revision, under the clone's lock, so that probes started at the same time take turns:

```bash
mkdir -p ~/.cache/unfolded-tabletop-probe
flock -o ~/.cache/unfolded-tabletop-probe/lock bash /absolute/path/to/probe.sh HEAD
```

`--discard-changes` takes out the fault that the last probe planted, and `-o` frees the lock although a program that the probe started still runs. Put a heavy build behind `"$checkout/scripts/build-slot" --` inside the script, so that every probe takes the lock before the slot; `git clean` would delete the helper that the clone's own copy builds.

## What the host needs

On an unfamiliar host or in a new sandbox, check local socket and child tracing access before building the full suite. These focused checks use the same prerequisites as the full suite and build without Bevy:

```sh
cargo test --locked -p unfolded-agent-players --test client one_request_is_sent_and_its_answer_printed_as_it_arrived -- --exact
cargo test --locked -p unfolded-record-replacement --test record_replacement_trace replacement_holds_the_same_sidecar_through_both_installations -- --exact
```

Run them in the intended test environment. If the sandbox denies socket binding
or child tracing that a test requires, use the runner's permitted host execution
as an ordinary user for that check and subsequent checks with the same
requirement.

The default tests need no graphics adapter, desktop, game assets or sibling checkout. The ignored `tests/pipeline.rs` check requires a Vulkan render device and exercises Bevy's cache through an empty cache, successful compilation, outstanding work and terminal shader failure. Run it explicitly.

```bash
cargo test --locked --features render --test pipeline -- --ignored
```

The ignored `tests/image_set.rs` check also requires a Vulkan render device. It submits actual image uploads, then samples a partial set, a complete set, loss before acknowledgement, and restoration.

```bash
cargo test --locked --features render --test image_set -- --ignored
```

Hosted CI runs `dev-tools/tests/window_geometry.rs` separately from
`scripts/check` on an isolated Xvfb server with two 24-bit X11 screens. It
requires the named test to pass. The test reads a bare client on screen 0 and a
reparented client on screen 1 through one connection. It compares geometry with
painted corners in the root image before and after each resize.

```bash
xvfb-run -a -s '-screen 0 640x480x24 -screen 1 640x480x24 -nolisten tcp' \
  cargo test --locked -p unfolded-dev-tools --test window_geometry \
  -- --ignored --exact geometry_finds_painted_client_corners_before_and_after_resize
```

Rustup selects the compiler and components in `rust-toolchain.toml`, and the committed lockfile fixes the dependencies. Beyond that:

- **Network** on a cold Cargo cache, to fetch the locked dependencies.
- **Python 3** with its standard library runs the fixtures of the architecture report and the session report. No browser is needed for `scripts/check`.
- **ShellCheck** on `PATH`, for `scripts/check` (preinstalled on GitHub's Ubuntu runners).
- **Lychee 0.24.2** on `PATH`, for `scripts/check-docs`: `cargo install lychee --locked --version 0.24.2`. CI installs the same release, checked against its SHA-256. The check runs offline.
- **Bounded builds.** `.cargo/config.toml` sets four jobs and no debug info for every Cargo command run here, since unbounded parallel links of the Bevy test executables can exhaust a session's memory. The environment may override them. CI sets two jobs. Where several sessions share a machine, use `scripts/build-slot -- <command>` for heavy commands. It waits for a quiet window and reports queue and command durations separately. In the same execution context, `scripts/build-slot --status` reports the holder and threshold from one sample.
- **ptrace.** `record-replacement/tests/record_replacement_trace.rs` traces its own child's renames. Ordinary Linux hosts and GitHub's Ubuntu runners allow it; a container that forbids ptrace fails it.
- **Directory permissions that hold.** `agent-transport/tests/socket.rs` claims a socket in a directory its owner may write and search but not read, and expects opening that directory to be refused. Run the tests as an ordinary user: root, or a process with `CAP_DAC_OVERRIDE` or `CAP_DAC_READ_SEARCH`, as some containers grant, fails that case. GitHub's Ubuntu runners run as an ordinary user.
- **Unix-domain sockets** under the system's temporary directory, whose path must leave each socket within 107 bytes: `tests/seat.rs`, `tests/seat_start.rs`, `tests/agent_transport.rs`, `agent-transport/tests/transport.rs`, `agent-transport/tests/socket.rs`, `agent-players/tests/client.rs`, `agent-players/tests/transport.rs`, `agent-players/tests/waking.rs`, `seat-client/tests/seat_client.rs`, `seat-client/tests/hosting.rs` and `seat-client/tests/held_start.rs` listen on them. `waking.rs` and `held_start.rs` also start child processes, and `waking.rs` runs its own from a copy in that directory, which must let it run programs. `agent-players/tests/folder.rs` and `waking.rs` also need that directory's path to hold only ASCII letters, digits, `/`, `.`, `_` and `-`.
- **`git`**: `scripts/check` requires full Git history (a non-shallow clone) so it can resolve self-repository commit SHAs cited in docs; `dev-tools/tests/cli` needs it to build a repository for the recorder's source fingerprints, `dev-tools/tests/source_analysis.rs` to test `GitSources` against a real repository, `seat-client/tests/held_start.rs` to build a repository for `--clean`, `dev-tools/tests/move_pin.rs` to build the checkouts whose pins it moves, `dev-tools/tests/plant_fault.rs` to build the checkout whose revision a receipt names, `scripts/test-check-source-links` (with `bash` 4+, `awk`, and `grep`) to build two disposable SHA-1 repositories for `scripts/check-source-links`, `scripts/test-check-target` to build three for `scripts/check-target`, and `scripts/test-check` to build one for `scripts/check`, in the system's temporary directory, which must let it run stand-in programs.
- **`jq`** on `PATH`, for `scripts/check-target` (preinstalled on GitHub's Ubuntu runners).
- **Linux's `/proc`, `sh` and `sleep`**: `dev-tools/tests/process.rs` starts its children with `sh` and `sleep`, and the process support it tests reads `/proc`. `dev-tools/tests/build_slot.rs` runs `unfolded-dev-tools build-slot` and `scripts/build-slot` (which runs `bash`, `dirname`, `df`, `awk` and `find` for cold-start disk preflight), starts test children with `sh` and `sleep`, and reads `/proc/<pid>/stat` and `/proc/<pid>/status` to check signal handling and that a child's descendant ended on `SIGTERM`. `dev-tools/tests/cli` checks `/proc/meminfo` and `/proc/stat` in recorded resource samples and reads `/proc/<pid>/stat` to check spawned children. `seat-client/tests/stdio.rs` spawns stand-in child processes from its own test executable and reads `/proc` to distinguish a reparented zombie grandchild after process-group cleanup. `dev-tools/tests/plant_fault.rs` gives `plant-fault` checks to run that start `sh`, `bash`, `grep`, `cat`, `seq`, `rm`, `chmod`, `kill`, `test`, `true`, `sleep` and util-linux's `setsid`, reads `/proc/<pid>/stat` to see that a check's descendant ended, and expects an ordinary user to be refused a write to a file without write permission, which root is not. It hides the host's Git settings and any checkout above its scratch directories from `plant-fault` and from the `git` it runs.
- **`sha256sum`**: `seat-client/tests/held_start.rs` checks the executable's digest in a record against coreutils' own.
- **Linux file leases** on the temporary filesystem: `seat-client/tests/held_start.rs` exercises the recorder's wait for the detached seat to close its stderr log.
- **Linux staging fixtures**: `dev-tools/tests/copy_verified.rs` needs FIFO creation in the temporary directory. `dev-tools/tests/copy_verified_limit.rs` needs to execute its own test binary as a child and set that child's `RLIMIT_FSIZE`.

`tests/seat.rs` takes about 30 seconds: one case waits out the capture limit for pipelines that are never ready.

A test that forks, traces or waits on a child has a test executable of its own (`CODING_STANDARDS.md`, "Isolated process tests"); several are their own harness, so they print their own `ok` lines.

## Constitution reader

Install `rule` if needed and ensure Cargo's bin directory is on `PATH`.

```sh
cargo install --locked --git https://github.com/joeloverbeck/principles-for-repos --rev e4cef7189772c23875839ed5a0b5e436a73e7f80 --bin rule
```

For an existing installation, `command -v rule` shows the executable selected by
the shell. For a Cargo install, find the source revision under `reading-checker`
in `cargo install --list`, adding `--root <install-root>` for a custom root.
For byte-for-byte evidence, install the pin above with
`--root <temporary-directory>` and invoke that directory's `bin/rule` directly.

If `rule` is unavailable, read the constitution revision line in
`docs/principles/principles-for-repos.md`. Find each `### ID — Title` heading in
that file or an adopted module in `docs/principles/` and read through the line
before the next Markdown heading.

# Testing this repository

While you work, run the tests of what you change. Run `scripts/check` once before merging, or let the hosted run be that check: CI runs the same script on Ubuntu, and it must pass on the pull request's head. A change to Markdown alone needs only `scripts/check-docs` locally.

`scripts/check` checks formatting, the shell scripts, local Markdown links, Clippy, that no Bevy-free package reaches Bevy, that the `waker` feature brings no renderer, rustdoc and the tests. It does not replace any consumer's own checks: assets, GPU, a real render through the seat and saved-game continuity stay with each game.

Give each worktree or clone of this repository a Cargo target of its own. Two copies that share one can run each other's programs.

## What the host needs

The default tests need no graphics adapter, desktop, game assets or sibling checkout. Run them as an ordinary user on Linux, where Unix-domain sockets, `ptrace` of a child process, inotify and `/proc` work. A sandbox that refuses one of these fails the tests that use it: run them outside it.

- **Rust** comes from `rust-toolchain.toml` through Rustup, and the locked dependencies need the network on a cold Cargo cache.
- **On `PATH`:** `git`, ShellCheck, Bash, `timeout`, `tmux`, and Lychee 0.24.2 (`cargo install lychee --locked --version 0.24.2`). The tests of `unfolded-client-terminals` start `tmux` servers of their own, and end them.
- **A plain temporary directory:** its path is short, since a socket's must stay within 107 bytes, and holds only ASCII letters, digits, `/`, `.`, `_` and `-`. Programs can run from it.
- **Memory:** `.cargo/config.toml` sets four build jobs and no debug info, since unbounded links of the Bevy tests can exhaust a session's memory.

Two ignored tests need a Vulkan device. Run them after a change to `pipeline` or `image_set`:

```bash
cargo test --locked --features render --test pipeline -- --ignored
cargo test --locked --features render --test image_set -- --ignored
```

The check of the installed agent clients runs only when you start its arguments with `check` and name a client. Run it after a change to `client-launch`, `client-terminals`, `client-check` or `tool-server`:

```bash
cargo test --locked -p unfolded-client-check --test clients -- check claude codex
```

It needs Claude Code and Codex at the versions that `client-check/tests/clients.rs` names, `strace`, `socat` and `openssl`. It uses no sign-in and no allowance, and takes about two minutes for both. Name a part after a client to run that alone, as `-- check codex sitting`. `left-alone` runs only when it is named: it takes half an hour, and needs `script`.

`dev-tools/tests/window_geometry.rs` needs an X server with two screens. CI runs it under Xvfb (`.github/workflows/check.yml`).

## Constitution reader

Install `rule` if needed and ensure Cargo's bin directory is on `PATH`.

```sh
cargo install --locked --git https://github.com/joeloverbeck/principles-for-repos --rev e4cef7189772c23875839ed5a0b5e436a73e7f80 --bin rule
```

If `rule` is unavailable, find each `### ID — Title` heading in `docs/principles/principles-for-repos.md` or an adopted module in `docs/principles/`, and read through the line before the next Markdown heading.

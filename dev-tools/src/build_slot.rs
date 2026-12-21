//! Build-slot admission for heavy commands on Linux: checks free disk space and waits for a
//! consecutive quiet window with no heavy `cargo` process tree and no heavy user systemd
//! `run-*.scope` before running a command.
//!
//! A consumer mounts [`Args`] as a subcommand in a tool of its own (such as `baseball-tools
//! build-slot`) and invokes [`run`] after installing [`crate::process::install_interrupt_handler`],
//! or runs `unfolded-dev-tools build-slot` through [`crate::run_cli`].
//!
//! # Contract
//!
//! - **What it checks:**
//!   1. **Free disk space:** reads available blocks with `statvfs` at the nearest existing
//!      ancestor of `CARGO_TARGET_DIR` (or `.`) and `TMPDIR` (or `/tmp`), floored to whole
//!      GiB. Refuses with exit `1` before waiting or running the command when either path is
//!      below the minimum free GiB.
//!   2. **Cargo process trees:** scans `/proc/<pid>/stat` for processes named `cargo`, sums
//!      resident memory across each `cargo` process and its descendants, and treats the slot as
//!      busy while any tree meets or exceeds `--cargo-threshold-mib` (default `512`).
//!   3. **User systemd scopes:** scans
//!      `/sys/fs/cgroup/user.slice/user-<uid>.slice/user@<uid>.service/app.slice/run-*.scope`
//!      for non-cache memory (`memory.current - (file - shmem)` from `memory.stat`, falling back
//!      to `memory.current` when `memory.stat` is unreadable or lacks `file`), and treats the slot
//!      as busy while any scope meets or exceeds `--scope-threshold-mib` (default `2048`).
//!   4. **Quiet window:** requires `ceil(quiet_seconds / poll_seconds)` consecutive quiet samples
//!      of `--poll-seconds` (default `10`) each — 3 samples for the default `--quiet-seconds 30`
//!      — before running the command. Logs the holder when waiting starts and every five minutes
//!      thereafter.
//! - **What it refuses:** non-numeric, non-UTF-8, or negative `BUILD_SLOT_MIN_FREE_GIB` (exit
//!   `2`), `--poll-seconds 0` (exit `2`), and insufficient free disk space (exit `1`).
//! - **Interrupts:** [`crate::process::pause`] checks [`crate::process::interrupted`] during the
//!   quiet wait, and [`OwnedChild`] owns the spawned command in its own process group so `SIGINT`
//!   or `SIGTERM` cleans up the child group and exits `130`.
//! - **What it leaves to the consumer:** resource thresholds, systemd unit/scope lifecycle,
//!   working-tree cleanliness, check recording, and delivery verdicts.
//! - **What no test holds:** live host contention with another `cargo` tree above
//!   `--cargo-threshold-mib`, a live user systemd `run-*.scope` above `--scope-threshold-mib`, or
//!   a live busy-to-quiet reset across multiple poll samples; the cgroup v2 non-cache calculation
//!   and Cargo process-tree aggregation are unit-tested on fixture data, while disk refusal,
//!   wait-only mode, argument preservation, exit propagation, and signal cleanup are tested
//!   against real child processes in `dev-tools/tests/build_slot.rs`.

use crate::process::{self, Completion, OwnedChild};
use anyhow::{Context, Result};
use clap::Args as ClapArgs;
use std::{
    collections::{HashMap, HashSet},
    ffi::{CString, OsStr, OsString},
    fs,
    mem::MaybeUninit,
    os::unix::{ffi::OsStrExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const DEFAULT_MIN_FREE_GIB: u64 = 20;
const STATUS_REPEAT_SECS: u64 = 300;
const CHILD_WAIT_SLICE: Duration = Duration::from_secs(3600);

/// Exit statuses returned by [`run`].
const EXIT_OK: u8 = 0;
const EXIT_REFUSED: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_INTERRUPTED: u8 = 130;

/// Wait for a quiet build slot and run a heavy command.
#[derive(ClapArgs, Debug)]
pub struct Args {
    /// Print one sample of slot state and free disk without waiting.
    #[arg(long, conflicts_with = "command")]
    pub status: bool,
    /// Minimum free GiB required on target and tmp filesystems (overrides `BUILD_SLOT_MIN_FREE_GIB`).
    #[arg(long)]
    pub min_free_gib: Option<u64>,
    /// Cargo process-tree resident memory threshold in MiB.
    #[arg(long, default_value_t = 512)]
    pub cargo_threshold_mib: u64,
    /// Non-cache memory threshold for active `run-*.scope` units in MiB.
    #[arg(long, default_value_t = 2048)]
    pub scope_threshold_mib: u64,
    /// Required consecutive quiet window in seconds (`0` skips waiting after the disk check).
    #[arg(long, default_value_t = 30)]
    pub quiet_seconds: u64,
    /// Poll interval in seconds while waiting for a quiet window (must be at least `1`).
    #[arg(long, default_value_t = 10)]
    pub poll_seconds: u64,
    /// Command and arguments to run once admitted (after `--`).
    #[arg(last = true)]
    pub command: Vec<OsString>,
}

fn parse_min_free_gib(
    explicit: Option<u64>,
    env_val: Option<&OsStr>,
) -> std::result::Result<u64, String> {
    if let Some(value) = explicit {
        return Ok(value);
    }
    let Some(raw_os) = env_val else {
        return Ok(DEFAULT_MIN_FREE_GIB);
    };
    if raw_os.is_empty() {
        return Ok(DEFAULT_MIN_FREE_GIB);
    }
    let invalid = || {
        format!(
            "build-slot: invalid BUILD_SLOT_MIN_FREE_GIB={raw_os:?}; expected a non-negative integer"
        )
    };
    let Some(raw) = raw_os.to_str() else {
        return Err(invalid());
    };
    if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    raw.parse::<u64>().map_err(|_| invalid())
}

fn env_path_or(name: &str, default: &str) -> PathBuf {
    match std::env::var_os(name) {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => PathBuf::from(default),
    }
}

fn existing_ancestor(path: &Path) -> PathBuf {
    let mut current = path.to_path_buf();
    while !current.exists() {
        match current.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => current = parent.to_path_buf(),
            _ if path.is_relative() => return PathBuf::from("."),
            _ => return PathBuf::from("/"),
        }
    }
    current
}

fn free_gib(path: &Path) -> Option<u64> {
    let target = existing_ancestor(path);
    let c_path = CString::new(target.as_os_str().as_bytes()).ok()?;
    let mut stat = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c_path` is a valid NUL-terminated path and `stat` points to writable storage.
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: `libc::statvfs` returned 0, so it initialized `stat`.
    let stat = unsafe { stat.assume_init() };
    let unit = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    let avail_bytes = u128::from(stat.f_bavail).saturating_mul(u128::from(unit));
    Some((avail_bytes / (1024u128 * 1024 * 1024)) as u64)
}

fn check_disk_space(min_free_gib: u64, target: &Path, tmp: &Path) -> bool {
    for path in [target, tmp] {
        if let Some(avail) = free_gib(path)
            && avail < min_free_gib
        {
            eprintln!(
                "build-slot: refusing build: only {avail} GiB free at {} (need at least {min_free_gib} GiB; set BUILD_SLOT_MIN_FREE_GIB to override).",
                path.display()
            );
            return false;
        }
    }
    true
}

#[derive(Debug, Clone)]
struct ProcInfo {
    ppid: u32,
    comm: String,
    rss_kib: u64,
}

fn parse_proc_stat(stat: &str, page_size: u64) -> Option<ProcInfo> {
    let (left, right) = stat.rsplit_once(')')?;
    let (_, comm) = left.split_once('(')?;
    let fields: Vec<&str> = right.split_whitespace().collect();
    // After ')', field 0 is state (proc field 3), field 1 is ppid (4), field 21 is rss (24).
    let ppid = fields.get(1)?.parse::<u32>().ok()?;
    let rss_pages = fields.get(21)?.parse::<u64>().ok()?;
    Some(ProcInfo {
        ppid,
        comm: comm.to_string(),
        rss_kib: rss_pages.saturating_mul(page_size) / 1024,
    })
}

fn read_procs() -> HashMap<u32, ProcInfo> {
    // SAFETY: `sysconf(_SC_PAGESIZE)` has no preconditions.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return map;
    };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        if let Some(info) = parse_proc_stat(&stat, page_size) {
            map.insert(pid, info);
        }
    }
    map
}

fn cargo_tree_rss(procs: &HashMap<u32, ProcInfo>, root: u32) -> (u64, Option<u32>) {
    let mut total_kib = 0u64;
    let mut largest_child = None;
    let mut largest_rss = 0u64;
    for (&pid, info) in procs {
        let mut cur = pid;
        let mut seen = HashSet::new();
        while cur != root && cur > 1 && seen.insert(cur) {
            match procs.get(&cur) {
                Some(parent_info) => cur = parent_info.ppid,
                None => break,
            }
        }
        if cur == root {
            total_kib = total_kib.saturating_add(info.rss_kib);
            if pid != root && info.rss_kib > largest_rss {
                largest_rss = info.rss_kib;
                largest_child = Some(pid);
            }
        }
    }
    (total_kib, largest_child)
}

fn exe_label(pid: u32) -> String {
    match fs::read_link(format!("/proc/{pid}/exe")) {
        Ok(path) => match path.file_name() {
            Some(name) => format!(" [exe {}]", name.to_string_lossy()),
            None => String::new(),
        },
        Err(_) => String::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScopeMemoryBreakdown {
    anon_mib: u64,
    page_cache_mib: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ScopeMemory {
    non_cache_bytes: u64,
    breakdown: Option<ScopeMemoryBreakdown>,
}

fn scope_non_cache_memory(scope: &Path) -> Option<ScopeMemory> {
    let current = fs::read_to_string(scope.join("memory.current"))
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    if let Ok(stat) = fs::read_to_string(scope.join("memory.stat")) {
        let mut file = 0u64;
        let mut shmem = 0u64;
        let mut anon = 0u64;
        let mut seen_file = false;
        for line in stat.lines() {
            let mut parts = line.split_whitespace();
            let (Some(key), Some(val_str)) = (parts.next(), parts.next()) else {
                continue;
            };
            let Ok(val) = val_str.parse::<u64>() else {
                continue;
            };
            match key {
                "file" => {
                    file = val;
                    seen_file = true;
                }
                "shmem" => shmem = val,
                "anon" => anon = val,
                _ => {}
            }
        }
        if seen_file {
            let page_cache = file.saturating_sub(shmem);
            let non_cache_bytes = current.saturating_sub(page_cache);
            return Some(ScopeMemory {
                non_cache_bytes,
                breakdown: Some(ScopeMemoryBreakdown {
                    anon_mib: anon / (1024 * 1024),
                    page_cache_mib: page_cache / (1024 * 1024),
                }),
            });
        }
    }
    Some(ScopeMemory {
        non_cache_bytes: current,
        breakdown: None,
    })
}

fn find_busy_holder(cargo_threshold_mib: u64, scope_threshold_mib: u64) -> Option<String> {
    let procs = read_procs();
    let cargo_threshold_kib = cargo_threshold_mib.saturating_mul(1024);
    let mut cargo_pids: Vec<u32> = procs
        .iter()
        .filter_map(|(&pid, info)| (info.comm == "cargo").then_some(pid))
        .collect();
    cargo_pids.sort_unstable();

    for root in cargo_pids {
        let (total_kib, largest_child) = cargo_tree_rss(&procs, root);
        if total_kib >= cargo_threshold_kib {
            let cwd = fs::read_link(format!("/proc/{root}/cwd"))
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "unknown checkout".to_string());
            let child_lbl = largest_child.map(exe_label).unwrap_or_default();
            return Some(format!(
                "cargo PID {root} in {cwd} ({} MiB tree RSS, {cargo_threshold_mib} MiB threshold){child_lbl}",
                total_kib / 1024
            ));
        }
    }

    // SAFETY: `geteuid` has no preconditions.
    let uid = unsafe { libc::geteuid() };
    let scopes_dir = PathBuf::from(format!(
        "/sys/fs/cgroup/user.slice/user-{uid}.slice/user@{uid}.service/app.slice"
    ));
    let scope_threshold_bytes = scope_threshold_mib.saturating_mul(1024 * 1024);
    if let Ok(entries) = fs::read_dir(&scopes_dir) {
        let mut scopes: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|n| n.starts_with("run-") && n.ends_with(".scope"))
            })
            .collect();
        scopes.sort();
        for scope in scopes {
            let Some(memory) = scope_non_cache_memory(&scope) else {
                continue;
            };
            if memory.non_cache_bytes >= scope_threshold_bytes {
                let name = scope
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let mut largest_pid = None;
                let mut largest_rss = 0u64;
                if let Ok(members) = fs::read_to_string(scope.join("cgroup.procs")) {
                    for line in members.lines() {
                        if let Ok(pid) = line.trim().parse::<u32>()
                            && let Some(info) = procs.get(&pid)
                            && info.rss_kib > largest_rss
                        {
                            largest_rss = info.rss_kib;
                            largest_pid = Some(pid);
                        }
                    }
                }
                let exe = largest_pid.map(exe_label).unwrap_or_default();
                let mib = memory.non_cache_bytes / (1024 * 1024);
                return Some(match memory.breakdown {
                    Some(ScopeMemoryBreakdown {
                        anon_mib,
                        page_cache_mib,
                    }) => format!(
                        "{name} ({mib} MiB non-cache scope memory, anon {anon_mib} MiB, page cache {page_cache_mib} MiB, {scope_threshold_mib} MiB threshold){exe}"
                    ),
                    None => format!(
                        "{name} ({mib} MiB scope memory, {scope_threshold_mib} MiB threshold){exe}"
                    ),
                });
            }
        }
    }
    None
}

/// Runs build-slot status reporting or waits for admission and runs the given command.
pub fn run(args: Args) -> Result<u8> {
    if args.poll_seconds == 0 {
        eprintln!("build-slot: --poll-seconds must be at least 1");
        return Ok(EXIT_USAGE);
    }
    let env_min_free = std::env::var_os("BUILD_SLOT_MIN_FREE_GIB");
    let min_free = match parse_min_free_gib(args.min_free_gib, env_min_free.as_deref()) {
        Ok(value) => value,
        Err(message) => {
            eprintln!("{message}");
            return Ok(EXIT_USAGE);
        }
    };

    let target = env_path_or("CARGO_TARGET_DIR", ".");
    let tmp = env_path_or("TMPDIR", "/tmp");

    if args.status {
        if let Some(holder) = find_busy_holder(args.cargo_threshold_mib, args.scope_threshold_mib) {
            println!("build-slot: busy with {holder}");
        } else {
            println!(
                "build-slot: quiet at this sample. Admission requires a {}-second quiet window.",
                args.quiet_seconds
            );
        }
        let target_free = free_gib(&target)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".to_string());
        let tmp_free = free_gib(&tmp)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".to_string());
        println!(
            "build-slot: free disk: target {target_free} GiB, tmp {tmp_free} GiB (minimum {min_free} GiB)."
        );
        return Ok(EXIT_OK);
    }

    if !check_disk_space(min_free, &target, &tmp) {
        return Ok(EXIT_REFUSED);
    }

    let required_samples = args.quiet_seconds.div_ceil(args.poll_seconds);
    let mut quiet = 0u64;
    let mut last_report: Option<Instant> = None;
    let queued_at = Instant::now();
    while quiet < required_samples {
        if process::interrupted() {
            return Ok(EXIT_INTERRUPTED);
        }
        if let Some(holder) = find_busy_holder(args.cargo_threshold_mib, args.scope_threshold_mib) {
            quiet = 0;
            if last_report.is_none_or(|t| t.elapsed() >= Duration::from_secs(STATUS_REPEAT_SECS)) {
                eprintln!(
                    "build-slot: waited {}s so far for {holder}",
                    queued_at.elapsed().as_secs()
                );
                last_report = Some(Instant::now());
            }
        } else {
            quiet += 1;
        }
        if process::pause(Duration::from_secs(args.poll_seconds)).is_err() {
            return Ok(EXIT_INTERRUPTED);
        }
    }

    eprintln!("build-slot: queue {}s", queued_at.elapsed().as_secs());
    let Some((program, rest)) = args.command.split_first() else {
        return Ok(EXIT_OK);
    };

    if process::interrupted() {
        return Ok(EXIT_INTERRUPTED);
    }

    let started = Instant::now();
    let mut command = Command::new(program);
    command.args(rest);
    let mut child = match OwnedChild::spawn(&mut command) {
        Ok(child) => child,
        Err(_) if process::interrupted() => return Ok(EXIT_INTERRUPTED),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to launch {}", program.to_string_lossy()));
        }
    };
    let status = loop {
        match child.wait(CHILD_WAIT_SLICE)? {
            Completion::Exited(status) => break status,
            Completion::TimedOut => continue,
            Completion::Interrupted => {
                if let Err(error) = child.cleanup() {
                    eprintln!("build-slot: warning: child cleanup failed: {error:#}");
                }
                return Ok(EXIT_INTERRUPTED);
            }
        }
    };
    if let Err(error) = child.cleanup() {
        eprintln!("build-slot: warning: child cleanup failed: {error:#}");
    }
    let code = status
        .code()
        .or_else(|| status.signal().map(|sig| 128 + sig))
        .unwrap_or(1) as u8;
    eprintln!(
        "build-slot: command {}s, exit {code}",
        started.elapsed().as_secs()
    );
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_free_gib_parses_explicit_env_and_rejects_invalid_strings() {
        assert_eq!(
            parse_min_free_gib(Some(5), Some(OsStr::new("abc"))).unwrap(),
            5
        );
        assert_eq!(parse_min_free_gib(None, None).unwrap(), 20);
        assert_eq!(parse_min_free_gib(None, Some(OsStr::new(""))).unwrap(), 20);
        assert_eq!(
            parse_min_free_gib(None, Some(OsStr::new("42"))).unwrap(),
            42
        );
        assert_eq!(parse_min_free_gib(None, Some(OsStr::new("08"))).unwrap(), 8);
        assert!(parse_min_free_gib(None, Some(OsStr::new(" 42 "))).is_err());
        assert!(parse_min_free_gib(None, Some(OsStr::new("abc"))).is_err());
        assert!(parse_min_free_gib(None, Some(OsStr::new("-1"))).is_err());
        assert!(parse_min_free_gib(None, Some(OsStr::from_bytes(&[0xff, 0xfe]))).is_err());
    }

    #[test]
    fn scope_non_cache_memory_subtracts_reclaimable_file_cache_only() {
        let tmp = tempfile::tempdir().unwrap();
        let mib = 1024 * 1024u64;
        // 3000 MiB current, 1000 MiB file (of which 200 MiB is shmem -> 800 MiB page cache)
        // non-cache = 3000 - 800 = 2200 MiB, anon = 2100 MiB.
        fs::write(
            tmp.path().join("memory.current"),
            format!("{}\n", 3000 * mib),
        )
        .unwrap();
        fs::write(
            tmp.path().join("memory.stat"),
            format!(
                "anon {}\nfile {}\nshmem {}\n",
                2100 * mib,
                1000 * mib,
                200 * mib
            ),
        )
        .unwrap();
        assert_eq!(
            scope_non_cache_memory(tmp.path()),
            Some(ScopeMemory {
                non_cache_bytes: 2200 * mib,
                breakdown: Some(ScopeMemoryBreakdown {
                    anon_mib: 2100,
                    page_cache_mib: 800,
                }),
            })
        );

        // Missing memory.stat falls back to raw memory.current.
        fs::remove_file(tmp.path().join("memory.stat")).unwrap();
        assert_eq!(
            scope_non_cache_memory(tmp.path()),
            Some(ScopeMemory {
                non_cache_bytes: 3000 * mib,
                breakdown: None,
            })
        );

        // memory.stat lacking `file` also falls back to raw memory.current.
        fs::write(
            tmp.path().join("memory.stat"),
            format!("anon {}\n", 2100 * mib),
        )
        .unwrap();
        assert_eq!(
            scope_non_cache_memory(tmp.path()),
            Some(ScopeMemory {
                non_cache_bytes: 3000 * mib,
                breakdown: None,
            })
        );
    }

    #[test]
    fn cargo_tree_rss_sums_descendants_and_names_largest_child() {
        let mut procs = HashMap::new();
        procs.insert(
            100,
            ProcInfo {
                ppid: 1,
                comm: "cargo".into(),
                rss_kib: 50_000,
            },
        );
        procs.insert(
            101,
            ProcInfo {
                ppid: 100,
                comm: "rustc".into(),
                rss_kib: 200_000,
            },
        );
        procs.insert(
            102,
            ProcInfo {
                ppid: 101,
                comm: "lld".into(),
                rss_kib: 350_000,
            },
        );
        // Unrelated sibling process under init.
        procs.insert(
            200,
            ProcInfo {
                ppid: 1,
                comm: "other".into(),
                rss_kib: 999_999,
            },
        );
        // Expected: 50_000 + 200_000 + 350_000 = 600_000 KiB; largest child is PID 102.
        assert_eq!(cargo_tree_rss(&procs, 100), (600_000, Some(102)));
    }

    #[test]
    fn parse_proc_stat_handles_spaces_and_parentheses_in_comm() {
        // Synthetic /proc/<pid>/stat line with ')' inside comm, ppid=42, rss=1024 pages (4096 KiB).
        let line =
            "99 (odd (name) 1) S 42 42 42 0 -1 4194304 0 0 0 0 0 0 0 0 20 0 1 0 100 0 1024 0";
        let info = parse_proc_stat(line, 4096).unwrap();
        assert_eq!(info.comm, "odd (name) 1");
        assert_eq!(info.ppid, 42);
        assert_eq!(info.rss_kib, 4096);
    }

    #[test]
    fn existing_ancestor_walks_up_missing_segments() {
        let tmp = tempfile::tempdir().unwrap();
        let deep = tmp.path().join("does/not/exist/yet");
        assert_eq!(existing_ancestor(&deep), tmp.path());
        assert_eq!(
            existing_ancestor(Path::new("no-such-relative-dir-build-slot/sub")),
            Path::new(".")
        );
    }
}

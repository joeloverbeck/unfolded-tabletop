//! Isolated process and CLI tests for `unfolded-dev-tools build-slot` and `scripts/build-slot`.

use std::{
    ffi::OsStr,
    fs,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_unfolded-dev-tools")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("dev-tools sits under workspace root")
        .to_path_buf()
}

fn alive(pid: u32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        !stat
            .rsplit_once(')')
            .unwrap()
            .1
            .trim_start()
            .starts_with('Z')
    })
}

fn wait_until_gone(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
    true
}

fn wait_for_sigterm_caught(pid: u32) {
    let bit = 1u64 << (libc::SIGTERM as u32 - 1);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(status) = fs::read_to_string(format!("/proc/{pid}/status"))
            && let Some(line) = status.lines().find(|l| l.starts_with("SigCgt:"))
            && let Some(hex) = line.split_whitespace().nth(1)
            && let Ok(mask) = u64::from_str_radix(hex, 16)
            && (mask & bit) != 0
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "pid {pid} did not register SIGTERM handler within 5s"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_pid_file(path: &Path) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(pid) = fs::read_to_string(path)
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "pid file was never written");
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn status_reports_thresholds_and_disk_space() {
    let out = Command::new(bin())
        .args(["build-slot", "--status"])
        .env_remove("BUILD_SLOT_MIN_FREE_GIB")
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("build-slot: quiet at this sample.")
            || stdout.contains("build-slot: busy with "),
        "unexpected stdout: {stdout}"
    );
    assert!(
        stdout.contains("build-slot: free disk: target ") && stdout.contains("(minimum 20 GiB)."),
        "unexpected disk line: {stdout}"
    );
}

#[test]
fn invalid_min_free_env_and_zero_poll_are_refused_with_exit_2() {
    for bad in ["abc", "-5", "12.5"] {
        let out = Command::new(bin())
            .args(["build-slot", "--status"])
            .env("BUILD_SLOT_MIN_FREE_GIB", bad)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "bad={bad} should exit 2");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("invalid BUILD_SLOT_MIN_FREE_GIB"),
            "missing diagnostic for bad={bad}: {stderr}"
        );
    }

    let zero_poll = Command::new(bin())
        .args([
            "build-slot",
            "--poll-seconds",
            "0",
            "--quiet-seconds",
            "0",
            "--",
            "sh",
            "-c",
            "exit 0",
        ])
        .env_remove("BUILD_SLOT_MIN_FREE_GIB")
        .output()
        .unwrap();
    assert_eq!(zero_poll.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&zero_poll.stderr).contains("--poll-seconds"),
        "expected poll-seconds error"
    );

    let status_with_cmd = Command::new(bin())
        .args(["build-slot", "--status", "--", "sh", "-c", "exit 0"])
        .env_remove("BUILD_SLOT_MIN_FREE_GIB")
        .output()
        .unwrap();
    assert_eq!(status_with_cmd.status.code(), Some(2));

    let non_utf8 = Command::new(bin())
        .args(["build-slot", "--status"])
        .env("BUILD_SLOT_MIN_FREE_GIB", OsStr::from_bytes(&[0xff, 0xfe]))
        .output()
        .unwrap();
    assert_eq!(non_utf8.status.code(), Some(2));
}

#[test]
fn disk_refusal_stops_before_running_child() {
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("ran");
    let out = Command::new(bin())
        .args([
            "build-slot",
            "--quiet-seconds",
            "0",
            "--",
            "sh",
            "-c",
            "touch \"$1\"",
            "sh",
        ])
        .arg(&marker)
        .env("BUILD_SLOT_MIN_FREE_GIB", "999999999")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        !marker.exists(),
        "child command must not run after disk refusal"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("build-slot: refusing build:")
            && stderr.contains("need at least 999999999 GiB"),
        "unexpected stderr: {stderr}"
    );
}

#[test]
fn admitted_command_preserves_arguments_and_nonzero_exit_status() {
    let out = Command::new(bin())
        .args([
            "build-slot",
            "--min-free-gib",
            "0",
            "--quiet-seconds",
            "0",
            "--",
            "sh",
            "-c",
            "printf '%s|%s' \"$1\" \"$2\"; exit 7",
            "sh",
            "prior $test.json",
            "two words",
        ])
        // Explicit --min-free-gib overrides env.
        .env("BUILD_SLOT_MIN_FREE_GIB", "invalid-ignored")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(7));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "prior $test.json|two words"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("build-slot: queue "), "stderr: {stderr}");
    assert!(
        stderr.contains("build-slot: command ") && stderr.contains(", exit 7"),
        "stderr: {stderr}"
    );

    // Wait-only mode (no command after `--`) succeeds after admission.
    let wait_only = Command::new(bin())
        .args(["build-slot", "--min-free-gib", "0", "--quiet-seconds", "0"])
        .output()
        .unwrap();
    assert_eq!(wait_only.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&wait_only.stderr).contains("build-slot: queue "),
        "stderr: {}",
        String::from_utf8_lossy(&wait_only.stderr)
    );
}

#[test]
fn sigterm_during_queue_wait_exits_promptly_without_running_child() {
    let tmp = tempfile::tempdir().unwrap();
    let marker = tmp.path().join("ran");
    let mut child = Command::new(bin())
        .args([
            "build-slot",
            "--min-free-gib",
            "0",
            "--quiet-seconds",
            "30",
            "--poll-seconds",
            "10",
            "--",
            "sh",
            "-c",
            "touch \"$1\"",
            "sh",
        ])
        .arg(&marker)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    wait_for_sigterm_caught(child.id());
    let stopped_at = Instant::now();
    // SAFETY: signaling our own spawned child process.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    let status = child.wait().unwrap();
    let elapsed = stopped_at.elapsed();
    assert_eq!(status.code(), Some(130));
    assert!(
        elapsed < Duration::from_secs(3),
        "queue wait took {elapsed:?} to stop on SIGTERM"
    );
    assert!(
        !marker.exists(),
        "child must not run when interrupted in queue"
    );
}

#[test]
fn sigterm_during_running_child_cleans_up_descendant_group() {
    let tmp = tempfile::tempdir().unwrap();
    let pid_file = tmp.path().join("desc.pid");
    let mut child = Command::new(bin())
        .args([
            "build-slot",
            "--min-free-gib",
            "0",
            "--quiet-seconds",
            "0",
            "--",
            "sh",
            "-c",
            "sleep 60 & echo $! > \"$1\"; wait",
            "sh",
        ])
        .arg(&pid_file)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let desc_pid = wait_for_pid_file(&pid_file);
    assert!(alive(desc_pid));
    // SAFETY: signaling our own spawned child process.
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGTERM) }, 0);
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(130));
    assert!(
        wait_until_gone(desc_pid),
        "descendant pid {desc_pid} survived build-slot SIGTERM"
    );
}

#[test]
fn wrapper_script_cold_preflight_refuses_bad_env_and_low_disk_before_building() {
    let script = repo_root().join("scripts/build-slot");
    let tmp = tempfile::tempdir().unwrap();
    let cold_target = tmp.path().join("cold-target");
    let stub_bin = tmp.path().join("bin");
    fs::create_dir(&stub_bin).unwrap();
    let cargo_ran = tmp.path().join("cargo-ran");
    let stub_cargo = stub_bin.join("cargo");
    fs::write(
        &stub_cargo,
        format!("#!/bin/sh\necho ran > '{}'\nexit 99\n", cargo_ran.display()),
    )
    .unwrap();
    fs::set_permissions(&stub_cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let path_env = format!(
        "{}:{}",
        stub_bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    for bad in ["abc", "-5", "18446744073709551616"] {
        let out = Command::new(&script)
            .arg("--status")
            .env("PATH", &path_env)
            .env("BUILD_SLOT_TARGET_DIR", &cold_target)
            .env("BUILD_SLOT_MIN_FREE_GIB", bad)
            .env_remove("BUILD_SLOT_BIN")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "bad={bad} must exit 2");
        assert!(!cargo_ran.exists(), "bad={bad} must not invoke cargo build");
    }

    // Low disk refuses both normal invocations and cold `--status` (including leading-zero
    // decimal values and u64::MAX without octal crash or 64-bit signed wraparound).
    for (label, value, args) in [
        ("normal", "999999999", &["--", "sh", "-c", "exit 0"][..]),
        (
            "leading-zero",
            "0999999999",
            &["--", "sh", "-c", "exit 0"][..],
        ),
        (
            "u64-max",
            "18446744073709551615",
            &["--", "sh", "-c", "exit 0"][..],
        ),
        ("cold-status", "999999999", &["--status"][..]),
    ] {
        let out = Command::new(&script)
            .args(args)
            .env("PATH", &path_env)
            .env("BUILD_SLOT_TARGET_DIR", &cold_target)
            .env("BUILD_SLOT_MIN_FREE_GIB", value)
            .env_remove("BUILD_SLOT_BIN")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "case={label} must exit 1");
        assert!(
            !cargo_ran.exists(),
            "case={label} must refuse before invoking cargo build"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("build-slot: refusing build:"),
            "case={label} stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Warm delegation via BUILD_SLOT_BIN passes arguments and exit code without invoking cargo.
    let warm = Command::new(&script)
        .args([
            "--min-free-gib",
            "0",
            "--quiet-seconds",
            "0",
            "--",
            "sh",
            "-c",
            "printf '%s' \"$1\"; exit 9",
            "sh",
            "warm-ok",
        ])
        .env("PATH", &path_env)
        .env("BUILD_SLOT_BIN", bin())
        .output()
        .unwrap();
    assert_eq!(warm.status.code(), Some(9));
    assert_eq!(String::from_utf8_lossy(&warm.stdout), "warm-ok");
    assert!(
        !cargo_ran.exists(),
        "warm BUILD_SLOT_BIN must not invoke cargo"
    );

    // Non-executable BUILD_SLOT_BIN refuses immediately with exit 2 without invoking cargo.
    let missing = Command::new(&script)
        .arg("--status")
        .env("PATH", &path_env)
        .env("BUILD_SLOT_BIN", tmp.path().join("missing-bin"))
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));
    assert!(!cargo_ran.exists());
}

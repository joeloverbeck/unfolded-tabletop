//! Everything that touches the owner's desktop outside the request folder.
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Its own process group, so Ctrl+C here never closes the browser or empties the clipboard.
fn quiet(program: &str) -> Command {
    let mut c = Command::new(program);
    c.process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

pub fn open(target: impl AsRef<OsStr>) -> Result<()> {
    let mut child = quiet("xdg-open")
        .arg(target)
        .spawn()
        .context("Could not run xdg-open")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A window of its own, so it can be closed later without touching the owner's other tabs.
pub fn open_folder(dir: &Path) -> Result<()> {
    let mut child = quiet("nautilus")
        .arg("--new-window")
        .arg(dir)
        .spawn()
        .context("Could not run nautilus")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn file_manager(args: &[&str]) -> Result<Vec<u8>> {
    let out = quiet("busctl")
        .args(["--user", "--auto-start=no", "--timeout=5", "--json=short"])
        .args(args)
        .stdout(Stdio::piped())
        .output()?;
    ensure!(out.status.success(), "the file manager did not answer");
    Ok(out.stdout)
}

/// Closes each window that shows this folder and nothing else. A window with other
/// tabs stays, because Nautilus can only close whichever tab is in front.
pub fn close_folder(dir: &Path) -> Result<()> {
    let name = "org.freedesktop.FileManager1";
    let answer = file_manager(&[
        "get-property",
        name,
        "/org/freedesktop/FileManager1",
        name,
        "OpenWindowsWithLocations",
    ])?;
    let open: Open = serde_json::from_slice(&answer)?;
    let dir = dir.canonicalize()?;
    for (window, folders) in open.data {
        if let [only] = &folders[..]
            && local(only).is_some_and(|p| p == dir)
        {
            file_manager(&[
                "call",
                "org.gnome.Nautilus",
                &window,
                "org.gtk.Actions",
                "Activate",
                "sava{sv}",
                "close-current-view",
                "0",
                "0",
            ])?;
        }
    }
    Ok(())
}

/// Each open window, with the folders in its tabs.
#[derive(serde::Deserialize)]
struct Open {
    data: BTreeMap<String, Vec<String>>,
}

fn local(uri: &str) -> Option<PathBuf> {
    let bytes = percent_encoding::percent_decode_str(uri.strip_prefix("file://")?).collect();
    PathBuf::from(OsString::from_vec(bytes)).canonicalize().ok()
}

pub fn notify(app: &str, text: &str) {
    let _ = quiet("notify-send")
        .args([&format!("--app-name={app}"), text])
        .status();
}

pub fn downloads() -> Result<PathBuf> {
    let out = Command::new("xdg-user-dir").arg("DOWNLOAD").output()?;
    let dir = PathBuf::from(String::from_utf8(out.stdout)?.trim());
    ensure!(
        dir.is_absolute() && dir.is_dir(),
        "Could not find your Downloads folder"
    );
    Ok(dir)
}

/// Puts the text on the clipboard and reads it back, because GNOME can accept a copy and lose it.
pub fn copy(text: &str) -> Result<()> {
    let mut writer = quiet("timeout")
        .args(["5", "wl-copy", "--type", "text/plain;charset=utf-8"])
        .stdin(Stdio::piped())
        .spawn()?;
    let sent = writer
        .stdin
        .take()
        .context("No pipe to wl-copy")?
        .write_all(text.as_bytes());
    let status = writer.wait()?;
    ensure!(
        status.code() != Some(127),
        "wl-copy is missing, install it once with: sudo apt install wl-clipboard"
    );
    ensure!(status.success(), "wl-copy failed");
    sent?;
    std::thread::sleep(Duration::from_millis(200));
    let back = quiet("timeout")
        .args(["5", "wl-paste", "--no-newline"])
        .stdout(Stdio::piped())
        .output()?;
    ensure!(
        back.stdout == text.as_bytes(),
        "the clipboard holds something else"
    );
    Ok(())
}

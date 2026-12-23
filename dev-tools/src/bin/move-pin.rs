//! Move a consumer's pin of this repository to another revision. `ABOUT`, which
//! `move-pin --help` prints, describes what it changes and refuses.
//!
//! What no test holds: a lockfile refresh that succeeds, which needs the network to
//! fetch the new revision. The tests hold every manifest edit, every refusal, and the
//! files put back when a refresh fails.

use anyhow::{Context, Result, bail};
use clap::Parser;
use std::{
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};
use unfolded_dev_tools::shared_pins::{Declaration, REPOSITORY, declarations};

/// What `--help` prints above the options.
const ABOUT: &str = "\
Move a consumer's pin of unfolded-tabletop to another revision.

It reads every Cargo.toml that Git tracks in the checkout, finds each package declared
from github.com/joeloverbeck/unfolded-tabletop, and replaces its rev with the new one.
Then it refreshes each Cargo.lock that Git tracks there, with `cargo metadata`, so the
consumer's `--locked` checks pass. It prints each file it changed.

It reads each manifest as TOML and finds a declaration as the shared_pins check does: in
any letter case, with or without a .git ending or a trailing slash, under any scheme, in
any kind of quotes, and inside another table or an array. It does not know a rarer spelling
such as one with a port or a .. segment, and leaves that pin where it is, saying nothing.
The URL stays as it is written.
In a comment the URL pins nothing, and neither does it in a string that is not a git value
or a key, such as a homepage: both are left alone.

It refuses, and changes nothing, when the checkout is not a Git working tree, when the
revision is not a full 40-character commit hash, when no manifest pins this repository,
when a declaration of it is not a one-line inline table with a rev, when a key or a table
header names it, when a manifest that spells its URL is not valid TOML, or when the pins
disagree: every manifest must move together. With --align, pins that disagree, such as a
manifest left behind when the others last moved, all move to the revision. A checkout
already at the revision only has its lockfiles refreshed. When a lockfile cannot be
refreshed, as for a revision not yet pushed to GitHub, every manifest and lockfile is put
back as it was.

Exit status: 0 when the pins and lockfiles are at the revision, 1 otherwise.";

#[derive(Parser)]
#[command(
    name = "move-pin",
    about = "Move a consumer's pin of unfolded-tabletop to another revision.",
    long_about = ABOUT
)]
struct Args {
    /// The consumer's checkout.
    checkout: PathBuf,
    /// The full commit hash to pin.
    revision: String,
    /// Move pins that disagree to the revision as well, instead of refusing.
    #[arg(long)]
    align: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    match move_pin(&args.checkout, &args.revision, args.align) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("move-pin: {error:#}");
            ExitCode::from(1)
        }
    }
}

/// One manifest and its pins, in the order their revisions stand in `text`: a pin inside
/// another one can stand before the other's `rev`.
struct Manifest {
    path: PathBuf,
    text: String,
    pins: Vec<Declaration>,
}

fn move_pin(checkout: &Path, revision: &str, align: bool) -> Result<()> {
    if revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("{revision:?} is not a full 40-character commit hash");
    }
    let mut manifests = Vec::new();
    let mut problems = Vec::new();
    for path in tracked(checkout, "Cargo.toml")? {
        let text = std::fs::read_to_string(checkout.join(&path))
            .with_context(|| format!("cannot read {}", path.display()))?;
        let mut pins = Vec::new();
        for read in declarations(&text) {
            match read {
                Ok(pin) => pins.push(pin),
                Err(unreadable) => problems.push(format!(
                    "  {}:{}: {}",
                    path.display(),
                    unreadable.line,
                    unreadable.problem
                )),
            }
        }
        if !pins.is_empty() {
            pins.sort_by_key(|pin| pin.revision_at.start);
            manifests.push(Manifest { path, text, pins });
        }
    }
    if !problems.is_empty() {
        bail!(
            "cannot move every line that names {REPOSITORY}, so nothing moved:\n{}",
            problems.join("\n")
        );
    }
    let mut current: Vec<(String, &str)> = Vec::new();
    for manifest in &manifests {
        for pin in &manifest.pins {
            current.push((
                format!("{}:{}", manifest.path.display(), pin.line),
                &pin.revision,
            ));
        }
    }
    let Some((_, old)) = current.first() else {
        bail!(
            "no Cargo.toml that Git tracks in {} pins https://{REPOSITORY}",
            checkout.display()
        );
    };
    if !align && current.iter().any(|(_, rev)| rev != old) {
        let listed: Vec<String> = current
            .iter()
            .map(|(place, rev)| format!("  {place}: {rev}"))
            .collect();
        bail!(
            "the pins disagree, so nothing moved:\n{}\n\
             To move every one of them to {revision} anyway, run again with --align.",
            listed.join("\n")
        );
    }
    // What the run prints once every file is at the revision; a failure prints none of it.
    let mut report = Vec::new();
    if current.iter().all(|(_, rev)| *rev == revision) {
        report.push(format!("already pinned at {revision}"));
    } else {
        for manifest in &manifests {
            let mut text = manifest.text.clone();
            let mut was: Vec<&str> = Vec::new();
            for pin in manifest.pins.iter().rev() {
                let rev = pin.revision.as_str();
                if !was.contains(&rev) {
                    was.insert(0, rev);
                }
                text.replace_range(pin.revision_at.clone(), revision);
            }
            std::fs::write(checkout.join(&manifest.path), text)
                .with_context(|| format!("cannot write {}", manifest.path.display()))?;
            report.push(format!(
                "{}: {} pin(s) {} -> {revision}",
                manifest.path.display(),
                manifest.pins.len(),
                was.join(", ")
            ));
        }
    }
    let mut originals: Vec<(PathBuf, String)> = manifests
        .iter()
        .map(|manifest| (manifest.path.clone(), manifest.text.clone()))
        .collect();
    let locks = tracked(checkout, "Cargo.lock")?;
    for lock in &locks {
        let text = std::fs::read_to_string(checkout.join(lock))
            .with_context(|| format!("cannot read {}", lock.display()))?;
        originals.push((lock.clone(), text));
    }
    for lock in &locks {
        if let Err(error) = refresh(checkout, lock) {
            for (path, text) in &originals {
                std::fs::write(checkout.join(path), text)
                    .with_context(|| format!("cannot put back {}", path.display()))?;
            }
            bail!(
                "{error:#}, so every manifest and lockfile was put back and nothing moved. \
                 Cargo fetches {revision} from GitHub: is it pushed?"
            );
        }
        report.push(format!("refreshed {}", lock.display()));
    }
    for line in report {
        println!("{line}");
    }
    Ok(())
}

/// Refresh one tracked lockfile against the manifest beside it.
fn refresh(checkout: &Path, lock: &Path) -> Result<()> {
    let manifest = checkout.join(lock).with_file_name("Cargo.toml");
    let status = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--manifest-path"])
        .arg(&manifest)
        .stdout(Stdio::null())
        .status()
        .context("cannot run cargo")?;
    if !status.success() {
        bail!("cargo metadata could not refresh {}", lock.display());
    }
    Ok(())
}

/// Every file of this name that Git tracks in the checkout, relative to it.
fn tracked(checkout: &Path, name: &str) -> Result<Vec<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(checkout)
        .args(["ls-files", "-z", "--"])
        .arg(format!(":(glob)**/{name}"))
        .output()
        .context("cannot run git")?;
    if !output.status.success() {
        bail!(
            "{} is not a Git working tree: {}",
            checkout.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output
        .stdout
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| PathBuf::from(String::from_utf8_lossy(path).into_owned()))
        .collect())
}

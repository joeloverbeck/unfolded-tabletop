//! Verify that a consumer's `Cargo.lock` holds one Bevy version and one wgpu version, with
//! `wgpu-hal` from this repository, so that the game builds on the Bevy and wgpu this
//! repository builds on (`docs/adr/0001-keep-every-game-on-the-newest-bevy.md`).
//!
//! The `bevy` package's version is the Bevy version. This repository requires `bevy`
//! exactly (`=`), and Cargo holds one version of a package in each compatible range, so a
//! consumer's `bevy` is this repository's. An exact requirement holds only the `bevy`
//! package: it requires Bevy's other packages at a compatible version (`^`), so a lockfile
//! can hold them at another patch release of the same Bevy. This check refuses that. wgpu's
//! version is that of the `wgpu-hal` this repository's patch supplies. That the patch's
//! revision is the game's pin is [`shared_pins`](crate::shared_pins)' check of its manifests.
//!
//! Reads the lockfile as text without invoking Cargo. Refusals:
//! - more than one `bevy` package;
//! - a `bevy_*` package whose version is compatible with `bevy`'s but not equal to it;
//! - a `bevy_*` package at more than one version;
//! - the packages named `wgpu`, `wgpu-*`, `naga` and `naga-*` at more than one version;
//! - with `bevy` present, a `wgpu-hal` from a registry, from a path, or from a Git
//!   repository other than [`REPOSITORY`]: this repository's patch is not the one in use;
//! - a `[[package]]` entry without a readable `name` or `version`.
//!
//! A lockfile without a `bevy` package passes, with nothing compared, wgpu included. A
//! `bevy_*` package at a version incompatible with `bevy`'s, such as `bevy_mikktspace`
//! 1.0.0, is released apart from Bevy and is compared only with itself.
//!
//! What stays in the consumer: which lockfile to pass, CLI command naming, and local/CI
//! wiring. What no test here holds: that a `bevy_*` package of another project, at a version
//! compatible with Bevy's, is one of Bevy's own; that a `wgpu-*` or `naga-*` package of
//! another project, such as `wgpu-profiler`, is not wgpu's (one would be compared with
//! wgpu's and refused); and that the lockfile passed is the one Cargo builds with, which a
//! consumer's `--locked` checks hold.

use crate::shared_pins::REPOSITORY;
use std::{
    fmt::{self, Write as _},
    path::{Path, PathBuf},
};

/// Command-line arguments for checking a consumer's lockfile.
#[derive(Debug, Clone, clap::Args)]
pub struct Args {
    /// The lockfile to check (for example `Cargo.lock`).
    #[arg(value_name = "LOCKFILE")]
    pub lockfile: PathBuf,
}

/// Failure from [`check_file`].
#[derive(Debug)]
pub enum Failure {
    /// The lockfile could not be read.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The lockfile held more than one Bevy or wgpu version, an unpatched `wgpu-hal`, or an
    /// unreadable package entry.
    Check(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::Check(report) => f.write_str(report),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Check(_) => None,
        }
    }
}

impl Failure {
    /// Process exit code for this failure: `1` for version problems, `2` for I/O errors.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Check(_) => 1,
            Self::Read { .. } => 2,
        }
    }
}

#[derive(Debug)]
struct Package<'a> {
    name: &'a str,
    version: &'a str,
    source: Option<&'a str>,
}

/// A `[[package]]` entry being read: its header's line and the keys read since it.
#[derive(Default)]
struct Entry<'a> {
    line: usize,
    name: Option<&'a str>,
    version: Option<&'a str>,
    source: Option<&'a str>,
}

/// The `[[package]]` entries of a lockfile, or a report line for each unreadable one.
fn packages<'a>(label: &str, text: &'a str) -> Result<Vec<Package<'a>>, String> {
    fn close<'a>(
        label: &str,
        entry: Option<Entry<'a>>,
        found: &mut Vec<Package<'a>>,
        problems: &mut String,
    ) {
        let Some(entry) = entry else { return };
        match (entry.name, entry.version) {
            (Some(name), Some(version)) => found.push(Package {
                name,
                version,
                source: entry.source,
            }),
            _ => writeln!(
                problems,
                "  {label}:{}: a [[package]] without a readable name and version",
                entry.line
            )
            .unwrap(),
        }
    }

    let mut found = Vec::new();
    let mut problems = String::new();
    let mut open: Option<Entry> = None;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        // A table header ends the open entry; only `[[package]]` opens one.
        if line.starts_with('[') {
            close(label, open.take(), &mut found, &mut problems);
            if line == "[[package]]" {
                open = Some(Entry {
                    line: index + 1,
                    ..Entry::default()
                });
            }
            continue;
        }
        let Some(entry) = open.as_mut() else {
            continue;
        };
        if let Some(value) = string_value(line, "name") {
            entry.name = Some(value);
        } else if let Some(value) = string_value(line, "version") {
            entry.version = Some(value);
        } else if let Some(value) = string_value(line, "source") {
            entry.source = Some(value);
        }
    }
    close(label, open.take(), &mut found, &mut problems);
    if problems.is_empty() {
        Ok(found)
    } else {
        Err(problems)
    }
}

/// The quoted value of `key = "value"`, if the line is that key's.
fn string_value<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?.trim_start().strip_prefix('=')?;
    let value = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
    (!value.is_empty() && !value.contains('"')).then_some(value)
}

/// Cargo's compatible range of a version: its numbers up to the first that is not zero,
/// so `0.20.1` is in `0.20` and `1.0.0` in `1`.
fn compatible_range(version: &str) -> &str {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut end = 0;
    for part in core.split('.') {
        end += part.len();
        if part != "0" {
            return &core[..end];
        }
        end += 1;
    }
    core
}

fn is_bevy_package(name: &str) -> bool {
    name.starts_with("bevy_")
}

fn is_wgpu_package(name: &str) -> bool {
    name == "wgpu" || name.starts_with("wgpu-") || name == "naga" || name.starts_with("naga-")
}

/// Whether a lockfile `source` is this repository's Git URL, matched as `shared_pins`
/// matches a manifest's `git` key.
fn from_repository(source: &str) -> bool {
    let Some(url) = source.strip_prefix("git+") else {
        return false;
    };
    let url = url.split(['?', '#']).next().unwrap_or(url);
    crate::shared_pins::is_repository(url)
}

/// Where a lockfile's `wgpu-hal` must come from: a consumer's from this repository's Git
/// URL; this repository's own, which only its test checks, from its vendored copy, which
/// Cargo locks with no `source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Patch {
    Git,
    #[cfg(test)]
    Vendored,
}

impl Patch {
    fn supplies(self, source: Option<&str>) -> bool {
        match (self, source) {
            (Self::Git, Some(source)) => from_repository(source),
            #[cfg(test)]
            (Self::Vendored, None) => true,
            _ => false,
        }
    }

    fn origin(self) -> &'static str {
        match self {
            Self::Git => REPOSITORY,
            #[cfg(test)]
            Self::Vendored => "this repository's vendor/wgpu-hal",
        }
    }
}

/// Versions in first-seen order, each with the packages at it.
fn by_version<'a>(packages: &[&Package<'a>]) -> Vec<(&'a str, Vec<&'a str>)> {
    let mut versions: Vec<(&str, Vec<&str>)> = Vec::new();
    for package in packages {
        match versions
            .iter_mut()
            .find(|(version, _)| *version == package.version)
        {
            Some((_, names)) => names.push(package.name),
            None => versions.push((package.version, vec![package.name])),
        }
    }
    versions
}

/// Returns a summary when the lockfile passes, and otherwise a report naming each problem.
/// `label` names the lockfile in both.
///
/// It passes when it holds no `bevy` package, or when it holds one Bevy version and at most
/// one wgpu version with every `wgpu-hal` from [`REPOSITORY`]. A lockfile with Bevy and no
/// wgpu package, as a game that does not draw has, passes with "no wgpu"; one with wgpu
/// packages and no `wgpu-hal` passes "without wgpu-hal".
pub fn check(label: &str, lockfile: &str) -> Result<String, String> {
    check_patched(label, lockfile, Patch::Git)
}

fn check_patched(label: &str, lockfile: &str, patch: Patch) -> Result<String, String> {
    let packages = packages(label, lockfile)
        .map_err(|problems| format!("{label} could not be read:\n{problems}"))?;
    let bevy: Vec<&Package> = packages.iter().filter(|p| p.name == "bevy").collect();
    let bevy_version = match bevy[..] {
        [] => {
            return Ok(format!(
                "{label} holds no bevy package, so nothing to compare"
            ));
        }
        [only] => only.version,
        _ => {
            let versions: Vec<&str> = bevy.iter().map(|p| p.version).collect();
            return Err(format!(
                "{label} must hold one Bevy version:\n  bevy is at {} versions: {}\n",
                versions.len(),
                versions.join(", ")
            ));
        }
    };
    let mut problems = String::new();

    let range = compatible_range(bevy_version);
    let bevy_packages: Vec<&Package> = packages
        .iter()
        .filter(|p| is_bevy_package(p.name) && compatible_range(p.version) == range)
        .collect();
    for (version, names) in by_version(&bevy_packages) {
        if version != bevy_version {
            writeln!(
                problems,
                "  {} Bevy packages are at {version}, not at bevy's {bevy_version}: {}",
                names.len(),
                names.join(", ")
            )
            .unwrap();
        }
    }
    // A package of another compatible range, as an outdated plugin brings, is a second Bevy.
    let all_bevy: Vec<&Package> = packages
        .iter()
        .filter(|p| is_bevy_package(p.name))
        .collect();
    let mut seen: Vec<&str> = Vec::new();
    for package in &all_bevy {
        if seen.contains(&package.name) {
            continue;
        }
        seen.push(package.name);
        let versions: Vec<&str> = all_bevy
            .iter()
            .filter(|other| other.name == package.name)
            .map(|other| other.version)
            .collect();
        if versions.len() > 1 {
            writeln!(
                problems,
                "  {} is at {} versions: {}",
                package.name,
                versions.len(),
                versions.join(", ")
            )
            .unwrap();
        }
    }

    let wgpu_packages: Vec<&Package> = packages
        .iter()
        .filter(|p| is_wgpu_package(p.name))
        .collect();
    let wgpu_versions = by_version(&wgpu_packages);
    if wgpu_versions.len() > 1 {
        let listed: Vec<String> = wgpu_versions
            .iter()
            .map(|(version, names)| format!("{version} ({})", names.join(", ")))
            .collect();
        writeln!(
            problems,
            "  wgpu and naga packages are at {} versions: {}",
            wgpu_versions.len(),
            listed.join("; ")
        )
        .unwrap();
    }
    let hal: Vec<&&Package> = wgpu_packages
        .iter()
        .filter(|p| p.name == "wgpu-hal")
        .collect();
    let origin = patch.origin();
    for package in &hal {
        if !patch.supplies(package.source) {
            writeln!(
                problems,
                "  wgpu-hal {} comes from {}, not from {origin}: this repository's patch is not the one in use",
                package.version,
                package.source.unwrap_or("a path")
            )
            .unwrap();
        }
    }

    if !problems.is_empty() {
        return Err(format!(
            "{label} must hold one Bevy version and one wgpu version, with wgpu-hal from {origin}:\n{problems}"
        ));
    }
    let wgpu = match wgpu_versions.first() {
        Some((version, names)) if !hal.is_empty() => format!(
            "; wgpu {version} in {} packages, with wgpu-hal from {origin}",
            names.len()
        ),
        Some((version, names)) => {
            format!(
                "; wgpu {version} in {} packages, without wgpu-hal",
                names.len()
            )
        }
        None => "; no wgpu".to_string(),
    };
    Ok(format!(
        "{label}: Bevy {bevy_version} in {} packages{wgpu}",
        bevy_packages.len() + 1
    ))
}

/// Reads the named lockfile and checks it.
pub fn check_file(path: impl AsRef<Path>) -> Result<String, Failure> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path).map_err(|source| Failure::Read {
        path: path.to_path_buf(),
        source,
    })?;
    check(&path.display().to_string(), &text).map_err(Failure::Check)
}

/// Runs the check for CLI arguments, printing the summary to stdout or the failure report
/// to stderr, and returns the process exit code (`0`, `1`, or `2`).
pub fn run(args: Args) -> u8 {
    match check_file(&args.lockfile) {
        Ok(summary) => {
            println!("{summary}");
            0
        }
        Err(failure) => {
            let code = failure.exit_code();
            let text = failure.to_string();
            if text.ends_with('\n') {
                eprint!("{text}");
            } else {
                eprintln!("{text}");
            }
            code
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Patch, check_patched};
    use std::path::Path;

    /// What follows `prefix` on the first line that starts with it, up to the next quote.
    fn quoted_after<'a>(text: &'a str, prefix: &str) -> &'a str {
        let line = text
            .lines()
            .find(|line| line.starts_with(prefix))
            .unwrap_or_else(|| panic!("no line starts with {prefix}"));
        let rest = &line[prefix.len()..];
        &rest[..rest.find('"').unwrap()]
    }

    #[test]
    fn this_repositorys_lockfile_holds_the_bevy_it_requires_and_its_vendored_wgpu() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
        let manifest = read("Cargo.toml");
        let bevy = quoted_after(&manifest, "bevy = { version = \"=");
        let patch = read("vendor/wgpu-hal/Cargo.toml");
        let wgpu = quoted_after(&patch, "version = \"");

        let summary = check_patched("Cargo.lock", &read("Cargo.lock"), Patch::Vendored).unwrap();
        assert!(
            summary.starts_with(&format!("Cargo.lock: Bevy {bevy} in ")),
            "{summary}"
        );
        assert!(
            summary.contains(&format!("; wgpu {wgpu} in "))
                && summary.ends_with(", with wgpu-hal from this repository's vendor/wgpu-hal"),
            "{summary}"
        );
    }
}

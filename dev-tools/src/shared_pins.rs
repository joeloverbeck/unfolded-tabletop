//! Verify that every declaration of `github.com/joeloverbeck/unfolded-tabletop` across a
//! consumer's Cargo manifests pins the same full 40-character hexadecimal revision: shared
//! packages and the `[patch.crates-io]` `wgpu-hal` patch move together.
//!
//! Reads the manifests as TOML without invoking Cargo. Each declaration referencing this
//! repository, wherever it stands, must be written as a one-line inline table with a
//! 40-character hexadecimal `rev`. Refusals:
//! - an empty manifest list;
//! - any manifest declaring zero packages from this repository;
//! - missing `rev`, `branch`/`tag`-only pins, or `rev` values other than 40 ASCII hex digits;
//! - declarations in another layout: over several lines, with a dotted `git` key, or in a
//!   table of their own;
//! - a key or a table header that names this repository;
//! - a manifest that spells this repository's URL and is not valid TOML.
//!
//! A URL is this repository's in any letter case, under any scheme, with or without a `.git`
//! ending or a trailing slash, and with any query or fragment after it. The check compares it
//! as text, so it passes over the rarer spellings that Cargo takes for the same URL, such as
//! one with a port (`https://github.com:443/…`), a `..` segment, a percent escape, or a `.`
//! segment before the name.
//!
//! What stays in the consumer: choosing which manifests to pass, CLI command naming, and
//! local/CI wiring. What no test here holds: consumer Cargo lockfile consistency or CI
//! workflow wiring, which stay in each consumer's own checks.

use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

use std::{
    fmt::{self, Write as _},
    ops::Range,
    path::{Path, PathBuf},
};

/// Canonical host and path suffix matched case-insensitively against `git` URLs.
pub const REPOSITORY: &str = "github.com/joeloverbeck/unfolded-tabletop";

/// What the report of a split ends with. The check knows neither the game's checkout nor
/// the revision wanted, so both stay placeholders.
const REMEDY: &str = "\
Move them all to one revision with a checkout of unfolded-tabletop:
  cargo run --manifest-path …/unfolded-tabletop/Cargo.toml -p unfolded-dev-tools --bin move-pin -- --align <game checkout> <full commit hash>
";

/// Command-line arguments for checking a consumer's manifests.
#[derive(Debug, Clone, clap::Args)]
pub struct Args {
    /// Cargo manifests to compare (for example `Cargo.toml` and `tools/Cargo.toml`).
    #[arg(required = true, num_args = 1.., value_name = "MANIFEST")]
    pub manifests: Vec<PathBuf>,
}

/// Failure from [`check_files`].
#[derive(Debug)]
pub enum Failure {
    /// No manifest paths were supplied.
    NoManifests,
    /// A manifest file could not be read.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Manifests disagreed, contained an unreadable/invalid declaration, or declared no pin.
    Check(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoManifests => f.write_str("expected at least one manifest"),
            Self::Read { path, source } => write!(f, "read {}: {source}", path.display()),
            Self::Check(report) => f.write_str(report),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::NoManifests | Self::Check(_) => None,
        }
    }
}

impl Failure {
    /// Process exit code for this failure: `1` for pin problems, `2` for usage or I/O errors.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Check(_) => 1,
            Self::NoManifests | Self::Read { .. } => 2,
        }
    }
}

/// A package from this repository, declared as a one-line inline table with a `rev`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Declaration {
    /// The line it stands on, counted from 1.
    pub line: usize,
    /// The declared package's key, such as `unfolded-random`.
    pub name: String,
    /// What `rev` names, whether or not it is a full commit hash.
    pub revision: String,
    /// The bytes of the manifest between the quotes of `rev`'s value.
    pub revision_at: Range<usize>,
}

/// A line that names this repository but cannot be read as a [`Declaration`], or where a
/// manifest that spells its URL stops being TOML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The line, counted from 1.
    pub line: usize,
    /// What is wrong with it.
    pub problem: String,
}

/// Whether a `git` source is the repository. Tabs, line ends and white space at the end of
/// the URL count for nothing, as they do to Cargo. After the repository's name may follow a
/// `.git` ending, empty and `.` segments, a query and a fragment. A path that leads back to
/// the name, such as `/x/..`, is not followed.
pub(crate) fn is_repository(git: &str) -> bool {
    let git = git.to_ascii_lowercase().replace(['\t', '\n', '\r'], "");
    let git = git.trim_end_matches(|end: char| end <= ' ');
    let Some((_, after)) = git.rsplit_once(REPOSITORY) else {
        return false;
    };
    let after = after.strip_prefix(".git").unwrap_or(after);
    let path = after.split(['?', '#']).next().unwrap_or(after);
    let mut segments = path.split(['/', '\\']);
    segments.next() == Some("") && segments.all(|segment| matches!(segment, "" | "."))
}

/// Whether the text of a manifest that is not valid TOML spells the repository's URL, and not
/// only one whose name goes on with a letter, a digit, `-` or `_`.
fn spells_repository(manifest: &str) -> bool {
    let manifest = manifest.to_ascii_lowercase();
    manifest.split(REPOSITORY).skip(1).any(|after| {
        !after.starts_with(|next: char| next.is_ascii_alphanumeric() || matches!(next, '-' | '_'))
    })
}

/// Whether a `rev` value is a full 40-character hexadecimal Git commit hash.
fn is_full_revision(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// What a walk over a manifest's tables has found, each with the byte it stands at.
struct Reading<'a> {
    manifest: &'a str,
    found: Vec<(usize, Result<Declaration, Unreadable>)>,
}

impl Reading<'_> {
    /// The line a byte of the manifest stands on, counted from 1.
    fn line(&self, at: usize) -> usize {
        let before = self.manifest.bytes().take(at);
        before.filter(|byte| *byte == b'\n').count() + 1
    }

    fn refuse(&mut self, at: usize, problem: String) {
        let line = self.line(at);
        self.found.push((at, Err(Unreadable { line, problem })));
    }

    /// Reads the table at `name`, whose text is at `span`, and every table inside it.
    fn table(&mut self, name: &str, span: Range<usize>, table: &DeTable<'_>) {
        if let Some(git) = table.get("git")
            && git.get_ref().as_str().is_some_and(is_repository)
        {
            let at = git.span().start;
            match self.declaration(name, at, &self.manifest[span], table.get("rev")) {
                Ok(pin) => self.found.push((at, Ok(pin))),
                Err(problem) => self.refuse(at, problem),
            }
        }
        for (key, value) in table {
            if is_repository(key.get_ref()) {
                self.refuse(
                    key.span().start,
                    "names the repository in a key or a table header, which this check cannot compare"
                        .into(),
                );
            }
            self.value(key.get_ref(), value);
        }
    }

    fn value(&mut self, name: &str, value: &Spanned<DeValue<'_>>) {
        match value.get_ref() {
            DeValue::Table(table) => self.table(name, value.span(), table),
            DeValue::Array(values) => values.iter().for_each(|value| self.value(name, value)),
            _ => {}
        }
    }

    /// Reads the table `written`, whose `git` stands at the byte `at` and is the repository.
    fn declaration(
        &self,
        name: &str,
        at: usize,
        written: &str,
        rev: Option<&Spanned<DeValue<'_>>>,
    ) -> Result<Declaration, String> {
        if !written.starts_with('{') || written.contains('\n') {
            return Err("declares the repository outside a one-line inline table".into());
        }
        let revision = rev.and_then(|rev| Some((rev.get_ref().as_str()?, rev.span())));
        let Some((revision, span)) = revision else {
            return Err(format!("`{name}` names no `rev`; pin the shared revision"));
        };
        let value = &self.manifest[span.clone()];
        let triple = value.starts_with("\"\"\"") || value.starts_with("'''");
        let quotes = if triple { 3 } else { 1 };
        Ok(Declaration {
            line: self.line(at),
            name: name.to_owned(),
            revision: revision.to_owned(),
            revision_at: span.start + quotes..span.end - quotes,
        })
    }
}

/// Reads a manifest as TOML and returns each package it declares from this repository, and
/// each place that names the repository and cannot be read as such a declaration, in the
/// order in which their `git` values and keys stand. [`check`] and the `move-pin` program
/// both read manifests through this.
///
/// A declaration is a table whose `git` is this repository, wherever it stands: inside
/// another table, another declaration or an array too. A key that names the repository is
/// returned once, where it first stands, however many table headers repeat it. The URL in a
/// comment, or in a string that is neither a key nor a `git` value, declares nothing. A
/// manifest that is not valid TOML is one unreadable line if it spells the URL, and otherwise
/// declares nothing.
///
/// A `rev` that is no full commit hash is left to the caller: [`check`] refuses it.
pub fn declarations(manifest: &str) -> Vec<Result<Declaration, Unreadable>> {
    let mut reading = Reading {
        manifest,
        found: Vec::new(),
    };
    match DeTable::parse(manifest) {
        Ok(document) => reading.table("", document.span(), document.get_ref()),
        Err(error) if spells_repository(manifest) => reading.refuse(
            error.span().map_or(0, |span| span.start),
            format!("is not valid TOML: {}", error.message()),
        ),
        Err(_) => {}
    }
    reading.found.sort_by_key(|(at, _)| *at);
    reading.found.into_iter().map(|(_, read)| read).collect()
}

/// Returns a summary when every declaration across the manifests names one 40-character
/// hexadecimal revision, and otherwise a report naming each revision with its declarations,
/// each unreadable/invalid line, or each manifest that declared no pin. Only the report of
/// differing revisions ends with a remedy: the `move-pin --align` command.
///
/// Refuses an empty `manifests` slice and any manifest that declares zero packages from
/// [`REPOSITORY`].
pub fn check(manifests: &[(&str, &str)]) -> Result<String, String> {
    if manifests.is_empty() {
        return Err("expected at least one manifest\n".into());
    }
    let mut found: Vec<(String, Declaration)> = Vec::new();
    let mut counts = Vec::new();
    let mut problems = String::new();
    for (manifest, text) in manifests {
        let before = found.len();
        let problems_before = problems.len();
        for read in declarations(text) {
            let (line, problem) = match read {
                Ok(pin) if is_full_revision(&pin.revision) => {
                    found.push((format!("{manifest}:{}", pin.line), pin));
                    continue;
                }
                Ok(pin) => (
                    pin.line,
                    format!(
                        "`{}` pins `{}`, which is not a full 40-character hexadecimal commit hash",
                        pin.name, pin.revision
                    ),
                ),
                Err(unreadable) => (unreadable.line, unreadable.problem),
            };
            writeln!(problems, "  {manifest}:{line}: {problem}").unwrap();
        }
        let count = found.len() - before;
        if count == 0 && problems.len() == problems_before {
            writeln!(
                problems,
                "  {manifest}: declares no package from {REPOSITORY}"
            )
            .unwrap();
        }
        counts.push(format!("{manifest}: {count}"));
    }
    if !problems.is_empty() {
        return Err(format!(
            "Every declaration of {REPOSITORY} must be a readable 40-character pin:\n{problems}"
        ));
    }
    let mut revisions: Vec<(&str, Vec<(&str, &str)>)> = Vec::new();
    for (location, pin) in &found {
        let place = (location.as_str(), pin.name.as_str());
        match revisions
            .iter_mut()
            .find(|(revision, _)| *revision == pin.revision)
        {
            Some((_, group)) => group.push(place),
            None => revisions.push((&pin.revision, vec![place])),
        }
    }
    if let [(revision, _)] = revisions[..] {
        return Ok(format!(
            "All {} declarations of {REPOSITORY} name {revision} ({})",
            found.len(),
            counts.join(", ")
        ));
    }
    let mut report = format!(
        "The manifests name {} revisions of {REPOSITORY}; every declaration must name the same one:\n",
        revisions.len()
    );
    for (revision, group) in revisions {
        writeln!(report, "  {revision}").unwrap();
        for (location, name) in group {
            writeln!(report, "    {location} {name}").unwrap();
        }
    }
    report.push_str(REMEDY);
    Err(report)
}

/// Reads each named manifest file and checks that all shared pins agree.
pub fn check_files<P: AsRef<Path>>(paths: &[P]) -> Result<String, Failure> {
    if paths.is_empty() {
        return Err(Failure::NoManifests);
    }
    let mut loaded = Vec::with_capacity(paths.len());
    for path in paths {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| Failure::Read {
            path: path.to_path_buf(),
            source,
        })?;
        loaded.push((path.display().to_string(), text));
    }
    let manifests: Vec<(&str, &str)> = loaded
        .iter()
        .map(|(label, text)| (label.as_str(), text.as_str()))
        .collect();
    check(&manifests).map_err(Failure::Check)
}

/// Runs the shared-pins check for CLI arguments, printing the summary to stdout or the
/// failure report to stderr, and returns the process exit code (`0`, `1`, or `2`).
pub fn run(args: Args) -> u8 {
    match check_files(&args.manifests) {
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

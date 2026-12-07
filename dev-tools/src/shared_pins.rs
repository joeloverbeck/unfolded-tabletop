//! Verify that every declaration of `github.com/joeloverbeck/unfolded-tabletop` across a
//! consumer's Cargo manifests pins the same full 40-character hexadecimal revision: shared
//! packages and the `[patch.crates-io]` `wgpu-hal` patch move together.
//!
//! Reads the manifests as text without invoking Cargo. Each declaration referencing this
//! repository must be written as a one-line inline table with a 40-character hexadecimal
//! `rev`; unreadable forms (table headers, multi-line tables, dotted keys, missing or
//! short revisions) are refused rather than silently skipped.
//!
//! What no test here holds: consumer Cargo lockfile consistency or CI workflow wiring,
//! which stay in each consumer's own checks.

use std::{
    fmt::{self, Write as _},
    path::{Path, PathBuf},
};

/// Canonical host and path suffix matched case-insensitively against `git` URLs.
pub const REPOSITORY: &str = "github.com/joeloverbeck/unfolded-tabletop";

/// Command-line arguments for checking a consumer's manifests.
#[derive(Debug, Clone, clap::Args)]
pub struct Args {
    /// Cargo manifests to compare (for example `Cargo.toml` and `tools/Cargo.toml`).
    #[arg(value_name = "MANIFEST")]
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
            Self::NoManifests => f.write_str("usage: check-shared-pins MANIFEST..."),
            Self::Read { path, source } => {
                write!(f, "check-shared-pins: read {}: {source}", path.display())
            }
            Self::Check(report) => write!(f, "check-shared-pins: {report}"),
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

#[derive(Debug)]
struct Declaration {
    location: String,
    name: String,
    revision: String,
}

/// A recursive reader for the one-line TOML values a dependency declaration uses.
struct Cursor<'a>(&'a str);

impl Cursor<'_> {
    fn skip_space(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t']);
    }

    fn eat(&mut self, expected: char) -> bool {
        match self.0.strip_prefix(expected) {
            Some(rest) => {
                self.0 = rest;
                true
            }
            None => false,
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let quote = self.0.chars().next().filter(|c| *c == '"' || *c == '\'');
        let quote = quote.ok_or("expected a string")?;
        if self.0.starts_with(&format!("{quote}{quote}{quote}")) {
            return Err("uses a multi-line string".into());
        }
        let mut content = String::new();
        let mut characters = self.0[1..].char_indices();
        while let Some((index, character)) = characters.next() {
            if character == quote {
                self.0 = &self.0[index + 2..];
                return Ok(content);
            }
            if character == '\\' && quote == '"' {
                let (_, escaped) = characters.next().ok_or("ends inside a string")?;
                let digits = match escaped {
                    'u' => 4,
                    'U' => 8,
                    _ => {
                        content.push(escaped);
                        continue;
                    }
                };
                let hex: String = characters.by_ref().take(digits).map(|(_, c)| c).collect();
                let code = u32::from_str_radix(&hex, 16)
                    .ok()
                    .filter(|_| hex.len() == digits);
                content.push(
                    code.and_then(char::from_u32)
                        .ok_or("has an invalid escape")?,
                );
            } else {
                content.push(character);
            }
        }
        Err("ends inside a string".into())
    }

    /// Reads a value, returning its text only when it is a string.
    fn value(&mut self) -> Result<Option<String>, String> {
        match self.0.chars().next() {
            Some('"' | '\'') => self.string().map(Some),
            Some('[') => {
                self.eat('[');
                loop {
                    self.skip_space();
                    if self.eat(']') {
                        return Ok(None);
                    }
                    self.value()?;
                    self.skip_space();
                    if !self.eat(',') {
                        self.skip_space();
                        return if self.eat(']') {
                            Ok(None)
                        } else {
                            Err("ends inside an array".into())
                        };
                    }
                }
            }
            Some('{') => self.table().map(|_| None),
            _ => {
                let end = self.0.find([',', ']', '}', ' ', '\t', '#']);
                let end = end.unwrap_or(self.0.len());
                if end == 0 {
                    return Err("has a missing value".into());
                }
                self.0 = &self.0[end..];
                Ok(None)
            }
        }
    }

    fn table(&mut self) -> Result<Vec<(String, Option<String>)>, String> {
        let mut pairs: Vec<(String, Option<String>)> = Vec::new();
        self.eat('{');
        self.skip_space();
        if self.eat('}') {
            return Ok(pairs);
        }
        loop {
            self.skip_space();
            let key = if self.0.starts_with(['"', '\'']) {
                self.string()?
            } else {
                let end = self.0.find(['=', ' ', '\t']).unwrap_or(self.0.len());
                let (key, rest) = self.0.split_at(end);
                self.0 = rest;
                key.to_owned()
            };
            self.skip_space();
            if key.is_empty() || !self.eat('=') {
                return Err("ends inside an inline table".into());
            }
            self.skip_space();
            let value = self.value()?;
            if pairs.iter().any(|(existing, _)| *existing == key) {
                return Err(format!("repeats `{key}`"));
            }
            pairs.push((key, value));
            self.skip_space();
            if self.eat(',') {
                self.skip_space();
                if self.eat('}') {
                    return Ok(pairs);
                }
            } else if self.eat('}') {
                return Ok(pairs);
            } else {
                return Err("ends inside an inline table".into());
            }
        }
    }
}

/// Whether text spells the repository's URL, in any letter case as Cargo compares GitHub URLs.
fn names_repository(text: &str) -> bool {
    text.to_ascii_lowercase().contains(REPOSITORY)
}

/// Whether a `git` source is the repository.
fn is_repository(git: &str) -> bool {
    let git = git.to_ascii_lowercase();
    let git = git.trim_end_matches('/');
    git.strip_suffix(".git")
        .unwrap_or(git)
        .ends_with(REPOSITORY)
}

/// A dotted key's segments without surrounding space or quotes.
fn key(text: &str) -> String {
    let segments: Vec<_> = text
        .split('.')
        .map(|segment| segment.trim().trim_matches(['"', '\'']))
        .collect();
    segments.join(".")
}

/// Whether a `rev` value is a full 40-character hexadecimal Git commit hash.
fn is_full_revision(revision: &str) -> bool {
    revision.len() == 40 && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Reads one `key = value` line. A line that spells the repository's URL must be readable: a
/// one-line inline table, or a plain value that is not a `git` key. Other unreadable lines are
/// left to Cargo, but any line whose `git` source is the repository is a declaration of it.
fn declaration(line: &str, spells_repository: bool) -> Result<Option<(String, String)>, String> {
    let unreadable = |problem: &str| {
        if spells_repository {
            Err(format!(
                "{problem}; write the declaration as a one-line inline table"
            ))
        } else {
            Ok(None)
        }
    };
    let Some((name, value)) = line.split_once('=') else {
        return unreadable("is not a `key = value` line");
    };
    let name = key(name);
    let mut cursor = Cursor(value.trim_start());
    let pairs = if cursor.0.starts_with('{') {
        match cursor.table() {
            Ok(pairs) => Some(pairs),
            Err(problem) => return unreadable(&problem),
        }
    } else {
        match cursor.value() {
            Ok(Some(git)) if (name == "git" || name.ends_with(".git")) && is_repository(&git) => {
                return Err("declares the repository outside a one-line inline table".into());
            }
            Ok(_) => None,
            Err(problem) => return unreadable(&problem),
        }
    };
    cursor.skip_space();
    if !(cursor.0.is_empty() || cursor.0.starts_with('#')) {
        return unreadable("has text after its value");
    }
    let Some(pairs) = pairs else {
        return Ok(None);
    };
    let field = |wanted: &str| pairs.iter().find(|(key, _)| key == wanted).map(|(_, v)| v);
    match (field("git"), field("rev")) {
        (Some(Some(git)), revision) if is_repository(git) => match revision {
            Some(Some(revision)) if is_full_revision(revision) => {
                Ok(Some((name, revision.clone())))
            }
            Some(Some(revision)) => Err(format!(
                "`{name}` pins `{revision}`, which is not a full 40-character hexadecimal commit hash"
            )),
            _ => Err(format!("`{name}` names no `rev`; pin the shared revision")),
        },
        _ => Ok(None),
    }
}

/// Returns a summary when every declaration across the manifests names one revision, and
/// otherwise a report naming each revision with its declarations, or each unreadable line.
pub fn check(manifests: &[(&str, &str)]) -> Result<String, String> {
    if manifests.is_empty() {
        return Err("expected at least one manifest\n".into());
    }
    let mut found = Vec::new();
    let mut counts = Vec::new();
    let mut problems = String::new();
    for (manifest, text) in manifests {
        let before = found.len();
        for (index, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with('#') {
                continue;
            }
            let spells_repository = names_repository(line);
            let location = format!("{manifest}:{}", index + 1);
            let result = if trimmed.starts_with('[') {
                if !spells_repository {
                    continue;
                }
                Err(
                    "names the repository in a table header, which this check cannot compare"
                        .into(),
                )
            } else {
                declaration(line, spells_repository)
            };
            match result {
                Ok(Some((name, revision))) => found.push(Declaration {
                    location,
                    name,
                    revision,
                }),
                Ok(None) => {}
                Err(problem) => writeln!(problems, "  {location}: {problem}").unwrap(),
            }
        }
        let count = found.len() - before;
        if count == 0 {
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
    let mut revisions: Vec<(&str, Vec<&Declaration>)> = Vec::new();
    for pin in &found {
        match revisions
            .iter_mut()
            .find(|(revision, _)| *revision == pin.revision)
        {
            Some((_, group)) => group.push(pin),
            None => revisions.push((&pin.revision, vec![pin])),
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
        for declaration in group {
            writeln!(report, "    {} {}", declaration.location, declaration.name).unwrap();
        }
    }
    Err(report)
}

/// Reads each named manifest file and checks that all shared pins agree.
pub fn check_files<P: AsRef<Path>>(paths: &[P]) -> Result<String, Failure> {
    if paths.is_empty() {
        return Err(Failure::NoManifests);
    }
    let mut labels = Vec::with_capacity(paths.len());
    let mut texts = Vec::with_capacity(paths.len());
    for path in paths {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|source| Failure::Read {
            path: path.to_path_buf(),
            source,
        })?;
        labels.push(path.display().to_string());
        texts.push(text);
    }
    let manifests: Vec<(&str, &str)> = labels
        .iter()
        .map(String::as_str)
        .zip(texts.iter().map(String::as_str))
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

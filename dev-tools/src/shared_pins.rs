//! Verify that every declaration of `github.com/joeloverbeck/unfolded-tabletop` across a
//! consumer's Cargo manifests pins the same full 40-character hexadecimal revision: shared
//! packages and the `[patch.crates-io]` `wgpu-hal` patch move together.
//!
//! Reads the manifests as text without invoking Cargo. Each declaration referencing this
//! repository must be written as a one-line inline table with a 40-character hexadecimal
//! `rev`. Refusals:
//! - an empty manifest list;
//! - any manifest declaring zero packages from this repository;
//! - missing `rev`, `branch`/`tag`-only pins, or `rev` values other than 40 ASCII hex digits;
//! - unreadable or multi-line declarations, repeated inline-table keys, dotted `git` keys,
//!   or table headers naming this repository.
//!
//! What stays in the consumer: choosing which manifests to pass, CLI command naming, and
//! local/CI wiring. What no test here holds: consumer Cargo lockfile consistency or CI
//! workflow wiring, which stay in each consumer's own checks.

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

/// A line that names this repository but cannot be read as a [`Declaration`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The line, counted from 1.
    pub line: usize,
    /// What is wrong with it.
    pub problem: String,
    /// Whether [`check`] passes over it (#268).
    unchecked: bool,
}

/// A string value of an inline table.
struct Text {
    content: String,
    /// How many bytes of the line follow its opening quote.
    left_at_start: usize,
    /// How many bytes of the line are left from its closing quote on.
    left_at_end: usize,
}

/// What one `key = value` line says of the repository.
enum Line {
    /// It declares this package, with this `rev`.
    Pin(String, Text),
    /// It declares nothing from it itself, and the repository's URL stands in its key, or in
    /// an inline table or an array, as in a declaration inside another.
    Elsewhere,
    /// It declares nothing from it.
    Other,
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

    fn table(&mut self) -> Result<Vec<(String, Option<Text>)>, String> {
        let mut pairs: Vec<(String, Option<Text>)> = Vec::new();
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
            let before = self.0.len();
            let value = self.value()?.map(|content| Text {
                content,
                left_at_start: before - 1,
                left_at_end: self.0.len() + 1,
            });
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
/// The URL of a repository whose name begins with this one's counts too.
fn names_repository(text: &str) -> bool {
    text.to_ascii_lowercase().contains(REPOSITORY)
}

/// As [`names_repository`], without the repositories whose names only begin with this one's.
fn names_only_this_repository(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.match_indices(REPOSITORY).any(|(at, url)| {
        !text[at + url.len()..]
            .starts_with(|next: char| next.is_ascii_alphanumeric() || matches!(next, '-' | '_'))
    })
}

/// Whether `names` holds for text as it is written, or for a string in it once its escapes
/// are read, such as a table header's quoted key.
fn as_written_or_read(line: &str, names: fn(&str) -> bool) -> bool {
    if names(line) {
        return true;
    }
    let mut rest = line;
    while let Some(pos) = rest.find(['"', '\'']) {
        let mut cursor = Cursor(&rest[pos..]);
        if let Ok(decoded) = cursor.string() {
            if names(&decoded) {
                return true;
            }
            rest = cursor.0;
        } else {
            rest = &rest[pos + 1..];
        }
    }
    false
}

/// Whether a `git` source is the repository.
pub(crate) fn is_repository(git: &str) -> bool {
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

/// Whether an inline table has the repository as its `git` source.
fn is_from_repository(pairs: &[(String, Option<Text>)]) -> bool {
    pairs.iter().any(|(key, value)| {
        key == "git"
            && value
                .as_ref()
                .is_some_and(|git| is_repository(&git.content))
    })
}

/// Reads one `key = value` line. A line that spells the repository's URL must be readable: a
/// one-line inline table, or a plain value that is not a `git` key. Other unreadable lines are
/// left to Cargo, but any line whose `git` source is the repository is a declaration of it.
fn declaration(line: &str, spells_repository: bool) -> Result<Line, String> {
    let unreadable = |problem: &str| {
        if spells_repository {
            Err(format!(
                "{problem}; write the declaration as a one-line inline table"
            ))
        } else {
            Ok(Line::Other)
        }
    };
    let Some((key_text, value)) = line.split_once('=') else {
        return unreadable("is not a `key = value` line");
    };
    let name = key(key_text);
    let value = value.trim_start();
    let mut cursor = Cursor(value);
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
    let read = &line[..line.len() - cursor.0.len()];
    cursor.skip_space();
    if !(cursor.0.is_empty() || cursor.0.starts_with('#')) {
        return unreadable("has text after its value");
    }
    let Some(pairs) = pairs.filter(|pairs| is_from_repository(pairs)) else {
        let searched = if value.starts_with(['{', '[']) {
            read
        } else {
            key_text
        };
        return Ok(
            if as_written_or_read(searched, names_only_this_repository) {
                Line::Elsewhere
            } else {
                Line::Other
            },
        );
    };
    match pairs.into_iter().find(|(key, _)| key == "rev") {
        Some((_, Some(revision))) => Ok(Line::Pin(name, revision)),
        _ => Err(format!("`{name}` names no `rev`; pin the shared revision")),
    }
}

/// Reads each line of a manifest that declares a package from this repository, in any
/// spelling of its URL, and reports each that spells the URL and cannot be read as a
/// declaration. [`check`] and the `move-pin` program both read manifests through this. A
/// line that starts with `#`, or whose value is a one-line string and whose key is not `git`,
/// declares nothing.
///
/// It differs from [`check`] in two ways. It leaves a `rev` that is no full commit hash to
/// the caller. It also reports a line that is no declaration itself and holds the URL in its
/// key, or anywhere in an inline table or an array, such as in a declaration inside it.
/// [`check`] passes over those (#268).
///
/// It reads a manifest line by line, not as TOML, so it misses the few forms that #268 lists.
pub fn declarations(manifest: &str) -> Vec<Result<Declaration, Unreadable>> {
    let mut found = Vec::new();
    let mut start = 0;
    let lines = manifest.split_inclusive('\n').zip(manifest.lines());
    for (index, (whole, line)) in lines.enumerate() {
        let trimmed = line.trim_start();
        let read = if trimmed.starts_with('#') {
            Ok(Line::Other)
        } else if !trimmed.starts_with('[') {
            declaration(line, names_repository(line))
        } else if as_written_or_read(trimmed, names_repository) {
            Err("names the repository in a table header, which this check cannot compare".into())
        } else {
            Ok(Line::Other)
        };
        let unreadable = |problem, unchecked| {
            Err(Unreadable {
                line: index + 1,
                problem,
                unchecked,
            })
        };
        let line_end = start + line.len();
        match read {
            Ok(Line::Pin(name, revision)) => found.push(Ok(Declaration {
                line: index + 1,
                name,
                revision: revision.content,
                revision_at: line_end - revision.left_at_start..line_end - revision.left_at_end,
            })),
            Ok(Line::Elsewhere) => found.push(unreadable(
                "names the repository in a key, a table or an array; give a declaration a line of its own"
                    .into(),
                true,
            )),
            Ok(Line::Other) => {}
            Err(problem) => found.push(unreadable(problem, false)),
        }
        start += whole.len();
    }
    found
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
                Err(unreadable) if unreadable.unchecked => continue,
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

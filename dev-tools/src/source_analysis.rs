//! Rust source analysis behind changed-test selection.
//!
//! # What it does
//!
//! Reads Rust module trees through [`Sources`] (with [`GitSources`] backed by `git`),
//! caches parsed `syn::File` ASTs for current and base revisions, resolves child modules
//! (`x.rs`, `x/mod.rs`, inline `mod x { ... }`, and `#[path = "..."]` with `.` and `..`),
//! compares a test target's modules against a base revision, and follows visible
//! unqualified names transitively from each `#[test]` function to changed helpers and
//! removed items. It also reports mixed-file outside changes ([`ModuleTree::outside_changed`])
//! and non-`#[cfg(test)]` module diffs ([`ModuleTree::diff_non_test`], [`non_test_items`]).
//!
//! # What it refuses and how edge cases behave
//!
//! - Inside [`ModuleTree::analyse_target`], a missing root module, an unparseable current
//!   file, or any declared child module whose file does not exist — including a
//!   `#[path = "..."]` attribute pointing to a missing file — returns an error.
//! - Outside target analysis, [`ModuleTree::children`] reports an out-of-line module
//!   whose file is absent (including a missing `#[path = "..."]` target) as `module: None`,
//!   and [`ModuleTree::load_module`] reports absent and unparseable files as
//!   [`LoadedModule::Missing`] and [`LoadedModule::Unparsed`] while propagating I/O errors
//!   from [`Sources::current`].
//! - [`GitSources`] checks base presence with `git ls-tree`, so an unresolvable base
//!   revision fails rather than treating paths as newly added.
//! - In [`ModuleTree::analyse_target`] and [`ModuleTree::diff_non_test`], a base file
//!   that does not parse as Rust counts as absent (every current item is reported as new).
//!   [`ModuleTree::outside_changed`] parses both versions of the mixed file and returns
//!   an error if either fails to parse.
//! - Reachability matches unqualified identifier tokens without type or trait resolution:
//!   public items are visible throughout the target, and private items in their own module
//!   and descendants.
//!
//! # What it leaves to you
//!
//! Which test targets exist, how `#[cfg(test)]` roots are discovered, which tests run and
//! in what order, cross-target helper accounting, deleted-file reporting, choice-literal
//! or tracked-file-scanner heuristics, user-facing wording, and delivery verdicts.
//!
//! # What no test holds
//!
//! Macro-expanded `mod` declarations or items, `include!`-expanded items as named symbols,
//! non-UTF-8 Rust source files, and type or trait resolution across same-named items.
use anyhow::{Context, Result, bail};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

mod ast;
mod git;
mod reachability;

pub use ast::non_test_items;
pub use git::GitSources;

use ast::{Items, Owner, Symbol};
use reachability::{Item, ItemId, Reached, ReferenceIndex, Removed};

/// The two versions of the repository files being compared.
pub trait Sources {
    /// The file's text now, or `None` when it does not exist.
    fn current(&self, path: &str) -> Result<Option<String>>;
    /// The file's text at the base revision, or `None` when it did not exist there.
    fn base(&self, path: &str) -> Result<Option<String>>;
    /// Whether a file or symlink (anything but a directory) exists at `path` now,
    /// without reading file contents.
    fn present(&self, path: &str) -> Result<bool>;
    /// Whether `path` differs from the base revision, without requiring UTF-8.
    fn differs(&self, path: &str) -> Result<bool>;
}

/// Where a Rust module lives: its source file, any inline `mod` nesting inside that
/// file, and its path within the crate.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Module {
    file: String,
    /// Whether this file's child modules live beside it (`lib.rs`, `mod.rs`, a crate
    /// root, or a `#[path]` file) rather than in a directory named after its stem.
    mod_rs: bool,
    inline: Vec<String>,
    module: Vec<String>,
}

impl Module {
    /// Creates a crate-root module at `file`.
    pub fn root(file: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            mod_rs: true,
            inline: Vec::new(),
            module: Vec::new(),
        }
    }

    /// Repository-relative path of the file holding this module.
    pub fn file(&self) -> &str {
        &self.file
    }

    /// Enclosing inline `mod` names inside [`Self::file`]; empty for a file-root module.
    pub fn inline(&self) -> &[String] {
        &self.inline
    }

    /// Crate-relative module path segments; empty at the crate root.
    pub fn path(&self) -> &[String] {
        &self.module
    }

    /// Whether this module is the file itself rather than an inline `mod` block inside it.
    pub fn is_file_root(&self) -> bool {
        self.inline.is_empty()
    }

    /// Human-readable module path (`"crate root"` when empty, otherwise `a::b`).
    pub fn display_path(&self) -> String {
        if self.module.is_empty() {
            "crate root".to_string()
        } else {
            self.module.join("::")
        }
    }

    /// Resolves a path written relative to this module's file (such as a literal
    /// `include_str!` path), normalizing `.` and `..` with forward slashes.
    pub fn resolve_file_relative(&self, relative: &str) -> String {
        let directory = Path::new(&self.file).parent().unwrap_or(Path::new(""));
        ast::normalize(&directory.join(relative))
    }

    fn inline_child(&self, name: &str) -> Self {
        let mut child = self.clone();
        child.inline.push(name.to_string());
        child.module.push(name.to_string());
        child
    }

    fn file_child(&self, name: &str, file: String, mod_rs: bool) -> Self {
        let mut module = self.module.clone();
        module.push(name.to_string());
        Self {
            file,
            mod_rs,
            inline: Vec::new(),
            module,
        }
    }
}

/// One `mod` declaration found inside a [`Module`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildModule {
    /// Declared module identifier.
    pub name: String,
    /// Whether the declaration carries an exact `#[cfg(test)]` attribute.
    pub cfg_test: bool,
    /// Resolved child module, or `None` when an out-of-line module's file (including
    /// a `#[path = "..."]` target) does not exist in current sources.
    pub module: Option<Module>,
}

/// Result of attempting to load a module's parsed `syn` items without failing on
/// absent files or syntax errors.
pub enum LoadedModule<'a> {
    /// The module's file does not exist in current sources.
    Missing,
    /// The module's file exists, but did not parse as Rust (or lacked the inline module).
    Unparsed,
    /// The module's parsed `syn` items.
    Loaded(&'a [syn::Item]),
}

/// A named item in a module: defined directly, inside an `impl` block, or imported by `use`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemName {
    /// Defined directly in its module (`fn`, `struct`, `const`, `macro_rules!`, etc.).
    Module(String),
    /// An associated item inside an `impl` block (for example `owner = "impl Foo"` or
    /// `"impl Drop for Guard"`).
    Impl { owner: String, name: String },
    /// A name brought into scope by a `use` item.
    Import(String),
}

/// How a test's own item differs from the comparison base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestChange {
    /// The test did not exist in the comparison base (or its base file did not parse).
    New,
    /// The test existed in the comparison base and its tokens changed.
    Body,
}

/// One `#[test]` function in an analysed test target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Test {
    /// Crate-relative module path segments; empty at the crate root.
    pub module: Vec<String>,
    /// Function identifier.
    pub name: String,
    /// Whether the function carries `#[ignore]`.
    pub ignored: bool,
    /// Whether the test's own item is new or changed against the base.
    pub change: Option<TestChange>,
    /// Sorted indices into [`TargetAnalysis::changed_helpers`] reached by visible name.
    pub reached_helpers: Vec<usize>,
    /// Sorted indices into [`TargetAnalysis::removed_items`] reached by visible name.
    pub reached_removed: Vec<usize>,
    /// Normalized token text of the `#[test]` function item, for consumer-specific inspection.
    pub tokens: String,
}

impl Test {
    /// Fully qualified test name as `libtest` lists it (`a::b::test_name` or `test_name`).
    pub fn qualified_name(&self) -> String {
        if self.module.is_empty() {
            self.name.clone()
        } else {
            format!("{}::{}", self.module.join("::"), self.name)
        }
    }
}

/// A changed non-test item in an analysed test target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedHelper {
    pub item: ItemName,
    pub file: String,
    /// Whether the item is defined in one of the root modules supplied to
    /// [`ModuleTree::analyse_target`].
    pub in_root: bool,
    /// Whether the item belongs to a trait implementation (`impl Trait for Type`),
    /// which the compiler can call where no code names it.
    pub trait_impl: bool,
}

/// A named item present in the comparison base and absent from the current target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemovedItem {
    pub item: ItemName,
    pub file: String,
    /// Whether the item was defined in one of the root modules supplied to
    /// [`ModuleTree::analyse_target`].
    pub in_root: bool,
    /// Whether the item belonged to a trait implementation (`impl Trait for Type`).
    pub trait_impl: bool,
}

/// Something inside an analysed test target that name-based analysis cannot resolve
/// to individual tests.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Uncertain {
    /// The module changed outside its named items (such as an item-level macro call
    /// or glob import).
    OutsideNamedItems { file: String, module: Vec<String> },
    /// A `mod` declaration's attributes or visibility changed (such as `#[path]` or `#[cfg]`).
    ModuleDeclarationChanged { file: String, name: String },
    /// A `mod` declaration present in the comparison base was removed.
    ModuleDeclarationRemoved { file: String, name: String },
}

/// Result of analysing one Rust test target against a base revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetAnalysis {
    /// Every `#[test]` function in the target, in walk and source order.
    pub tests: Vec<Test>,
    /// Every changed non-test item in the target, in walk and item order.
    pub changed_helpers: Vec<ChangedHelper>,
    /// Every named item present in the base and absent from the current target.
    pub removed_items: Vec<RemovedItem>,
    /// Cases name-based analysis cannot resolve to tests, in walk order.
    pub uncertain: Vec<Uncertain>,
    /// Whole source files belonging to this target's walked module tree.
    pub test_files: BTreeSet<String>,
    /// Source files that hold one or more inline root modules of this target beside
    /// other code, mapped to the inline module paths within each file.
    pub mixed_files: BTreeMap<String, Vec<Vec<String>>>,
}

/// One non-test item difference between a module's current and base versions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemDiff {
    Added(ItemName),
    Changed(ItemName),
    Removed(ItemName),
}

/// Non-test changes in one [`Module`] compared with the base revision.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleDiff {
    /// Added and changed items in current source order, followed by removed items in
    /// base source order; `#[cfg(...)]` variants sharing one `(owner, name)` are
    /// grouped so each item is reported at most once.
    pub items: Vec<ItemDiff>,
    /// Whether non-test items outside named items (such as item macros or glob
    /// imports) differ from the base.
    pub rest_changed: bool,
    /// Whether any non-test `mod` declaration differs from the base.
    pub declarations_changed: bool,
    /// For file-root modules, whether the file's inner attributes (`#![...]`) differ
    /// from the base. Always `false` for inline modules.
    pub inner_attrs_changed: bool,
}

enum CachedCurrent {
    Missing,
    Unparsed(String),
    Parsed(syn::File),
}

enum CachedBase {
    Absent,
    Unparsed,
    Parsed(syn::File),
}

struct Unit {
    at: Module,
    root: bool,
    items: Items,
}

struct RemovedEntry {
    module: Vec<String>,
    file: String,
    name: String,
    item: ItemName,
    public: bool,
    root: bool,
    traited: bool,
}

/// Cached Rust parser, module-tree navigator, and target analyser over [`Sources`].
pub struct ModuleTree<'a> {
    sources: &'a dyn Sources,
    parsed: HashMap<String, CachedCurrent>,
    base_parsed: HashMap<String, CachedBase>,
}

impl<'a> ModuleTree<'a> {
    /// Creates an empty module tree backed by `sources`.
    pub fn new(sources: &'a dyn Sources) -> Self {
        Self {
            sources,
            parsed: HashMap::new(),
            base_parsed: HashMap::new(),
        }
    }

    fn ensure_current(&mut self, file: &str) -> Result<()> {
        if self.parsed.contains_key(file) {
            return Ok(());
        }
        let entry = match self.sources.current(file)? {
            None => CachedCurrent::Missing,
            Some(text) => match syn::parse_file(&text) {
                Ok(parsed) => CachedCurrent::Parsed(parsed),
                Err(err) => CachedCurrent::Unparsed(err.to_string()),
            },
        };
        self.parsed.insert(file.to_string(), entry);
        Ok(())
    }

    fn ensure_base(&mut self, file: &str) -> Result<()> {
        if self.base_parsed.contains_key(file) {
            return Ok(());
        }
        let entry = match self.sources.base(file)? {
            None => CachedBase::Absent,
            // A base that does not parse counts as absent: every item is new.
            Some(text) => match syn::parse_file(&text) {
                Ok(parsed) => CachedBase::Parsed(parsed),
                Err(_) => CachedBase::Unparsed,
            },
        };
        self.base_parsed.insert(file.to_string(), entry);
        Ok(())
    }

    fn parsed_base_file(&self, path: &str) -> Option<&syn::File> {
        match self.base_parsed.get(path) {
            Some(CachedBase::Parsed(file)) => Some(file),
            _ => None,
        }
    }

    /// Loads `module`'s parsed items, distinguishing absent files and parse failures
    /// from I/O errors returned by [`Sources::current`].
    pub fn load_module(&mut self, module: &Module) -> Result<LoadedModule<'_>> {
        self.ensure_current(&module.file)?;
        match &self.parsed[&module.file] {
            CachedCurrent::Missing => Ok(LoadedModule::Missing),
            CachedCurrent::Unparsed(_) => Ok(LoadedModule::Unparsed),
            CachedCurrent::Parsed(file) => match ast::inline_items(&file.items, &module.inline) {
                Some(items) => Ok(LoadedModule::Loaded(items)),
                None => Ok(LoadedModule::Unparsed),
            },
        }
    }

    /// Returns the already-parsed current [`syn::File`] for `path`, if loaded and valid.
    pub fn parsed_file(&self, path: &str) -> Option<&syn::File> {
        match self.parsed.get(path) {
            Some(CachedCurrent::Parsed(file)) => Some(file),
            _ => None,
        }
    }

    /// Ensures the base revision of `path` is loaded and cached, returning whether
    /// `path` existed at the base revision (even if it did not parse as Rust).
    pub fn load_base(&mut self, path: &str) -> Result<bool> {
        self.ensure_base(path)?;
        Ok(!matches!(self.base_parsed[path], CachedBase::Absent))
    }

    /// Returns the cached current [`syn::Item`] slice for `module`, if its file was
    /// already loaded and parsed.
    pub fn cached_items(&self, module: &Module) -> Option<&[syn::Item]> {
        self.parsed_file(&module.file)
            .and_then(|file| ast::inline_items(&file.items, &module.inline))
    }

    /// Returns the cached base [`syn::Item`] slice for `module`, if its base file was
    /// already loaded and parsed.
    pub fn cached_base_items(&self, module: &Module) -> Option<&[syn::Item]> {
        self.parsed_base_file(&module.file)
            .and_then(|file| ast::inline_items(&file.items, &module.inline))
    }

    /// Compares `module`'s non-`#[cfg(test)]` items against the base revision, caching
    /// both parsed files.
    ///
    /// A missing or unparseable base file counts as absent. If `module`'s current file
    /// is absent or unparseable, returns an empty [`ModuleDiff`].
    pub fn diff_non_test(&mut self, module: &Module) -> Result<ModuleDiff> {
        self.ensure_current(&module.file)?;
        let Some(now_file) = self.parsed_file(&module.file) else {
            return Ok(ModuleDiff::default());
        };
        let now_items = ast::inline_items(&now_file.items, &module.inline).unwrap_or(&[]);
        let now = ast::collect(&ast::non_test_items(now_items));
        let now_inner_attrs = if module.is_file_root() {
            ast::attributes_text(&now_file.attrs)
        } else {
            String::new()
        };

        self.ensure_base(&module.file)?;
        let base_file = self.parsed_base_file(&module.file);
        let was_items = base_file
            .and_then(|file| ast::inline_items(&file.items, &module.inline))
            .unwrap_or(&[]);
        let was = ast::collect(&ast::non_test_items(was_items));
        let was_inner_attrs = if module.is_file_root() {
            base_file
                .map(|file| ast::attributes_text(&file.attrs))
                .unwrap_or_default()
        } else {
            String::new()
        };

        let before = tokens_by_key(&was);
        let after = tokens_by_key(&now);
        let mut reported = HashSet::new();
        let mut items = Vec::new();
        for s in &now.symbols {
            let key = (&s.owner, s.name.as_str());
            if !reported.insert(key) {
                continue;
            }
            match before.get(&key) {
                None => items.push(ItemDiff::Added(s.item_name())),
                Some(tokens) if *tokens != after[&key] => {
                    items.push(ItemDiff::Changed(s.item_name()));
                }
                Some(_) => {}
            }
        }
        for s in &was.symbols {
            let key = (&s.owner, s.name.as_str());
            if !after.contains_key(&key) && reported.insert(key) {
                items.push(ItemDiff::Removed(s.item_name()));
            }
        }

        Ok(ModuleDiff {
            items,
            rest_changed: now.rest != was.rest,
            declarations_changed: now.declarations != was.declarations,
            inner_attrs_changed: module.is_file_root() && now_inner_attrs != was_inner_attrs,
        })
    }

    fn strict_items(&self, module: &Module) -> Result<&[syn::Item]> {
        let file = match &self.parsed[&module.file] {
            CachedCurrent::Missing => {
                bail!("{} is declared as a module but does not exist", module.file);
            }
            CachedCurrent::Unparsed(err) => {
                bail!("parsing {}: {err}", module.file);
            }
            CachedCurrent::Parsed(file) => file,
        };
        ast::inline_items(&file.items, &module.inline).with_context(|| {
            format!(
                "{} has no inline module {}",
                module.file,
                module.inline.join("::")
            )
        })
    }

    /// Resolves every `mod` declaration inside `module`, returning `module: None` for
    /// out-of-line declarations whose file (including `#[path = "..."]`) does not exist.
    pub fn children(&mut self, module: &Module) -> Result<Vec<ChildModule>> {
        self.ensure_current(&module.file)?;
        let items = self.strict_items(module)?;
        let mut children = Vec::new();
        for item in items {
            let syn::Item::Mod(declared) = item else {
                continue;
            };
            let resolved = resolve_child(self.sources, module, declared)?;
            children.push(ChildModule {
                name: declared.ident.to_string(),
                cfg_test: ast::is_cfg_test(&declared.attrs),
                module: resolved,
            });
        }
        Ok(children)
    }

    /// Reports whether `file` changed outside the given inline `mod` paths between
    /// current and base sources.
    ///
    /// Reuses already-parsed files cached in this tree when available, and returns an
    /// error if either version of `file` fails to parse as Rust.
    pub fn outside_changed(&self, file: &str, inline_mods: &[Vec<String>]) -> Result<bool> {
        let now = match self.parsed.get(file) {
            Some(CachedCurrent::Parsed(parsed)) => ast::outside_file_text(parsed, inline_mods),
            Some(CachedCurrent::Missing) => String::new(),
            _ => ast::outside_text(self.sources.current(file)?, inline_mods)?,
        };
        let was = match self.base_parsed.get(file) {
            Some(CachedBase::Parsed(parsed)) => ast::outside_file_text(parsed, inline_mods),
            Some(CachedBase::Absent) => String::new(),
            _ => ast::outside_text(self.sources.base(file)?, inline_mods)?,
        };
        Ok(now != was)
    }

    /// Walks each root module and its entire descendant tree, compares every changed
    /// file against the base revision, and computes changed-helper and removed-item
    /// reachability for every `#[test]` function in the target.
    ///
    /// Fails if a root module or any declared child module's file (including a
    /// `#[path = "..."]` target) is missing or fails to parse.
    pub fn analyse_target(
        &mut self,
        roots: &[Module],
        changed_paths: &BTreeSet<&str>,
    ) -> Result<TargetAnalysis> {
        let mut units = Vec::new();
        let mut mixed_files: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
        for root in roots {
            if !root.is_file_root() {
                mixed_files
                    .entry(root.file.clone())
                    .or_default()
                    .push(root.inline.clone());
            }
            self.collect_unit(root, true, &mut units)?;
        }
        for mods in mixed_files.values_mut() {
            mods.sort();
            mods.dedup();
        }
        let mut test_files = BTreeSet::new();
        for unit in &units {
            if unit.at.is_file_root() {
                test_files.insert(unit.at.file.clone());
            }
        }

        let mut changed: HashMap<ItemId, TestChange> = HashMap::new();
        let mut removed: Vec<RemovedEntry> = Vec::new();
        let mut uncertain: Vec<Uncertain> = Vec::new();

        for (u, unit) in units.iter().enumerate() {
            if !changed_paths.contains(unit.at.file.as_str()) {
                continue;
            }
            self.ensure_base(&unit.at.file)?;
            let base_items = self
                .parsed_base_file(&unit.at.file)
                .and_then(|file| ast::inline_items(&file.items, &unit.at.inline))
                .unwrap_or(&[]);
            let base = ast::collect(base_items);
            let base_symbols: HashMap<(&Option<Owner>, &str), &Symbol> = base
                .symbols
                .iter()
                .map(|s| ((&s.owner, s.name.as_str()), s))
                .collect();
            let mut current = HashSet::new();
            for (i, s) in unit.items.symbols.iter().enumerate() {
                current.insert((&s.owner, s.name.as_str()));
                match base_symbols.get(&(&s.owner, s.name.as_str())) {
                    None => {
                        changed.insert((u, i), TestChange::New);
                    }
                    Some(b) if b.tokens != s.tokens => {
                        changed.insert((u, i), TestChange::Body);
                    }
                    Some(_) => {}
                }
            }
            for s in &base.symbols {
                if !current.contains(&(&s.owner, s.name.as_str())) {
                    removed.push(RemovedEntry {
                        module: unit.at.module.clone(),
                        file: unit.at.file.clone(),
                        name: s.name.clone(),
                        item: s.item_name(),
                        public: s.public,
                        root: unit.root,
                        traited: s.traited,
                    });
                }
            }
            if base.rest != unit.items.rest {
                uncertain.push(Uncertain::OutsideNamedItems {
                    file: unit.at.file.clone(),
                    module: unit.at.module.clone(),
                });
            }
            for (name, declaration) in &unit.items.declarations {
                if base
                    .declarations
                    .get(name)
                    .is_some_and(|before| before != declaration)
                {
                    uncertain.push(Uncertain::ModuleDeclarationChanged {
                        file: unit.at.file.clone(),
                        name: name.clone(),
                    });
                }
            }
            for name in base.declarations.keys() {
                if !unit.items.declarations.contains_key(name) {
                    uncertain.push(Uncertain::ModuleDeclarationRemoved {
                        file: unit.at.file.clone(),
                        name: name.clone(),
                    });
                }
            }
        }

        let mut helper_ids: Vec<ItemId> = changed
            .keys()
            .copied()
            .filter(|&(u, i)| !units[u].items.symbols[i].test)
            .collect();
        helper_ids.sort();
        let helper_index: HashMap<ItemId, usize> = helper_ids
            .iter()
            .enumerate()
            .map(|(idx, &id)| (id, idx))
            .collect();
        let changed_helpers: Vec<ChangedHelper> = helper_ids
            .iter()
            .map(|&(u, i)| {
                let s = &units[u].items.symbols[i];
                ChangedHelper {
                    item: s.item_name(),
                    file: units[u].at.file.clone(),
                    in_root: units[u].root,
                    trait_impl: s.traited,
                }
            })
            .collect();

        let references = (!changed_helpers.is_empty() || !removed.is_empty()).then(|| {
            ReferenceIndex::new(units.iter().enumerate().flat_map(|(u, unit)| {
                unit.items
                    .symbols
                    .iter()
                    .enumerate()
                    .map(move |(i, symbol)| ((u, i), symbol.name.as_str()))
            }))
        });

        let mut tests = Vec::new();
        for (u, unit) in units.iter().enumerate() {
            for (i, s) in unit.items.symbols.iter().enumerate() {
                if !(s.test && s.owner.is_none()) {
                    continue;
                }
                let (reached_helpers, reached_removed) = match &references {
                    Some(index) => {
                        let lookup = |at: ItemId| {
                            let symbol = &units[at.0].items.symbols[at.1];
                            Item {
                                module: &units[at.0].at.module,
                                names: &symbol.names,
                                public: symbol.public,
                                changed_helper: changed.contains_key(&at) && !symbol.test,
                            }
                        };
                        let removed_iter = removed.iter().map(|entry| Removed {
                            name: &entry.name,
                            module: &entry.module,
                            public: entry.public,
                        });
                        let Reached {
                            changed_helpers: reached,
                            removed_items: gone,
                        } = index.reached((u, i), lookup, removed_iter);
                        (
                            reached.into_iter().map(|id| helper_index[&id]).collect(),
                            gone.into_iter().collect(),
                        )
                    }
                    None => (Vec::new(), Vec::new()),
                };
                tests.push(Test {
                    module: unit.at.module.clone(),
                    name: s.name.clone(),
                    ignored: s.ignored,
                    change: changed.get(&(u, i)).copied(),
                    reached_helpers,
                    reached_removed,
                    tokens: s.tokens.clone(),
                });
            }
        }

        let removed_items = removed
            .into_iter()
            .map(|entry| RemovedItem {
                item: entry.item,
                file: entry.file,
                in_root: entry.root,
                trait_impl: entry.traited,
            })
            .collect();

        Ok(TargetAnalysis {
            tests,
            changed_helpers,
            removed_items,
            uncertain,
            test_files,
            mixed_files,
        })
    }

    fn collect_unit(&mut self, at: &Module, root: bool, units: &mut Vec<Unit>) -> Result<()> {
        self.ensure_current(&at.file)?;
        let (collected, children) = {
            let items = self.strict_items(at)?;
            let collected = ast::collect(items);
            let mut children = Vec::new();
            for item in items {
                let syn::Item::Mod(declared) = item else {
                    continue;
                };
                let Some(child) = resolve_child(self.sources, at, declared)? else {
                    bail!(
                        "cannot find the file of module `{}` declared in {}",
                        declared.ident,
                        at.file
                    );
                };
                children.push(child);
            }
            (collected, children)
        };
        units.push(Unit {
            at: at.clone(),
            root,
            items: collected,
        });
        for child in children {
            self.collect_unit(&child, false, units)?;
        }
        Ok(())
    }
}

fn resolve_child(
    sources: &dyn Sources,
    at: &Module,
    declared: &syn::ItemMod,
) -> Result<Option<Module>> {
    let name = declared.ident.to_string();
    if declared.content.is_some() {
        return Ok(Some(at.inline_child(&name)));
    }
    let parent = Path::new(&at.file).parent().unwrap_or(Path::new(""));
    let mut directory = if at.mod_rs {
        parent.to_path_buf()
    } else {
        parent.join(Path::new(&at.file).file_stem().unwrap_or_default())
    };
    for m in &at.inline {
        directory = directory.join(m);
    }
    if let Some(path) = ast::path_attribute(&declared.attrs) {
        // Outside inline modules a `#[path]` is relative to the declaring file's directory.
        let base = if at.inline.is_empty() {
            parent.to_path_buf()
        } else {
            directory
        };
        let resolved = ast::normalize(&base.join(path));
        if sources.current(&resolved)?.is_some() {
            return Ok(Some(at.file_child(&name, resolved, true)));
        }
        return Ok(None);
    }
    let flat = ast::slash(&directory.join(format!("{name}.rs")));
    if sources.current(&flat)?.is_some() {
        return Ok(Some(at.file_child(&name, flat, false)));
    }
    let nested = ast::slash(&directory.join(&name).join("mod.rs"));
    if sources.current(&nested)?.is_some() {
        return Ok(Some(at.file_child(&name, nested, true)));
    }
    Ok(None)
}

fn tokens_by_key(items: &Items) -> HashMap<(&Option<Owner>, &str), Vec<&str>> {
    let mut out: HashMap<(&Option<Owner>, &str), Vec<&str>> = HashMap::new();
    for s in &items.symbols {
        out.entry((&s.owner, s.name.as_str()))
            .or_default()
            .push(&s.tokens);
    }
    for tokens in out.values_mut() {
        tokens.sort_unstable();
    }
    out
}

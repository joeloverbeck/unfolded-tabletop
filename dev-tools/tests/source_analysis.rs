use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use unfolded_dev_tools::source_analysis::{
    ChangedHelper, GitSources, ItemDiff, ItemName, LoadedModule, Module, ModuleDiff, ModuleTree,
    RemovedItem, Sources, TestChange, Uncertain, non_test_items,
};

#[derive(Default)]
struct MemorySources {
    current: HashMap<String, String>,
    base: HashMap<String, String>,
}

impl MemorySources {
    fn both(mut self, path: &str, text: &str) -> Self {
        self.current.insert(path.into(), text.into());
        self.base.insert(path.into(), text.into());
        self
    }

    fn now(mut self, path: &str, text: &str) -> Self {
        self.current.insert(path.into(), text.into());
        self
    }

    fn was(mut self, path: &str, text: &str) -> Self {
        self.base.insert(path.into(), text.into());
        self
    }
}

impl Sources for MemorySources {
    fn current(&self, path: &str) -> Result<Option<String>> {
        Ok(self.current.get(path).cloned())
    }

    fn base(&self, path: &str) -> Result<Option<String>> {
        Ok(self.base.get(path).cloned())
    }

    fn present(&self, path: &str) -> Result<bool> {
        Ok(self.current.contains_key(path))
    }

    fn differs(&self, path: &str) -> Result<bool> {
        Ok(self.current.get(path) != self.base.get(path))
    }
}

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=Checks",
            "-c",
            "user.email=checks@example.invalid",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

#[test]
fn git_sources_distinguish_added_path_from_invalid_base_and_check_presence() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tracked = "fn tracked() {}\n";
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\xff\xfe";
    std::fs::write(root.join("tracked.rs"), tracked).unwrap();
    std::fs::write(root.join("image.png"), png).unwrap();
    std::fs::write(root.join("deleted.png"), png).unwrap();
    std::fs::write(root.join("became_dir"), b"file").unwrap();
    symlink("missing-target", root.join("dangling_link")).unwrap();

    git(root, &["init", "-q"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "base"]);

    std::fs::write(root.join("added.rs"), "fn added() {}\n").unwrap();
    std::fs::write(root.join("image.png"), [png, b"\x80"].concat()).unwrap();
    std::fs::remove_file(root.join("deleted.png")).unwrap();
    std::fs::remove_file(root.join("became_dir")).unwrap();
    std::fs::create_dir(root.join("became_dir")).unwrap();

    let sources = GitSources::new(root, "HEAD");
    assert_eq!(
        sources.current("tracked.rs").unwrap().as_deref(),
        Some(tracked)
    );
    assert_eq!(sources.current("missing.rs").unwrap(), None);
    assert_eq!(
        sources.base("tracked.rs").unwrap().as_deref(),
        Some(tracked)
    );
    assert_eq!(sources.base("added.rs").unwrap(), None);
    assert!(!sources.differs("tracked.rs").unwrap());
    assert!(sources.differs("added.rs").unwrap());
    assert!(sources.differs("image.png").unwrap());
    assert!(sources.differs("deleted.png").unwrap());
    assert!(sources.present("image.png").unwrap());
    assert!(sources.present("dangling_link").unwrap());
    assert!(!sources.present("deleted.png").unwrap());
    assert!(!sources.present("became_dir").unwrap());

    let invalid = GitSources::new(root, "does-not-resolve");
    assert!(invalid.base("added.rs").is_err());
    assert!(invalid.differs("added.rs").is_err());
}

#[test]
fn module_tree_resolves_path_with_parent_dir_flat_nested_inline_and_missing_path() {
    let sources = MemorySources::default()
        .both(
            "src/lib.rs",
            r#"
mod flat;
mod nested;
#[path = "../tests/support/shared.rs"]
mod shared;
#[path = "../tests/support/missing.rs"]
mod missing_path;
mod missing_plain;
#[cfg(test)]
mod inline_tests {
    #[path = "../shared_inline.rs"]
    mod from_inline;
    mod deep {
        pub fn marker() {}
    }
}
"#,
        )
        .both("src/flat.rs", "mod leaf;")
        .both("src/flat/leaf.rs", "pub fn leaf() {}")
        .both("src/nested/mod.rs", "mod beside;")
        .both("src/nested/beside.rs", "pub fn beside() {}")
        .both("tests/support/shared.rs", "pub fn shared() {}")
        .both("src/shared_inline.rs", "pub fn from_inline() {}");

    let mut tree = ModuleTree::new(&sources);
    let root = Module::root("src/lib.rs");
    let children = tree.children(&root).unwrap();

    let by_name: HashMap<_, _> = children
        .into_iter()
        .map(|child| (child.name.clone(), child))
        .collect();

    let flat = by_name["flat"].module.as_ref().unwrap();
    assert_eq!(flat.file(), "src/flat.rs");
    assert_eq!(flat.path(), ["flat"]);
    assert!(flat.is_file_root());
    assert!(!by_name["flat"].cfg_test);

    let flat_children = tree.children(flat).unwrap();
    assert_eq!(flat_children.len(), 1);
    assert_eq!(
        flat_children[0].module.as_ref().unwrap().file(),
        "src/flat/leaf.rs"
    );

    let nested = by_name["nested"].module.as_ref().unwrap();
    assert_eq!(nested.file(), "src/nested/mod.rs");
    let nested_children = tree.children(nested).unwrap();
    assert_eq!(
        nested_children[0].module.as_ref().unwrap().file(),
        "src/nested/beside.rs"
    );

    let shared = by_name["shared"].module.as_ref().unwrap();
    assert_eq!(shared.file(), "tests/support/shared.rs");
    assert_eq!(
        shared.resolve_file_relative("../data.txt"),
        "tests/data.txt"
    );

    assert!(by_name["missing_path"].module.is_none());
    assert!(by_name["missing_plain"].module.is_none());

    assert!(by_name["inline_tests"].cfg_test);
    let inline = by_name["inline_tests"].module.as_ref().unwrap();
    assert_eq!(inline.file(), "src/lib.rs");
    assert_eq!(inline.inline(), ["inline_tests"]);
    assert!(!inline.is_file_root());

    let inline_children = tree.children(inline).unwrap();
    let inline_by_name: HashMap<_, _> = inline_children
        .into_iter()
        .map(|child| (child.name.clone(), child))
        .collect();
    assert_eq!(
        inline_by_name["from_inline"]
            .module
            .as_ref()
            .unwrap()
            .file(),
        "src/shared_inline.rs"
    );
    let deep = inline_by_name["deep"].module.as_ref().unwrap();
    assert_eq!(deep.file(), "src/lib.rs");
    assert_eq!(deep.inline(), ["inline_tests", "deep"]);
    assert_eq!(deep.path(), ["inline_tests", "deep"]);
    assert_eq!(deep.display_path(), "inline_tests::deep");
}

#[test]
fn load_module_distinguishes_missing_unparsed_and_loaded_and_checks_outside_changes() {
    let base_table = r#"
pub fn game_code() -> u8 { 1 }
#[cfg(test)]
mod tests {
    #[test]
    fn checks() { assert_eq!(super::game_code(), 1); }
}
"#;
    let test_only_edit = base_table.replace("1);", "1 + 0);");
    let game_code_edit = base_table.replace("u8 { 1 }", "u8 { 2 }");

    let sources = MemorySources::default()
        .was("src/test_only.rs", base_table)
        .now("src/test_only.rs", &test_only_edit)
        .was("src/game_edit.rs", base_table)
        .now("src/game_edit.rs", &game_code_edit)
        .now("src/broken.rs", "fn broken( {");

    let mut tree = ModuleTree::new(&sources);
    assert!(matches!(
        tree.load_module(&Module::root("src/absent.rs")).unwrap(),
        LoadedModule::Missing
    ));
    assert!(matches!(
        tree.load_module(&Module::root("src/broken.rs")).unwrap(),
        LoadedModule::Unparsed
    ));
    assert!(matches!(
        tree.load_module(&Module::root("src/test_only.rs")).unwrap(),
        LoadedModule::Loaded(items) if items.len() == 2
    ));
    assert!(tree.parsed_file("src/test_only.rs").is_some());
    assert!(tree.parsed_file("src/broken.rs").is_none());

    let mods = vec![vec!["tests".to_string()]];
    assert!(!tree.outside_changed("src/test_only.rs", &mods).unwrap());
    assert!(tree.outside_changed("src/game_edit.rs", &mods).unwrap());
}

#[test]
fn analyse_target_follows_visible_helpers_through_cycles_and_preserves_removed_identities() {
    // Exercises every visibility, cycle, and removed-item invariant formerly tested in
    // `helper_reachability.rs`, now through Rust source analysis of one test target.
    let base = r#"
mod test_module {
    fn relay() {
        helper();
        deleted();
        other_test();
    }
    fn helper() {
        relay();
        test();
    }
    fn deleted() {}
    #[test]
    fn other_test() {}
    mod nested {
        #[test]
        fn test() {
            super::relay();
        }
    }
}
mod sibling {
    fn helper() {}
    fn deleted() {}
}
mod other_sibling {
    pub fn helper() {}
    pub fn deleted() {}
}
"#;
    let current = r#"
mod test_module {
    fn relay() {
        helper();
        deleted();
        other_test();
    }
    fn helper() {
        relay();
        test();
        let _ = 1;
    }
    #[test]
    fn other_test() {}
    mod nested {
        #[test]
        fn test() {
            super::relay();
        }
    }
}
mod sibling {
    fn helper() { let _ = 2; }
}
mod other_sibling {
    pub fn helper() { let _ = 3; }
}
"#;
    let sources = MemorySources::default()
        .was("tests/suite.rs", base)
        .now("tests/suite.rs", current);
    let mut tree = ModuleTree::new(&sources);
    let changed = BTreeSet::from(["tests/suite.rs"]);
    let analysis = tree
        .analyse_target(&[Module::root("tests/suite.rs")], &changed)
        .unwrap();

    // Three changed helpers exist: private `test_module::helper`, private `sibling::helper`,
    // and public `other_sibling::helper`.
    assert_eq!(analysis.changed_helpers.len(), 3);
    assert!(analysis.changed_helpers.iter().all(|h| {
        h.item == ItemName::Module("helper".into())
            && h.file == "tests/suite.rs"
            && !h.in_root
            && !h.trait_impl
    }));

    // Three removed items exist: `test_module::deleted` (private), `sibling::deleted` (private),
    // and `other_sibling::deleted` (public).
    assert_eq!(analysis.removed_items.len(), 3);

    let test = analysis
        .tests
        .iter()
        .find(|t| t.qualified_name() == "test_module::nested::test")
        .unwrap();
    assert_eq!(test.change, None);
    // Reaches `test_module::helper` (index 0, ancestor private) and `other_sibling::helper`
    // (index 2, public), NOT `sibling::helper` (index 1, private in sibling).
    assert_eq!(test.reached_helpers, vec![0, 2]);
    // Reaches `test_module::deleted` (index 0, ancestor private) and `other_sibling::deleted`
    // (index 2, public), NOT `sibling::deleted` (index 1, private in sibling).
    assert_eq!(test.reached_removed, vec![0, 2]);

    let other = analysis
        .tests
        .iter()
        .find(|t| t.qualified_name() == "test_module::other_test")
        .unwrap();
    assert!(other.reached_helpers.is_empty());
    assert!(other.reached_removed.is_empty());
}

#[test]
fn analyse_target_handles_use_leaves_impl_trait_items_declarations_and_unparseable_base() {
    let base_root = r#"
mod helpers;
mod removed_mod;
mod changed_decl;
use crate::pkg::{self, alpha as renamed, group::{beta, gamma}};
use ::external::plain;

struct Boxed;
impl Boxed {
    pub fn work(&self) -> u8 { 1 }
}
impl Drop for Boxed {
    fn drop(&mut self) {}
}

#[test]
#[ignore]
fn uses_renamed() { renamed(); }

#[test]
fn uses_self_and_group() { pkg(); beta(); }

#[test]
fn uses_impl() { let b = Boxed; b.work(); }

#[test]
fn unchanged_body() { plain(); }

#[test]
fn edited_body() { let _ = 1; }
"#;
    let current_root = r#"
mod helpers;
#[cfg(unix)]
mod changed_decl;
use crate::other::pkg::{self, alpha2 as renamed, group::{beta, gamma}};
use ::external::plain;
use crate::wild::*;

struct Boxed;
#[allow(dead_code)]
impl Boxed {
    pub fn work(&self) -> u8 { 1 }
}
impl Drop for Boxed {
    fn drop(&mut self) { let _ = 1; }
}

#[test]
#[ignore]
fn uses_renamed() { renamed(); }

#[test]
fn uses_self_and_group() { pkg(); beta(); }

#[test]
fn uses_impl() { let b = Boxed; b.work(); }

#[test]
fn unchanged_body() { plain(); }

#[test]
fn edited_body() { let _ = 2; }

#[test]
fn added_test() {}
"#;

    let sources = MemorySources::default()
        .was("tests/root.rs", base_root)
        .now("tests/root.rs", current_root)
        .was("tests/helpers.rs", "not valid rust {{{")
        .now(
            "tests/helpers.rs",
            "pub fn from_unparseable_base() {}\n#[test]\nfn helper_test() {}",
        )
        .both("tests/changed_decl.rs", "pub fn decl() {}");

    let mut tree = ModuleTree::new(&sources);
    let changed = BTreeSet::from(["tests/root.rs", "tests/helpers.rs"]);
    let analysis = tree
        .analyse_target(&[Module::root("tests/root.rs")], &changed)
        .unwrap();

    // Glob import added -> OutsideNamedItems; changed_decl attrs changed; removed_mod removed.
    assert_eq!(
        analysis.uncertain,
        vec![
            Uncertain::OutsideNamedItems {
                file: "tests/root.rs".into(),
                module: vec![],
            },
            Uncertain::ModuleDeclarationChanged {
                file: "tests/root.rs".into(),
                name: "changed_decl".into(),
            },
            Uncertain::ModuleDeclarationRemoved {
                file: "tests/root.rs".into(),
                name: "removed_mod".into(),
            },
        ]
    );

    // Changed helpers in root: `import pkg` (`self` leaf), `import renamed` (rename leaf),
    // `import beta` & `import gamma` (group leaves), `work` in `impl Boxed` (header
    // changed -> propagates to method, in_root), `drop` in `impl Drop for Boxed` (trait_impl,
    // in_root); plus `from_unparseable_base` in helpers.rs (unparseable base -> new, !in_root).
    assert_eq!(
        analysis.changed_helpers,
        vec![
            ChangedHelper {
                item: ItemName::Import("pkg".into()),
                file: "tests/root.rs".into(),
                in_root: true,
                trait_impl: false,
            },
            ChangedHelper {
                item: ItemName::Import("renamed".into()),
                file: "tests/root.rs".into(),
                in_root: true,
                trait_impl: false,
            },
            ChangedHelper {
                item: ItemName::Import("beta".into()),
                file: "tests/root.rs".into(),
                in_root: true,
                trait_impl: false,
            },
            ChangedHelper {
                item: ItemName::Import("gamma".into()),
                file: "tests/root.rs".into(),
                in_root: true,
                trait_impl: false,
            },
            ChangedHelper {
                item: ItemName::Impl {
                    owner: "impl Boxed".into(),
                    name: "work".into(),
                },
                file: "tests/root.rs".into(),
                in_root: true,
                trait_impl: false,
            },
            ChangedHelper {
                item: ItemName::Impl {
                    owner: "impl Drop for Boxed".into(),
                    name: "drop".into(),
                },
                file: "tests/root.rs".into(),
                in_root: true,
                trait_impl: true,
            },
            ChangedHelper {
                item: ItemName::Module("from_unparseable_base".into()),
                file: "tests/helpers.rs".into(),
                in_root: false,
                trait_impl: false,
            },
        ]
    );

    let test_by_name: HashMap<_, _> = analysis
        .tests
        .iter()
        .map(|t| (t.qualified_name(), t))
        .collect();

    assert!(test_by_name["uses_renamed"].ignored);
    // `uses_renamed` names `renamed`, whose path `crate::other::pkg::alpha2 as renamed`
    // also names `pkg`, so it transitively reaches both `import pkg` (0) and `import renamed` (1).
    assert_eq!(test_by_name["uses_renamed"].reached_helpers, vec![0, 1]);
    assert_eq!(
        test_by_name["uses_self_and_group"].reached_helpers,
        vec![0, 2]
    );
    assert_eq!(test_by_name["uses_impl"].reached_helpers, vec![4]);
    assert!(test_by_name["unchanged_body"].reached_helpers.is_empty());
    assert_eq!(test_by_name["unchanged_body"].change, None);
    assert_eq!(test_by_name["edited_body"].change, Some(TestChange::Body));
    assert_eq!(test_by_name["added_test"].change, Some(TestChange::New));
    assert_eq!(
        test_by_name["helpers::helper_test"].change,
        Some(TestChange::New)
    );
    assert_eq!(
        analysis.test_files,
        BTreeSet::from([
            "tests/changed_decl.rs".into(),
            "tests/helpers.rs".into(),
            "tests/root.rs".into(),
        ])
    );
    assert!(analysis.mixed_files.is_empty());
}

#[test]
fn analyse_target_records_mixed_files_removed_trait_items_and_errors_on_missing_path_mod() {
    let base_lib = r#"
pub fn prod() {}
#[cfg(test)]
mod tests {
    mod extra;
    struct S;
    trait Marker { fn mark(&self); }
    impl Marker for S { fn mark(&self) {} }
    #[test]
    fn t() { extra::go(); }
}
"#;
    let current_lib = r#"
pub fn prod() {}
#[cfg(test)]
mod tests {
    mod extra;
    struct S;
    trait Marker { fn mark(&self); }
    #[test]
    fn t() { extra::go(); }
}
"#;
    let sources = MemorySources::default()
        .was("src/lib.rs", base_lib)
        .now("src/lib.rs", current_lib)
        .both("src/tests/extra.rs", "pub fn go() {}");

    let mut tree = ModuleTree::new(&sources);
    let test_root = tree
        .children(&Module::root("src/lib.rs"))
        .unwrap()
        .into_iter()
        .find(|c| c.cfg_test)
        .unwrap()
        .module
        .unwrap();
    let changed = BTreeSet::from(["src/lib.rs"]);
    let analysis = tree.analyse_target(&[test_root], &changed).unwrap();

    assert_eq!(
        analysis.removed_items,
        vec![RemovedItem {
            item: ItemName::Impl {
                owner: "impl Marker for S".into(),
                name: "mark".into(),
            },
            file: "src/lib.rs".into(),
            in_root: true,
            trait_impl: true,
        }]
    );
    assert_eq!(
        analysis.test_files,
        BTreeSet::from(["src/tests/extra.rs".to_string()])
    );
    assert_eq!(
        analysis.mixed_files,
        BTreeMap::from([("src/lib.rs".to_string(), vec![vec!["tests".to_string()]])])
    );

    // A `#[path]` pointing to a missing file inside an analysed target returns an error.
    let missing = MemorySources::default().now(
        "tests/broken.rs",
        "#[path = \"does_not_exist.rs\"]\nmod absent;\n",
    );
    let mut missing_tree = ModuleTree::new(&missing);
    let err = missing_tree
        .analyse_target(&[Module::root("tests/broken.rs")], &BTreeSet::new())
        .unwrap_err();
    assert!(
        err.to_string().contains("absent") && err.to_string().contains("tests/broken.rs"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn diff_non_test_strips_cfg_test_groups_cfg_variants_and_exposes_cached_items() {
    let base = r#"
#![allow(dead_code)]

mod child;

#[cfg(unix)]
pub fn platform() -> u8 { 1 }
#[cfg(not(unix))]
pub fn platform() -> u8 { 2 }

pub fn kept_unchanged() -> u8 { 10 }
pub fn will_change() -> u8 { 1 }
pub fn will_remove() -> u8 { 2 }

pub struct Thing;
impl Thing {
    pub fn live(&self) -> u8 { 1 }
    #[cfg(test)]
    pub fn test_only_method(&self) -> u8 { 1 }
    #[cfg(any(test, feature = "extra"))]
    pub fn cfg_any_method(&self) -> u8 { 1 }
}

#[cfg(test)]
fn only_for_tests() -> u8 { 1 }
"#;
    let only_test_and_comment_edit = r#"
#![allow(dead_code)]

mod child;

// Reordered cfg variants and edited only #[cfg(test)] code.
#[cfg(not(unix))]
pub fn platform() -> u8 { 2 }
#[cfg(unix)]
pub fn platform() -> u8 { 1 }

pub fn kept_unchanged() -> u8 { 10 }
pub fn will_change() -> u8 { 1 }
pub fn will_remove() -> u8 { 2 }

pub struct Thing;
impl Thing {
    pub fn live(&self) -> u8 { 1 }
    #[cfg(test)]
    pub fn test_only_method(&self) -> u8 { 99 }
    #[cfg(any(test, feature = "extra"))]
    pub fn cfg_any_method(&self) -> u8 { 1 }
}

#[cfg(test)]
fn only_for_tests() -> u8 { 99 }
"#;
    let prod_edit = r#"
#![allow(dead_code, unused)]

#[cfg(unix)]
mod child;
use crate::wild::*;

#[cfg(unix)]
pub fn platform() -> u8 { 3 }
#[cfg(not(unix))]
pub fn platform() -> u8 { 2 }

pub fn kept_unchanged() -> u8 { 10 }
pub fn added_fn() -> u8 { 5 }
pub fn will_change() -> u8 { 2 }

pub struct Thing;
impl Thing {
    pub fn live(&self) -> u8 { 1 }
    #[cfg(any(test, feature = "extra"))]
    pub fn cfg_any_method(&self) -> u8 { 2 }
}
"#;

    let sources = MemorySources::default()
        .was("src/quiet.rs", base)
        .now("src/quiet.rs", only_test_and_comment_edit)
        .was("src/changed.rs", base)
        .now("src/changed.rs", prod_edit)
        .now("src/brand_new.rs", "pub fn fresh() {}");

    let mut tree = ModuleTree::new(&sources);
    assert!(tree.load_base("src/quiet.rs").unwrap());
    assert!(!tree.load_base("src/brand_new.rs").unwrap());

    let quiet = Module::root("src/quiet.rs");
    let quiet_diff = tree.diff_non_test(&quiet).unwrap();
    assert_eq!(
        quiet_diff,
        ModuleDiff {
            items: vec![],
            rest_changed: false,
            declarations_changed: false,
            inner_attrs_changed: false,
        }
    );

    let changed = Module::root("src/changed.rs");
    let prod_diff = tree.diff_non_test(&changed).unwrap();
    assert_eq!(
        prod_diff,
        ModuleDiff {
            items: vec![
                ItemDiff::Changed(ItemName::Module("platform".into())),
                ItemDiff::Added(ItemName::Module("added_fn".into())),
                ItemDiff::Changed(ItemName::Module("will_change".into())),
                ItemDiff::Changed(ItemName::Impl {
                    owner: "impl Thing".into(),
                    name: "cfg_any_method".into(),
                }),
                ItemDiff::Removed(ItemName::Module("will_remove".into())),
            ],
            rest_changed: true,
            declarations_changed: true,
            inner_attrs_changed: true,
        }
    );

    // Both current and base items are cached and borrowable together after `diff_non_test`.
    let now_items = tree.cached_items(&quiet).unwrap();
    let was_items = tree.cached_base_items(&quiet).unwrap();
    let stripped = non_test_items(now_items);
    assert_eq!(stripped.len(), 8);
    assert_eq!(non_test_items(was_items).len(), 8);
    let impl_items = stripped
        .iter()
        .find_map(|item| match item {
            syn::Item::Impl(block) => Some(block.items.len()),
            _ => None,
        })
        .unwrap();
    assert_eq!(impl_items, 2);
}

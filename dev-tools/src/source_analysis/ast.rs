use super::ItemName;
use anyhow::Result;
use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use std::collections::{BTreeMap, HashSet};
use std::path::{Component, Path, PathBuf};

/// What holds an item other than its module.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Owner {
    Impl(String),
    Use,
}

/// One named item, impl member, or imported leaf extracted from a module's AST.
pub(super) struct Symbol {
    pub(super) name: String,
    pub(super) owner: Option<Owner>,
    pub(super) tokens: String,
    pub(super) public: bool,
    pub(super) traited: bool,
    pub(super) test: bool,
    pub(super) ignored: bool,
    pub(super) names: HashSet<String>,
}

impl Symbol {
    fn new(name: String, tokens: &TokenStream, public: bool, attrs: &[syn::Attribute]) -> Self {
        let mut names = HashSet::new();
        identifiers(tokens.clone(), &mut names);
        Self {
            name,
            owner: None,
            tokens: tokens.to_string(),
            public,
            traited: false,
            test: has_attribute(attrs, "test"),
            ignored: has_attribute(attrs, "ignore"),
            names,
        }
    }

    pub(super) fn item_name(&self) -> ItemName {
        match &self.owner {
            None => ItemName::Module(self.name.clone()),
            Some(Owner::Impl(owner)) => ItemName::Impl {
                owner: owner.clone(),
                name: self.name.clone(),
            },
            Some(Owner::Use) => ItemName::Import(self.name.clone()),
        }
    }
}

#[derive(Default)]
pub(super) struct Items {
    pub(super) symbols: Vec<Symbol>,
    /// Token text of items that are neither named nor declarations, such as item-level
    /// macro calls and glob imports.
    pub(super) rest: String,
    /// Each `mod` declaration's attributes, visibility, and name.
    pub(super) declarations: BTreeMap<String, String>,
}

pub(super) fn normalize(path: &Path) -> String {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    slash(&out)
}

pub(super) fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

pub(super) fn inline_items<'a>(
    items: &'a [syn::Item],
    inline: &[String],
) -> Option<&'a [syn::Item]> {
    let Some((first, others)) = inline.split_first() else {
        return Some(items);
    };
    items.iter().find_map(|item| match item {
        syn::Item::Mod(m) if m.ident == first => m
            .content
            .as_ref()
            .and_then(|(_, inner)| inline_items(inner, others)),
        _ => None,
    })
}

pub(super) fn is_cfg_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && matches!(&a.meta, syn::Meta::List(list) if list.tokens.to_string() == "test")
    })
}

pub(super) fn path_attribute(attrs: &[syn::Attribute]) -> Option<String> {
    attrs.iter().find_map(|a| match &a.meta {
        syn::Meta::NameValue(nv) if nv.path.is_ident("path") => match &nv.value {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) => Some(s.value()),
            _ => None,
        },
        _ => None,
    })
}

fn has_attribute(attrs: &[syn::Attribute], name: &str) -> bool {
    attrs.iter().any(|a| a.path().is_ident(name))
}

pub(super) fn attributes_text(attrs: &[syn::Attribute]) -> String {
    attrs
        .iter()
        .map(|a| a.to_token_stream().to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn impl_header(item: &syn::ItemImpl) -> String {
    let mut header = item.clone();
    header.items.clear();
    header.to_token_stream().to_string()
}

fn impl_owner(item: &syn::ItemImpl) -> String {
    let ty = item.self_ty.to_token_stream();
    match &item.trait_ {
        Some((_, path, _)) => format!("impl {} for {ty}", path.to_token_stream()),
        None => format!("impl {ty}"),
    }
}

/// Collects a module's named items, `impl` items, imported leaves, `mod` declarations,
/// and remaining items.
pub(super) fn collect(items: &[syn::Item]) -> Items {
    let mut out = Items::default();
    let public = |v: &syn::Visibility| !matches!(v, syn::Visibility::Inherited);
    for item in items {
        let tokens = item.to_token_stream();
        let named: Option<(&syn::Ident, bool, &[syn::Attribute])> = match item {
            syn::Item::Fn(f) => Some((&f.sig.ident, public(&f.vis), &f.attrs)),
            syn::Item::Const(c) => Some((&c.ident, public(&c.vis), &[])),
            syn::Item::Static(s) => Some((&s.ident, public(&s.vis), &[])),
            syn::Item::Struct(s) => Some((&s.ident, public(&s.vis), &[])),
            syn::Item::Enum(e) => Some((&e.ident, public(&e.vis), &[])),
            syn::Item::Union(u) => Some((&u.ident, public(&u.vis), &[])),
            syn::Item::Type(t) => Some((&t.ident, public(&t.vis), &[])),
            syn::Item::Trait(t) => Some((&t.ident, public(&t.vis), &[])),
            // `macro_rules!` is in scope textually after its definition: treat it as public.
            syn::Item::Macro(syn::ItemMacro {
                ident: Some(ident), ..
            }) => Some((ident, true, &[])),
            _ => None,
        };
        if let Some((ident, is_pub, attrs)) = named {
            out.symbols
                .push(Symbol::new(ident.to_string(), &tokens, is_pub, attrs));
            continue;
        }
        match item {
            syn::Item::Impl(i) => {
                let header = impl_header(i);
                let owner = impl_owner(i);
                let traited = i.trait_.is_some();
                for inner in &i.items {
                    let (ident, vis) = match inner {
                        syn::ImplItem::Fn(f) => (&f.sig.ident, &f.vis),
                        syn::ImplItem::Const(c) => (&c.ident, &c.vis),
                        syn::ImplItem::Type(t) => (&t.ident, &t.vis),
                        _ => {
                            out.rest.push_str(&inner.to_token_stream().to_string());
                            continue;
                        }
                    };
                    let mut s = Symbol::new(
                        ident.to_string(),
                        &inner.to_token_stream(),
                        traited || public(vis),
                        &[],
                    );
                    // A changed header changes every item under it.
                    s.tokens = format!("{header} {}", s.tokens);
                    s.owner = Some(Owner::Impl(owner.clone()));
                    s.traited = traited;
                    out.symbols.push(s);
                }
            }
            syn::Item::Use(u) => {
                let mut leaves = Vec::new();
                let mut globs = Vec::new();
                let leading = if u.leading_colon.is_some() { "::" } else { "" };
                use_leaves(&u.tree, leading.to_string(), &mut leaves, &mut globs);
                let prefix = format!(
                    "{} {} use",
                    attributes_text(&u.attrs),
                    u.vis.to_token_stream()
                );
                for (name, path) in leaves {
                    let text: TokenStream = path.parse().unwrap_or_default();
                    let mut s = Symbol::new(name, &text, public(&u.vis), &[]);
                    s.tokens = format!("{prefix} {path}");
                    s.owner = Some(Owner::Use);
                    out.symbols.push(s);
                }
                for glob in globs {
                    out.rest.push_str(&format!("{prefix} {glob};"));
                }
            }
            syn::Item::Mod(m) => {
                let declaration = format!(
                    "{} {} mod {}",
                    attributes_text(&m.attrs),
                    m.vis.to_token_stream(),
                    m.ident
                );
                out.declarations.insert(m.ident.to_string(), declaration);
            }
            _ => out.rest.push_str(&tokens.to_string()),
        }
    }
    out
}

/// Each name a `use` tree brings into scope with its full path, and each glob's path.
fn use_leaves(
    tree: &syn::UseTree,
    prefix: String,
    leaves: &mut Vec<(String, String)>,
    globs: &mut Vec<String>,
) {
    match tree {
        syn::UseTree::Path(p) => {
            use_leaves(&p.tree, format!("{prefix}{}::", p.ident), leaves, globs)
        }
        syn::UseTree::Name(n) => {
            // `a::x::{self}` brings in `x`.
            let name = match n.ident.to_string().as_str() {
                "self" => prefix
                    .trim_end_matches("::")
                    .rsplit("::")
                    .next()
                    .unwrap_or_default()
                    .to_string(),
                other => other.to_string(),
            };
            leaves.push((name, format!("{prefix}{}", n.ident)))
        }
        syn::UseTree::Rename(r) => leaves.push((
            r.rename.to_string(),
            format!("{prefix}{} as {}", r.ident, r.rename),
        )),
        syn::UseTree::Glob(_) => globs.push(format!("{prefix}*")),
        syn::UseTree::Group(g) => {
            for t in &g.items {
                use_leaves(t, prefix.clone(), leaves, globs);
            }
        }
    }
}

fn identifiers(tokens: TokenStream, names: &mut HashSet<String>) {
    for tree in tokens {
        match tree {
            TokenTree::Ident(ident) => {
                names.insert(ident.to_string());
            }
            TokenTree::Group(g) => identifiers(g.stream(), names),
            _ => {}
        }
    }
}

/// A parsed file's token text without the given inline modules.
pub(super) fn outside_file_text(file: &syn::File, mods: &[Vec<String>]) -> String {
    let mut stripped = file.clone();
    for path in mods {
        remove_inline(&mut stripped.items, path);
    }
    stripped.to_token_stream().to_string()
}

/// A file's token text without the given inline modules.
pub(super) fn outside_text(text: Option<String>, mods: &[Vec<String>]) -> Result<String> {
    let Some(text) = text else {
        return Ok(String::new());
    };
    let file = syn::parse_file(&text)?;
    Ok(outside_file_text(&file, mods))
}

fn remove_inline(items: &mut Vec<syn::Item>, path: &[String]) {
    let Some((first, others)) = path.split_first() else {
        return;
    };
    if others.is_empty() {
        items.retain(
            |item| !matches!(item, syn::Item::Mod(m) if m.ident == first && m.content.is_some()),
        );
        return;
    }
    for item in items {
        if let syn::Item::Mod(m) = item
            && m.ident == first
            && let Some((_, inner)) = &mut m.content
        {
            remove_inline(inner, others);
        }
    }
}

/// Returns `items` with exact `#[cfg(test)]` items and `#[cfg(test)]` `impl` items removed.
///
/// Only an exact `#[cfg(test)]` attribute is stripped; compound attributes such as
/// `#[cfg(any(test, feature = "..."))]` are kept.
pub fn non_test_items(items: &[syn::Item]) -> Vec<syn::Item> {
    items
        .iter()
        .filter(|item| !is_cfg_test(item_attributes(item)))
        .cloned()
        .map(|mut item| {
            if let syn::Item::Impl(block) = &mut item {
                block.items.retain(|inner| {
                    let attrs: &[syn::Attribute] = match inner {
                        syn::ImplItem::Fn(f) => &f.attrs,
                        syn::ImplItem::Const(c) => &c.attrs,
                        syn::ImplItem::Type(t) => &t.attrs,
                        syn::ImplItem::Macro(m) => &m.attrs,
                        _ => &[],
                    };
                    !is_cfg_test(attrs)
                });
            }
            item
        })
        .collect()
}

fn item_attributes(item: &syn::Item) -> &[syn::Attribute] {
    match item {
        syn::Item::Const(i) => &i.attrs,
        syn::Item::Enum(i) => &i.attrs,
        syn::Item::ExternCrate(i) => &i.attrs,
        syn::Item::Fn(i) => &i.attrs,
        syn::Item::ForeignMod(i) => &i.attrs,
        syn::Item::Impl(i) => &i.attrs,
        syn::Item::Macro(i) => &i.attrs,
        syn::Item::Mod(i) => &i.attrs,
        syn::Item::Static(i) => &i.attrs,
        syn::Item::Struct(i) => &i.attrs,
        syn::Item::Trait(i) => &i.attrs,
        syn::Item::TraitAlias(i) => &i.attrs,
        syn::Item::Type(i) => &i.attrs,
        syn::Item::Union(i) => &i.attrs,
        syn::Item::Use(i) => &i.attrs,
        _ => &[],
    }
}

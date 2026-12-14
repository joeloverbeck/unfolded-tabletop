use std::collections::{BTreeSet, HashMap, HashSet};

/// A current item's unit index and its item index within that unit.
pub(super) type ItemId = (usize, usize);

/// Facts about a current item supplied by the target's analyzer.
#[derive(Clone, Copy)]
pub(super) struct Item<'a> {
    pub(super) module: &'a [String],
    pub(super) names: &'a HashSet<String>,
    pub(super) public: bool,
    pub(super) changed_helper: bool,
}

/// A named item present in the comparison base and absent from the current target.
#[derive(Clone, Copy)]
pub(super) struct Removed<'a> {
    pub(super) name: &'a str,
    pub(super) module: &'a [String],
    pub(super) public: bool,
}

/// The target-local identities reached from a starting item.
pub(super) struct Reached {
    pub(super) changed_helpers: BTreeSet<ItemId>,
    pub(super) removed_items: BTreeSet<usize>,
}

/// An index of current item names for one target, shared by its queries.
pub(super) struct ReferenceIndex<'a> {
    by_name: HashMap<&'a str, Vec<ItemId>>,
}

impl<'a> ReferenceIndex<'a> {
    pub(super) fn new(items: impl IntoIterator<Item = (ItemId, &'a str)>) -> Self {
        let mut by_name: HashMap<&str, Vec<ItemId>> = HashMap::new();
        for (id, name) in items {
            by_name.entry(name).or_default().push(id);
        }
        Self { by_name }
    }

    /// Follow visible names transitively, visiting each current item once.
    /// The start can lead to other items but is excluded from changed helpers,
    /// including when a cycle returns to it.
    pub(super) fn reached<'removed>(
        &self,
        start: ItemId,
        lookup: impl Fn(ItemId) -> Item<'a>,
        removed: impl Iterator<Item = Removed<'removed>> + Clone,
    ) -> Reached {
        let mut seen = HashSet::from([start]);
        let mut stack = vec![start];
        let mut changed_helpers = BTreeSet::new();
        let mut removed_items = BTreeSet::new();
        while let Some(at) = stack.pop() {
            let from = lookup(at);
            for (index, item) in removed.clone().enumerate() {
                if from.names.contains(item.name) && visible(from.module, item.module, item.public)
                {
                    removed_items.insert(index);
                }
            }
            for name in from.names {
                for &to in self.by_name.get(name.as_str()).into_iter().flatten() {
                    if seen.contains(&to) {
                        continue;
                    }
                    let item = lookup(to);
                    if visible(from.module, item.module, item.public) {
                        seen.insert(to);
                        if item.changed_helper {
                            changed_helpers.insert(to);
                        }
                        stack.push(to);
                    }
                }
            }
        }
        Reached {
            changed_helpers,
            removed_items,
        }
    }
}

fn visible(from: &[String], to: &[String], public: bool) -> bool {
    public || from.starts_with(to)
}

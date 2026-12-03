use std::collections::{BTreeSet, HashSet};
use unfolded_dev_tools::helper_reachability::{Item, Reached, ReferenceIndex, Removed};

#[test]
fn follows_visible_helpers_through_a_cycle_and_preserves_removed_identities() {
    let parent = ["test_module".to_owned()];
    let child = ["test_module".to_owned(), "nested".to_owned()];
    let sibling = ["sibling".to_owned()];
    let start_names = HashSet::from(["relay".to_owned()]);
    let relay_names = HashSet::from([
        "helper".to_owned(),
        "deleted".to_owned(),
        "other_test".to_owned(),
    ]);
    let helper_names = HashSet::from(["relay".to_owned()]);
    let no_names = HashSet::new();
    let items = [
        (
            (0, 0),
            "test",
            Item {
                module: &child,
                names: &start_names,
                public: false,
                changed_helper: false,
            },
        ),
        (
            (1, 0),
            "relay",
            Item {
                module: &parent,
                names: &relay_names,
                public: false,
                changed_helper: false,
            },
        ),
        (
            (1, 1),
            "helper",
            Item {
                module: &parent,
                names: &helper_names,
                public: false,
                changed_helper: true,
            },
        ),
        (
            (1, 2),
            "other_test",
            Item {
                module: &parent,
                names: &no_names,
                public: false,
                changed_helper: false,
            },
        ),
        (
            (2, 0),
            "helper",
            Item {
                module: &sibling,
                names: &no_names,
                public: false,
                changed_helper: true,
            },
        ),
        (
            (2, 1),
            "helper",
            Item {
                module: &sibling,
                names: &no_names,
                public: true,
                changed_helper: true,
            },
        ),
    ];
    let removed = [
        Removed {
            name: "deleted",
            module: &sibling,
            public: false,
        },
        Removed {
            name: "deleted",
            module: &parent,
            public: false,
        },
        Removed {
            name: "deleted",
            module: &sibling,
            public: true,
        },
    ];
    let index = ReferenceIndex::new(items.iter().map(|&(id, name, _)| (id, name)));
    let item = |id| items.iter().find(|entry| entry.0 == id).unwrap().2;

    let Reached {
        changed_helpers,
        removed_items,
    } = index.reached((0, 0), item, removed.into_iter());

    assert_eq!(changed_helpers, BTreeSet::from([(1, 1), (2, 1)]));
    assert_eq!(removed_items, BTreeSet::from([1, 2]));
}

//! QA-02: property tests for the team-bundle diff ([`classify`],
//! [`classify_removed`]): a member subscribes, applies the defaults, edits
//! or pins some items, and the team publishes a new version.
//!
//! * a default apply never overwrites or removes an item the member edited
//!   or pinned, nor an item that existed before it came from the bundle;
//! * untouched items follow the bundle (new content, removals);
//! * applying the defaults is idempotent: the next diff of the same bundle
//!   selects nothing.

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;

use super::{classify, classify_removed, BundleChange, ItemDecision};

const ITEMS: usize = 4;

/// Bundle content of item `i` (None = not in this bundle version).
type Bundle = Vec<Option<u8>>;

fn bundle_hash(c: u8) -> String {
    format!("bundle-{c}")
}

/// The local record hash after applying content `c`.
fn local_hash(c: u8) -> String {
    format!("local-{c}")
}

#[derive(Debug, Default, Clone)]
struct Member {
    /// item → local record hash
    local: BTreeMap<usize, String>,
    applied: BTreeMap<usize, String>,
    applied_local: BTreeMap<usize, String>,
    overrides: BTreeSet<usize>,
}

impl Member {
    /// As `team_bundle::diff`.
    fn diff(&self, bundle: &Bundle) -> BTreeMap<usize, ItemDecision> {
        let mut out = BTreeMap::new();
        for (i, c) in bundle.iter().enumerate() {
            if let Some(c) = c {
                out.insert(
                    i,
                    classify(
                        self.applied.get(&i).map(String::as_str),
                        &bundle_hash(*c),
                        self.local.get(&i).map(String::as_str),
                        self.applied_local.get(&i).map(String::as_str),
                        self.overrides.contains(&i),
                    ),
                );
            }
        }
        for i in self.applied.keys().filter(|i| bundle[**i].is_none()) {
            if let Some(d) = classify_removed(
                self.local.get(i).map(String::as_str),
                self.applied_local.get(i).map(String::as_str),
                self.overrides.contains(i),
            ) {
                out.insert(*i, d);
            }
        }
        out
    }

    /// As `team_bundle::apply` with the items selected by default.
    fn apply_defaults(&mut self, bundle: &Bundle) {
        let decisions = self.diff(bundle);
        for (i, c) in bundle.iter().enumerate() {
            let Some(c) = c else { continue };
            let selected = decisions.get(&i).is_some_and(|d| d.selected_by_default);
            if selected && !self.overrides.contains(&i) {
                self.local.insert(i, local_hash(*c));
                self.applied.insert(i, bundle_hash(*c));
                self.applied_local.insert(i, local_hash(*c));
            }
        }
        let gone: Vec<usize> = self
            .applied
            .keys()
            .copied()
            .filter(|i| bundle[*i].is_none())
            .collect();
        for i in gone {
            let selected = decisions.get(&i).is_some_and(|d| d.selected_by_default);
            if selected && !self.overrides.contains(&i) {
                self.local.remove(&i);
            }
            self.applied.remove(&i);
            self.applied_local.remove(&i);
        }
    }
}

fn bundle_strategy() -> impl Strategy<Value = Bundle> {
    proptest::collection::vec(proptest::option::of(0u8..3), ITEMS)
}

/// Per item: untouched, edited to a member value, or deleted.
fn local_edit_strategy() -> impl Strategy<Value = Vec<Option<Option<u8>>>> {
    proptest::collection::vec(
        prop_oneof![
            3 => Just(None),
            1 => (0u8..3).prop_map(|v| Some(Some(v))),
            1 => Just(Some(None)),
        ],
        ITEMS,
    )
}

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 1000,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn default_apply_respects_member_edits_and_follows_the_bundle(
        before in proptest::collection::vec(proptest::option::of(0u8..3), ITEMS),
        v1 in bundle_strategy(),
        v2 in bundle_strategy(),
        edits in local_edit_strategy(),
        pins in proptest::collection::vec(any::<bool>(), ITEMS),
    ) {
        let mut m = Member::default();
        // Items the member already had before subscribing.
        for (i, v) in before.iter().enumerate() {
            if let Some(v) = v {
                m.local.insert(i, format!("own-{v}"));
            }
        }
        m.apply_defaults(&v1);
        for (i, e) in edits.iter().enumerate() {
            match e {
                Some(Some(v)) => {
                    m.local.insert(i, format!("edited-{v}"));
                }
                Some(None) => {
                    m.local.remove(&i);
                }
                None => {}
            }
        }
        for (i, pin) in pins.iter().enumerate() {
            if *pin {
                m.overrides.insert(i);
            }
        }
        let snapshot = m.clone();
        let decisions = m.diff(&v2);
        m.apply_defaults(&v2);

        for (i, wanted) in v2.iter().enumerate() {
            let tracked = snapshot.applied.contains_key(&i);
            let edited = tracked
                && snapshot.applied_local.get(&i) != snapshot.local.get(&i);
            let pinned = snapshot.overrides.contains(&i);
            let foreign = !tracked && snapshot.local.contains_key(&i);
            if pinned || foreign || (edited && snapshot.local.contains_key(&i)) {
                prop_assert_eq!(m.local.get(&i), snapshot.local.get(&i), "item {} was overwritten", i);
                if let Some(d) = decisions.get(&i) {
                    prop_assert!(!d.selected_by_default || d.change == BundleChange::Added);
                }
                continue;
            }
            match *wanted {
                // Untouched items (and ones the member deleted) follow the bundle.
                Some(c) => prop_assert_eq!(m.local.get(&i), Some(&local_hash(c)), "item {}", i),
                None if tracked => prop_assert_eq!(m.local.get(&i), None, "item {}", i),
                None => prop_assert_eq!(m.local.get(&i), snapshot.local.get(&i)),
            }
        }

        // Idempotent: nothing is left to apply by default.
        let again = m.diff(&v2);
        let pending: Vec<usize> = again
            .iter()
            .filter(|(i, d)| d.selected_by_default && !m.overrides.contains(i))
            .map(|(i, _)| *i)
            .collect();
        prop_assert!(pending.is_empty(), "{:?}", pending);
    }
}

#[test]
fn classify_examples() {
    let d = classify(None, "h", None, None, false);
    assert_eq!(
        (d.change, d.selected_by_default),
        (BundleChange::Added, true)
    );
    let d = classify(None, "h", Some("l"), None, false);
    assert_eq!(
        (d.change, d.selected_by_default),
        (BundleChange::Exists, false)
    );
    let d = classify(Some("h"), "h", Some("l"), Some("l"), false);
    assert_eq!(d.change, BundleChange::Unchanged);
    let d = classify(Some("old"), "h", Some("l2"), Some("l"), false);
    assert_eq!(
        (d.change, d.local_modified, d.selected_by_default),
        (BundleChange::Changed, true, false)
    );
    let d = classify(Some("old"), "h", Some("l"), Some("l"), true);
    assert!(!d.selected_by_default, "pinned");
    assert!(classify_removed(None, Some("l"), false).is_none());
    let d = classify_removed(Some("l"), Some("l"), false).unwrap();
    assert!(d.selected_by_default);
}

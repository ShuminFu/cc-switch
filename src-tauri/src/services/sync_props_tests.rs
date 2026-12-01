//! QA-02: property tests for the record merge (TS-01).
//!
//! Two devices edit, delete and sync a small set of records through one
//! remote. The model runs the real decision code — [`plan_merge`] for the
//! three-way merge and [`refresh_log`] for the change log — and only
//! replaces the database and transport with maps, so 1,000 cases per
//! property finish in well under a second.
//!
//! Properties:
//! * **convergence** — after any sequence of edits and syncs, a settling
//!   round (A, B, A; conflicts answered) leaves both devices and the remote
//!   with the same records;
//! * **no lost one-sided edits** — an edit (or deletion) made on one device
//!   only is on both devices after the settling round; an item edited on
//!   both ends with the side the user picked;
//! * **idempotent re-sync** — once settled, syncing again changes nothing.
//!
//! Failing cases are shrunk and saved by proptest under
//! `src-tauri/proptest-regressions/services/sync_props_tests.txt` and are
//! replayed first on every run. Hand-picked scenarios (and any shrunk
//! failure worth keeping) live in `sync_fixtures/scenarios.json`; the folder
//! transport replays them against real databases (CL-06).

use std::collections::{BTreeMap, HashMap};

use proptest::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use super::sync_merge::{plan_merge, ConflictSide};
use super::sync_records::{record_from_data, refresh_log, ChangeEntry, Record, Records};

pub(crate) const ITEMS: u8 = 4;

/// One step of a two-device scenario. `dev` is 0 (A) or 1 (B).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "op")]
pub(crate) enum Op {
    Edit { dev: u8, item: u8, value: u8 },
    Delete { dev: u8, item: u8 },
    Sync { dev: u8 },
}

/// A saved scenario: ops, then a settling round in which conflicts are
/// answered with `resolve`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Scenario {
    pub name: String,
    pub ops: Vec<Op>,
    pub resolve: ConflictSideDto,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ConflictSideDto {
    Local,
    Remote,
}

impl From<ConflictSideDto> for ConflictSide {
    fn from(s: ConflictSideDto) -> Self {
        match s {
            ConflictSideDto::Local => ConflictSide::Local,
            ConflictSideDto::Remote => ConflictSide::Remote,
        }
    }
}

pub(crate) fn fixtures() -> Vec<Scenario> {
    serde_json::from_str(include_str!("sync_fixtures/scenarios.json")).expect("scenarios.json")
}

pub(crate) fn provider_id(item: u8) -> String {
    format!("p{item}")
}

pub(crate) fn provider_name(value: u8) -> String {
    format!("v{value}")
}

fn record(item: u8, value: u8) -> Record {
    let mut data = Map::new();
    data.insert("app_type".into(), json!("claude"));
    data.insert("id".into(), Value::String(provider_id(item)));
    data.insert("name".into(), Value::String(provider_name(value)));
    record_from_data("provider", data).unwrap()
}

#[derive(Debug, Clone, Default)]
struct Device {
    records: Records,
    log: HashMap<String, ChangeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Outcome {
    Unchanged,
    Changed,
}

impl Device {
    fn edit(&mut self, item: u8, value: u8) {
        let r = record(item, value);
        self.records.insert(r.key.clone(), r);
    }

    fn delete(&mut self, item: u8) {
        let key = record(item, 0).key;
        self.records.remove(&key);
    }

    fn mark_all_synced(&mut self, id: &str, now: i64) {
        refresh_log(&mut self.log, &self.records, id, now);
        self.log.retain(|_, e| e.content_hash.is_some());
        for e in self.log.values_mut() {
            e.base_hash = e.content_hash.clone();
        }
    }

    /// One merge sync (as `sync_merge::merge_sync_inner`), with conflicts
    /// answered by `resolve` (the user's pick in `SyncConflictDialog`).
    fn sync(
        &mut self,
        id: &str,
        remote: &mut Option<Records>,
        resolve: ConflictSide,
        now: i64,
    ) -> Outcome {
        refresh_log(&mut self.log, &self.records, id, now);
        let Some(rem) = remote.clone() else {
            *remote = Some(self.records.clone());
            self.mark_all_synced(id, now);
            return Outcome::Changed;
        };
        let mut plan = plan_merge(&self.records, &rem, &self.log, &HashMap::new());
        if !plan.conflicts.is_empty() {
            let picks: HashMap<String, ConflictSide> = plan
                .conflicts
                .iter()
                .map(|k| (k.clone(), resolve))
                .collect();
            plan = plan_merge(&self.records, &rem, &self.log, &picks);
        }
        for key in &plan.take_remote {
            match rem.get(key) {
                Some(r) => {
                    self.records.insert(key.clone(), r.clone());
                }
                None => {
                    self.records.remove(key);
                }
            }
            let hash = rem.get(key).map(|r| r.hash.clone());
            if hash.is_none() {
                self.log.remove(key);
            } else {
                self.log.insert(
                    key.clone(),
                    ChangeEntry {
                        content_hash: hash.clone(),
                        base_hash: hash,
                        updated_at: now,
                        device_id: String::new(),
                    },
                );
            }
        }
        let changed = !plan.take_remote.is_empty() || !plan.keep_local.is_empty();
        if !plan.keep_local.is_empty() {
            *remote = Some(self.records.clone());
        }
        self.mark_all_synced(id, now);
        if changed {
            Outcome::Changed
        } else {
            Outcome::Unchanged
        }
    }
}

const IDS: [&str; 2] = ["dev-a", "dev-b"];

struct World {
    devices: [Device; 2],
    remote: Option<Records>,
    clock: i64,
}

impl World {
    fn new() -> Self {
        Self {
            devices: [Device::default(), Device::default()],
            remote: None,
            clock: 0,
        }
    }

    fn run(&mut self, op: Op, resolve: ConflictSide) {
        self.clock += 1;
        match op {
            Op::Edit { dev, item, value } => self.devices[dev as usize % 2].edit(item, value),
            Op::Delete { dev, item } => self.devices[dev as usize % 2].delete(item),
            Op::Sync { dev } => {
                let d = dev as usize % 2;
                self.devices[d].sync(IDS[d], &mut self.remote, resolve, self.clock);
            }
        }
    }

    fn sync(&mut self, d: usize, resolve: ConflictSide) -> Outcome {
        self.clock += 1;
        self.devices[d].sync(IDS[d], &mut self.remote, resolve, self.clock)
    }

    fn settle(&mut self, resolve: ConflictSide) {
        self.sync(0, resolve);
        self.sync(1, resolve);
        self.sync(0, resolve);
    }

    fn names(&self, d: usize) -> BTreeMap<String, String> {
        names_of(&self.devices[d].records)
    }
}

fn names_of(records: &Records) -> BTreeMap<String, String> {
    records
        .values()
        .map(|r| (r.key.clone(), r.label()))
        .collect()
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0u8..2, 0..ITEMS, 0u8..4).prop_map(|(dev, item, value)| Op::Edit { dev, item, value }),
        1 => (0u8..2, 0..ITEMS).prop_map(|(dev, item)| Op::Delete { dev, item }),
        2 => (0u8..2).prop_map(|dev| Op::Sync { dev }),
    ]
}

fn side_strategy() -> impl Strategy<Value = ConflictSide> {
    prop_oneof![Just(ConflictSide::Local), Just(ConflictSide::Remote)]
}

/// Per item: untouched, set to a value, or deleted.
fn edits_strategy() -> impl Strategy<Value = Vec<Option<Option<u8>>>> {
    proptest::collection::vec(
        prop_oneof![
            2 => Just(None),
            3 => (0u8..4).prop_map(|v| Some(Some(v))),
            1 => Just(Some(None)),
        ],
        ITEMS as usize,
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
    fn devices_converge_after_any_history(
        ops in proptest::collection::vec(op_strategy(), 0..24),
        resolve in side_strategy(),
    ) {
        let mut w = World::new();
        for op in &ops {
            w.run(*op, resolve);
        }
        w.settle(resolve);
        let remote = names_of(w.remote.as_ref().unwrap_or(&Records::new()));
        prop_assert_eq!(w.names(0), w.names(1));
        prop_assert_eq!(w.names(0), remote);
    }

    #[test]
    fn one_sided_edits_are_never_lost(
        base in proptest::collection::vec(proptest::option::of(0u8..4), ITEMS as usize),
        edits_a in edits_strategy(),
        edits_b in edits_strategy(),
        resolve in side_strategy(),
    ) {
        let mut w = World::new();
        for (item, v) in base.iter().enumerate() {
            if let Some(v) = v {
                w.devices[0].edit(item as u8, *v);
            }
        }
        w.sync(0, resolve);
        w.sync(1, resolve);
        for (d, edits) in [(0usize, &edits_a), (1, &edits_b)] {
            for (item, e) in edits.iter().enumerate() {
                match e {
                    Some(Some(v)) => w.devices[d].edit(item as u8, *v),
                    Some(None) => w.devices[d].delete(item as u8),
                    None => {}
                }
            }
        }
        // A syncs first, so B sees the conflicts and answers them.
        w.settle(resolve);
        for item in 0..ITEMS as usize {
            let key = record(item as u8, 0).key;
            let base_v = base[item];
            // What each side holds after its own edits (None = deleted).
            let a = edits_a[item].unwrap_or(base_v);
            let b = edits_b[item].unwrap_or(base_v);
            let expected = match (edits_a[item].is_some() && a != base_v, edits_b[item].is_some() && b != base_v) {
                (false, false) => base_v,
                (true, false) => a,
                (false, true) => b,
                // Both changed it: identical results agree, otherwise B (the
                // device that met the conflict) applies the user's pick.
                (true, true) if a == b => a,
                (true, true) => match resolve {
                    ConflictSide::Local => b,
                    ConflictSide::Remote => a,
                },
            };
            let got = w.names(1).get(&key).cloned();
            prop_assert_eq!(got.clone(), expected.map(provider_name), "item {}", item);
            prop_assert_eq!(w.names(0).get(&key).cloned(), got);
        }
    }

    #[test]
    fn resync_after_settling_changes_nothing(
        ops in proptest::collection::vec(op_strategy(), 0..24),
        resolve in side_strategy(),
    ) {
        let mut w = World::new();
        for op in &ops {
            w.run(*op, resolve);
        }
        w.settle(resolve);
        let before = (w.names(0), w.names(1), w.remote.clone().map(|r| names_of(&r)));
        for d in [0usize, 1, 0, 1] {
            prop_assert_eq!(w.sync(d, resolve), Outcome::Unchanged);
        }
        let after = (w.names(0), w.names(1), w.remote.clone().map(|r| names_of(&r)));
        prop_assert_eq!(before, after);
    }
}

#[test]
fn saved_scenarios_converge_in_the_model() {
    for s in fixtures() {
        let mut w = World::new();
        let resolve = s.resolve.into();
        for op in &s.ops {
            w.run(*op, resolve);
        }
        w.settle(resolve);
        assert_eq!(w.names(0), w.names(1), "{}", s.name);
    }
}

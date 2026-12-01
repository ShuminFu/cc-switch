//! Property tests (CCS-1409): codec round trips and the per-row sync merge.
//!
//! `PROPTEST_CASES` raises the case count (the nightly workflow runs 2048).

use std::collections::{BTreeMap, BTreeSet};

use proptest::prelude::*;
use serde_json::{json, Value};

use crate::database::sync_bundle::{SyncBundle, TableData};
use crate::database::sync_merge::{base_of, merge, MergeBase, ROW_META_TABLE};
use crate::proxy::codec::anthropic_sse::{collect_message, message_to_events};
use crate::proxy::codec::{data_url, open_envelope, parse_data_url, seal_envelope};

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(256),
        ..ProptestConfig::default()
    }
}

// ---------------------------------------------------------------------------
// Codec round trips.

fn text() -> impl Strategy<Value = String> {
    "[ -~\u{4e00}-\u{4e20}\n]{1,40}"
}

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i32>().prop_map(|n| json!(n)),
        text().prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::btree_map("[a-z_]{1,8}", inner, 0..4)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

#[derive(Debug, Clone)]
enum Block {
    Text(String),
    Thinking(String, String),
    ToolUse(String, String, Value),
}

fn block() -> impl Strategy<Value = Block> {
    prop_oneof![
        text().prop_map(Block::Text),
        (text(), "[A-Za-z0-9]{8,16}").prop_map(|(t, s)| Block::Thinking(t, s)),
        (
            "toolu_[a-z0-9]{6}",
            "[a-z_]{1,12}",
            prop::collection::btree_map("[a-z]{1,6}", json_value(), 0..4)
        )
            .prop_map(|(id, name, input)| Block::ToolUse(
                id,
                name,
                Value::Object(input.into_iter().collect())
            )),
    ]
}

fn block_json(block: &Block) -> Value {
    match block {
        Block::Text(t) => json!({ "type": "text", "text": t }),
        Block::Thinking(t, s) => json!({ "type": "thinking", "thinking": t, "signature": s }),
        Block::ToolUse(id, name, input) => {
            json!({ "type": "tool_use", "id": id, "name": name, "input": input })
        }
    }
}

proptest! {
    #![proptest_config(config())]

    /// An Anthropic message replayed as SSE (non-streaming upstream answer
    /// to a streaming request) aggregates back to the same content, stop
    /// reason and output tokens.
    #[test]
    fn anthropic_message_survives_sse_round_trip(
        blocks in prop::collection::vec(block(), 0..6),
        stop in prop_oneof![Just("end_turn"), Just("tool_use"), Just("max_tokens")],
        input_tokens in 0u32..100_000,
        output_tokens in 0u32..100_000,
    ) {
        let content: Vec<Value> = blocks.iter().map(block_json).collect();
        let message = json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "model": "claude-test",
            "content": content,
            "stop_reason": stop,
            "usage": { "input_tokens": input_tokens, "output_tokens": output_tokens }
        });
        let sse: String = message_to_events(&message)
            .iter()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect();
        let back = collect_message(&sse).unwrap();
        prop_assert_eq!(back["content"].as_array().unwrap(), &content);
        prop_assert_eq!(&back["stop_reason"], &json!(stop));
        prop_assert_eq!(&back["usage"]["output_tokens"], &json!(output_tokens));
        prop_assert_eq!(&back["usage"]["input_tokens"], &json!(input_tokens));
    }

    /// Opaque cross-protocol envelopes open to what was sealed, and only
    /// with their own prefix.
    #[test]
    fn envelope_round_trip(value in json_value(), prefix in "[a-z]{2,6}:") {
        let sealed = seal_envelope(&prefix, &value).unwrap();
        prop_assert_eq!(open_envelope(&prefix, &sealed), Some(value));
        prop_assert_eq!(open_envelope("other-prefix:", &sealed), None);
    }

    #[test]
    fn data_url_round_trip(media in "[a-z]{1,8}/[a-z0-9.+-]{1,12}", data in "[A-Za-z0-9+/=]{0,64}") {
        let url = data_url(&media, &data);
        prop_assert_eq!(parse_data_url(&url), Some((media.as_str(), data.as_str())));
    }
}

// ---------------------------------------------------------------------------
// Sync merge: one keyed table plus the row-metadata (tombstone) table.

const TABLE: &str = "items";

fn key_json(id: &str) -> String {
    json!([id]).to_string()
}

/// A bundle with `rows` (id → value) and tombstones (id → deleted at).
fn bundle(rows: &BTreeMap<String, String>, tombstones: &BTreeMap<String, i64>) -> SyncBundle {
    let mut tables = BTreeMap::new();
    tables.insert(
        TABLE.to_string(),
        TableData {
            columns: vec!["id".into(), "v".into()],
            rows: rows.iter().map(|(k, v)| vec![json!(k), json!(v)]).collect(),
        },
    );
    tables.insert(
        ROW_META_TABLE.to_string(),
        TableData {
            columns: vec![
                "tbl".into(),
                "row_key".into(),
                "updated_at".into(),
                "device_id".into(),
                "deleted".into(),
            ],
            rows: tombstones
                .iter()
                .map(|(k, at)| {
                    vec![
                        json!(TABLE),
                        json!(key_json(k)),
                        json!(at),
                        json!("d"),
                        json!(1),
                    ]
                })
                .collect(),
        },
    );
    let mut entities = BTreeMap::new();
    entities.insert("e".to_string(), tables);
    SyncBundle {
        format: crate::database::sync_bundle::BUNDLE_FORMAT.into(),
        version: 1,
        db_compat_version: None,
        entities,
    }
}

fn pks() -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([(TABLE.to_string(), vec!["id".to_string()])])
}

fn rows_of(bundle: &SyncBundle) -> BTreeMap<String, String> {
    bundle
        .entities
        .values()
        .filter_map(|tables| tables.get(TABLE))
        .flat_map(|data| data.rows.iter())
        .map(|row| {
            (
                row[0].as_str().unwrap().to_string(),
                row[1].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn base_for(rows: &BTreeMap<String, String>) -> MergeBase {
    base_of(&bundle(rows, &BTreeMap::new()), &pks())
}

#[derive(Debug, Clone, Copy)]
enum Edit {
    Keep,
    Change,
    Delete,
}

fn edit() -> impl Strategy<Value = Edit> {
    prop_oneof![Just(Edit::Keep), Just(Edit::Change), Just(Edit::Delete)]
}

/// Applies `edits` to `base` as one device: returns its rows and tombstones.
fn device(
    base: &BTreeMap<String, String>,
    edits: &[Edit],
    tag: &str,
    added: &BTreeSet<String>,
    at: i64,
) -> (BTreeMap<String, String>, BTreeMap<String, i64>) {
    let mut rows = BTreeMap::new();
    let mut tombstones = BTreeMap::new();
    for ((k, v), e) in base.iter().zip(edits.iter().cycle()) {
        match e {
            Edit::Keep => {
                rows.insert(k.clone(), v.clone());
            }
            Edit::Change => {
                rows.insert(k.clone(), format!("{v}+{tag}"));
            }
            Edit::Delete => {
                tombstones.insert(k.clone(), at);
            }
        }
    }
    for k in added {
        rows.insert(format!("{tag}-{k}"), format!("new-{tag}"));
    }
    (rows, tombstones)
}

fn rows_strategy() -> impl Strategy<Value = BTreeMap<String, String>> {
    prop::collection::btree_map("[a-h]{1,2}", "[a-z]{1,4}", 0..10)
}

proptest! {
    #![proptest_config(config())]

    /// Merging a bundle with itself changes nothing and conflicts nowhere,
    /// with or without a base.
    #[test]
    fn merge_is_idempotent(rows in rows_strategy(), with_base in any::<bool>()) {
        let b = bundle(&rows, &BTreeMap::new());
        let base = if with_base { base_for(&rows) } else { MergeBase::new() };
        let out = merge(&base, &b, &b, &pks());
        prop_assert!(out.conflicts.is_empty());
        prop_assert_eq!(rows_of(&out.bundle), rows);
    }

    /// Without conflicts the result does not depend on which side is local.
    #[test]
    fn merge_is_commutative_without_conflicts(
        base_rows in rows_strategy(),
        local_edits in prop::collection::vec(edit(), 1..6),
        remote_edits in prop::collection::vec(edit(), 1..6),
        local_added in prop::collection::btree_set("[a-z]{1,3}", 0..3),
        remote_added in prop::collection::btree_set("[a-z]{1,3}", 0..3),
    ) {
        let base = base_for(&base_rows);
        let (lr, lt) = device(&base_rows, &local_edits, "l", &local_added, 10);
        let (rr, rt) = device(&base_rows, &remote_edits, "r", &remote_added, 20);
        let local = bundle(&lr, &lt);
        let remote = bundle(&rr, &rt);
        let ab = merge(&base, &local, &remote, &pks());
        let ba = merge(&base, &remote, &local, &pks());
        prop_assume!(ab.conflicts.is_empty() && ba.conflicts.is_empty());
        prop_assert_eq!(rows_of(&ab.bundle), rows_of(&ba.bundle));
    }

    /// A row deleted on one device does not come back from a device that
    /// did not change it, whether or not the base knows the row.
    #[test]
    fn tombstones_never_resurrect(
        rows in prop::collection::btree_map("[a-h]{1,2}", "[a-z]{1,4}", 1..10),
        pick in any::<prop::sample::Index>(),
        with_base in any::<bool>(),
        deleted_at in 1i64..1_000,
        local_is_deleter in any::<bool>(),
    ) {
        let victim = rows.keys().nth(pick.index(rows.len())).unwrap().clone();
        let mut after = rows.clone();
        after.remove(&victim);
        let deleter = bundle(&after, &BTreeMap::from([(victim.clone(), deleted_at)]));
        let keeper = bundle(&rows, &BTreeMap::new());
        let base = if with_base { base_for(&rows) } else { MergeBase::new() };
        let out = if local_is_deleter {
            merge(&base, &deleter, &keeper, &pks())
        } else {
            merge(&base, &keeper, &deleter, &pks())
        };
        prop_assert!(out.conflicts.is_empty());
        let merged = rows_of(&out.bundle);
        prop_assert!(!merged.contains_key(&victim), "{} came back", victim);
        prop_assert_eq!(merged, after);
    }
}

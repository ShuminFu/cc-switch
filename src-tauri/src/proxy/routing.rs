//! Rule-based model routing (PX-02).
//!
//! Each app has an ordered list of rules. A rule matches on the requested
//! model (glob), the request size, `stream`, tool use, a local time window,
//! the project or working directory and the client session (RT-05); the
//! first enabled match sends the request to its target provider
//! (optionally rewriting the model). Rules are evaluated before failover:
//! the target goes to the front of the candidate list and the normal
//! failover chain stays behind it. Unmatched requests are unaffected.

use crate::database::{lock_conn, Database};
use crate::error::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Local time window `HH:MM`–`HH:MM` (may wrap midnight; equal = all day).
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingTimeWindow {
    pub start: String,
    pub end: String,
}

/// What a rule matches on. Every set condition must hold.
#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutingConditions {
    /// Glob on the requested model (`*` and `?`, case-insensitive).
    pub model_glob: Option<String>,
    /// Minimum serialized request size in bytes.
    pub min_body_bytes: Option<u32>,
    /// Maximum serialized request size in bytes.
    pub max_body_bytes: Option<u32>,
    /// Match only streaming (`true`) or non-streaming (`false`) requests.
    pub stream: Option<bool>,
    /// Match only requests with (`true`) or without (`false`) tools.
    pub has_tools: Option<bool>,
    /// Match only inside this local time window.
    pub time_window: Option<RoutingTimeWindow>,
    /// RT-05: the active project's id (exact), or a glob on the client's
    /// working directory (`*` and `?`, case-insensitive).
    pub project: Option<String>,
    /// RT-05: glob on the request's session id.
    pub session_id: Option<String>,
}

#[cfg_attr(
    test,
    derive(ts_rs::TS),
    ts(export, export_to = "../../src/types/generated/")
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingRule {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub conditions: RoutingConditions,
    pub target_provider_id: String,
    /// Model sent to the target provider instead of the requested one.
    #[serde(default)]
    pub model_rewrite: Option<String>,
}

fn default_true() -> bool {
    true
}

/// What a rule sees of the request body.
#[derive(Clone, Copy)]
pub enum RequestShape<'a> {
    /// A real request (sizes and flags are read from it on demand).
    Body(&'a Value),
    /// Given values (routing simulator, RT-06).
    Given {
        stream: bool,
        has_tools: bool,
        body_bytes: usize,
    },
}

/// Facts about one request the rules are evaluated against.
pub struct RequestFacts<'a> {
    pub model: &'a str,
    pub shape: RequestShape<'a>,
    pub now: chrono::NaiveTime,
    /// RT-05: active project id of the app, if any.
    pub project_id: Option<&'a str>,
    /// RT-05: the client's working directory, read from its prompt.
    pub cwd: Option<&'a str>,
    /// RT-05: the request's session id.
    pub session_id: Option<&'a str>,
}

impl<'a> RequestFacts<'a> {
    /// Facts of a real request body with no project or session hints.
    pub fn from_body(model: &'a str, body: &'a Value, now: chrono::NaiveTime) -> Self {
        Self {
            model,
            shape: RequestShape::Body(body),
            now,
            project_id: None,
            cwd: None,
            session_id: None,
        }
    }

    pub fn is_stream(&self) -> bool {
        match self.shape {
            RequestShape::Body(body) => {
                body.get("stream").and_then(Value::as_bool).unwrap_or(false)
            }
            RequestShape::Given { stream, .. } => stream,
        }
    }

    pub fn has_tools(&self) -> bool {
        match self.shape {
            RequestShape::Body(body) => body
                .get("tools")
                .map(|t| match t {
                    Value::Array(a) => !a.is_empty(),
                    Value::Null => false,
                    _ => true,
                })
                .unwrap_or(false),
            RequestShape::Given { has_tools, .. } => has_tools,
        }
    }

    pub fn body_bytes(&self) -> usize {
        let body = match self.shape {
            RequestShape::Body(body) => body,
            RequestShape::Given { body_bytes, .. } => return body_bytes,
        };
        struct Counter(usize);
        impl std::io::Write for Counter {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0 += buf.len();
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut c = Counter(0);
        let _ = serde_json::to_writer(&mut c, body);
        c.0
    }

    /// RT-05: the project condition holds for the active project id
    /// (exact or glob) or for the working directory (glob).
    fn matches_project(&self, pattern: &str) -> bool {
        self.project_id
            .is_some_and(|id| id == pattern || glob_match(pattern, id))
            || self.cwd.is_some_and(|cwd| {
                let cwd = cwd.trim_end_matches(['/', '\\']);
                let pattern = pattern.trim_end_matches(['/', '\\']);
                glob_match(pattern, cwd)
            })
    }
}

/// Case-insensitive glob with `*` (any run) and `?` (one character).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn parse_hhmm(s: &str) -> Option<chrono::NaiveTime> {
    chrono::NaiveTime::parse_from_str(s.trim(), "%H:%M").ok()
}

fn in_window(window: &RoutingTimeWindow, now: chrono::NaiveTime) -> bool {
    let (Some(start), Some(end)) = (parse_hhmm(&window.start), parse_hhmm(&window.end)) else {
        return false;
    };
    if start == end {
        true
    } else if start < end {
        now >= start && now < end
    } else {
        now >= start || now < end
    }
}

impl RoutingRule {
    pub fn matches(&self, facts: &RequestFacts<'_>) -> bool {
        if !self.enabled {
            return false;
        }
        let c = &self.conditions;
        if let Some(glob) = c.model_glob.as_deref().filter(|g| !g.trim().is_empty()) {
            if !glob_match(glob.trim(), facts.model) {
                return false;
            }
        }
        if let Some(stream) = c.stream {
            if facts.is_stream() != stream {
                return false;
            }
        }
        if let Some(tools) = c.has_tools {
            if facts.has_tools() != tools {
                return false;
            }
        }
        if let Some(window) = &c.time_window {
            if !in_window(window, facts.now) {
                return false;
            }
        }
        if let Some(project) = c
            .project
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            if !facts.matches_project(project) {
                return false;
            }
        }
        if let Some(glob) = c
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|g| !g.is_empty())
        {
            if !facts.session_id.is_some_and(|id| glob_match(glob, id)) {
                return false;
            }
        }
        if c.min_body_bytes.is_some() || c.max_body_bytes.is_some() {
            let size = facts.body_bytes();
            if c.min_body_bytes.is_some_and(|min| size < min as usize) {
                return false;
            }
            if c.max_body_bytes.is_some_and(|max| size > max as usize) {
                return false;
            }
        }
        true
    }

    fn validate(&self) -> Result<(), AppError> {
        let invalid = |msg: &str| {
            AppError::localized(
                "routing.invalid_rule",
                format!("路由规则无效: {msg}"),
                format!("Invalid routing rule: {msg}"),
            )
        };
        if self.name.trim().is_empty() {
            return Err(invalid("name is empty"));
        }
        if self.target_provider_id.trim().is_empty() {
            return Err(invalid("target provider is empty"));
        }
        if let (Some(min), Some(max)) = (
            self.conditions.min_body_bytes,
            self.conditions.max_body_bytes,
        ) {
            if min > max {
                return Err(invalid("min size is larger than max size"));
            }
        }
        if let Some(w) = &self.conditions.time_window {
            if parse_hhmm(&w.start).is_none() || parse_hhmm(&w.end).is_none() {
                return Err(invalid("time window must use HH:MM"));
            }
        }
        Ok(())
    }
}

/// First matching enabled rule (in order).
pub fn first_match<'a>(
    rules: &'a [RoutingRule],
    facts: &RequestFacts<'_>,
) -> Option<&'a RoutingRule> {
    rules.iter().find(|r| r.matches(facts))
}

/// Rules of one app, in evaluation order.
pub fn list_rules(db: &Database, app_type: &str) -> Result<Vec<RoutingRule>, AppError> {
    let conn = lock_conn!(db.conn);
    let mut stmt = conn
        .prepare(
            "SELECT id, name, enabled, conditions, target_provider_id, model_rewrite
             FROM routing_rules WHERE app_type = ?1 ORDER BY sort_index, created_at",
        )
        .map_err(|e| AppError::Database(e.to_string()))?;
    let rows = stmt
        .query_map([app_type], |row| {
            let conditions: String = row.get(3)?;
            Ok(RoutingRule {
                id: row.get(0)?,
                name: row.get(1)?,
                enabled: row.get::<_, i64>(2)? != 0,
                conditions: serde_json::from_str(&conditions).unwrap_or_default(),
                target_provider_id: row.get(4)?,
                model_rewrite: row.get(5)?,
            })
        })
        .map_err(|e| AppError::Database(e.to_string()))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::Database(e.to_string()))
}

/// The stored columns of a rule that a save can change.
#[derive(PartialEq)]
struct StoredRow {
    name: String,
    enabled: bool,
    sort_index: i64,
    conditions: String,
    target: String,
    rewrite: Option<String>,
}

type PreviousRows = std::collections::HashMap<String, (StoredRow, i64, i64)>;

fn previous_rows(conn: &rusqlite::Connection, app_type: &str) -> Result<PreviousRows, AppError> {
    let db_err = |e: rusqlite::Error| AppError::Database(e.to_string());
    let mut stmt = conn
        .prepare(
            "SELECT id, name, enabled, sort_index, conditions, target_provider_id, model_rewrite,
                    created_at, updated_at
             FROM routing_rules WHERE app_type = ?1",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([app_type], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (
                    StoredRow {
                        name: r.get(1)?,
                        enabled: r.get::<_, i64>(2)? != 0,
                        sort_index: r.get(3)?,
                        conditions: r.get(4)?,
                        target: r.get(5)?,
                        rewrite: r.get(6)?,
                    },
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                ),
            ))
        })
        .map_err(db_err)?;
    rows.collect::<Result<PreviousRows, _>>().map_err(db_err)
}

/// Replace the rules of one app (list order = evaluation order). Rules
/// locked by a team policy (CL-02) must be kept unchanged.
pub fn save_rules(
    db: &Database,
    app_type: &str,
    rules: &[RoutingRule],
) -> Result<Vec<RoutingRule>, AppError> {
    crate::services::team_bundle::policy::check_routing_rules(db, app_type, rules)?;
    store_rules(db, app_type, rules)
}

/// [`save_rules`] without the policy check (installing a team policy).
pub(crate) fn store_rules(
    db: &Database,
    app_type: &str,
    rules: &[RoutingRule],
) -> Result<Vec<RoutingRule>, AppError> {
    for rule in rules {
        rule.validate()?;
    }
    let now = chrono::Utc::now().timestamp();
    {
        let mut conn = lock_conn!(db.conn);
        let tx = conn
            .transaction()
            .map_err(|e| AppError::Database(e.to_string()))?;
        // CL-01: unchanged rules keep their timestamps, so saving one rule
        // does not make every rule of the app a sync change (or conflict).
        let previous = previous_rows(&tx, app_type)?;
        tx.execute("DELETE FROM routing_rules WHERE app_type = ?1", [app_type])
            .map_err(|e| AppError::Database(e.to_string()))?;
        for (index, rule) in rules.iter().enumerate() {
            let id = if rule.id.trim().is_empty() {
                uuid::Uuid::new_v4().to_string()
            } else {
                rule.id.clone()
            };
            let conditions = crate::database::to_json_string(&rule.conditions)?;
            let rewrite = rule
                .model_rewrite
                .as_deref()
                .map(str::trim)
                .filter(|m| !m.is_empty());
            let row = StoredRow {
                name: rule.name.trim().to_string(),
                enabled: rule.enabled,
                sort_index: index as i64,
                conditions: conditions.clone(),
                target: rule.target_provider_id.clone(),
                rewrite: rewrite.map(str::to_string),
            };
            let (created, updated) = match previous.get(&id) {
                Some((old, c, u)) if *old == row => (*c, *u),
                Some((_, c, _)) => (*c, now),
                None => (now, now),
            };
            tx.execute(
                "INSERT OR REPLACE INTO routing_rules
                    (id, app_type, name, enabled, sort_index, conditions, target_provider_id,
                     model_rewrite, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                rusqlite::params![
                    id,
                    app_type,
                    rule.name.trim(),
                    rule.enabled as i64,
                    index as i64,
                    conditions,
                    rule.target_provider_id,
                    rewrite,
                    created,
                    updated,
                ],
            )
            .map_err(|e| AppError::Database(e.to_string()))?;
        }
        tx.commit().map_err(|e| AppError::Database(e.to_string()))?;
    }
    list_rules(db, app_type)
}

/// The rule that applies to a request, if any.
pub fn match_request(
    db: &Database,
    app_type: &str,
    facts: &RequestFacts<'_>,
) -> Option<RoutingRule> {
    let rules = match list_rules(db, app_type) {
        Ok(rules) => rules,
        Err(e) => {
            log::warn!("[{app_type}] [PX-02] failed to load routing rules: {e}");
            return None;
        }
    };
    if rules.is_empty() {
        return None;
    }
    first_match(&rules, facts).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(conditions: RoutingConditions) -> RoutingRule {
        RoutingRule {
            id: "r".into(),
            name: "r".into(),
            enabled: true,
            conditions,
            target_provider_id: "p2".into(),
            model_rewrite: None,
        }
    }

    fn facts<'a>(model: &'a str, body: &'a Value) -> RequestFacts<'a> {
        RequestFacts::from_body(
            model,
            body,
            chrono::NaiveTime::from_hms_opt(12, 0, 0).unwrap(),
        )
    }

    #[test]
    fn project_and_session_conditions() {
        let body = json!({"model": "m"});
        let by_dir = rule(RoutingConditions {
            project: Some("/work/client-a/*".into()),
            ..Default::default()
        });
        let mut f = facts("m", &body);
        assert!(!by_dir.matches(&f), "no working directory known");
        f.cwd = Some("/work/client-a/api");
        assert!(by_dir.matches(&f));
        f.cwd = Some("/work/client-b/api");
        assert!(!by_dir.matches(&f));

        let by_id = rule(RoutingConditions {
            project: Some("profile-42".into()),
            ..Default::default()
        });
        f.project_id = Some("profile-42");
        assert!(by_id.matches(&f));
        f.project_id = Some("profile-7");
        assert!(!by_id.matches(&f));

        let exact_dir = rule(RoutingConditions {
            project: Some("/work/client-b/api/".into()),
            ..Default::default()
        });
        f.cwd = Some("/work/client-b/api");
        assert!(exact_dir.matches(&f), "trailing slashes are ignored");

        let by_session = rule(RoutingConditions {
            session_id: Some("ci-*".into()),
            ..Default::default()
        });
        assert!(!by_session.matches(&f));
        f.session_id = Some("ci-1234");
        assert!(by_session.matches(&f));
        f.session_id = Some("dev-1");
        assert!(!by_session.matches(&f));
    }

    #[test]
    fn given_shape_matches_like_a_body() {
        let body =
            json!({"model": "m", "stream": true, "tools": [{"name": "t"}], "pad": "x".repeat(500)});
        let real = facts("m", &body);
        let given = RequestFacts {
            shape: RequestShape::Given {
                stream: true,
                has_tools: true,
                body_bytes: real.body_bytes(),
            },
            ..facts("m", &body)
        };
        for r in [
            rule(RoutingConditions {
                stream: Some(true),
                ..Default::default()
            }),
            rule(RoutingConditions {
                has_tools: Some(false),
                ..Default::default()
            }),
            rule(RoutingConditions {
                min_body_bytes: Some(400),
                ..Default::default()
            }),
            rule(RoutingConditions {
                max_body_bytes: Some(400),
                ..Default::default()
            }),
        ] {
            assert_eq!(r.matches(&real), r.matches(&given));
        }
    }

    #[test]
    fn glob_matches_wildcards_case_insensitively() {
        assert!(glob_match("claude-*haiku*", "Claude-3-5-HAIKU-20241022"));
        assert!(glob_match("gpt-?o", "gpt-4o"));
        assert!(!glob_match("claude-*haiku*", "claude-sonnet-4"));
        assert!(glob_match("*", ""));
        assert!(!glob_match("a", ""));
    }

    #[test]
    fn conditions_must_all_hold() {
        let body = json!({"model": "m", "stream": true, "tools": [{"name": "x"}]});
        let r = rule(RoutingConditions {
            model_glob: Some("m".into()),
            stream: Some(true),
            has_tools: Some(true),
            ..Default::default()
        });
        assert!(r.matches(&facts("m", &body)));
        let r = rule(RoutingConditions {
            stream: Some(false),
            ..Default::default()
        });
        assert!(!r.matches(&facts("m", &body)));
        let mut disabled = rule(RoutingConditions::default());
        disabled.enabled = false;
        assert!(!disabled.matches(&facts("m", &body)));
    }

    #[test]
    fn size_and_time_window_conditions() {
        let small = json!({"model": "m"});
        let big = json!({"model": "m", "pad": "x".repeat(2000)});
        let r = rule(RoutingConditions {
            min_body_bytes: Some(1000),
            ..Default::default()
        });
        assert!(!r.matches(&facts("m", &small)));
        assert!(r.matches(&facts("m", &big)));
        let night = rule(RoutingConditions {
            time_window: Some(RoutingTimeWindow {
                start: "22:00".into(),
                end: "06:00".into(),
            }),
            ..Default::default()
        });
        assert!(!night.matches(&facts("m", &small)));
        let mut f = facts("m", &small);
        f.now = chrono::NaiveTime::from_hms_opt(23, 30, 0).unwrap();
        assert!(night.matches(&f));
    }

    #[test]
    fn save_and_list_keep_order_and_validate() {
        let db = Database::memory().unwrap();
        let mut a = rule(RoutingConditions::default());
        a.id = String::new();
        a.name = "first".into();
        let mut b = rule(RoutingConditions {
            model_glob: Some("x*".into()),
            ..Default::default()
        });
        b.id = "b".into();
        b.name = "second".into();
        b.model_rewrite = Some("  ".into());
        let saved = save_rules(&db, "claude", &[b.clone(), a]).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].name, "second");
        assert_eq!(saved[0].model_rewrite, None);
        assert!(!saved[1].id.is_empty());
        assert!(list_rules(&db, "codex").unwrap().is_empty());

        let mut bad = b;
        bad.conditions.time_window = Some(RoutingTimeWindow {
            start: "25:00".into(),
            end: "01:00".into(),
        });
        assert!(save_rules(&db, "claude", &[bad]).is_err());
        assert_eq!(list_rules(&db, "claude").unwrap().len(), 2);
    }
}

//! Explanations of routing decisions (roadmap risk #4).
//!
//! Every request carries a [`RoutingDecision`]: which providers were
//! considered, which were skipped or demoted and why, which rule matched, and
//! which strategy ordered them. After forwarding, [`RoutingDecision::explain`]
//! renders one line — "routed to B because rule 3 'large'; skipped A:
//! cooldown 25s (retry-after: 30)" — that goes to the log, the request
//! inspector and the routing journal.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;

/// What the router did with one provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NoteAction {
    Skipped,
    Demoted,
    /// Kept, with a remark (e.g. budget at 85 %, warn only).
    Noted,
}

#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct CandidateNote {
    pub provider_id: String,
    pub provider_name: String,
    pub action: NoteAction,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct RoutingDecision {
    pub app: String,
    /// The matched rule ("rule 2 'images'"), if any.
    pub rule: Option<String>,
    /// Strategy that ordered the candidates, when not plain priority.
    pub strategy: Option<String>,
    /// Model alias / rule rewrite of the request model.
    pub model_rewrite: Option<String>,
    /// Candidate order handed to the forwarder (provider ids).
    pub order: Vec<String>,
    pub notes: Vec<CandidateNote>,
    /// Attempt outcomes the forwarder reported (failover, retries).
    pub attempts: Vec<String>,
}

impl RoutingDecision {
    pub fn new(app: &str) -> Self {
        Self {
            app: app.to_string(),
            ..Default::default()
        }
    }

    pub fn note(&mut self, id: &str, name: &str, action: NoteAction, reason: impl Into<String>) {
        self.notes.push(CandidateNote {
            provider_id: id.to_string(),
            provider_name: name.to_string(),
            action,
            reason: reason.into(),
        });
    }

    /// One-line explanation; `served_by` is the provider that answered (or
    /// the last one tried).
    pub fn explain(&self, served_by: Option<&str>) -> String {
        let mut because: Vec<String> = Vec::new();
        if let Some(rule) = &self.rule {
            because.push(rule.clone());
        }
        if let Some(rewrite) = &self.model_rewrite {
            because.push(rewrite.clone());
        }
        if let Some(strategy) = &self.strategy {
            because.push(format!("strategy {strategy}"));
        }
        let mut out = match served_by {
            Some(p) => format!("routed to {p}"),
            None => "no provider served the request".to_string(),
        };
        if because.is_empty() {
            out.push_str(" (priority order)");
        } else {
            out.push_str(" because ");
            out.push_str(&because.join("; "));
        }
        for note in &self.notes {
            let verb = match note.action {
                NoteAction::Skipped => "skipped",
                NoteAction::Demoted => "demoted",
                NoteAction::Noted => "note",
            };
            out.push_str(&format!("; {verb} {}: {}", note.provider_name, note.reason));
        }
        for attempt in &self.attempts {
            out.push_str("; ");
            out.push_str(attempt);
        }
        out
    }
}

/// A rendered decision kept for the UI.
#[derive(Debug, Clone, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "RoutingJournalEntry"))]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub trace_id: Option<String>,
    pub at: i64,
    pub app: String,
    pub provider_id: Option<String>,
    pub explanation: String,
    pub decision: RoutingDecision,
}

const JOURNAL_CAP: usize = 500;

/// Always-on, bounded journal of recent routing decisions.
#[derive(Default)]
pub struct RoutingJournal {
    entries: Mutex<VecDeque<JournalEntry>>,
}

impl RoutingJournal {
    pub fn push(&self, entry: JournalEntry) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if entries.len() == JOURNAL_CAP {
            entries.pop_front();
        }
        entries.push_back(entry);
    }

    /// Most recent first; `app` filters.
    pub fn recent(&self, app: Option<&str>, limit: usize) -> Vec<JournalEntry> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .iter()
            .rev()
            .filter(|e| app.is_none_or(|a| e.app == a))
            .take(limit)
            .cloned()
            .collect()
    }

    pub fn by_trace(&self, trace_id: &str) -> Option<JournalEntry> {
        let entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        entries
            .iter()
            .rev()
            .find(|e| e.trace_id.as_deref() == Some(trace_id))
            .cloned()
    }
}

/// Renders `decision`, logs it and keeps it in the journal and the request
/// inspector. `served_by` is (id, name) of the provider that answered or was
/// tried last. Returns the explanation.
pub fn publish(decision: &RoutingDecision, served_by: Option<(&str, &str)>) -> String {
    let explanation = decision.explain(served_by.map(|(_, name)| name));
    // CCS-1307: providers in use are the ones whose quotas are polled.
    if let Some((id, _)) = served_by {
        crate::proxy::quota_poller::mark_used(&decision.app, id);
    }
    log::info!("[{}] [Routing] {explanation}", decision.app);
    crate::proxy::inspector::record_routing(&explanation);
    journal().push(JournalEntry {
        trace_id: crate::proxy::trace::current(),
        at: chrono::Utc::now().timestamp_millis(),
        app: decision.app.clone(),
        provider_id: served_by.map(|(id, _)| id.to_string()),
        explanation: explanation.clone(),
        decision: decision.clone(),
    });
    explanation
}

/// [`publish`], then stores the explanation with the request (CCS-1306)
/// through the batched writer when request logging is on, so the request-log
/// detail shows it after a restart.
pub fn publish_and_store(
    writer: &crate::proxy::usage::writer::DbWriter,
    persist: bool,
    decision: &RoutingDecision,
    served_by: Option<(&str, &str)>,
) -> String {
    let explanation = publish(decision, served_by);
    if persist {
        if let Some(trace_id) = crate::proxy::trace::current() {
            writer.routing(crate::proxy::usage::writer::RoutingWrite {
                trace_id,
                app_type: decision.app.clone(),
                provider_id: served_by.map(|(id, _)| id.to_string()),
                explanation: crate::proxy::usage::writer::clamp_explanation(&explanation),
                created_at: chrono::Utc::now().timestamp(),
            });
        }
    }
    explanation
}

/// The process-wide journal.
pub fn journal() -> &'static RoutingJournal {
    static JOURNAL: std::sync::OnceLock<RoutingJournal> = std::sync::OnceLock::new();
    JOURNAL.get_or_init(RoutingJournal::default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explanation_names_the_reason_for_every_choice() {
        let mut d = RoutingDecision::new("claude");
        d.rule = Some("rule 3 'large'".into());
        d.note(
            "a",
            "A",
            NoteAction::Skipped,
            "cooldown 25s (retry-after: 30)",
        );
        d.attempts.push("B failed: 502".into());
        let text = d.explain(Some("C"));
        assert_eq!(
            text,
            "routed to C because rule 3 'large'; skipped A: cooldown 25s (retry-after: 30); B failed: 502"
        );
        assert_eq!(
            RoutingDecision::new("claude").explain(Some("A")),
            "routed to A (priority order)"
        );
    }

    #[test]
    fn journal_is_bounded_and_searchable() {
        let j = RoutingJournal::default();
        for i in 0..(JOURNAL_CAP + 10) {
            j.push(JournalEntry {
                trace_id: Some(format!("t{i}")),
                at: i as i64,
                app: "claude".into(),
                provider_id: None,
                explanation: String::new(),
                decision: RoutingDecision::new("claude"),
            });
        }
        assert_eq!(j.recent(None, usize::MAX).len(), JOURNAL_CAP);
        assert!(j.by_trace("t0").is_none());
        assert!(j.by_trace(&format!("t{}", JOURNAL_CAP + 9)).is_some());
        assert!(j.recent(Some("codex"), 10).is_empty());
    }
}

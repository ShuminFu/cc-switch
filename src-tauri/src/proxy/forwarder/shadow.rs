//! Shadow requests (CCS-712): mirror a sampled request to a candidate
//! provider in the background and compare the answers. Streaming requests
//! are mirrored as streams (CCS-1311): the client's stream passes through a
//! copying tee chunk by chunk (its time to first token is unchanged), the
//! mirror's stream is read to its end in the background, and both answers'
//! text and usage are gathered from their events.
//!
//! The mirror is planned before forwarding (sampling, a mirror slot, then
//! the request copy) and launched once the client's own response headers
//! arrived. The client's body is passed through a tee that only copies
//! bytes; the mirror runs on its own task with its own forwarder (no
//! failover, no status counters, separate session stores) and never touches
//! the client response.
//!
//! CCS-1010: a mirror is spent for real, so its usage is written like any
//! request (`data_source = 'shadow'`: hidden from the dashboards, counted
//! in the spend counters and the inbound key's budget) and priced by the
//! usage calculator. A mirror's 429 or exhausted-quota headers cool the
//! candidate down only when the app's `shadowCoolsCandidate` is set.

use super::*;
use crate::proxy::handler_context::RequestContext;
use crate::proxy::routing::shadow::{self, ShadowSample};
use crate::proxy::server::ProxyState;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

/// Largest client body copied for the comparison.
const MAX_COMPARED_BYTES: usize = 2 * 1024 * 1024;

/// A mirror decided for one request.
pub(crate) struct ShadowPlan {
    app: AppType,
    candidate: Provider,
    method: http::Method,
    body: Value,
    headers: axum::http::HeaderMap,
    forwarder: RequestForwarder,
    snapshot: Arc<crate::proxy::routing::RoutingSnapshot>,
    started: Instant,
    timeout: Duration,
    /// The app's mirror slot, taken before the request was copied.
    _slot: shadow::InFlight<'static>,
    /// Model the client asked for.
    request_model: String,
    /// Inbound key of the client request (the mirror is charged to it).
    inbound_key_id: Option<String>,
    /// Whether usage rows are stored (usage logging on).
    persist: bool,
    /// Whether the mirror's rate-limit signals reach the shared router.
    cools_candidate: bool,
    /// Prompt token estimate of the request (CCS-1107: computed once).
    token_estimate: u64,
    /// Whether the client streams (the mirror then streams too).
    streaming: bool,
}

/// Samples the app's shadow shares for a request; `None` when nothing is
/// mirrored. Called before forwarding (the body is copied only when
/// sampled).
pub(crate) async fn plan(
    state: &ProxyState,
    ctx: &RequestContext,
    method: &http::Method,
    body: &Value,
    headers: &axum::http::HeaderMap,
    is_stream: bool,
) -> Option<ShadowPlan> {
    if *method != http::Method::POST || !body.is_object() {
        return None;
    }
    let snapshot = state.provider_router.snapshot().await.ok()?;
    let app = ctx.app_type_str;
    let policy = snapshot.policy.app(app);
    if policy.shadow.is_empty() {
        return None;
    }
    let share = shadow::pick(&policy.shadow, shadow::roll())?;
    if share.provider_id == ctx.provider.id {
        return None;
    }
    let candidate = snapshot.app(app).providers.get(&share.provider_id)?.clone();
    // CCS-1107: take the slot before copying the request.
    let store = shadow::store();
    let Some(slot) = store.begin(app) else {
        store.record_skip(app, &candidate.id);
        persist_skip(state.provider_router.writer(), app, &candidate.id);
        return None;
    };
    let cools_candidate = policy.shadow_cools_candidate;
    Some(ShadowPlan {
        app: ctx.app_type.clone(),
        candidate,
        method: method.clone(),
        body: body.clone(),
        headers: headers.clone(),
        forwarder: shadow_forwarder(state, ctx),
        snapshot,
        started: Instant::now(),
        timeout: ctx.timeouts.total_non_stream,
        _slot: slot,
        request_model: ctx.request_model.clone(),
        inbound_key_id: ctx.inbound_key_id.clone(),
        persist: crate::proxy::usage::recorder::logging_enabled(state),
        cools_candidate,
        token_estimate: ctx.token_estimate(),
        streaming: is_stream,
    })
}

/// Stores a skipped mirror (CCS-1310).
fn persist_skip(writer: &crate::proxy::usage::writer::DbWriter, app: &str, candidate: &str) {
    writer.shadow_sample(crate::database::shadow_samples::ShadowRow {
        app_type: app.to_string(),
        candidate_id: candidate.to_string(),
        sample: None,
        at: chrono::Utc::now().timestamp_millis(),
    });
}

/// A forwarder for mirrors: one attempt, no failover, its own status and
/// session stores, so nothing it does is seen by client requests.
fn shadow_forwarder(state: &ProxyState, ctx: &RequestContext) -> RequestForwarder {
    RequestForwarder::new(
        state.provider_router.clone(),
        ctx.timeouts,
        false,
        Arc::new(RwLock::new(ProxyStatus::default())),
        Arc::new(RwLock::new(std::collections::HashMap::new())),
        Arc::new(GeminiShadowStore::new()),
        Arc::new(CodexChatHistoryStore::default()),
        state.failover_manager.clone(),
        None,
        String::new(),
        uuid::Uuid::new_v4().to_string(),
        false,
        ctx.rectifier_config.clone(),
        ctx.optimizer_config.clone(),
        ctx.copilot_optimizer_config.clone(),
        0,
    )
}

/// The client body as it was read: bytes and when the last byte arrived.
type PrimaryBody = (Bytes, Duration);

/// Copies a body stream for the comparison while passing it through
/// untouched.
struct TeeBody {
    inner: Pin<Box<dyn futures::Stream<Item = Result<Bytes, std::io::Error>> + Send>>,
    copy: bytes::BytesMut,
    started: Instant,
    done: Option<tokio::sync::oneshot::Sender<PrimaryBody>>,
}

impl futures::Stream for TeeBody {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let polled = self.inner.as_mut().poll_next(cx);
        match &polled {
            Poll::Ready(Some(Ok(chunk))) => {
                if self.copy.len() + chunk.len() <= MAX_COMPARED_BYTES {
                    self.copy.extend_from_slice(chunk);
                } else {
                    // Too large to compare: give up the copy.
                    self.done = None;
                }
            }
            Poll::Ready(None) => {
                if let Some(done) = self.done.take() {
                    let copy = std::mem::take(&mut self.copy).freeze();
                    let _ = done.send((copy, self.started.elapsed()));
                }
            }
            Poll::Ready(Some(Err(_))) => self.done = None,
            Poll::Pending => {}
        }
        polled
    }
}

impl ShadowPlan {
    /// Records the mirror in the routing explanation of a request answered
    /// by `served_by`.
    pub(crate) fn note(
        &self,
        decision: &mut crate::proxy::routing::decision::RoutingDecision,
        served_by: &str,
    ) {
        if served_by != self.candidate.id {
            decision.note(
                &self.candidate.id,
                &self.candidate.name,
                crate::proxy::routing::decision::NoteAction::Noted,
                "shadow copy sent in the background (not returned)",
            );
        }
    }

    /// Starts the mirror for a request `primary` (id) answered with
    /// `response`; returns the response for the client, unchanged apart
    /// from passing through a copying tee.
    pub(crate) fn launch(
        self,
        response: ProxyResponse,
        primary: &Provider,
        primary_model: Option<String>,
        endpoint: &str,
    ) -> ProxyResponse {
        if primary.id == self.candidate.id {
            return response;
        }
        let app_str = self.app.as_str().to_string();
        let (tx, rx) = tokio::sync::oneshot::channel::<PrimaryBody>();
        let response = match response {
            ProxyResponse::Buffered {
                status,
                headers,
                body,
            } => {
                let _ = tx.send((body.clone(), self.started.elapsed()));
                ProxyResponse::buffered(status, headers, body)
            }
            other => {
                let status = other.status();
                let headers = other.headers().clone();
                let tee = TeeBody {
                    inner: Box::pin(other.bytes_stream()),
                    copy: bytes::BytesMut::new(),
                    started: self.started,
                    done: Some(tx),
                };
                ProxyResponse::streamed(status, headers, tee)
            }
        };
        let primary_id = primary.id.clone();
        let endpoint = endpoint.to_string();
        // A plain spawn: the mirror runs outside the client's trace, so the
        // request inspector never sees it; its usage row is its own.
        tokio::spawn(async move {
            self.run(app_str, primary_id, primary_model, endpoint, rx)
                .await;
        });
        response
    }

    async fn run(
        self,
        app: String,
        primary_id: String,
        primary_model: Option<String>,
        endpoint: String,
        primary_rx: tokio::sync::oneshot::Receiver<PrimaryBody>,
    ) {
        let store = shadow::store();
        let candidate_id = self.candidate.id.clone();
        let routing = self.snapshot.app(&app);
        let limits = self
            .snapshot
            .policy
            .app(&app)
            .provider_limits
            .get(&candidate_id)
            .cloned();
        // CCS-705: a mirror never waits for a slot of the candidate.
        let _permit = match limits.filter(|l| !l.is_empty()) {
            Some(limits) => {
                let key = crate::proxy::kinds::BreakerKey::new(&app, &candidate_id);
                let estimate = self.token_estimate;
                match self
                    .forwarder
                    .router
                    .limits()
                    .try_acquire(&key, &limits, estimate, None)
                {
                    Ok(permit) => Some(permit),
                    Err(_) => {
                        store.record_skip(&app, &candidate_id);
                        persist_skip(self.forwarder.router.writer(), &app, &candidate_id);
                        return;
                    }
                }
            }
            None => None,
        };

        let adapter = get_adapter(&self.app);
        let shadow_started = Instant::now();
        let outcome = async {
            let (response, _format, outbound) = self
                .forwarder
                .forward_with(
                    &self.app,
                    &self.method,
                    &self.candidate,
                    &endpoint,
                    &self.body,
                    &self.headers,
                    &Extensions::new(),
                    adapter.as_ref(),
                    false,
                    // CCS-1010: cooldowns from mirrors only when asked for.
                    self.cools_candidate,
                )
                .await?;
            let status = response.status().as_u16();
            let encoding = get_content_encoding(response.headers());
            let raw = tokio::time::timeout(self.timeout, response.bytes())
                .await
                .map_err(|_| ProxyError::Timeout("shadow response body".into()))??;
            Ok::<_, ProxyError>((status, decoded(encoding.as_deref(), raw), outbound))
        }
        .await;
        let shadow_latency = shadow_started.elapsed();

        // The client's answer, if it was read completely.
        let primary = tokio::time::timeout(self.timeout, primary_rx)
            .await
            .ok()
            .and_then(Result::ok);

        // CCS-1311: one JSON answer, or the events of a stream.
        let primary_answer = primary
            .as_ref()
            .and_then(|(bytes, _)| shadow::answer_of(bytes));
        let primary_cost = primary_answer.as_ref().and_then(|(_, usage)| {
            let usage = usage.as_ref()?;
            let model = primary_model.clone().or_else(|| usage.model.clone())?;
            shadow::cost_of(
                &self.snapshot.prices,
                &app,
                &model,
                usage,
                routing.pricing_for(&primary_id).0,
            )
        });

        let mut sample = ShadowSample {
            at: chrono::Utc::now().timestamp_millis(),
            primary_provider_id: primary_id.clone(),
            primary_latency_ms: primary
                .as_ref()
                .map_or(0, |(_, latency)| latency.as_millis() as u64),
            shadow_latency_ms: shadow_latency.as_millis() as u64,
            status: None,
            error: None,
            primary_cost_usd: primary_cost,
            shadow_cost_usd: None,
            similarity: None,
            streaming: self.streaming,
        };
        match outcome {
            Ok((status, body, outbound)) => {
                sample.status = Some(status);
                let shadow_answer = shadow::answer_of(&body);
                if !(200..300).contains(&status) {
                    sample.error = Some(format!("HTTP {status}"));
                } else if let Some((shadow_text, shadow_usage)) = shadow_answer {
                    // CCS-1010: the mirror's usage is written and priced like
                    // any request; the report shows that logged cost.
                    if let Some(usage) = shadow_usage {
                        sample.shadow_cost_usd = self
                            .write_usage(&app, usage, outbound.clone(), status, shadow_latency)
                            .await;
                    }
                    sample.similarity = primary_answer.as_ref().and_then(|(primary_text, _)| {
                        shadow::similarity(primary_text, &shadow_text)
                    });
                } else {
                    sample.error = Some("unreadable response".into());
                }
            }
            Err(e) => {
                sample.status = match &e {
                    ProxyError::UpstreamError { status, .. } => Some(*status),
                    _ => None,
                };
                sample.error = Some(attempt_error_label(&e));
            }
        }
        log::debug!(
            "[{app}] [Shadow] {candidate_id}: {}ms vs {}ms, similarity {:?}, error {:?}",
            sample.shadow_latency_ms,
            sample.primary_latency_ms,
            sample.similarity,
            sample.error
        );
        // CCS-1310: stored, so the report survives a restart.
        self.forwarder
            .router
            .writer()
            .shadow_sample(crate::database::shadow_samples::ShadowRow {
                app_type: app.clone(),
                candidate_id: candidate_id.clone(),
                sample: Some(sample.clone()),
                at: sample.at,
            });
        store.record(&app, &candidate_id, sample);
    }
}

impl ShadowPlan {
    /// Writes the mirror's usage row (`data_source = 'shadow'`) through the
    /// batched writer: priced by the usage calculator, added to the spend
    /// counters and charged to the client's inbound key. Returns the logged
    /// cost.
    async fn write_usage(
        &self,
        app: &str,
        usage: crate::proxy::usage::parser::TokenUsage,
        outbound: Option<String>,
        status: u16,
        latency: Duration,
    ) -> Option<f64> {
        use crate::proxy::kinds::PricingSource;
        let (multiplier, source) = self.snapshot.app(app).pricing_for(&self.candidate.id);
        let outbound_model = outbound.unwrap_or_else(|| self.request_model.clone());
        let model = usage
            .model
            .clone()
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| outbound_model.clone());
        let pricing_model = if source == PricingSource::Request {
            outbound_model
        } else {
            model.clone()
        };
        let row = crate::proxy::usage::writer::UsageWrite {
            request_id: format!("shadow:{}", uuid::Uuid::new_v4().simple()),
            provider_id: self.candidate.id.clone(),
            app_type: app.to_string(),
            model,
            request_model: self.request_model.clone(),
            pricing_model,
            usage,
            multiplier,
            latency_ms: latency.as_millis() as u64,
            first_token_ms: None,
            status_code: status,
            session_id: None,
            is_streaming: self.streaming,
            inbound_key_id: self.inbound_key_id.clone(),
            persist: self.persist,
            data_source: crate::proxy::usage::writer::DATA_SOURCE_SHADOW,
        };
        let router = &self.forwarder.router;
        let routing = router.on_usage_written(self.snapshot.clone());
        let key = self.inbound_key_id.clone();
        let cost = Arc::new(std::sync::Mutex::new(None));
        let seen = cost.clone();
        let on_written: crate::proxy::usage::writer::OnWritten =
            Box::new(move |log: &crate::proxy::usage::logger::RequestLog| {
                if let Some(callback) = routing {
                    callback(log);
                }
                let usd = log
                    .cost
                    .as_ref()
                    .and_then(|c| rust_decimal::prelude::ToPrimitive::to_f64(&c.total_cost));
                if let (Some(key), Some(usd)) = (&key, usd) {
                    crate::proxy::inbound_keys::add_spend(key, usd);
                }
                *seen.lock().unwrap_or_else(|e| e.into_inner()) = usd;
            });
        router.writer().usage(row, Some(on_written)).await.ok()?;
        let logged = *cost.lock().unwrap_or_else(|e| e.into_inner());
        logged
    }
}

fn decoded(encoding: Option<&str>, raw: Bytes) -> Bytes {
    match encoding {
        Some(encoding) => match decompress_body(encoding, &raw) {
            Ok(Some(plain)) => Bytes::from(plain),
            _ => raw,
        },
        None => raw,
    }
}

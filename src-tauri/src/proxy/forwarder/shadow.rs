//! Shadow requests (CCS-712): mirror a sampled non-streaming request to a
//! candidate provider in the background and compare the answers.
//!
//! The mirror is planned before forwarding (sampling, request copy) and
//! launched once the client's own response headers arrived. The client's
//! body is passed through a tee that only copies bytes; the mirror runs on
//! its own task with its own forwarder (no failover, no status counters,
//! separate session stores) and never touches the client response.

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
}

/// Samples the app's shadow shares for a non-streaming request; `None`
/// when nothing is mirrored. Called before forwarding (the body is copied
/// only when sampled).
pub(crate) async fn plan(
    state: &ProxyState,
    ctx: &RequestContext,
    method: &http::Method,
    body: &Value,
    headers: &axum::http::HeaderMap,
    is_stream: bool,
) -> Option<ShadowPlan> {
    if is_stream || *method != http::Method::POST || !body.is_object() {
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
    })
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
        if primary.id == self.candidate.id || response.is_sse() {
            return response;
        }
        let store = shadow::store();
        let app_str = self.app.as_str().to_string();
        let Some(slot) = store.begin(&app_str) else {
            store.record_skip(&app_str, &self.candidate.id);
            return response;
        };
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
        // request inspector and usage log never see it.
        tokio::spawn(async move {
            let _slot = slot;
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
                let estimate = crate::proxy::routing::limits::estimate_request_tokens(&self.body);
                match self
                    .forwarder
                    .router
                    .limits()
                    .try_acquire(&key, &limits, estimate, None)
                {
                    Ok(permit) => Some(permit),
                    Err(_) => {
                        store.record_skip(&app, &candidate_id);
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
                .forward(
                    &self.app,
                    &self.method,
                    &self.candidate,
                    &endpoint,
                    &self.body,
                    &self.headers,
                    &Extensions::new(),
                    adapter.as_ref(),
                    false,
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

        let multiplier = |id: &str| {
            rust_decimal::prelude::ToPrimitive::to_f64(&routing.pricing_for(id).0).unwrap_or(1.0)
        };
        let primary_json = primary
            .as_ref()
            .and_then(|(bytes, _)| serde_json::from_slice::<Value>(bytes).ok());
        let primary_cost = primary_json.as_ref().and_then(|body| {
            let usage = shadow::usage_of(body)?;
            let model = primary_model.clone().or_else(|| usage.model.clone())?;
            shadow::cost_of(
                &self.snapshot.prices,
                &model,
                &usage,
                multiplier(&primary_id),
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
        };
        match outcome {
            Ok((status, body, outbound)) => {
                sample.status = Some(status);
                let shadow_json = serde_json::from_slice::<Value>(&body).ok();
                if !(200..300).contains(&status) {
                    sample.error = Some(format!("HTTP {status}"));
                } else if let Some(shadow_json) = &shadow_json {
                    sample.shadow_cost_usd = shadow::usage_of(shadow_json).and_then(|usage| {
                        let model = outbound.clone().or_else(|| usage.model.clone())?;
                        shadow::cost_of(
                            &self.snapshot.prices,
                            &model,
                            &usage,
                            multiplier(&candidate_id),
                        )
                    });
                    sample.similarity = primary_json.as_ref().and_then(|primary| {
                        shadow::similarity(
                            &shadow::response_text(primary),
                            &shadow::response_text(shadow_json),
                        )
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
        store.record(&app, &candidate_id, sample);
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

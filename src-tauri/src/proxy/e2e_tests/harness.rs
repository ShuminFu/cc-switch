//! Multi-app harness helpers (CA-14, RT-03…RT-08, QA-06).

use super::*;

/// Settings for a Codex provider pointing at `url` (plain Responses upstream).
pub(super) fn codex_settings(id: &str, url: &str) -> Value {
    json!({ "base_url": url, "apiKey": format!("key-{id}") })
}

impl Harness {
    /// Start the proxy for `app` with providers `(id, settings_config)` in
    /// priority order; `customize` adjusts each provider before it is saved.
    pub(super) async fn app(
        app: &str,
        providers: &[(&str, Value)],
        failover: bool,
        customize: impl Fn(&str, &mut Provider),
    ) -> Self {
        let home = TestHome::new();
        let db = Arc::new(Database::memory().unwrap());
        for (id, settings) in providers {
            let mut provider =
                Provider::with_id(id.to_string(), id.to_uppercase(), settings.clone(), None);
            customize(id, &mut provider);
            db.save_provider(app, &provider).unwrap();
            if failover {
                db.add_to_failover_queue(app, id).unwrap();
            }
        }
        let first = providers[0].0;
        db.set_current_provider(app, first).unwrap();
        let app_type: AppType = app.parse().unwrap();
        crate::settings::set_current_provider(&app_type, Some(first)).unwrap();

        let mut cfg_app = db.get_proxy_config_for_app(app).await.unwrap();
        cfg_app.enabled = true;
        cfg_app.auto_failover_enabled = failover;
        cfg_app.max_retries = providers.len() as u32;
        cfg_app.streaming_first_byte_timeout = 5;
        cfg_app.streaming_idle_timeout = 2;
        cfg_app.non_streaming_timeout = 20;
        db.update_proxy_config_for_app(cfg_app).await.unwrap();

        let mut cfg = db.get_proxy_config().await.unwrap();
        cfg.listen_port = 0;
        db.update_proxy_config(cfg).await.unwrap();

        let service = ProxyService::new(db.clone());
        let info = service.start().await.expect("start proxy");
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap();
        Self {
            _home: home,
            db,
            service,
            base: format!("http://127.0.0.1:{}", info.port),
            client,
        }
    }

    /// POST `body` to `path` with extra headers.
    pub(super) async fn post(
        &self,
        path: &str,
        body: impl Into<reqwest::Body>,
        headers: &[(&str, &str)],
    ) -> reqwest::Response {
        let mut req = self
            .client
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/json");
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        req.body(body).send().await.expect("request")
    }
}

/// A Responses API reply.
pub(super) fn responses_reply(text: &str) -> Value {
    json!({
        "id": "resp_1",
        "object": "response",
        "status": "completed",
        "model": "gpt-test",
        "output": [{
            "type": "message",
            "id": "msg_1",
            "role": "assistant",
            "status": "completed",
            "content": [{"type": "output_text", "text": text, "annotations": []}]
        }],
        "usage": {"input_tokens": 7, "output_tokens": 3, "total_tokens": 10}
    })
}

/// Send `body` to `path` from a separate OS thread and return the peak heap
/// allocated on *this* thread (the proxy's runtime) meanwhile.
pub(super) async fn peak_for_path(
    h: &Harness,
    path: &str,
    body: Bytes,
    headers: Vec<(&'static str, String)>,
) -> (usize, u16) {
    let url = format!("{}{path}", h.base);
    crate::test_alloc::start();
    let client = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let mut req = reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .post(url)
                .header("content-type", "application/json");
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let resp = req.body(body).send().await.expect("request");
            let status = resp.status().as_u16();
            let _ = resp.bytes().await;
            status
        })
    });
    let status = loop {
        if client.is_finished() {
            break client.join().unwrap();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    (crate::test_alloc::stop(), status)
}

/// An upstream on its own OS thread that drops request bodies unread (so
/// they never count against the measuring thread) and answers `status` with
/// `payload`.
pub(super) fn plain_upstream_with(status: u16, payload: Value) -> String {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let app = axum::Router::new()
                .fallback(move |body: Bytes| {
                    let payload = payload.to_string();
                    async move {
                        drop(body);
                        Response::builder()
                            .status(status)
                            .header("content-type", "application/json")
                            .body(Body::from(payload))
                            .unwrap()
                    }
                })
                .layer(axum::extract::DefaultBodyLimit::disable());
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(format!("http://{}", listener.local_addr().unwrap()))
                .unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    rx.recv().unwrap()
}

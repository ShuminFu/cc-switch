//! CA-14: Codex request bodies are parsed from frames (and decompressed as a
//! stream), like the Claude and Gemini handlers since NX-01.

use super::harness::*;
use super::*;

fn big_codex_request(bytes: usize) -> String {
    format!(
        r#"{{"model":"gpt-test","stream":false,"input":[{{"role":"user","content":"{}"}}]}}"#,
        "x".repeat(bytes)
    )
}

fn zstd(data: &[u8]) -> Vec<u8> {
    zstd::stream::encode_all(std::io::Cursor::new(data), 1).unwrap()
}

async fn codex_peaks(body: Bytes, headers: Vec<(&'static str, String)>) -> (usize, usize) {
    let ok = plain_upstream_with(200, responses_reply("ok"));
    let single = Harness::app(
        "codex",
        &[("p1", codex_settings("p1", &ok))],
        true,
        |_, _| {},
    )
    .await;
    let (one, status) =
        peak_for_path(&single, "/v1/responses", body.clone(), headers.clone()).await;
    assert_eq!(status, 200);
    single.shutdown().await;

    let down = json!({"error": {"message": "down"}});
    let failover = Harness::app(
        "codex",
        &[
            (
                "p1",
                codex_settings("p1", &plain_upstream_with(503, down.clone())),
            ),
            ("p2", codex_settings("p2", &plain_upstream_with(502, down))),
            (
                "p3",
                codex_settings("p3", &plain_upstream_with(200, responses_reply("ok"))),
            ),
        ],
        true,
        |_, _| {},
    )
    .await;
    let (three, status) = peak_for_path(&failover, "/v1/responses", body, headers).await;
    assert_eq!(status, 200);
    failover.shutdown().await;
    (one, three)
}

/// CA-14 acceptance: a 50 MB Codex `/responses` request peaks below 1.5x the
/// body for 1 and 3 attempts, sent plain and zstd-compressed.
#[tokio::test]
#[serial]
async fn codex_responses_attempts_do_not_copy_a_large_request_body() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    const BODY: usize = 50 * 1024 * 1024;
    let request = big_codex_request(BODY);
    let compressed = Bytes::from(zstd(request.as_bytes()));
    let plain = Bytes::from(request);

    let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
    for (label, body, headers) in [
        ("plain", plain, vec![]),
        (
            "zstd",
            compressed,
            vec![("content-encoding", "zstd".to_string())],
        ),
    ] {
        let (one, three) = codex_peaks(body, headers).await;
        eprintln!(
            "CA-14 Codex {label} peak heap: 1 attempt {:.1} MB, 3 attempts {:.1} MB (body {:.1} MB)",
            mb(one),
            mb(three),
            mb(BODY)
        );
        for (attempts, peak) in [(1, one), (3, three)] {
            assert!(
                peak < BODY + BODY / 2,
                "{label}: {attempts} attempt(s) peaked at {peak} bytes (>= 1.5x the body)"
            );
        }
        assert!(
            three < one + BODY / 10,
            "{label}: extra attempts must not copy the body: {three} vs {one}"
        );
    }
}

/// CA-14: a compressed Codex request reaches the upstream as plain JSON
/// (no stale `Content-Encoding`), byte-for-byte what an uncompressed request
/// produces, for the streamed (zstd, gzip) and buffered (deflate) decoders;
/// a corrupt body is a 400 without an upstream call.
#[tokio::test]
#[serial]
async fn compressed_codex_requests_reach_the_upstream_decoded() {
    use std::io::Write;
    let upstream = MockUpstream::default();
    upstream.always(MockResponse::Json(200, responses_reply("ok")));
    let url = upstream.clone().serve().await;
    let h = Harness::app(
        "codex",
        &[("p1", codex_settings("p1", &url))],
        false,
        |_, _| {},
    )
    .await;

    let request = json!({
        "model": "gpt-test",
        "stream": false,
        "input": [{"role": "user", "content": "é \"q\" 中\n".repeat(400_000)}],
    })
    .to_string();
    let resp = h.post("/v1/responses", request.clone(), &[]).await;
    assert_eq!(resp.status(), 200);
    let expected = upstream.raw_bodies.lock().unwrap()[0].clone();

    let gzip = {
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(request.as_bytes()).unwrap();
        enc.finish().unwrap()
    };
    let deflate = {
        let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        enc.write_all(request.as_bytes()).unwrap();
        enc.finish().unwrap()
    };
    for (encoding, body) in [
        ("zstd", zstd(request.as_bytes())),
        ("gzip", gzip),
        ("deflate", deflate),
    ] {
        let resp = h
            .post("/v1/responses", body, &[("content-encoding", encoding)])
            .await;
        assert_eq!(resp.status(), 200, "{encoding}");
        let sent = upstream.raw_bodies.lock().unwrap().last().cloned().unwrap();
        assert!(sent == expected, "{encoding}: wire bytes differ");
        let headers = upstream.last_headers.lock().unwrap().clone().unwrap();
        assert!(headers.get("content-encoding").is_none(), "{encoding}");
    }

    let hits = upstream.hits();
    let resp = h
        .post(
            "/v1/responses",
            b"definitely not zstd".to_vec(),
            &[("content-encoding", "zstd")],
        )
        .await;
    assert_eq!(resp.status(), 400);
    assert_eq!(upstream.hits(), hits);
    h.shutdown().await;
}

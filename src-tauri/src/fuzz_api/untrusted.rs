//! QA-03: fuzz entry points for the parsers that take untrusted input: the
//! local API connection, declarative plugin documents and the files they
//! edit, the signed catalog index, team bundles and the proxy's frame-wise
//! JSON reader. Each one checks an invariant, not only "no panic".

use std::sync::Arc;

use serde_json::Value;

/// The proxy's frame-wise JSON reader (ADR-0013) must agree with
/// `serde_json::from_slice`. The first byte picks the frame size and the
/// long-string threshold (lowered from 64 KB so small inputs reach the
/// scanner, the unescaper and the array splitting).
pub fn inbound_json(data: &[u8]) {
    let Some((&control, body)) = data.split_first() else {
        return;
    };
    let frame = usize::from(control & 0x1F).max(1);
    let long_string = usize::from(control >> 5) * 2 + 1;
    let frames: Vec<bytes::Bytes> = body
        .chunks(frame)
        .map(bytes::Bytes::copy_from_slice)
        .collect();
    let split = crate::proxy::inbound_json::parse_frames_split(frames, long_string);
    let whole = serde_json::from_slice::<Value>(body);
    match (split, whole) {
        (Ok(a), Ok(b)) => assert_eq!(a, b, "split parse differs from serde_json"),
        (Err(_), Err(_)) => {}
        (a, b) => panic!(
            "split parse and serde_json disagree: split ok = {}, serde_json ok = {}",
            a.is_ok(),
            b.is_ok()
        ),
    }
}

/// A declarative plugin document (`parse_manifest`). An accepted manifest
/// serializes to a document that parses back to the same value.
pub fn plugin_manifest(data: &[u8]) {
    let reserved: std::collections::HashSet<String> = crate::app_adapter::adapters()
        .map(|a| a.id().to_string())
        .collect();
    let parse = crate::services::declarative_apps::plugins::parse_manifest;
    if let Ok(manifest) = parse(data, &reserved) {
        let text = serde_json::to_vec(&manifest).expect("manifest serializes");
        let again = parse(&text, &reserved).expect("a serialized manifest parses again");
        assert_eq!(manifest, again, "manifest round trip");
    }
}

/// The declarative engine's JSON / TOML / YAML editing (the files a plugin
/// app declares). `data` = `<format byte><key.path>\0<json value>\0
/// <document>`; a value that is not JSON removes the key. An edit either
/// fails or produces a document that parses again.
pub fn declarative_formats(data: &[u8]) {
    use crate::services::declarative_apps::formats::{yaml, Document};
    let Some((&format, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    let mut parts = text.splitn(3, '\0');
    let (path, value, doc) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let segs: Vec<&str> = path.split('.').collect();
    let value = serde_json::from_str::<Value>(value).ok();
    match format % 3 {
        0 => {
            let Ok(parsed) = doc.parse::<toml_edit::DocumentMut>() else {
                return;
            };
            let mut document = Document::Toml(parsed);
            let _ = document.to_json();
            if document.set(&segs, value).is_ok() {
                let out = document.render().expect("TOML renders");
                if let Err(e) = out.parse::<toml_edit::DocumentMut>() {
                    panic!("edited TOML does not parse again: {e}\n{out}");
                }
            }
        }
        1 => {
            if let Ok(out) = yaml::set(doc, &segs, value.as_ref()) {
                yaml::parse(&out).expect("edited YAML parses again");
            }
        }
        _ => {
            let Ok(Value::Object(map)) = serde_json::from_str(doc) else {
                return;
            };
            let mut document = Document::Json(map);
            if document.set(&segs, value).is_ok() {
                let out = document.render().expect("JSON renders");
                serde_json::from_str::<Value>(&out).expect("edited JSON parses again");
            }
        }
    }
}

/// The signed catalog index. `data` = `<signature>\0<document>`: the
/// signature is checked against the release key (and decoded as a key, for
/// the key parser), then the document is parsed. An accepted catalog
/// serializes to a document that parses back to the same value.
pub fn catalog(data: &[u8]) {
    use crate::services::catalog;
    let split = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    let signature = &data[..split];
    let body = data.get(split + 1..).unwrap_or_default();
    if let Ok(signature) = std::str::from_utf8(signature) {
        let _ = catalog::verify(body, signature, catalog::RELEASE_PUBKEY);
        let _ = catalog::validate_public_key(signature);
    }
    if let Ok(parsed) = catalog::parse(body) {
        let text = serde_json::to_vec(&parsed).expect("catalog serializes");
        let again = catalog::parse(&text).expect("a serialized catalog parses again");
        assert_eq!(parsed, again, "catalog round trip");
    }
}

/// A team bundle, policy section included (`parse_bundle`). An accepted
/// bundle serializes to a document that is accepted again.
pub fn team_bundle(data: &[u8]) {
    use crate::services::team_bundle;
    if let Ok(bundle) = team_bundle::parse_bundle(data) {
        let text = serde_json::to_vec(&bundle).expect("bundle serializes");
        if let Err(e) = team_bundle::parse_bundle(&text) {
            panic!("a serialized bundle is rejected: {e}");
        }
    }
}

/// Point HOME and the app's data directory at a fresh temporary directory
/// for the rest of the process. The `local_api` fuzz binary calls this once,
/// so methods only ever touch throwaway files.
pub fn isolate_home() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("cc-switch-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fuzz home");
    for var in ["HOME", "USERPROFILE", "CC_SWITCH_TEST_HOME"] {
        std::env::set_var(var, &dir);
    }
    dir
}

/// The bytes the client sends: an `auth` line first when `authed`, then
/// `input` without the `proxy.start` lines (they would bind a port).
fn client_stream(input: &[u8], authed: bool) -> Vec<u8> {
    let mut stream = Vec::with_capacity(input.len() + 96);
    if authed {
        stream.extend_from_slice(
            br#"{"jsonrpc":"2.0","id":0,"method":"auth","params":{"token":"fuzz-token"}}"#,
        );
        stream.push(b'\n');
    }
    let mut lines = input.split(|b| *b == b'\n').peekable();
    while let Some(line) = lines.next() {
        let starts_proxy = serde_json::from_slice::<Value>(line)
            .ok()
            .is_some_and(|v| v.get("method").and_then(Value::as_str) == Some("proxy.start"));
        if !starts_proxy {
            stream.extend_from_slice(line);
            if lines.peek().is_some() {
                stream.push(b'\n');
            }
        }
    }
    stream
}

/// One local API connection (JSON-RPC lines, `local_api::server::handle`)
/// over an in-memory stream with an in-memory database. An odd first byte
/// authenticates first; otherwise the token is random, so no request may get
/// a result. Every response line must be JSON-RPC 2.0. Does nothing unless
/// [`isolate_home`] (or a test home) set `CC_SWITCH_TEST_HOME`.
pub fn local_api(data: &[u8]) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    if std::env::var_os("CC_SWITCH_TEST_HOME").is_none() {
        return;
    }
    let (authed, input) = match data.split_first() {
        Some((&b, rest)) => (b & 1 == 1, rest),
        None => (false, data),
    };
    let token = if authed {
        "fuzz-token".to_string()
    } else {
        uuid::Uuid::new_v4().to_string()
    };
    let stream = client_stream(input, authed);
    let Ok(db) = crate::database::Database::memory() else {
        return;
    };
    let ctx = Arc::new(crate::local_api::methods::ApiContext {
        state: crate::store::AppState::new(Arc::new(db)),
        events: Arc::new(crate::local_api::NoEvents),
    });
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let output = runtime.block_on(async move {
        let (client, server) = tokio::io::duplex(64 * 1024);
        let (mut reader, mut writer) = tokio::io::split(client);
        let write = async move {
            let _ = writer.write_all(&stream).await;
            let _ = writer.shutdown().await;
        };
        let read = async move {
            let mut out = Vec::new();
            let _ = reader.read_to_end(&mut out).await;
            out
        };
        let serve = crate::local_api::server::handle(server, ctx, Arc::new(token));
        let ((), (), out) = tokio::join!(write, serve, read);
        out
    });
    for line in output.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        let v: Value = serde_json::from_slice(line).expect("every response line is JSON");
        assert_eq!(v["jsonrpc"], "2.0", "response without jsonrpc 2.0: {v}");
        if !authed {
            assert!(v.get("result").is_none(), "result without auth: {v}");
        }
    }
}

//! SR-02: entry points for the cargo-fuzz targets in `fuzz/` (feature
//! `fuzzing`). They also run on stable as a seeded mutation smoke test
//! (`cargo test --lib fuzz_api`). Not part of the app's API.

/// Feed `data` to the SSE splitter in chunks whose size comes from the
/// first byte, as the proxy does with network reads.
pub fn sse(data: &[u8]) {
    let chunk = usize::from(data.first().copied().unwrap_or(1) % 64).max(1);
    let mut buffer = String::new();
    let mut remainder = Vec::new();
    for part in data.chunks(chunk) {
        crate::proxy::sse::append_utf8_safe(&mut buffer, &mut remainder, part);
        while let Some(block) = crate::proxy::sse::take_sse_block(&mut buffer) {
            for line in crate::proxy::sse::sse_block_lines(&block) {
                if let Some(data) = crate::proxy::sse::strip_sse_field(&line, "data") {
                    let _ = serde_json::from_str::<serde_json::Value>(data);
                }
            }
        }
    }
}

/// Parse `data` as a deep link (with signature verification against no
/// trusted keys) and merge its embedded config.
pub fn deeplink(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(request) = crate::deeplink::parse_deeplink_url_with_keys(text, &[]) {
        if request.config_url.is_none() {
            let _ = crate::deeplink::parse_and_merge_config(&request);
        }
    }
}

/// `data` = `<base>\0<patch>`: JSON deep merge/remove/subset when both
/// halves are JSON, and the TOML common-config snippet merge.
pub fn config_merge(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (base, patch) = text.split_once('\0').unwrap_or((text, ""));
    crate::services::provider::fuzz_config_merge(base, patch);
}

mod untrusted;
pub use untrusted::{
    catalog, declarative_formats, inbound_json, isolate_home, local_api, plugin_manifest,
    team_bundle,
};

#[cfg(test)]
mod tests {
    //! Stable-Rust smoke fuzzing: mutate seed inputs with a fixed-seed
    //! PRNG and make sure no entry point panics.

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    const INTERESTING: &[&[u8]] = &[
        b"\n\n",
        b"\r\n\r\n",
        b"\r\r",
        b"data:",
        b"data: ",
        b"event: ",
        b"{",
        b"}",
        b"[",
        b"\"",
        b"\0",
        b"=",
        b"&",
        b"%",
        b"%ZZ",
        b"%00",
        b"+",
        b"\xF0\x9F\x98",
        b"\xC3",
        b"[[a]]",
        b"[a.b]",
        b"a = ",
        b"sig=",
        b"\\u0000",
        b"\xFF",
    ];

    fn mutate(rng: &mut Rng, seed: &[u8]) -> Vec<u8> {
        let mut v = seed.to_vec();
        for _ in 0..=rng.below(8) {
            match rng.below(5) {
                0 if !v.is_empty() => {
                    let i = rng.below(v.len());
                    v[i] = rng.next() as u8;
                }
                1 if !v.is_empty() => {
                    let i = rng.below(v.len());
                    let len = rng.below(v.len() - i + 1);
                    v.drain(i..i + len);
                }
                2 => {
                    let i = rng.below(v.len() + 1);
                    let tok = INTERESTING[rng.below(INTERESTING.len())];
                    v.splice(i..i, tok.iter().copied());
                }
                3 if !v.is_empty() => {
                    let i = rng.below(v.len());
                    let len = rng.below(v.len() - i + 1).min(64);
                    let copy = v[i..i + len].to_vec();
                    let at = rng.below(v.len() + 1);
                    v.splice(at..at, copy);
                }
                _ => v.push(rng.next() as u8),
            }
        }
        v
    }

    /// `CCS_FUZZ_ITERS` raises the iteration count for a longer local
    /// run (e.g. `CCS_FUZZ_ITERS=5000000 cargo test --lib fuzz_api`).
    fn run(seeds: &[&[u8]], f: fn(&[u8]), iterations: usize, seed: u64) {
        let iterations = std::env::var("CCS_FUZZ_ITERS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(iterations);
        let seed = std::env::var("CCS_FUZZ_SEED")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(seed);
        let mut rng = Rng(seed);
        for seed in seeds {
            f(seed);
        }
        for _ in 0..iterations {
            let s = seeds[rng.below(seeds.len())];
            f(&mutate(&mut rng, s));
        }
    }

    #[test]
    fn sse_smoke() {
        run(
            &[
                b"\x07event: message_start\ndata: {\"type\":\"message_start\"}\n\ndata: [DONE]\n\n",
                b"\x01data: a\r\ndata: b\r\n\r\n: comment\r\rid: 1\n\n",
                "\x03data: {\"text\":\"\u{4f60}\u{597d}\"}\n\n".as_bytes(),
            ],
            super::sse,
            20_000,
            0x5EED_0001,
        );
    }

    #[test]
    fn deeplink_smoke() {
        run(
            &[
                b"ccswitch://v1/import?resource=provider&app=claude&name=Test&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-test",
                b"ccswitch://v1/import?resource=mcp&apps=claude,codex&name=x&config=eyJtY3BTZXJ2ZXJzIjp7fX0",
                b"ccswitch://v1/import?resource=prompt&app=claude&name=p&content=IyBIZWxsbw",
                b"ccswitch://v1/import?resource=skill&repo=a/b&directory=c",
                b"ccswitch://v1/import?resource=profile&action=activate&name=x&scope=claude",
                b"ccswitch://v1/import?resource=provider&app=codex&name=c&configFormat=toml&config=bW9kZWwgPSAieCIK&sig=dW50cnVzdGVk",
            ],
            super::deeplink,
            20_000,
            0x5EED_0002,
        );
    }

    #[test]
    fn config_merge_smoke() {
        run(
            &[
                b"{\"env\":{\"A\":\"1\",\"list\":[1,2,{\"x\":1}]}}\0{\"env\":{\"B\":2,\"list\":[{\"x\":1}]}}",
                b"model = \"gpt\"\n[model_providers.a]\nbase_url = \"x\"\n\0[model_providers.a]\nwire_api = \"responses\"\n[[b]]\nc = 1\n",
                b"a = [1, {b = 2}]\n\0a = [{b = 2}]\n[x.y]\nz = true\n",
            ],
            super::config_merge,
            20_000,
            0x5EED_0003,
        );
    }

    /// QA-03: the committed seeds (`fuzz/seeds/<target>/`, from the unit
    /// test fixtures) and crash reproducers (`fuzz/regressions/<target>/`).
    fn corpus(target: &str) -> Vec<Vec<u8>> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz");
        let mut out = Vec::new();
        for sub in ["seeds", "regressions"] {
            let Ok(entries) = std::fs::read_dir(root.join(sub).join(target)) else {
                continue;
            };
            let mut paths: Vec<_> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
            paths.sort();
            out.extend(paths.iter().map(|p| std::fs::read(p).expect("corpus file")));
        }
        assert!(!out.is_empty(), "no seeds for {target}");
        out
    }

    fn run_corpus(target: &str, f: fn(&[u8]), iterations: usize, seed: u64) {
        let files = corpus(target);
        let seeds: Vec<&[u8]> = files.iter().map(Vec::as_slice).collect();
        run(&seeds, f, iterations, seed);
    }

    #[test]
    fn inbound_json_smoke() {
        run_corpus("inbound_json", super::inbound_json, 20_000, 0x5EED_0004);
    }

    #[test]
    fn plugin_manifest_smoke() {
        run_corpus(
            "plugin_manifest",
            super::plugin_manifest,
            20_000,
            0x5EED_0005,
        );
    }

    #[test]
    fn declarative_formats_smoke() {
        run_corpus(
            "declarative_formats",
            super::declarative_formats,
            20_000,
            0x5EED_0006,
        );
    }

    #[test]
    fn catalog_smoke() {
        run_corpus("catalog", super::catalog, 20_000, 0x5EED_0007);
    }

    #[test]
    fn team_bundle_smoke() {
        run_corpus("team_bundle", super::team_bundle, 20_000, 0x5EED_0008);
    }

    #[test]
    #[serial_test::serial]
    fn local_api_smoke() {
        let _home = crate::test_support::TestHome::new();
        run_corpus("local_api", super::local_api, 500, 0x5EED_0009);
    }
}

//! RT-08: cost of scanning an outbound prompt for secrets.
//!
//! A 1 MB Claude request (mixed English, code and CJK text, no secrets, so
//! the whole prompt is scanned) through `secret_scan::scan_body`. Budget:
//! < 5 ms per request (numbers in docs/dev/performance.md). Run with
//! `cargo bench --features bench --bench secret_scan`.

use cc_switch_lib::bench_api::secret_scan_body;
use criterion::{black_box, criterion_group, criterion_main, Criterion, Throughput};
use serde_json::json;

fn megabyte_request() -> serde_json::Value {
    let chunk = "Refactor fn main() { let total = items.iter().map(|x| x.price).sum::<f64>(); } \
                 because MAX_TOKENS=4096 is too low; 请检查配置文件中的设置。 ";
    let messages: Vec<serde_json::Value> = (0..64)
        .map(|i| {
            json!({
                "role": if i % 2 == 0 { "user" } else { "assistant" },
                "content": [{"type": "text", "text": chunk.repeat(1024 * 1024 / 64 / chunk.len())}],
            })
        })
        .collect();
    json!({"model": "claude-sonnet-4-5", "system": "You are a coding agent.", "messages": messages})
}

fn scan(c: &mut Criterion) {
    let body = megabyte_request();
    let bytes = body.to_string().len() as u64;
    let mut group = c.benchmark_group("secret_scan");
    group.throughput(Throughput::Bytes(bytes));
    group.bench_function("scan/1mb_prompt", |b| {
        b.iter(|| black_box(secret_scan_body(black_box(&body)).len()))
    });
    group.finish();
}

criterion_group!(benches, scan);
criterion_main!(benches);

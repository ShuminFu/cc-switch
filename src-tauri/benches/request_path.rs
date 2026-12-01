//! CCS-1107: the request path on a 1 MB body.
//!
//! * `body_work/1mb`: the proxy's own work on the body (parse, routing
//!   features and token estimate, provider model mapping, serialization).
//! * `proxy_round_trip/1mb`: one request through a running proxy to a local
//!   upstream (ingress, handler, routing, forwarder, usage recording).
//!
//! Run with `cargo bench --features bench --bench request_path`.

use cc_switch_lib::bench_api;
use criterion::{criterion_group, criterion_main, Criterion, Throughput};

const ONE_MB: usize = 1024 * 1024;

fn request_path(c: &mut Criterion) {
    let body = bench_api::messages_body(ONE_MB);

    let mut group = c.benchmark_group("body_work");
    group.throughput(Throughput::Bytes(body.len() as u64));
    let provider = bench_api::provider("http://127.0.0.1:9");
    group.bench_function("1mb", |b| {
        b.iter(|| bench_api::body_work(std::hint::black_box(&body), &provider))
    });
    group.finish();

    let proxy = bench_api::ProxyRoundTrip::start();
    let mut group = c.benchmark_group("proxy_round_trip");
    group.throughput(Throughput::Bytes(body.len() as u64));
    group.sample_size(30);
    group.bench_function("1mb", |b| {
        b.iter(|| assert_eq!(proxy.post(std::hint::black_box(&body)), 200))
    });
    group.finish();
}

criterion_group!(benches, request_path);
criterion_main!(benches);

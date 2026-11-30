#!/usr/bin/env bash
# Fails when a proxy handler reads a client request body without a size limit
# (CCS-402).
#
# Request bodies must go through `ingress::read_limited_body`, which enforces
# the configured limit while reading. A bare `body.collect().await` or
# `to_bytes(body, usize::MAX)` buffers whatever the client sends.
set -euo pipefail

# Request-side code: handlers and middleware. Upstream response bodies are
# read elsewhere (forwarder, hyper_client) with their own bounds.
files=(
  src-tauri/src/proxy/handlers.rs
  src-tauri/src/proxy/server.rs
  src-tauri/src/proxy/trace.rs
  src-tauri/src/proxy/handler_context.rs
)

hits=$(perl -0ne '
  # strip the #[cfg(test)] module at the end of the file
  s/\n#\[cfg\(test\)\]\nmod tests.*//s;
  while (/\b(?:req_body|request_body|body)\s*\.\s*collect\(\)\s*\.\s*await/g) {
    print "$ARGV: unbounded .collect() on a request body\n";
  }
  while (/to_bytes\([^;]*?usize::MAX/sg) {
    print "$ARGV: to_bytes(.., usize::MAX) on a request body\n";
  }
' "${files[@]}")

if [ -n "$hits" ]; then
  echo "$hits"
  echo "error: read request bodies with proxy::ingress::read_limited_body."
  exit 1
fi
echo "request body reads: all bounded"

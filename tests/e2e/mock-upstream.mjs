#!/usr/bin/env node
// QA-11 / QA-13: mock upstream for the end-to-end harness.
//
// One HTTP server that answers like the three upstream APIs the proxy talks
// to, streaming and non-streaming:
//
//   Anthropic Messages   POST /v1/messages, /v1/messages/count_tokens
//   OpenAI Responses     POST /v1/responses (+ /v1/chat/completions, GET /v1/models)
//   Gemini               POST /v1beta/models/{model}:generateContent
//                                              :streamGenerateContent (?alt=sse)
//                                              :countTokens
//
// Every reply carries MOCK_REPLY so a client's output proves the round trip.
// Every request is recorded (method, path, the credential headers it carried
// and the query string) for the harness to assert on: GET /__requests returns
// them, DELETE /__requests clears them. Nothing here is a real credential.
//
// Run standalone:  node tests/e2e/mock-upstream.mjs [port]   (prints the port)

import http from "node:http";
import { pathToFileURL } from "node:url";

export const MOCK_REPLY = "MOCK_UPSTREAM_OK";

const CREDENTIAL_HEADERS = [
  "authorization",
  "x-api-key",
  "x-goog-api-key",
  "x-cc-switch-token",
  "chatgpt-account-id",
];

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => resolve(Buffer.concat(chunks).toString("utf8")));
    req.on("error", reject);
  });
}

function parseJson(text) {
  try {
    return text ? JSON.parse(text) : {};
  } catch {
    return {};
  }
}

function sendJson(res, status, value) {
  const body = JSON.stringify(value);
  res.writeHead(status, {
    "content-type": "application/json",
    "content-length": Buffer.byteLength(body),
  });
  res.end(body);
}

function sse(res, events) {
  res.writeHead(200, {
    "content-type": "text/event-stream",
    "cache-control": "no-cache",
    connection: "keep-alive",
  });
  for (const [event, data] of events) {
    if (event) res.write(`event: ${event}\n`);
    res.write(`data: ${JSON.stringify(data)}\n\n`);
  }
  res.end();
}

// ─── Anthropic ──────────────────────────────────────────────

function anthropicMessage(model) {
  return {
    id: "msg_mock_0001",
    type: "message",
    role: "assistant",
    model: model || "claude-mock",
    content: [{ type: "text", text: MOCK_REPLY }],
    stop_reason: "end_turn",
    stop_sequence: null,
    usage: { input_tokens: 12, output_tokens: 4 },
  };
}

function anthropic(res, body) {
  const msg = anthropicMessage(body.model);
  if (!body.stream) return sendJson(res, 200, msg);
  sse(res, [
    [
      "message_start",
      {
        type: "message_start",
        message: {
          ...msg,
          content: [],
          stop_reason: null,
          usage: { input_tokens: 12, output_tokens: 0 },
        },
      },
    ],
    [
      "content_block_start",
      {
        type: "content_block_start",
        index: 0,
        content_block: { type: "text", text: "" },
      },
    ],
    [
      "content_block_delta",
      {
        type: "content_block_delta",
        index: 0,
        delta: { type: "text_delta", text: MOCK_REPLY },
      },
    ],
    ["content_block_stop", { type: "content_block_stop", index: 0 }],
    [
      "message_delta",
      {
        type: "message_delta",
        delta: { stop_reason: "end_turn", stop_sequence: null },
        usage: { output_tokens: 4 },
      },
    ],
    ["message_stop", { type: "message_stop" }],
  ]);
}

// ─── OpenAI Responses ───────────────────────────────────────

function responsesObject(model, status, output) {
  return {
    id: "resp_mock_0001",
    object: "response",
    created_at: Math.floor(Date.now() / 1000),
    status,
    model: model || "gpt-mock",
    output,
    usage: {
      input_tokens: 12,
      input_tokens_details: { cached_tokens: 0 },
      output_tokens: 4,
      output_tokens_details: { reasoning_tokens: 0 },
      total_tokens: 16,
    },
  };
}

function responses(res, body) {
  const part = { type: "output_text", text: MOCK_REPLY, annotations: [] };
  const item = {
    id: "msg_mock_0001",
    type: "message",
    status: "completed",
    role: "assistant",
    content: [part],
  };
  if (!body.stream) {
    return sendJson(res, 200, responsesObject(body.model, "completed", [item]));
  }
  let seq = 0;
  const ev = (type, data) => [type, { type, sequence_number: seq++, ...data }];
  sse(res, [
    ev("response.created", {
      response: responsesObject(body.model, "in_progress", []),
    }),
    ev("response.in_progress", {
      response: responsesObject(body.model, "in_progress", []),
    }),
    ev("response.output_item.added", {
      output_index: 0,
      item: { ...item, status: "in_progress", content: [] },
    }),
    ev("response.content_part.added", {
      item_id: item.id,
      output_index: 0,
      content_index: 0,
      part: { ...part, text: "" },
    }),
    ev("response.output_text.delta", {
      item_id: item.id,
      output_index: 0,
      content_index: 0,
      delta: MOCK_REPLY,
    }),
    ev("response.output_text.done", {
      item_id: item.id,
      output_index: 0,
      content_index: 0,
      text: MOCK_REPLY,
    }),
    ev("response.content_part.done", {
      item_id: item.id,
      output_index: 0,
      content_index: 0,
      part,
    }),
    ev("response.output_item.done", { output_index: 0, item }),
    ev("response.completed", {
      response: responsesObject(body.model, "completed", [item]),
    }),
  ]);
}

function chatCompletions(res, body) {
  const base = {
    id: "chatcmpl-mock",
    created: Math.floor(Date.now() / 1000),
    model: body.model || "gpt-mock",
  };
  if (!body.stream) {
    return sendJson(res, 200, {
      ...base,
      object: "chat.completion",
      choices: [
        {
          index: 0,
          message: { role: "assistant", content: MOCK_REPLY },
          finish_reason: "stop",
        },
      ],
      usage: { prompt_tokens: 12, completion_tokens: 4, total_tokens: 16 },
    });
  }
  res.writeHead(200, { "content-type": "text/event-stream" });
  const chunk = (delta, finish) => ({
    ...base,
    object: "chat.completion.chunk",
    choices: [{ index: 0, delta, finish_reason: finish }],
  });
  res.write(
    `data: ${JSON.stringify(chunk({ role: "assistant", content: MOCK_REPLY }, null))}\n\n`,
  );
  res.write(`data: ${JSON.stringify(chunk({}, "stop"))}\n\n`);
  res.write("data: [DONE]\n\n");
  res.end();
}

// ─── Gemini ─────────────────────────────────────────────────

function geminiResponse(model) {
  return {
    candidates: [
      {
        content: { role: "model", parts: [{ text: MOCK_REPLY }] },
        finishReason: "STOP",
        index: 0,
      },
    ],
    usageMetadata: {
      promptTokenCount: 12,
      candidatesTokenCount: 4,
      totalTokenCount: 16,
    },
    modelVersion: model,
  };
}

function gemini(res, model, method, query) {
  if (method === "countTokens") return sendJson(res, 200, { totalTokens: 12 });
  if (method === "streamGenerateContent") {
    if (query.get("alt") === "sse") {
      return sse(res, [[null, geminiResponse(model)]]);
    }
    return sendJson(res, 200, [geminiResponse(model)]);
  }
  return sendJson(res, 200, geminiResponse(model));
}

// ─── server ─────────────────────────────────────────────────

/**
 * Start the mock upstream. Resolves to `{ port, url, requests, close }`;
 * `requests` is the live array of recorded requests.
 */
export async function startMockUpstream({ port = 0, host = "127.0.0.1" } = {}) {
  const requests = [];
  const server = http.createServer(async (req, res) => {
    const url = new URL(req.url, "http://mock");
    const path = url.pathname;
    try {
      if (path === "/__requests") {
        if (req.method === "DELETE") requests.length = 0;
        return sendJson(res, 200, requests);
      }
      if (path === "/health") return sendJson(res, 200, { ok: true });

      const text = await readBody(req);
      const body = parseJson(text);
      const headers = {};
      for (const name of CREDENTIAL_HEADERS) {
        if (req.headers[name] !== undefined) headers[name] = req.headers[name];
      }
      requests.push({
        method: req.method,
        path,
        query: url.search,
        headers,
        model: body.model ?? null,
        stream: Boolean(body.stream),
      });

      if (req.method === "GET" && /\/models\/?$/.test(path)) {
        return sendJson(res, 200, {
          object: "list",
          data: [{ id: "gpt-mock", object: "model", owned_by: "mock" }],
          models: [{ name: "models/gemini-mock", displayName: "Gemini Mock" }],
        });
      }
      if (req.method !== "POST") {
        return sendJson(res, 404, { error: { message: `no route ${path}` } });
      }
      if (path.endsWith("/messages/count_tokens")) {
        return sendJson(res, 200, { input_tokens: 12 });
      }
      if (path.endsWith("/messages")) return anthropic(res, body);
      if (path.endsWith("/responses")) return responses(res, body);
      if (path.endsWith("/chat/completions")) return chatCompletions(res, body);
      const g = path.match(/\/models\/([^/:]+):(\w+)$/);
      if (g) return gemini(res, g[1], g[2], url.searchParams);
      return sendJson(res, 404, { error: { message: `no route ${path}` } });
    } catch (e) {
      return sendJson(res, 500, { error: { message: String(e) } });
    }
  });
  await new Promise((resolve) => server.listen(port, host, resolve));
  const actual = server.address().port;
  return {
    port: actual,
    url: `http://${host}:${actual}`,
    requests,
    close: () =>
      new Promise((resolve) => {
        server.closeAllConnections?.();
        server.close(() => resolve());
      }),
  };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const mock = await startMockUpstream({ port: Number(process.argv[2] ?? 0) });
  process.stdout.write(`${mock.port}\n`);
}

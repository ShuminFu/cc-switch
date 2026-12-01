import { afterAll, beforeAll, beforeEach, describe, expect, it } from "vitest";
import { http, passthrough } from "msw";
import { server } from "../msw/server";
// @ts-expect-error - plain ESM script without type declarations
import { MOCK_REPLY, startMockUpstream } from "./mock-upstream.mjs";

/**
 * QA-11 / QA-13: the mock upstream the end-to-end harness points providers
 * at. Each API answers in its real wire format, streaming and not, and every
 * request's credential headers are recorded for the token assertions.
 */
let mock: { url: string; close: () => Promise<void> };

beforeAll(async () => {
  mock = await startMockUpstream();
});
beforeEach(() => {
  // the real mock server answers these, not MSW
  server.use(http.all(`${mock.url}/*`, () => passthrough()));
});
afterAll(async () => {
  await mock.close();
});

async function post(path: string, body: unknown, headers = {}) {
  return fetch(`${mock.url}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body: JSON.stringify(body),
  });
}

function sseEvents(text: string) {
  return text
    .split("\n\n")
    .filter((b) => b.includes("data: "))
    .map((block) => {
      const event = block.match(/^event: (.+)$/m)?.[1] ?? null;
      const data = JSON.parse(block.match(/^data: (.+)$/m)![1]);
      return { event, data };
    });
}

describe("mock upstream", () => {
  it("answers Anthropic Messages (JSON and SSE)", async () => {
    const json = await (
      await post("/v1/messages", { model: "claude-x", messages: [] })
    ).json();
    expect(json.content[0].text).toBe(MOCK_REPLY);

    const res = await post(
      "/v1/messages",
      { model: "claude-x", stream: true },
      { "x-api-key": "sk-upstream" },
    );
    expect(res.headers.get("content-type")).toContain("text/event-stream");
    const events = sseEvents(await res.text());
    expect(events.map((e) => e.event)).toEqual([
      "message_start",
      "content_block_start",
      "content_block_delta",
      "content_block_stop",
      "message_delta",
      "message_stop",
    ]);
    expect(events[2].data.delta.text).toBe(MOCK_REPLY);
  });

  it("answers OpenAI Responses (JSON and SSE) and chat completions", async () => {
    const json = await (
      await post("/v1/responses", { model: "gpt-x", input: "hi" })
    ).json();
    expect(json.output[0].content[0].text).toBe(MOCK_REPLY);

    const events = sseEvents(
      await (await post("/v1/responses", { model: "gpt-x", stream: true })).text(),
    );
    expect(events[0].event).toBe("response.created");
    expect(events.at(-1)!.event).toBe("response.completed");
    expect(events.at(-1)!.data.response.status).toBe("completed");
    expect(
      events.find((e) => e.event === "response.output_text.delta")!.data.delta,
    ).toBe(MOCK_REPLY);
    events.forEach((e, i) => expect(e.data.sequence_number).toBe(i));

    const chat = await (
      await post("/v1/chat/completions", { model: "gpt-x", messages: [] })
    ).json();
    expect(chat.choices[0].message.content).toBe(MOCK_REPLY);
  });

  it("answers Gemini generate / stream / countTokens", async () => {
    const g = await (
      await post("/v1beta/models/gemini-x:generateContent", {})
    ).json();
    expect(g.candidates[0].content.parts[0].text).toBe(MOCK_REPLY);

    const s = await post(
      "/v1beta/models/gemini-x:streamGenerateContent?alt=sse",
      {},
      { "x-goog-api-key": "g-upstream" },
    );
    const events = sseEvents(await s.text());
    expect(events[0].data.candidates[0].finishReason).toBe("STOP");

    const c = await (
      await post("/v1beta/models/gemini-x:countTokens", {})
    ).json();
    expect(c.totalTokens).toBeGreaterThan(0);
  });

  it("records the credential headers of every request", async () => {
    await fetch(`${mock.url}/__requests`, { method: "DELETE" });
    await post(
      "/v1/messages",
      { model: "m", stream: true },
      { authorization: "Bearer sk-up", "x-other": "not-recorded" },
    );
    const recorded = await (await fetch(`${mock.url}/__requests`)).json();
    expect(recorded).toEqual([
      {
        method: "POST",
        path: "/v1/messages",
        query: "",
        headers: { authorization: "Bearer sk-up" },
        model: "m",
        stream: true,
      },
    ]);
  });
});

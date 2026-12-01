import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { PassthroughPanel } from "@/components/providers/PassthroughPanel";
import { DeclarativeProxyToggle } from "@/components/moreApps/DeclarativeProxyToggle";
import { additiveProtocol } from "@/lib/api/passthrough";
import type { Provider } from "@/types";
import { server } from "../msw/server";

const wrap = (ui: ReactNode) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{ui}</QueryClientProvider>,
  );
};

const provider = (id: string, npm: string): Provider => ({
  id,
  name: id.toUpperCase(),
  settingsConfig: { npm, options: { baseURL: `https://${id}.example/v1` } },
});

describe("RT-01 / RT-02 / CA-18 proxy passthrough", () => {
  it("derives the protocol like the backend", () => {
    expect(additiveProtocol("opencode", { npm: "@ai-sdk/anthropic" })).toBe(
      "anthropic",
    );
    expect(additiveProtocol("openclaw", { api: "google-generative-ai" })).toBe(
      "gemini",
    );
    expect(additiveProtocol("hermes", { api_mode: "chat_completions" })).toBe(
      "openai",
    );
  });

  it("routes a provider and offers only same-protocol fallbacks", async () => {
    const calls: Array<Record<string, unknown>> = [];
    server.use(
      http.post("http://tauri.local/get_proxy_passthrough", () =>
        HttpResponse.json({ providers: {}, takeover: false }),
      ),
      http.post(
        "http://tauri.local/set_proxy_passthrough_provider",
        async ({ request }) => {
          const body = (await request.json()) as Record<string, unknown>;
          calls.push(body);
          return HttpResponse.json({
            providers: { [body.providerId as string]: body.entry },
            takeover: false,
          });
        },
      ),
    );
    wrap(
      <PassthroughPanel
        appId="opencode"
        providers={[
          provider("p1", "@ai-sdk/openai-compatible"),
          provider("p2", "@ai-sdk/openai-compatible"),
          provider("a1", "@ai-sdk/anthropic"),
        ]}
      />,
    );
    const [toggle] = await screen.findAllByRole("switch", {
      name: "passthrough.route",
    });
    fireEvent.click(toggle);
    await waitFor(() => expect(calls).toHaveLength(1));
    expect(calls[0]).toMatchObject({
      app: "opencode",
      providerId: "p1",
      entry: { takeover: true, fallbacks: [] },
    });
    // P1 and P2 offer each other as fallbacks; the Anthropic provider has
    // no candidate.
    expect(screen.getAllByText("passthrough.fallbacks")).toHaveLength(2);
  });

  it("toggles a declarative app", async () => {
    const calls: unknown[] = [];
    server.use(
      http.post("http://tauri.local/get_proxy_passthrough", () =>
        HttpResponse.json({ providers: {}, takeover: false }),
      ),
      http.post(
        "http://tauri.local/set_declarative_proxy_passthrough",
        async ({ request }) => {
          calls.push(await request.json());
          return HttpResponse.json({ providers: {}, takeover: true });
        },
      ),
    );
    wrap(<DeclarativeProxyToggle appId="qwen-code" />);
    fireEvent.click(
      await screen.findByRole("switch", {
        name: "passthrough.declarativeTitle",
      }),
    );
    await waitFor(() =>
      expect(calls).toEqual([{ app: "qwen-code", enabled: true }]),
    );
  });
});

import { commands } from "@/types/generated/commands";
import type { PassthroughEntry } from "@/types/generated/PassthroughEntry";
import type { PassthroughSettings } from "@/types/generated/PassthroughSettings";
import type { Protocol } from "@/types/generated/Protocol";

export type { PassthroughEntry, PassthroughSettings, Protocol };

/**
 * RT-01 / RT-02 / CA-18: route single providers of additive apps (OpenCode,
 * OpenClaw, Hermes) or a declarative app's current provider through the
 * local proxy, with optional same-protocol fallbacks.
 */
export const passthroughApi = {
  get: (app: string) => commands.getProxyPassthrough(app),
  setProvider: (app: string, providerId: string, entry: PassthroughEntry) =>
    commands.setProxyPassthroughProvider(app, providerId, entry),
  setDeclarative: (app: string, enabled: boolean) =>
    commands.setDeclarativeProxyPassthrough(app, enabled),
};

export const passthroughKey = (app: string) => ["proxyPassthrough", app];

type Settings = Record<string, unknown> | undefined;

const field = (obj: Settings, ...path: string[]): string | undefined => {
  let cur: unknown = obj;
  for (const key of path) {
    if (!cur || typeof cur !== "object") return undefined;
    cur = (cur as Record<string, unknown>)[key];
  }
  return typeof cur === "string" ? cur : undefined;
};

/** Protocol of an additive provider (mirrors `additive_protocol` in Rust). */
export function additiveProtocol(app: string, settings: Settings): Protocol {
  if (app === "opencode") {
    const npm = field(settings, "npm");
    if (npm === "@ai-sdk/anthropic") return "anthropic";
    if (npm === "@ai-sdk/google") return "gemini";
    return "openai";
  }
  if (app === "openclaw") {
    const api = field(settings, "api");
    if (api === "anthropic-messages") return "anthropic";
    if (api === "google-generative-ai") return "gemini";
    return "openai";
  }
  return field(settings, "api_mode") === "anthropic_messages"
    ? "anthropic"
    : "openai";
}

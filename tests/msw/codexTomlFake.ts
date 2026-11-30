import { parse, stringify } from "smol-toml";
import type { CodexTomlEdit, CodexTomlFields } from "@/lib/api/codexToml";

/**
 * REF-17 test double for the backend `codex_toml_inspect` / `codex_toml_edit`
 * commands. The real implementation (format-preserving, `toml_edit`) is
 * tested in `src-tauri/src/codex_config/form_fields_tests.rs`; this one only
 * mirrors the field semantics so UI tests can run without the backend. It
 * re-serialises the document, so layout and comments are not preserved.
 */

type Table = Record<string, unknown>;

const RESERVED = new Set([
  "amazon-bedrock",
  "openai",
  "ollama",
  "lmstudio",
  "oss",
  "ollama-chat",
]);

const asTable = (value: unknown): Table | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Table)
    : undefined;

const str = (value: unknown): string | undefined =>
  typeof value === "string" && value.trim() ? value.trim() : undefined;

const customProviderId = (doc: Table): string | undefined => {
  const id = str(doc.model_provider);
  return id && !RESERVED.has(id.toLowerCase()) ? id : undefined;
};

const providerTable = (doc: Table, id: string | undefined) =>
  id ? asTable(asTable(doc.model_providers)?.[id]) : undefined;

export const fakeInspectCodexToml = (text: string): CodexTomlFields => {
  const doc = parse(text) as Table;
  const id = customProviderId(doc);
  const provider = providerTable(doc, id);
  const field = (key: string) => str(provider?.[key]) ?? str(doc[key]);
  const int = (key: string) =>
    typeof doc[key] === "number" || typeof doc[key] === "bigint"
      ? Number(doc[key])
      : undefined;
  return {
    wireApi: field("wire_api"),
    baseUrl: field("base_url"),
    model: str(doc.model),
    experimentalBearerToken: field("experimental_bearer_token"),
    goalMode: asTable(doc.features)?.goals === true,
    remoteCompaction: str(provider?.name) === "OpenAI",
    modelContextWindow: int("model_context_window"),
    modelAutoCompactTokenLimit: int("model_auto_compact_token_limit"),
  };
};

const setProviderField = (doc: Table, key: string, value: string) => {
  const id = customProviderId(doc);
  let target = doc;
  if (id) {
    delete doc[key];
    const providers = (asTable(doc.model_providers) ?? {}) as Table;
    doc.model_providers = providers;
    target = (asTable(providers[id]) ?? {}) as Table;
    providers[id] = target;
  }
  if (value.trim()) target[key] = value.trim();
  else delete target[key];
};

export const fakeEditCodexToml = (
  text: string,
  edits: CodexTomlEdit[],
): string => {
  const doc = parse(text) as Table;
  for (const edit of edits) {
    switch (edit.op) {
      case "setBaseUrl":
        setProviderField(doc, "base_url", edit.value);
        break;
      case "setWireApi":
        setProviderField(doc, "wire_api", edit.value);
        break;
      case "setModel":
        if (edit.value.trim()) doc.model = edit.value.trim();
        else delete doc.model;
        break;
      case "setBearerToken": {
        const provider = providerTable(doc, customProviderId(doc));
        const target =
          provider && "experimental_bearer_token" in provider
            ? provider
            : "experimental_bearer_token" in doc
              ? doc
              : undefined;
        if (!target) break;
        if (edit.value.trim())
          target.experimental_bearer_token = edit.value.trim();
        else delete target.experimental_bearer_token;
        break;
      }
      case "setGoalMode": {
        const features = (asTable(doc.features) ?? {}) as Table;
        if (edit.enabled) {
          features.goals = true;
          doc.features = features;
        } else {
          delete features.goals;
          if (Object.keys(features).length === 0) delete doc.features;
        }
        break;
      }
      case "setRemoteCompaction": {
        const id = customProviderId(doc);
        if (!id) break;
        const provider = providerTable(doc, id);
        if (!provider && !edit.enabled) break;
        const providers = (asTable(doc.model_providers) ?? {}) as Table;
        doc.model_providers = providers;
        const target = (provider ?? {}) as Table;
        providers[id] = target;
        target.name = edit.enabled ? "OpenAI" : edit.fallbackName?.trim() || id;
        break;
      }
      case "setTopLevelInt":
        if (edit.value === null) delete doc[edit.field];
        else doc[edit.field] = edit.value;
        break;
      case "removeTopLevelField":
        delete doc[edit.field];
        break;
    }
  }
  return stringify(doc);
};

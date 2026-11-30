/**
 * Price diffing between the built-in table (model_pricing.json) and
 * models.dev (CO-05). Pure functions, used by scripts/build-catalog.mjs and
 * tested in tests/scripts/priceDiff.test.ts.
 *
 * Existing rows are never overwritten: the catalog workflow opens a pull
 * request whose body is the Markdown table rendered here, and a maintainer
 * edits model_pricing.json by hand.
 */

/** Price fields compared, as [row key, column label]. */
export const PRICE_FIELDS = [
  ["input", "Input"],
  ["output", "Output"],
  ["cache_read", "Cache read"],
  ["cache_creation", "Cache write"],
];

/**
 * models.dev provider keys that are the origin of a model family. When a
 * model id is listed by several providers (resellers, clouds), the origin's
 * price wins; otherwise the first listing is used.
 */
const ORIGINS = [
  [/^claude/, "anthropic"],
  [/^(gpt|o\d|chatgpt|codex)/, "openai"],
  [/^gemini/, "google"],
  [/^grok/, "xai"],
  [/^deepseek/, "deepseek"],
  [/^kimi/, "moonshotai"],
  [/^glm/, "zhipuai"],
  [/^qwen/, "alibaba"],
  [/^minimax/, "minimax"],
];

const price = (n) => (n == null ? "0" : String(Number(n)));

/**
 * Flatten the models.dev api.json document into pricing rows, one per model
 * id (lower-cased), preferring the model family's origin provider.
 */
export function modelsDevRows(data) {
  const byId = new Map();
  for (const [providerKey, provider] of Object.entries(data ?? {})) {
    for (const [rawId, model] of Object.entries(provider?.models ?? {})) {
      const cost = model?.cost;
      if (!cost || cost.input == null || cost.output == null) continue;
      const id = rawId.toLowerCase();
      const row = {
        model_id: id,
        display_name: model.name ?? rawId,
        input: price(cost.input),
        output: price(cost.output),
        cache_read: price(cost.cache_read),
        cache_creation: price(cost.cache_write),
        source: providerKey,
      };
      const existing = byId.get(id);
      const origin = ORIGINS.find(([re]) => re.test(id))?.[1];
      if (!existing || (origin === providerKey && existing.source !== origin)) {
        byId.set(id, row);
      }
    }
  }
  return [...byId.values()];
}

const same = (a, b) => Math.abs(Number(a ?? 0) - Number(b ?? 0)) < 1e-9;

/**
 * Models present in both tables whose prices differ.
 * @returns {{model_id: string, display_name: string, source: string,
 *   changes: {field: string, label: string, old: string, new: string}[]}[]}
 */
export function diffPrices(builtin, upstream) {
  const remote = new Map(upstream.map((r) => [r.model_id.toLowerCase(), r]));
  const diffs = [];
  for (const row of builtin) {
    const other = remote.get(row.model_id.toLowerCase());
    if (!other) continue;
    const changes = PRICE_FIELDS.filter(
      ([key]) => !same(row[key], other[key]),
    ).map(([key, label]) => ({
      field: key,
      label,
      old: String(row[key] ?? "0"),
      new: other[key],
    }));
    if (changes.length) {
      diffs.push({
        model_id: row.model_id,
        display_name: row.display_name ?? row.model_id,
        source: other.source ?? "models.dev",
        changes,
      });
    }
  }
  return diffs.sort((a, b) => a.model_id.localeCompare(b.model_id));
}

/** Markdown pull-request body listing old → new prices per model. */
export function renderDiffMarkdown(diffs) {
  const lines = [
    "## Pricing differences from models.dev",
    "",
    "Prices are USD per million tokens. `model_pricing.json` was **not** changed;",
    "review each row and update `src-tauri/src/resources/model_pricing.json` by hand.",
    "",
    "| Model | Source | Field | Old | New |",
    "|---|---|---|---:|---:|",
  ];
  for (const d of diffs) {
    for (const c of d.changes) {
      lines.push(
        `| \`${d.model_id}\` | ${d.source} | ${c.label} | ${c.old} | ${c.new} |`,
      );
    }
  }
  lines.push("", `${diffs.length} model(s) differ.`, "");
  return lines.join("\n");
}

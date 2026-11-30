import { useEffect, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import { routingApi } from "@/lib/api/routing";
import { copyText } from "@/lib/clipboard";
import { extractErrorMessage } from "@/utils/errorUtils";
import type {
  ModelAlias,
  RoutingPreview,
  RoutingRule,
  Strategy,
  UpstreamApiFormat,
} from "@/types/routing";
import { STRATEGIES } from "./StrategyPanel";
import { appPolicy, useRoutingPolicy } from "./usePolicy";

const API_FORMATS: UpstreamApiFormat[] = [
  "anthropic",
  "openai_chat",
  "openai_responses",
  "gemini_native",
];

export const emptyRule = (): RoutingRule => ({
  name: "",
  enabled: true,
  when: {},
  providers: [],
});

/** Moves item `index` by `delta` (rule order is evaluation order). */
export function moveRule<T>(items: T[], index: number, delta: number): T[] {
  const target = index + delta;
  if (target < 0 || target >= items.length) return items;
  const next = items.slice();
  [next[index], next[target]] = [next[target], next[index]];
  return next;
}

type TriState = "any" | "yes" | "no";
const toTri = (v?: boolean): TriState =>
  v === undefined ? "any" : v ? "yes" : "no";
const fromTri = (v: TriState): boolean | undefined =>
  v === "any" ? undefined : v === "yes";
const optNumber = (v: string): number | undefined => {
  const n = Number(v);
  return v.trim() === "" || !Number.isFinite(n) || n < 0
    ? undefined
    : Math.round(n);
};

const selectClass = "h-7 rounded-md border bg-background px-1 text-xs";

function RuleCard({
  rule,
  index,
  count,
  providers,
  showApiFormat,
  onChange,
  onMove,
  onDelete,
}: {
  rule: RoutingRule;
  index: number;
  count: number;
  providers: { id: string; name: string }[];
  showApiFormat: boolean;
  onChange: (rule: RoutingRule) => void;
  onMove: (delta: number) => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const when = rule.when;
  const setWhen = (patch: Partial<RoutingRule["when"]>) =>
    onChange({ ...rule, when: { ...when, ...patch } });
  const window = when.timeWindow;
  return (
    <div className="space-y-2 rounded-md border p-3 text-xs">
      <div className="flex items-center gap-2">
        <span className="font-mono text-muted-foreground">#{index + 1}</span>
        <Input
          className="h-7 flex-1 text-xs"
          placeholder={t("routing.rules.name")}
          aria-label={t("routing.rules.name")}
          value={rule.name}
          onChange={(e) => onChange({ ...rule, name: e.target.value })}
        />
        <Switch
          checked={rule.enabled}
          aria-label={t("routing.rules.enabled")}
          onCheckedChange={(enabled) => onChange({ ...rule, enabled })}
        />
        <Button
          variant="ghost"
          size="sm"
          className="h-7 px-1.5"
          disabled={index === 0}
          aria-label={t("routing.rules.moveUp")}
          onClick={() => onMove(-1)}
        >
          <ArrowUp className="h-3.5 w-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="sm"
          className="h-7 px-1.5"
          disabled={index === count - 1}
          aria-label={t("routing.rules.moveDown")}
          onClick={() => onMove(1)}
        >
          <ArrowDown className="h-3.5 w-3.5" />
        </Button>
        <Button
          variant="ghost"
          size="sm"
          className="h-7 px-1.5"
          aria-label={t("routing.rules.delete")}
          onClick={onDelete}
        >
          <Trash2 className="h-3.5 w-3.5" />
        </Button>
      </div>

      <p className="font-medium">{t("routing.rules.when")}</p>
      <div className="grid grid-cols-2 gap-2 md:grid-cols-3">
        <Input
          className="h-7 text-xs"
          placeholder={t("routing.rules.modelPattern")}
          aria-label={t("routing.rules.modelPattern")}
          value={when.model ?? ""}
          onChange={(e) => setWhen({ model: e.target.value || undefined })}
        />
        <label className="flex items-center gap-1">
          <span>{t("routing.rules.images")}</span>
          <select
            className={selectClass}
            value={toTri(when.hasImages)}
            onChange={(e) =>
              setWhen({ hasImages: fromTri(e.target.value as TriState) })
            }
          >
            {(["any", "yes", "no"] as const).map((v) => (
              <option key={v} value={v}>
                {t(`routing.rules.tri.${v}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex items-center gap-1">
          <span>{t("routing.rules.tools")}</span>
          <select
            className={selectClass}
            value={toTri(when.hasTools)}
            onChange={(e) =>
              setWhen({ hasTools: fromTri(e.target.value as TriState) })
            }
          >
            {(["any", "yes", "no"] as const).map((v) => (
              <option key={v} value={v}>
                {t(`routing.rules.tri.${v}`)}
              </option>
            ))}
          </select>
        </label>
        <Input
          className="h-7 text-xs"
          inputMode="numeric"
          placeholder={t("routing.rules.minContext")}
          aria-label={t("routing.rules.minContext")}
          value={when.minContextTokens ?? ""}
          onChange={(e) =>
            setWhen({ minContextTokens: optNumber(e.target.value) })
          }
        />
        <Input
          className="h-7 text-xs"
          inputMode="numeric"
          placeholder={t("routing.rules.maxContext")}
          aria-label={t("routing.rules.maxContext")}
          value={when.maxContextTokens ?? ""}
          onChange={(e) =>
            setWhen({ maxContextTokens: optNumber(e.target.value) })
          }
        />
        <div className="flex items-center gap-1">
          <Input
            className="h-7 text-xs"
            placeholder={t("routing.rules.windowStart")}
            aria-label={t("routing.rules.windowStart")}
            value={window?.start ?? ""}
            onChange={(e) =>
              setWhen({
                timeWindow:
                  e.target.value || window?.end
                    ? {
                        start: e.target.value,
                        end: window?.end ?? "",
                        days: window?.days ?? [],
                      }
                    : undefined,
              })
            }
          />
          <Input
            className="h-7 text-xs"
            placeholder={t("routing.rules.windowEnd")}
            aria-label={t("routing.rules.windowEnd")}
            value={window?.end ?? ""}
            onChange={(e) =>
              setWhen({
                timeWindow:
                  e.target.value || window?.start
                    ? {
                        start: window?.start ?? "",
                        end: e.target.value,
                        days: window?.days ?? [],
                      }
                    : undefined,
              })
            }
          />
        </div>
      </div>

      <p className="font-medium">{t("routing.rules.then")}</p>
      <div className="flex flex-wrap gap-2">
        {providers.map((p) => {
          const checked = rule.providers.includes(p.id);
          return (
            <label key={p.id} className="flex items-center gap-1">
              <input
                type="checkbox"
                checked={checked}
                onChange={() =>
                  onChange({
                    ...rule,
                    providers: checked
                      ? rule.providers.filter((id) => id !== p.id)
                      : [...rule.providers, p.id],
                  })
                }
              />
              <span>{p.name}</span>
            </label>
          );
        })}
      </div>
      <div className="grid grid-cols-2 gap-2 md:grid-cols-3">
        <Input
          className="h-7 text-xs"
          placeholder={t("routing.rules.outboundModel")}
          aria-label={t("routing.rules.outboundModel")}
          value={rule.model ?? ""}
          onChange={(e) =>
            onChange({ ...rule, model: e.target.value || undefined })
          }
        />
        {showApiFormat && (
          <select
            className={selectClass}
            aria-label={t("routing.rules.apiFormat")}
            value={rule.apiFormat ?? ""}
            onChange={(e) =>
              onChange({
                ...rule,
                apiFormat: (e.target.value || undefined) as
                  | UpstreamApiFormat
                  | undefined,
              })
            }
          >
            <option value="">{t("routing.rules.apiFormatDefault")}</option>
            {API_FORMATS.map((f) => (
              <option key={f} value={f}>
                {f}
              </option>
            ))}
          </select>
        )}
        <select
          className={selectClass}
          aria-label={t("routing.strategy.title")}
          value={rule.strategy ?? ""}
          onChange={(e) =>
            onChange({
              ...rule,
              strategy: (e.target.value || undefined) as Strategy | undefined,
            })
          }
        >
          <option value="">{t("routing.rules.strategyDefault")}</option>
          {STRATEGIES.map((s) => (
            <option key={s} value={s}>
              {t(`routing.strategy.option.${s}`)}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
}

function PreviewBox({ appType }: { appType: string }) {
  const { t } = useTranslation();
  const [model, setModel] = useState("");
  const [hasImages, setHasImages] = useState(false);
  const [hasTools, setHasTools] = useState(false);
  const [contextTokens, setContextTokens] = useState("");
  const [at, setAt] = useState("");
  const [result, setResult] = useState<RoutingPreview | null>(null);
  const preview = useMutation({
    mutationFn: () =>
      routingApi.preview(appType, {
        model,
        hasImages,
        hasTools,
        contextTokens: optNumber(contextTokens) ?? 0,
        at: at || null,
      }),
    onSuccess: setResult,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  return (
    <div className="space-y-2 rounded-md border border-dashed p-3 text-xs">
      <p className="font-medium">{t("routing.preview.title")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <Input
          className="h-7 w-48 text-xs"
          placeholder={t("routing.preview.model")}
          aria-label={t("routing.preview.model")}
          value={model}
          onChange={(e) => setModel(e.target.value)}
        />
        <label className="flex items-center gap-1">
          <input
            type="checkbox"
            checked={hasImages}
            onChange={(e) => setHasImages(e.target.checked)}
          />
          {t("routing.rules.images")}
        </label>
        <label className="flex items-center gap-1">
          <input
            type="checkbox"
            checked={hasTools}
            onChange={(e) => setHasTools(e.target.checked)}
          />
          {t("routing.rules.tools")}
        </label>
        <Input
          className="h-7 w-28 text-xs"
          inputMode="numeric"
          placeholder={t("routing.preview.contextTokens")}
          aria-label={t("routing.preview.contextTokens")}
          value={contextTokens}
          onChange={(e) => setContextTokens(e.target.value)}
        />
        <Input
          className="h-7 w-44 text-xs"
          type="datetime-local"
          aria-label={t("routing.preview.at")}
          value={at}
          onChange={(e) => setAt(e.target.value)}
        />
        <Button
          size="sm"
          className="h-7"
          disabled={!model.trim() || preview.isPending}
          onClick={() => preview.mutate()}
        >
          {t("routing.preview.run")}
        </Button>
      </div>
      {result && (
        <div className="space-y-1" data-testid="routing-preview-result">
          {result.error && (
            <p className="text-red-600 dark:text-red-400">{result.error}</p>
          )}
          {result.explanation && <p>{result.explanation}</p>}
          {result.candidates.length > 0 && (
            <ol className="list-decimal pl-5">
              {result.candidates.map((c) => (
                <li key={c.providerId}>
                  {c.providerName}{" "}
                  <span className="font-mono text-muted-foreground">
                    → {c.outboundModel}
                  </span>
                </li>
              ))}
            </ol>
          )}
        </div>
      )}
    </div>
  );
}

/**
 * Model routing rules and aliases of an app (CCS-702): ordered rules (first
 * match wins) on model pattern, images, tools, context size and time
 * window → providers, outbound model, API format and strategy; aliases;
 * a "test a request" preview; JSON export/import.
 */
export function RulesEditor({
  appType,
  providers,
}: {
  appType: string;
  providers: { id: string; name: string }[];
}) {
  const { t } = useTranslation();
  const { policy, saveApp, isSaving } = useRoutingPolicy();
  const [rules, setRules] = useState<RoutingRule[]>([]);
  const [aliases, setAliases] = useState<ModelAlias[]>([]);
  const [importText, setImportText] = useState<string | null>(null);

  useEffect(() => {
    const current = appPolicy(policy, appType);
    setRules(current.rules ?? []);
    setAliases(current.aliases ?? []);
  }, [policy, appType]);

  const save = (nextRules = rules, nextAliases = aliases) =>
    saveApp(appType, (current) => ({
      ...current,
      rules: nextRules,
      aliases: nextAliases.filter((a) => a.alias.trim() && a.model.trim()),
    }));

  const exportJson = async () => {
    const json = JSON.stringify({ rules, aliases }, null, 2);
    try {
      await copyText(json);
      toast.success(t("routing.rules.copied"));
    } catch {
      setImportText(json);
    }
  };

  const applyImport = () => {
    try {
      const parsed = JSON.parse(importText ?? "") as {
        rules?: RoutingRule[];
        aliases?: ModelAlias[];
      };
      const nextRules = Array.isArray(parsed.rules) ? parsed.rules : [];
      const nextAliases = Array.isArray(parsed.aliases) ? parsed.aliases : [];
      setRules(nextRules);
      setAliases(nextAliases);
      setImportText(null);
      void save(nextRules, nextAliases);
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  return (
    <div className="space-y-3">
      {rules.length === 0 && (
        <p className="text-xs text-muted-foreground">
          {t("routing.rules.empty")}
        </p>
      )}
      {rules.map((rule, index) => (
        <RuleCard
          key={index}
          rule={rule}
          index={index}
          count={rules.length}
          providers={providers}
          showApiFormat={appType === "claude" || appType === "claude-desktop"}
          onChange={(next) =>
            setRules((r) => r.map((x, i) => (i === index ? next : x)))
          }
          onMove={(delta) => setRules((r) => moveRule(r, index, delta))}
          onDelete={() => setRules((r) => r.filter((_, i) => i !== index))}
        />
      ))}

      <div className="space-y-1.5">
        <p className="text-xs font-medium">{t("routing.rules.aliases")}</p>
        {aliases.map((alias, index) => (
          <div key={index} className="flex items-center gap-2">
            <Input
              className="h-7 text-xs"
              placeholder={t("routing.rules.alias")}
              aria-label={t("routing.rules.alias")}
              value={alias.alias}
              onChange={(e) =>
                setAliases((a) =>
                  a.map((x, i) =>
                    i === index ? { ...x, alias: e.target.value } : x,
                  ),
                )
              }
            />
            <span className="text-muted-foreground">→</span>
            <Input
              className="h-7 text-xs"
              placeholder={t("routing.rules.aliasModel")}
              aria-label={t("routing.rules.aliasModel")}
              value={alias.model}
              onChange={(e) =>
                setAliases((a) =>
                  a.map((x, i) =>
                    i === index ? { ...x, model: e.target.value } : x,
                  ),
                )
              }
            />
            <Button
              variant="ghost"
              size="sm"
              className="h-7 px-1.5"
              aria-label={t("routing.rules.delete")}
              onClick={() => setAliases((a) => a.filter((_, i) => i !== index))}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          </div>
        ))}
      </div>

      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="outline"
          onClick={() => setRules((r) => [...r, emptyRule()])}
        >
          <Plus className="mr-1 h-3.5 w-3.5" />
          {t("routing.rules.add")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          onClick={() => setAliases((a) => [...a, { alias: "", model: "" }])}
        >
          <Plus className="mr-1 h-3.5 w-3.5" />
          {t("routing.rules.addAlias")}
        </Button>
        <Button size="sm" variant="outline" onClick={() => void exportJson()}>
          {t("routing.rules.export")}
        </Button>
        <Button size="sm" variant="outline" onClick={() => setImportText("")}>
          {t("routing.rules.import")}
        </Button>
        <Button size="sm" onClick={() => void save()} disabled={isSaving}>
          {t("routing.save")}
        </Button>
      </div>

      {importText !== null && (
        <div className="space-y-2">
          <Textarea
            className="h-32 font-mono text-xs"
            aria-label={t("routing.rules.import")}
            value={importText}
            onChange={(e) => setImportText(e.target.value)}
          />
          <div className="flex gap-2">
            <Button size="sm" onClick={applyImport}>
              {t("routing.rules.applyImport")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => setImportText(null)}
            >
              {t("routing.rules.cancel")}
            </Button>
          </div>
        </div>
      )}

      <PreviewBox appType={appType} />
    </div>
  );
}

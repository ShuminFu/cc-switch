/**
 * 模型路由规则编辑器（PRX-F1）
 *
 * 规则按顺序匹配，第一条启用且命中的规则生效；都不命中时沿用原有的
 * env 模型映射。保存时后端会再次校验。
 */
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, Plus, Route, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { Checkbox } from "@/components/ui/checkbox";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { useProvidersQuery } from "@/lib/query/queries";
import type { AppId } from "@/lib/api";
import {
  proxyFeaturesApi,
  type ModelRoutingRule,
  type RuleValidationError,
} from "@/lib/api/proxyFeatures";
import { queryKeys } from "@/lib/query/keys";

const NO_OVERRIDE = "__none__";

function newRuleId(): string {
  return `rule-${Date.now().toString(36)}-${Math.random()
    .toString(36)
    .slice(2, 7)}`;
}

export function emptyRule(): ModelRoutingRule {
  return {
    id: newRuleId(),
    match: "",
    matchType: "glob",
    targetModel: "",
    stripOneM: false,
    enabled: true,
  };
}

/** 去掉未填写的可选字段，便于持久化 */
export function normalizeRulesForSave(
  rules: ModelRoutingRule[],
): ModelRoutingRule[] | undefined {
  const cleaned = rules.map((r) => ({
    ...r,
    match: r.match.trim(),
    name: r.name?.trim() || undefined,
    targetModel: r.targetModel?.trim() || undefined,
    providerOverride: r.providerOverride || undefined,
  }));
  return cleaned.length > 0 ? cleaned : undefined;
}

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const id = setTimeout(() => setV(value), ms);
    return () => clearTimeout(id);
  }, [value, ms]);
  return v;
}

interface Props {
  appId: AppId;
  providerId?: string;
  rules: ModelRoutingRule[];
  onChange: (rules: ModelRoutingRule[]) => void;
}

export function ModelRoutingRulesEditor({
  appId,
  providerId,
  rules,
  onChange,
}: Props) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(rules.length > 0);
  const [testModel, setTestModel] = useState("");
  const { data: providersData } = useProvidersQuery(appId);
  const others = Object.values(providersData?.providers ?? {}).filter(
    (p) => p.id !== providerId,
  );

  const debouncedRules = useDebounced(rules, 300);
  const debouncedModel = useDebounced(testModel, 300);
  const cleaned = normalizeRulesForSave(debouncedRules) ?? [];

  const { data: errors = [] } = useQuery({
    queryKey: queryKeys.modelRoutingValidate(appId, providerId, cleaned),
    queryFn: () =>
      proxyFeaturesApi.validateModelRoutingRules(
        appId,
        providerId ?? null,
        cleaned,
      ),
    enabled: cleaned.length > 0,
  });
  const { data: preview } = useQuery({
    queryKey: queryKeys.modelRoutingPreview(cleaned, debouncedModel),
    queryFn: () =>
      proxyFeaturesApi.previewModelRouting(cleaned, debouncedModel.trim()),
    enabled: debouncedModel.trim().length > 0,
  });

  const errorsFor = (i: number): RuleValidationError[] =>
    errors.filter((e) => e.index === i);

  const update = (i: number, patch: Partial<ModelRoutingRule>) =>
    onChange(rules.map((r, idx) => (idx === i ? { ...r, ...patch } : r)));
  const move = (i: number, d: -1 | 1) => {
    const j = i + d;
    if (j < 0 || j >= rules.length) return;
    const next = [...rules];
    [next[i], next[j]] = [next[j], next[i]];
    onChange(next);
  };

  return (
    <Collapsible open={open} onOpenChange={setOpen}>
      <div className="rounded-lg border border-border/50 p-3">
        <CollapsibleTrigger asChild>
          <button
            type="button"
            className="flex w-full items-center gap-2 text-left text-sm font-medium"
          >
            <Route className="h-4 w-4 text-primary" />
            {t("modelRouting.title")}
            {rules.length > 0 && (
              <span className="text-xs text-muted-foreground">
                ({rules.length})
              </span>
            )}
          </button>
        </CollapsibleTrigger>
        <CollapsibleContent className="space-y-3 pt-3">
          <p className="text-xs text-muted-foreground">
            {t("modelRouting.description")}
          </p>

          {rules.map((rule, i) => (
            <div
              key={rule.id || i}
              className="space-y-2 rounded border border-border/40 p-2"
              data-testid={`routing-rule-${i}`}
            >
              <div className="flex flex-wrap items-center gap-2">
                <span className="w-5 text-xs text-muted-foreground">
                  {i + 1}.
                </span>
                <Switch
                  checked={rule.enabled ?? true}
                  onCheckedChange={(enabled) => update(i, { enabled })}
                  aria-label={t("modelRouting.enabled")}
                />
                <Select
                  value={rule.matchType ?? "glob"}
                  onValueChange={(v) =>
                    update(i, { matchType: v as ModelRoutingRule["matchType"] })
                  }
                >
                  <SelectTrigger className="h-8 w-24 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="glob">
                      {t("modelRouting.glob")}
                    </SelectItem>
                    <SelectItem value="regex">
                      {t("modelRouting.regex")}
                    </SelectItem>
                  </SelectContent>
                </Select>
                <Input
                  className="h-8 min-w-[10rem] flex-1 font-mono text-xs"
                  value={rule.match}
                  placeholder={
                    rule.matchType === "regex"
                      ? "^claude-(opus|sonnet)"
                      : "claude-haiku-*"
                  }
                  aria-label={t("modelRouting.pattern")}
                  onChange={(e) => update(i, { match: e.target.value })}
                />
                <span className="text-xs text-muted-foreground">→</span>
                <Input
                  className="h-8 min-w-[10rem] flex-1 font-mono text-xs"
                  value={rule.targetModel ?? ""}
                  placeholder={t("modelRouting.targetPlaceholder")}
                  aria-label={t("modelRouting.target")}
                  onChange={(e) => update(i, { targetModel: e.target.value })}
                />
              </div>
              <div className="flex flex-wrap items-center gap-3 pl-7">
                <Select
                  value={rule.providerOverride || NO_OVERRIDE}
                  onValueChange={(v) =>
                    update(i, {
                      providerOverride: v === NO_OVERRIDE ? undefined : v,
                    })
                  }
                >
                  <SelectTrigger className="h-8 w-56 text-xs">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value={NO_OVERRIDE}>
                      {t("modelRouting.noOverride")}
                    </SelectItem>
                    {others.map((p) => (
                      <SelectItem key={p.id} value={p.id}>
                        {t("modelRouting.overrideTo", { name: p.name })}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <div className="flex items-center gap-1.5">
                  <Checkbox
                    id={`strip-${rule.id || i}`}
                    checked={rule.stripOneM ?? false}
                    onCheckedChange={(v) =>
                      update(i, { stripOneM: v === true })
                    }
                  />
                  <Label
                    htmlFor={`strip-${rule.id || i}`}
                    className="text-xs font-normal"
                  >
                    {t("modelRouting.stripOneM")}
                  </Label>
                </div>
                <Input
                  className="h-8 w-40 text-xs"
                  value={rule.name ?? ""}
                  placeholder={t("modelRouting.namePlaceholder")}
                  aria-label={t("modelRouting.name")}
                  onChange={(e) => update(i, { name: e.target.value })}
                />
                <div className="ml-auto flex gap-1">
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    className="h-7 w-7"
                    disabled={i === 0}
                    onClick={() => move(i, -1)}
                    aria-label={t("modelRouting.moveUp")}
                  >
                    <ArrowUp className="h-3.5 w-3.5" />
                  </Button>
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    className="h-7 w-7"
                    disabled={i === rules.length - 1}
                    onClick={() => move(i, 1)}
                    aria-label={t("modelRouting.moveDown")}
                  >
                    <ArrowDown className="h-3.5 w-3.5" />
                  </Button>
                  <Button
                    type="button"
                    size="icon"
                    variant="ghost"
                    className="h-7 w-7 text-red-500"
                    onClick={() => onChange(rules.filter((_, k) => k !== i))}
                    aria-label={t("modelRouting.remove")}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </Button>
                </div>
              </div>
              {errorsFor(i).map((e) => (
                <p key={e.code} className="pl-7 text-xs text-red-500">
                  {t(`modelRouting.errors.${e.code}`, {
                    defaultValue: e.message,
                  })}
                </p>
              ))}
            </div>
          ))}

          {errors
            .filter((e) => e.index == null)
            .map((e) => (
              <p key={e.code} className="text-xs text-red-500">
                {t(`modelRouting.errors.${e.code}`, {
                  defaultValue: e.message,
                })}
              </p>
            ))}

          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              onChange([...rules, emptyRule()]);
              setOpen(true);
            }}
          >
            <Plus className="mr-1 h-4 w-4" />
            {t("modelRouting.add")}
          </Button>

          {rules.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 border-t border-border/40 pt-3">
              <Input
                className="h-8 w-64 font-mono text-xs"
                value={testModel}
                placeholder={t("modelRouting.testPlaceholder")}
                aria-label={t("modelRouting.test")}
                onChange={(e) => setTestModel(e.target.value)}
              />
              {debouncedModel.trim() && (
                <span className="text-xs" data-testid="routing-preview">
                  {preview
                    ? t("modelRouting.previewHit", {
                        index: preview.ruleIndex + 1,
                        model: preview.model,
                      })
                    : t("modelRouting.previewMiss")}
                </span>
              )}
            </div>
          )}
        </CollapsibleContent>
      </div>
    </Collapsible>
  );
}

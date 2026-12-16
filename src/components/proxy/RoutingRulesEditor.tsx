import { useState } from "react";
import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  SegmentedControl,
  type SegmentedOption,
} from "@/components/common/SegmentedControl";
import type {
  FailoverQueueItem,
  ModelRoutingRule,
  RoutingStrategy,
} from "@/types/proxy";
import {
  emptyRule,
  firstMatchingRule,
  moveItem,
  ruleLabel,
  staleRuleProviders,
  toggleRuleProvider,
} from "./routingRules";

/** Rule strategy picker value: a strategy, or the app's own strategy. */
type RuleStrategy = RoutingStrategy | "inherit";

interface RoutingRulesEditorProps {
  appType: string;
  rules: ModelRoutingRule[];
  queue: FailoverQueueItem[];
  strategies: SegmentedOption<RoutingStrategy>[];
  disabled: boolean;
  onChange: (rules: ModelRoutingRule[]) => void;
}

/**
 * Model rules (PRODUCT-13, CCS-097): an ordered list where the first rule
 * whose pattern matches the requested model picks the candidate providers.
 */
export function RoutingRulesEditor({
  appType,
  rules,
  queue,
  strategies,
  disabled,
  onChange,
}: RoutingRulesEditorProps) {
  const { t } = useTranslation();
  const [testModel, setTestModel] = useState("");

  const updateRule = (index: number, patch: Partial<ModelRoutingRule>) =>
    onChange(
      rules.map((rule, i) => (i === index ? { ...rule, ...patch } : rule)),
    );

  const ruleStrategies: SegmentedOption<RuleStrategy>[] = [
    {
      value: "inherit",
      label: t("proxy.routing.rules.inheritStrategy", {
        defaultValue: "App default",
      }),
    },
    ...strategies,
  ];

  const queueIds = queue.map((item) => item.providerId);

  const testId = `routing-rules-test-${appType}`;
  const matched = testModel.trim() ? firstMatchingRule(rules, testModel) : -1;

  return (
    <div className="space-y-3" data-testid={`routing-rules-${appType}`}>
      <div>
        <h5 className="text-sm font-medium">
          {t("proxy.routing.rules.title", { defaultValue: "Model rules" })}
        </h5>
        <p className="text-xs text-muted-foreground">
          {t("proxy.routing.rules.description", {
            defaultValue:
              "The first rule whose pattern matches the requested model picks the providers. Use * as a wildcard; matching ignores case.",
          })}
        </p>
      </div>

      {rules.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          {t("proxy.routing.rules.empty", {
            defaultValue:
              "No model rules. Every model uses the strategy above.",
          })}
        </p>
      ) : (
        <ol className="space-y-3">
          {rules.map((rule, index) => {
            const prefix = `routing-rule-${appType}-${index}`;
            const position = index + 1;
            const stale = staleRuleProviders(rule.providers, queueIds);
            return (
              <li
                key={index}
                className="space-y-3 rounded-lg border border-border/60 p-3"
                data-testid={prefix}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-medium text-muted-foreground">
                    {t("proxy.routing.rules.position", {
                      defaultValue: "Rule {{position}}",
                      position,
                    })}
                  </span>
                  <div className="flex items-center gap-1">
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      className="h-7 w-7"
                      disabled={disabled || index === 0}
                      aria-label={t("proxy.routing.rules.moveUp", {
                        defaultValue: "Move rule {{position}} up",
                        position,
                      })}
                      onClick={() => onChange(moveItem(rules, index, -1))}
                    >
                      <ArrowUp className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      className="h-7 w-7"
                      disabled={disabled || index === rules.length - 1}
                      aria-label={t("proxy.routing.rules.moveDown", {
                        defaultValue: "Move rule {{position}} down",
                        position,
                      })}
                      onClick={() => onChange(moveItem(rules, index, 1))}
                    >
                      <ArrowDown className="h-3.5 w-3.5" />
                    </Button>
                    <Button
                      type="button"
                      size="icon"
                      variant="ghost"
                      className="h-7 w-7"
                      disabled={disabled}
                      aria-label={t("proxy.routing.rules.delete", {
                        defaultValue: "Delete rule {{position}}",
                        position,
                      })}
                      onClick={() =>
                        onChange(rules.filter((_, i) => i !== index))
                      }
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                </div>

                <div className="grid gap-3 sm:grid-cols-2">
                  <div className="space-y-1">
                    <Label htmlFor={`${prefix}-pattern`} className="text-xs">
                      {t("proxy.routing.rules.pattern", {
                        defaultValue: "Model pattern",
                      })}
                    </Label>
                    <Input
                      id={`${prefix}-pattern`}
                      className="h-8 font-mono text-xs"
                      placeholder="claude-haiku-*"
                      disabled={disabled}
                      value={rule.pattern}
                      onChange={(event) =>
                        updateRule(index, { pattern: event.target.value })
                      }
                    />
                  </div>
                  <div className="space-y-1">
                    <Label htmlFor={`${prefix}-name`} className="text-xs">
                      {t("proxy.routing.rules.name", {
                        defaultValue: "Name in the request trace (optional)",
                      })}
                    </Label>
                    <Input
                      id={`${prefix}-name`}
                      className="h-8 text-xs"
                      disabled={disabled}
                      value={rule.name}
                      onChange={(event) =>
                        updateRule(index, { name: event.target.value })
                      }
                    />
                  </div>
                </div>

                <fieldset className="space-y-1">
                  <legend className="text-xs">
                    {t("proxy.routing.rules.providers", {
                      defaultValue:
                        "Providers (none selected = every queued provider)",
                    })}
                  </legend>
                  {queue.length === 0 && stale.length === 0 ? (
                    <p className="text-xs text-muted-foreground">
                      {t("proxy.routing.rules.noQueue", {
                        defaultValue:
                          "Add providers to the failover queue first.",
                      })}
                    </p>
                  ) : (
                    <div className="flex flex-wrap gap-x-4 gap-y-1">
                      {queue.map((item) => {
                        const checkboxId = `${prefix}-provider-${item.providerId}`;
                        const checked = rule.providers.includes(
                          item.providerId,
                        );
                        return (
                          <div
                            key={item.providerId}
                            className="flex items-center gap-1.5"
                          >
                            <Checkbox
                              id={checkboxId}
                              checked={checked}
                              disabled={disabled}
                              onCheckedChange={(value) =>
                                updateRule(index, {
                                  providers: toggleRuleProvider(
                                    rule.providers,
                                    queueIds,
                                    item.providerId,
                                    value === true,
                                  ),
                                })
                              }
                            />
                            <Label htmlFor={checkboxId} className="text-xs">
                              {item.providerName}
                            </Label>
                          </div>
                        );
                      })}
                      {stale.map((providerId) => {
                        const checkboxId = `${prefix}-stale-${providerId}`;
                        return (
                          <div
                            key={`stale-${providerId}`}
                            className="flex items-center gap-1.5"
                            data-testid={`${prefix}-stale`}
                          >
                            <Checkbox
                              id={checkboxId}
                              checked
                              disabled={disabled}
                              onCheckedChange={(value) =>
                                updateRule(index, {
                                  providers: toggleRuleProvider(
                                    rule.providers,
                                    queueIds,
                                    providerId,
                                    value === true,
                                  ),
                                })
                              }
                            />
                            <Label
                              htmlFor={checkboxId}
                              className="text-xs text-destructive"
                            >
                              {t("proxy.routing.rules.notInQueue", {
                                defaultValue:
                                  "{{id}} (not in the failover queue)",
                                id: providerId,
                              })}
                            </Label>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </fieldset>

                <SegmentedControl
                  ariaLabel={t("proxy.routing.rules.strategy", {
                    defaultValue: "Strategy for rule {{position}}",
                    position,
                  })}
                  options={ruleStrategies}
                  value={rule.strategy ?? "inherit"}
                  onChange={(value) =>
                    updateRule(index, {
                      strategy: value === "inherit" ? null : value,
                    })
                  }
                  disabled={disabled}
                  className="flex-wrap"
                />

                <div className="flex items-center justify-between gap-3">
                  <Label htmlFor={`${prefix}-exclusive`} className="text-xs">
                    {t("proxy.routing.rules.exclusive", {
                      defaultValue:
                        "Only these providers (never fall back to the rest of the queue)",
                    })}
                  </Label>
                  <Switch
                    id={`${prefix}-exclusive`}
                    checked={rule.exclusive}
                    disabled={disabled}
                    onCheckedChange={(exclusive) =>
                      updateRule(index, { exclusive })
                    }
                  />
                </div>
              </li>
            );
          })}
        </ol>
      )}

      <div className="flex flex-wrap items-center gap-3">
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={disabled}
          onClick={() => onChange([...rules, emptyRule()])}
        >
          <Plus className="mr-1 h-4 w-4" />
          {t("proxy.routing.rules.add", { defaultValue: "Add rule" })}
        </Button>
        {rules.length > 0 && (
          <div className="flex min-w-0 flex-1 items-center gap-2">
            <Label htmlFor={testId} className="shrink-0 text-xs">
              {t("proxy.routing.rules.testLabel", {
                defaultValue: "Test a model",
              })}
            </Label>
            <Input
              id={testId}
              className="h-8 font-mono text-xs"
              placeholder="claude-haiku-4-5"
              value={testModel}
              onChange={(event) => setTestModel(event.target.value)}
            />
          </div>
        )}
      </div>
      {rules.length > 0 && testModel.trim() !== "" && (
        <p className="text-xs" role="status" data-testid={`${testId}-result`}>
          {matched >= 0
            ? t("proxy.routing.rules.testMatch", {
                defaultValue:
                  "Rule {{position}} ({{label}}) handles this model.",
                position: matched + 1,
                label: ruleLabel(rules[matched]) || "—",
              })
            : t("proxy.routing.rules.testNoMatch", {
                defaultValue:
                  "No rule matches; the strategy above handles this model.",
              })}
        </p>
      )}
    </div>
  );
}

/**
 * Per-provider prompt caching for Anthropic-format upstreams (CCS-710): the
 * local routing server adds `cache_control` breakpoints with the chosen TTL
 * to the system prompt, the tool definitions and the last turns.
 */
import { useTranslation } from "react-i18next";
import { Checkbox } from "@/components/ui/checkbox";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";
import type { PromptCachingConfig } from "@/types";

export const DEFAULT_PROMPT_CACHING: PromptCachingConfig = {
  enabled: true,
  ttl: "5m",
  cacheSystem: true,
  cacheTools: true,
  cacheLastTurns: 2,
};

interface PromptCachingFieldProps {
  value: PromptCachingConfig | undefined;
  onChange: (value: PromptCachingConfig | undefined) => void;
}

function Segment<T extends string | number>({
  options,
  value,
  onSelect,
  label,
}: {
  options: readonly { value: T; label: string }[];
  value: T;
  onSelect: (value: T) => void;
  label: string;
}) {
  return (
    <div role="group" aria-label={label} className="inline-flex gap-1">
      {options.map((option) => (
        <button
          key={String(option.value)}
          type="button"
          aria-pressed={option.value === value}
          onClick={() => onSelect(option.value)}
          className={cn(
            "rounded-md border px-2.5 py-1 text-xs transition-colors",
            option.value === value
              ? "border-primary bg-primary text-primary-foreground"
              : "border-border hover:bg-muted",
          )}
        >
          {option.label}
        </button>
      ))}
    </div>
  );
}

export function PromptCachingField({
  value,
  onChange,
}: PromptCachingFieldProps) {
  const { t } = useTranslation();
  const enabled = value?.enabled ?? false;
  const config = { ...DEFAULT_PROMPT_CACHING, ...value };
  const update = (patch: Partial<PromptCachingConfig>) =>
    onChange({ ...config, ...patch });

  return (
    <div className="space-y-3 rounded-lg border border-border p-3">
      <div className="flex items-center justify-between gap-4">
        <div className="space-y-1">
          <p className="text-sm font-medium" id="prompt-caching-label">
            {t("providerForm.promptCaching.title")}
          </p>
          <p className="text-xs text-muted-foreground">
            {t("providerForm.promptCaching.hint")}
          </p>
        </div>
        <Switch
          aria-labelledby="prompt-caching-label"
          checked={enabled}
          onCheckedChange={(checked) =>
            onChange(checked ? { ...config, enabled: true } : undefined)
          }
        />
      </div>
      {enabled && (
        <div className="space-y-3 border-t border-border pt-3 text-sm">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>{t("providerForm.promptCaching.ttl")}</span>
            <Segment
              label={t("providerForm.promptCaching.ttl")}
              options={[
                { value: "5m", label: t("providerForm.promptCaching.ttl5m") },
                { value: "1h", label: t("providerForm.promptCaching.ttl1h") },
              ]}
              value={config.ttl ?? "5m"}
              onSelect={(ttl) => update({ ttl })}
            />
          </div>
          <div className="flex flex-wrap items-center gap-4">
            <label className="flex items-center gap-2">
              <Checkbox
                checked={config.cacheSystem}
                onCheckedChange={(checked) =>
                  update({ cacheSystem: checked === true })
                }
              />
              {t("providerForm.promptCaching.system")}
            </label>
            <label className="flex items-center gap-2">
              <Checkbox
                checked={config.cacheTools}
                onCheckedChange={(checked) =>
                  update({ cacheTools: checked === true })
                }
              />
              {t("providerForm.promptCaching.tools")}
            </label>
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span>{t("providerForm.promptCaching.lastTurns")}</span>
            <Segment
              label={t("providerForm.promptCaching.lastTurns")}
              options={[0, 1, 2].map((n) => ({ value: n, label: String(n) }))}
              value={config.cacheLastTurns}
              onSelect={(cacheLastTurns) => update({ cacheLastTurns })}
            />
          </div>
        </div>
      )}
    </div>
  );
}

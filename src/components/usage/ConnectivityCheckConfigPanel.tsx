import { useState, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Loader2, Info } from "lucide-react";
import {
  getStreamCheckConfig,
  saveStreamCheckConfig,
  type StreamCheckConfig,
} from "@/lib/api/connectivity-check";
import { SKIP_SAVE, useAutoSave } from "@/hooks/useAutoSave";
import { AutoSaveStatus, FieldError } from "@/components/common/AutoSaveStatus";
import { parseIntInRange } from "@/utils/parseIntInRange";

type FieldKey = keyof StreamCheckConfig;

const FIELDS: ReadonlyArray<{
  key: FieldKey;
  labelKey: string;
  min: number;
  max: number;
  step?: number;
}> = [
  { key: "timeoutSecs", labelKey: "streamCheck.timeout", min: 2, max: 60 },
  { key: "maxRetries", labelKey: "streamCheck.maxRetries", min: 0, max: 5 },
  {
    key: "degradedThresholdMs",
    labelKey: "streamCheck.degradedThreshold",
    min: 1000,
    max: 30000,
    step: 1000,
  },
];

/** UX-08: auto-saves (debounced); out-of-range values block the save. */
export function ConnectivityCheckConfigPanel() {
  const { t } = useTranslation();
  const [isLoading, setIsLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  // 使用字符串状态以支持完全清空数字输入框
  const [config, setConfig] = useState<Record<FieldKey, string>>({
    timeoutSecs: "8",
    maxRetries: "1",
    degradedThresholdMs: "6000",
  });

  useEffect(() => {
    let cancelled = false;
    getStreamCheckConfig()
      .then((data) => {
        if (cancelled) return;
        setConfig({
          timeoutSecs: String(data.timeoutSecs),
          maxRetries: String(data.maxRetries),
          degradedThresholdMs: String(data.degradedThresholdMs),
        });
      })
      .catch((e: unknown) => {
        if (!cancelled) setLoadError(String(e));
      })
      .finally(() => {
        if (!cancelled) setIsLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const parsed = Object.fromEntries(
    FIELDS.map((f) => [f.key, parseIntInRange(config[f.key], f.min, f.max)]),
  ) as Record<FieldKey, number | null>;
  const isValid = FIELDS.every((f) => parsed[f.key] !== null);

  const autoSave = useAutoSave(async () => {
    if (!isValid) return SKIP_SAVE;
    await saveStreamCheckConfig(parsed as StreamCheckConfig);
  });

  const handleChange = (key: FieldKey, value: string) => {
    setConfig((prev) => ({ ...prev, [key]: value }));
    autoSave.schedule();
  };

  if (isLoading) {
    return (
      <div className="flex items-center justify-center p-4">
        <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
      </div>
    );
  }

  return (
    <div className="space-y-6">
      {loadError && (
        <Alert variant="destructive">
          <AlertDescription>{loadError}</AlertDescription>
        </Alert>
      )}

      {/* 连通检测语义说明：可达 ≠ 配置正确 */}
      <Alert>
        <Info className="h-4 w-4" />
        <AlertDescription>{t("streamCheck.connectivityNote")}</AlertDescription>
      </Alert>

      {/* 检查参数配置 */}
      <div className="space-y-4">
        <h4 className="text-sm font-medium text-muted-foreground">
          {t("streamCheck.checkParams")}
        </h4>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          {FIELDS.map((field) => {
            const invalid = parsed[field.key] === null;
            const errorId = `${field.key}-error`;
            return (
              <div key={field.key} className="space-y-2">
                <Label htmlFor={field.key}>{t(field.labelKey)}</Label>
                <Input
                  id={field.key}
                  type="number"
                  min={field.min}
                  max={field.max}
                  step={field.step}
                  value={config[field.key]}
                  aria-invalid={invalid}
                  aria-describedby={invalid ? errorId : undefined}
                  onChange={(e) => handleChange(field.key, e.target.value)}
                />
                <FieldError
                  id={errorId}
                  message={
                    invalid
                      ? t("common.autoSave.intRange", {
                          min: field.min,
                          max: field.max,
                        })
                      : undefined
                  }
                />
              </div>
            );
          })}
        </div>
      </div>

      <AutoSaveStatus status={autoSave.status} error={autoSave.error} />
    </div>
  );
}

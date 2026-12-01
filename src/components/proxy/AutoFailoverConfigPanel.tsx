import { useState, useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Loader2, Info } from "lucide-react";
import { useAppProxyConfig, useUpdateAppProxyConfig } from "@/lib/query/proxy";
import type { AppProxyConfig } from "@/types/proxy";
import { SKIP_SAVE, useAutoSave } from "@/hooks/useAutoSave";
import { AutoSaveStatus, FieldError } from "@/components/common/AutoSaveStatus";
import { parseIntInRange } from "@/utils/parseIntInRange";

export interface AutoFailoverConfigPanelProps {
  appType: string;
  disabled?: boolean;
}

type FieldKey =
  | "maxRetries"
  | "streamingFirstByteTimeout"
  | "streamingIdleTimeout"
  | "nonStreamingTimeout"
  | "circuitFailureThreshold"
  | "circuitSuccessThreshold"
  | "circuitTimeoutSeconds"
  | "circuitErrorRateThreshold"
  | "circuitMinRequests";

interface FieldSpec {
  key: FieldKey;
  /** DOM id prefix (kept from the previous markup; `-${appType}` appended). */
  id: string;
  /** `proxy.autoFailover.<i18n>` label, `<i18n>Hint` hint. */
  i18n: string;
  min: number;
  max: number;
  step?: number;
}

const SECTIONS: ReadonlyArray<{
  titleKey: string;
  gridClass: string;
  fields: FieldSpec[];
}> = [
  {
    titleKey: "proxy.autoFailover.retrySettings",
    gridClass: "grid grid-cols-1 md:grid-cols-2 gap-4",
    fields: [
      {
        key: "maxRetries",
        id: "maxRetries",
        i18n: "maxRetries",
        min: 0,
        max: 10,
      },
      {
        key: "circuitFailureThreshold",
        id: "failureThreshold",
        i18n: "failureThreshold",
        min: 1,
        max: 20,
      },
    ],
  },
  {
    titleKey: "proxy.autoFailover.timeoutSettings",
    gridClass: "grid grid-cols-1 md:grid-cols-3 gap-4",
    fields: [
      {
        key: "streamingFirstByteTimeout",
        id: "streamingFirstByte",
        i18n: "streamingFirstByte",
        min: 1,
        max: 120,
      },
      {
        key: "streamingIdleTimeout",
        id: "streamingIdle",
        i18n: "streamingIdle",
        min: 0,
        max: 600,
      },
      {
        key: "nonStreamingTimeout",
        id: "nonStreaming",
        i18n: "nonStreaming",
        min: 60,
        max: 1200,
      },
    ],
  },
  {
    titleKey: "proxy.autoFailover.circuitBreakerSettings",
    gridClass: "grid grid-cols-2 md:grid-cols-4 gap-4",
    fields: [
      {
        key: "circuitSuccessThreshold",
        id: "successThreshold",
        i18n: "successThreshold",
        min: 1,
        max: 10,
      },
      {
        key: "circuitTimeoutSeconds",
        id: "timeoutSeconds",
        i18n: "timeout",
        min: 0,
        max: 300,
      },
      {
        key: "circuitErrorRateThreshold",
        id: "errorRateThreshold",
        i18n: "errorRate",
        min: 0,
        max: 100,
        step: 5,
      },
      {
        key: "circuitMinRequests",
        id: "minRequests",
        i18n: "minRequests",
        min: 5,
        max: 100,
      },
    ],
  },
];

const ALL_FIELDS = SECTIONS.flatMap((section) => section.fields);

type FormData = Record<FieldKey, string>;

function toForm(config: AppProxyConfig): FormData {
  return {
    maxRetries: String(config.maxRetries),
    streamingFirstByteTimeout: String(config.streamingFirstByteTimeout),
    streamingIdleTimeout: String(config.streamingIdleTimeout),
    nonStreamingTimeout: String(config.nonStreamingTimeout),
    circuitFailureThreshold: String(config.circuitFailureThreshold),
    circuitSuccessThreshold: String(config.circuitSuccessThreshold),
    circuitTimeoutSeconds: String(config.circuitTimeoutSeconds),
    // 存储百分比值
    circuitErrorRateThreshold: String(
      Math.round(config.circuitErrorRateThreshold * 100),
    ),
    circuitMinRequests: String(config.circuitMinRequests),
  };
}

const DEFAULT_FORM: FormData = {
  maxRetries: "3",
  streamingFirstByteTimeout: "60",
  streamingIdleTimeout: "120",
  nonStreamingTimeout: "600",
  circuitFailureThreshold: "5",
  circuitSuccessThreshold: "2",
  circuitTimeoutSeconds: "60",
  circuitErrorRateThreshold: "50",
  circuitMinRequests: "10",
};

/**
 * UX-08: retry / timeout / circuit-breaker settings of one app. Edits
 * auto-save (debounced, flushed on unmount); out-of-range values are marked
 * on the field and block the save.
 */
export function AutoFailoverConfigPanel({
  appType,
  disabled = false,
}: AutoFailoverConfigPanelProps) {
  const { t } = useTranslation();
  const { data: config, isLoading, error } = useAppProxyConfig(appType);
  const updateConfig = useUpdateAppProxyConfig();

  // 使用字符串状态以支持完全清空数字输入框
  const [formData, setFormData] = useState<FormData>(DEFAULT_FORM);
  // Local edits not saved yet: a refetch must not overwrite them.
  const editSeq = useRef(0);
  const savedSeq = useRef(0);

  useEffect(() => {
    if (config && editSeq.current === savedSeq.current) {
      setFormData(toForm(config));
    }
  }, [config]);

  const parsed = Object.fromEntries(
    ALL_FIELDS.map((f) => [
      f.key,
      parseIntInRange(formData[f.key], f.min, f.max),
    ]),
  ) as Record<FieldKey, number | null>;
  const isValid = ALL_FIELDS.every((f) => parsed[f.key] !== null);
  const loaded = config ? toForm(config) : null;
  const isDirty =
    loaded !== null &&
    ALL_FIELDS.some((f) => formData[f.key] !== loaded[f.key]);

  const autoSave = useAutoSave(async () => {
    if (!config || !isValid) return SKIP_SAVE;
    const seq = editSeq.current;
    const values = parsed as Record<FieldKey, number>;
    await updateConfig.mutateAsync({
      ...config,
      appType,
      ...values,
      circuitErrorRateThreshold: values.circuitErrorRateThreshold / 100,
    });
    savedSeq.current = seq;
  });

  const handleChange = (key: FieldKey, value: string) => {
    editSeq.current += 1;
    setFormData((prev) => ({ ...prev, [key]: value }));
    autoSave.schedule();
  };

  const handleReset = () => {
    if (!config) return;
    autoSave.cancel();
    savedSeq.current = editSeq.current;
    setFormData(toForm(config));
  };

  if (isLoading) {
    return (
      <div className="flex items-center justify-center p-4">
        <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
      </div>
    );
  }

  return (
    <div className="border-0 rounded-none shadow-none bg-transparent">
      <div className="space-y-4">
        {error && (
          <Alert variant="destructive">
            <AlertDescription>{String(error)}</AlertDescription>
          </Alert>
        )}

        <Alert className="border-blue-500/40 bg-blue-500/10">
          <Info className="h-4 w-4" />
          <AlertDescription className="text-sm">
            {t("proxy.autoFailover.info")}
          </AlertDescription>
        </Alert>

        {SECTIONS.map((section) => (
          <div
            key={section.titleKey}
            className="space-y-4 rounded-lg border border-white/10 bg-muted/30 p-4"
          >
            <h4 className="text-sm font-semibold">{t(section.titleKey)}</h4>
            <div className={section.gridClass}>
              {section.fields.map((field) => {
                const id = `${field.id}-${appType}`;
                const errorId = `${id}-error`;
                const invalid = parsed[field.key] === null;
                return (
                  <div key={field.key} className="space-y-2">
                    <Label htmlFor={id}>
                      {t(`proxy.autoFailover.${field.i18n}`)}
                    </Label>
                    <Input
                      id={id}
                      type="number"
                      min={field.min}
                      max={field.max}
                      step={field.step}
                      value={formData[field.key]}
                      onChange={(e) => handleChange(field.key, e.target.value)}
                      aria-invalid={invalid}
                      aria-describedby={invalid ? errorId : undefined}
                      disabled={disabled}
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
                    <p className="text-xs text-muted-foreground">
                      {t(`proxy.autoFailover.${field.i18n}Hint`)}
                    </p>
                  </div>
                );
              })}
            </div>
          </div>
        ))}

        <div className="flex items-center justify-end gap-3 pt-2">
          <AutoSaveStatus status={autoSave.status} error={autoSave.error} />
          <Button
            variant="outline"
            onClick={handleReset}
            disabled={disabled || !isDirty}
          >
            {t("common.reset")}
          </Button>
        </div>
      </div>
    </div>
  );
}

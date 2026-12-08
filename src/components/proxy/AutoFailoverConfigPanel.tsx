import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Save, Loader2, Info } from "lucide-react";
import { toast } from "sonner";
import { useAppProxyConfig, useUpdateAppProxyConfig } from "@/lib/query/proxy";
import {
  FAILOVER_FIELDS,
  failoverFormFromConfig,
  failoverFormFromValues,
  sameFailoverForm,
  syncUneditedFailoverFields,
  validateFailoverForm,
  type FailoverField,
  type FailoverForm,
  type FailoverRange,
  type FailoverValidationResult,
} from "./failoverValidation";

export interface AutoFailoverConfigPanelProps {
  appType: string;
  disabled?: boolean;
}

export function AutoFailoverConfigPanel({
  appType,
  disabled = false,
}: AutoFailoverConfigPanelProps) {
  const { t } = useTranslation();
  const { data: config, isLoading, error } = useAppProxyConfig(appType);
  const updateConfig = useUpdateAppProxyConfig();

  // 使用字符串状态以支持完全清空数字输入框
  const [formData, setFormData] = useState<FailoverForm>({
    maxRetries: "3",
    streamingFirstByteTimeout: "60",
    streamingIdleTimeout: "120",
    nonStreamingTimeout: "600",
    circuitFailureThreshold: "5",
    circuitSuccessThreshold: "2",
    circuitTimeoutSeconds: "60",
    circuitErrorRateThreshold: "50", // 存储百分比值
    circuitMinRequests: "10",
  });

  // Server values the form was last seeded with: a field that still holds
  // its seeded value has no unsaved edit.
  const [seeded, setSeeded] = useState<{
    appType: string;
    form: FailoverForm;
  } | null>(null);

  const [fieldErrors, setFieldErrors] = useState<
    FailoverValidationResult["errors"]
  >({});

  // Follow the stored config (adjusted during render, compared by value).
  // The first load seeds the whole form. A later change, e.g. a tray click
  // that turns auto-failover off and refetches this config, only updates the
  // fields the user has not edited, so unsaved edits and their inline errors
  // survive.
  const serverForm = config ? failoverFormFromConfig(config) : null;
  const seededForm = seeded?.appType === appType ? seeded.form : null;
  if (serverForm && !(seededForm && sameFailoverForm(seededForm, serverForm))) {
    setSeeded({ appType, form: serverForm });
    if (!seededForm) {
      setFieldErrors({});
      setFormData(serverForm);
    } else {
      const { form, synced } = syncUneditedFailoverFields(
        formData,
        seededForm,
        serverForm,
      );
      if (synced.length > 0) {
        setFormData(form);
        const nextErrors = { ...fieldErrors };
        for (const field of synced) delete nextErrors[field];
        setFieldErrors(nextErrors);
      }
    }
  }

  const updateField = (field: FailoverField, value: string) => {
    setFormData((prev) => ({ ...prev, [field]: value }));
    setFieldErrors((prev) => {
      if (!prev[field]) return prev;
      const next = { ...prev };
      delete next[field];
      return next;
    });
  };

  const rangeMessage = (range: FailoverRange) =>
    range.allowZero
      ? t("proxy.autoFailover.rangeErrorOrZero", {
          min: range.min,
          max: range.max,
        })
      : t("proxy.autoFailover.rangeError", { min: range.min, max: range.max });

  const fieldLabels: Record<FailoverField, string> = {
    maxRetries: t("proxy.autoFailover.maxRetries", "最大重试次数"),
    streamingFirstByteTimeout: t(
      "proxy.autoFailover.streamingFirstByte",
      "流式首字节超时",
    ),
    streamingIdleTimeout: t("proxy.autoFailover.streamingIdle", "流式静默超时"),
    nonStreamingTimeout: t("proxy.autoFailover.nonStreaming", "非流式超时"),
    circuitFailureThreshold: t(
      "proxy.autoFailover.failureThreshold",
      "失败阈值",
    ),
    circuitSuccessThreshold: t(
      "proxy.autoFailover.successThreshold",
      "恢复成功阈值",
    ),
    circuitTimeoutSeconds: t("proxy.autoFailover.timeout", "恢复等待时间"),
    circuitErrorRateThreshold: t("proxy.autoFailover.errorRate", "错误率阈值"),
    circuitMinRequests: t("proxy.autoFailover.minRequests", "最小请求数"),
  };

  // Input id of each field (hint: `${id}-hint`, inline error: `${id}-error`).
  const fieldIds: Record<FailoverField, string> = {
    maxRetries: `maxRetries-${appType}`,
    streamingFirstByteTimeout: `streamingFirstByte-${appType}`,
    streamingIdleTimeout: `streamingIdle-${appType}`,
    nonStreamingTimeout: `nonStreaming-${appType}`,
    circuitFailureThreshold: `failureThreshold-${appType}`,
    circuitSuccessThreshold: `successThreshold-${appType}`,
    circuitTimeoutSeconds: `timeoutSeconds-${appType}`,
    circuitErrorRateThreshold: `errorRateThreshold-${appType}`,
    circuitMinRequests: `minRequests-${appType}`,
  };

  /** aria wiring of one input: hint always, inline error when invalid. */
  const fieldA11y = (field: FailoverField) => {
    const id = fieldIds[field];
    const invalid = Boolean(fieldErrors[field]);
    return {
      "aria-invalid": invalid || undefined,
      "aria-describedby": invalid ? `${id}-hint ${id}-error` : `${id}-hint`,
    };
  };

  const renderFieldError = (field: FailoverField) => {
    const range = fieldErrors[field];
    if (!range) return null;
    return (
      <p id={`${fieldIds[field]}-error`} className="text-xs text-destructive">
        {rangeMessage(range)}
      </p>
    );
  };

  const handleSave = async () => {
    if (!config) return;

    const { ok, values: raw, errors } = validateFailoverForm(formData);
    setFieldErrors(errors);

    if (!ok) {
      const summary = FAILOVER_FIELDS.flatMap((field) => {
        const range = errors[field];
        return range ? [`${fieldLabels[field]}: ${rangeMessage(range)}`] : [];
      }).join("; ");
      toast.error(
        t("proxy.autoFailover.validationFailed", {
          fields: summary,
          defaultValue: `以下字段超出有效范围: ${summary}`,
        }),
      );
      return;
    }

    try {
      await updateConfig.mutateAsync({
        appType,
        enabled: config.enabled,
        // Always the stored flag: a tray click may have turned auto-failover
        // off while this form was open, and saving must not turn it back on.
        autoFailoverEnabled: config.autoFailoverEnabled,
        maxRetries: raw.maxRetries,
        streamingFirstByteTimeout: raw.streamingFirstByteTimeout,
        streamingIdleTimeout: raw.streamingIdleTimeout,
        nonStreamingTimeout: raw.nonStreamingTimeout,
        circuitFailureThreshold: raw.circuitFailureThreshold,
        circuitSuccessThreshold: raw.circuitSuccessThreshold,
        circuitTimeoutSeconds: raw.circuitTimeoutSeconds,
        circuitErrorRateThreshold: raw.circuitErrorRateThreshold / 100,
        circuitMinRequests: raw.circuitMinRequests,
      });
      // Show the stored values (e.g. "05" -> "5").
      setFormData(failoverFormFromValues(raw));
      toast.success(
        t("proxy.autoFailover.configSaved", "自动故障转移配置已保存"),
        { closeButton: true },
      );
    } catch (e) {
      toast.error(
        t("proxy.autoFailover.configSaveFailed", "保存失败") + ": " + String(e),
      );
    }
  };

  const handleReset = () => {
    if (config) {
      setFieldErrors({});
      setFormData(failoverFormFromConfig(config));
    }
  };

  if (isLoading) {
    return (
      <div className="flex items-center justify-center p-4">
        <Loader2 className="h-6 w-6 animate-spin text-muted-foreground" />
      </div>
    );
  }

  const isDisabled = disabled || updateConfig.isPending;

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
            {t(
              "proxy.autoFailover.info",
              "当故障转移队列中配置了多个供应商时，系统会在请求失败时按优先级顺序依次尝试。当某个供应商连续失败达到阈值时，熔断器会打开并在一段时间内跳过该供应商。",
            )}
          </AlertDescription>
        </Alert>

        {/* 重试与超时配置 */}
        <div className="space-y-4 rounded-lg border border-white/10 bg-muted/30 p-4">
          <h4 className="text-sm font-semibold">
            {t("proxy.autoFailover.retrySettings", "重试与超时设置")}
          </h4>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
            <div className="space-y-2">
              <Label htmlFor={`maxRetries-${appType}`}>
                {t("proxy.autoFailover.maxRetries", "最大重试次数")}
              </Label>
              <Input
                id={`maxRetries-${appType}`}
                type="number"
                min="0"
                max="10"
                value={formData.maxRetries}
                onChange={(e) => updateField("maxRetries", e.target.value)}
                {...fieldA11y("maxRetries")}
                disabled={isDisabled}
              />
              <p
                id={`maxRetries-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.maxRetriesHint",
                  "请求失败时的重试次数（0-10）",
                )}
              </p>
              {renderFieldError("maxRetries")}
            </div>

            <div className="space-y-2">
              <Label htmlFor={`failureThreshold-${appType}`}>
                {t("proxy.autoFailover.failureThreshold", "失败阈值")}
              </Label>
              <Input
                id={`failureThreshold-${appType}`}
                type="number"
                min="1"
                max="20"
                value={formData.circuitFailureThreshold}
                onChange={(e) =>
                  updateField("circuitFailureThreshold", e.target.value)
                }
                {...fieldA11y("circuitFailureThreshold")}
                disabled={isDisabled}
              />
              <p
                id={`failureThreshold-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.failureThresholdHint",
                  "连续失败多少次后打开熔断器（建议: 3-10）",
                )}
              </p>
              {renderFieldError("circuitFailureThreshold")}
            </div>
          </div>
        </div>

        {/* 超时配置 */}
        <div className="space-y-4 rounded-lg border border-white/10 bg-muted/30 p-4">
          <h4 className="text-sm font-semibold">
            {t("proxy.autoFailover.timeoutSettings", "超时配置")}
          </h4>

          <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
            <div className="space-y-2">
              <Label htmlFor={`streamingFirstByte-${appType}`}>
                {t(
                  "proxy.autoFailover.streamingFirstByte",
                  "流式首字节超时（秒）",
                )}
              </Label>
              <Input
                id={`streamingFirstByte-${appType}`}
                type="number"
                min="1"
                max="120"
                value={formData.streamingFirstByteTimeout}
                onChange={(e) =>
                  updateField("streamingFirstByteTimeout", e.target.value)
                }
                {...fieldA11y("streamingFirstByteTimeout")}
                disabled={isDisabled}
              />
              <p
                id={`streamingFirstByte-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.streamingFirstByteHint",
                  "等待首个数据块的最大时间，范围 1-120 秒，默认 60 秒",
                )}
              </p>
              {renderFieldError("streamingFirstByteTimeout")}
            </div>

            <div className="space-y-2">
              <Label htmlFor={`streamingIdle-${appType}`}>
                {t("proxy.autoFailover.streamingIdle", "流式静默超时（秒）")}
              </Label>
              <Input
                id={`streamingIdle-${appType}`}
                type="number"
                min="0"
                max="600"
                value={formData.streamingIdleTimeout}
                onChange={(e) =>
                  updateField("streamingIdleTimeout", e.target.value)
                }
                {...fieldA11y("streamingIdleTimeout")}
                disabled={isDisabled}
              />
              <p
                id={`streamingIdle-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.streamingIdleHint",
                  "数据块之间的最大间隔，范围 60-600 秒，填 0 禁用（防止中途卡住）",
                )}
              </p>
              {renderFieldError("streamingIdleTimeout")}
            </div>

            <div className="space-y-2">
              <Label htmlFor={`nonStreaming-${appType}`}>
                {t("proxy.autoFailover.nonStreaming", "非流式超时（秒）")}
              </Label>
              <Input
                id={`nonStreaming-${appType}`}
                type="number"
                min="60"
                max="1200"
                value={formData.nonStreamingTimeout}
                onChange={(e) =>
                  updateField("nonStreamingTimeout", e.target.value)
                }
                {...fieldA11y("nonStreamingTimeout")}
                disabled={isDisabled}
              />
              <p
                id={`nonStreaming-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.nonStreamingHint",
                  "非流式请求的总超时时间，范围 60-1200 秒，默认 600 秒（10 分钟）",
                )}
              </p>
              {renderFieldError("nonStreamingTimeout")}
            </div>
          </div>
        </div>

        {/* 熔断器配置 */}
        <div className="space-y-4 rounded-lg border border-white/10 bg-muted/30 p-4">
          <h4 className="text-sm font-semibold">
            {t("proxy.autoFailover.circuitBreakerSettings", "熔断器配置")}
          </h4>

          <div className="grid grid-cols-2 md:grid-cols-4 gap-4">
            <div className="space-y-2">
              <Label htmlFor={`successThreshold-${appType}`}>
                {t("proxy.autoFailover.successThreshold", "恢复成功阈值")}
              </Label>
              <Input
                id={`successThreshold-${appType}`}
                type="number"
                min="1"
                max="10"
                value={formData.circuitSuccessThreshold}
                onChange={(e) =>
                  updateField("circuitSuccessThreshold", e.target.value)
                }
                {...fieldA11y("circuitSuccessThreshold")}
                disabled={isDisabled}
              />
              <p
                id={`successThreshold-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.successThresholdHint",
                  "半开状态下成功多少次后关闭熔断器",
                )}
              </p>
              {renderFieldError("circuitSuccessThreshold")}
            </div>

            <div className="space-y-2">
              <Label htmlFor={`timeoutSeconds-${appType}`}>
                {t("proxy.autoFailover.timeout", "恢复等待时间（秒）")}
              </Label>
              <Input
                id={`timeoutSeconds-${appType}`}
                type="number"
                min="0"
                max="300"
                value={formData.circuitTimeoutSeconds}
                onChange={(e) =>
                  updateField("circuitTimeoutSeconds", e.target.value)
                }
                {...fieldA11y("circuitTimeoutSeconds")}
                disabled={isDisabled}
              />
              <p
                id={`timeoutSeconds-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.timeoutHint",
                  "熔断器打开后，等待多久后尝试恢复（建议: 30-120）",
                )}
              </p>
              {renderFieldError("circuitTimeoutSeconds")}
            </div>

            <div className="space-y-2">
              <Label htmlFor={`errorRateThreshold-${appType}`}>
                {t("proxy.autoFailover.errorRate", "错误率阈值 (%)")}
              </Label>
              <Input
                id={`errorRateThreshold-${appType}`}
                type="number"
                min="0"
                max="100"
                step="5"
                value={formData.circuitErrorRateThreshold}
                onChange={(e) =>
                  updateField("circuitErrorRateThreshold", e.target.value)
                }
                {...fieldA11y("circuitErrorRateThreshold")}
                disabled={isDisabled}
              />
              <p
                id={`errorRateThreshold-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.errorRateHint",
                  "错误率超过此值时打开熔断器",
                )}
              </p>
              {renderFieldError("circuitErrorRateThreshold")}
            </div>

            <div className="space-y-2">
              <Label htmlFor={`minRequests-${appType}`}>
                {t("proxy.autoFailover.minRequests", "最小请求数")}
              </Label>
              <Input
                id={`minRequests-${appType}`}
                type="number"
                min="5"
                max="100"
                value={formData.circuitMinRequests}
                onChange={(e) =>
                  updateField("circuitMinRequests", e.target.value)
                }
                {...fieldA11y("circuitMinRequests")}
                disabled={isDisabled}
              />
              <p
                id={`minRequests-${appType}-hint`}
                className="text-xs text-muted-foreground"
              >
                {t(
                  "proxy.autoFailover.minRequestsHint",
                  "计算错误率前的最小请求数",
                )}
              </p>
              {renderFieldError("circuitMinRequests")}
            </div>
          </div>
        </div>

        {/* 操作按钮 */}
        <div className="flex justify-end gap-3 pt-2">
          <Button variant="outline" onClick={handleReset} disabled={isDisabled}>
            {t("common.reset", "重置")}
          </Button>
          <Button onClick={handleSave} disabled={isDisabled}>
            {updateConfig.isPending ? (
              <>
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                {t("common.saving", "保存中...")}
              </>
            ) : (
              <>
                <Save className="mr-2 h-4 w-4" />
                {t("common.save", "保存")}
              </>
            )}
          </Button>
        </div>
      </div>
    </div>
  );
}

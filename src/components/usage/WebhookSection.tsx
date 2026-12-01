import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { useSaveWebhook, useWebhook } from "@/lib/query/usageControls";
import {
  usageControlsApi,
  type WebhookFormat,
  type WebhookSettings,
  type WebhookUpdate,
} from "@/lib/api/usageControls";
import { extractErrorMessage } from "@/utils/errorUtils";
import { selectClass } from "./BudgetsPanel";

/** Activity kinds that can be forwarded to the webhook (CO-07). */
export const WEBHOOK_EVENTS = [
  "budget_threshold",
  "breaker_opened",
  "usage_digest",
  "usage_anomaly",
  "limit_reached",
  "failover_switched",
] as const;

/** Payload formats (OB-10). */
export const WEBHOOK_FORMATS: WebhookFormat[] = [
  "generic",
  "slack",
  "discord",
  "telegram",
  "ntfy",
];

const URL_PLACEHOLDER: Record<WebhookFormat, string> = {
  generic: "https://example.com/hooks/cc-switch",
  slack: "https://hooks.slack.com/services/…",
  discord: "https://discord.com/api/webhooks/…",
  telegram: "",
  ntfy: "https://ntfy.sh/your-topic",
};

/** Whether `format` has what it needs to be switched on. */
export function webhookConfigured(
  hook: WebhookSettings,
  format: WebhookFormat,
): boolean {
  return format === "telegram"
    ? hook.hasToken && hook.chatId.trim() !== ""
    : hook.hasUrl;
}

/** A write-only secret: blank input, "stored" placeholder, save / remove. */
function SecretInput({
  label,
  stored,
  placeholder,
  storedPlaceholder,
  saveLabel,
  removeLabel,
  busy,
  onSave,
}: {
  label: string;
  stored: boolean;
  placeholder: string;
  storedPlaceholder: string;
  saveLabel: string;
  removeLabel: string;
  busy: boolean;
  onSave: (value: string) => void;
}) {
  const [value, setValue] = useState("");
  return (
    <div className="flex items-center gap-2">
      <Input
        type="password"
        aria-label={label}
        placeholder={stored ? storedPlaceholder : placeholder}
        value={value}
        onChange={(e) => setValue(e.target.value)}
      />
      <Button
        variant="outline"
        size="sm"
        disabled={value.trim() === "" || busy}
        onClick={() => {
          onSave(value.trim());
          setValue("");
        }}
      >
        {saveLabel}
      </Button>
      {stored && (
        <Button
          variant="ghost"
          size="sm"
          disabled={busy}
          onClick={() => onSave("")}
        >
          {removeLabel}
        </Button>
      )}
    </div>
  );
}

/** CO-07 webhook with OB-10 chat presets (Slack, Discord, Telegram, ntfy). */
export function WebhookSection() {
  const { t } = useTranslation();
  const { data: webhook } = useWebhook();
  const saveWebhook = useSaveWebhook();
  const [url, setUrl] = useState("");
  const [chatId, setChatId] = useState<string | null>(null);
  const [testing, setTesting] = useState(false);

  const format: WebhookFormat = webhook?.format ?? "generic";
  const events = new Set(webhook?.events ?? []);
  const busy = !webhook || saveWebhook.isPending;

  const saveHook = (
    patch: Partial<Omit<WebhookUpdate, "events">> & { events?: string[] },
  ) => {
    if (!webhook) return;
    saveWebhook.mutate(
      {
        enabled: patch.enabled ?? webhook.enabled,
        format: patch.format ?? webhook.format,
        events: patch.events ?? webhook.events,
        ...(patch.url !== undefined && { url: patch.url }),
        ...(patch.secret !== undefined && { secret: patch.secret }),
        ...(patch.token !== undefined && { token: patch.token }),
        ...(patch.chatId !== undefined && { chatId: patch.chatId }),
      },
      {
        onSuccess: () => {
          if (patch.url !== undefined) setUrl("");
        },
        onError: (error) =>
          toast.error(t("common.error"), {
            description: extractErrorMessage(error),
          }),
      },
    );
  };

  const changeFormat = (next: WebhookFormat) => {
    if (!webhook) return;
    setChatId(null);
    saveHook({
      format: next,
      enabled: webhook.enabled && webhookConfigured(webhook, next),
    });
  };

  const toggleEvent = (event: string, on: boolean) => {
    const next = new Set(events);
    if (on) next.add(event);
    else next.delete(event);
    saveHook({ events: WEBHOOK_EVENTS.filter((e) => next.has(e)) });
  };

  const test = async () => {
    setTesting(true);
    try {
      const result = await usageControlsApi.testWebhook();
      if (result.ok) {
        toast.success(
          t("usage.alerts.webhook.testOk", { status: result.status }),
        );
      } else {
        toast.error(
          t("usage.alerts.webhook.testStatus", { status: result.status }),
        );
      }
    } catch (error) {
      toast.error(
        t("usage.alerts.webhook.testFailed", {
          error: extractErrorMessage(error),
        }),
      );
    } finally {
      setTesting(false);
    }
  };

  const canEnable =
    !!webhook &&
    (webhookConfigured(webhook, format) ||
      (format !== "telegram" && url.trim() !== ""));
  const shownChatId = chatId ?? webhook?.chatId ?? "";

  return (
    <div className="space-y-2" data-testid="webhook-section">
      <div className="flex items-center gap-2">
        <Switch
          aria-label={t("usage.alerts.webhook.enabled")}
          checked={webhook?.enabled ?? false}
          disabled={busy || !canEnable}
          onCheckedChange={(enabled) =>
            saveHook({
              enabled,
              ...(url.trim() !== "" && { url: url.trim() }),
            })
          }
        />
        <select
          aria-label={t("usage.alerts.webhook.format")}
          className={selectClass}
          value={format}
          disabled={busy}
          onChange={(e) => changeFormat(e.target.value as WebhookFormat)}
        >
          {WEBHOOK_FORMATS.map((f) => (
            <option key={f} value={f}>
              {t(`usage.alerts.webhook.formats.${f}`)}
            </option>
          ))}
        </select>
        {format !== "telegram" && (
          <Input
            aria-label={t("usage.alerts.webhook.url")}
            placeholder={
              webhook?.hasUrl
                ? t("usage.alerts.webhook.urlSet", {
                    preview: webhook.urlPreview,
                  })
                : URL_PLACEHOLDER[format]
            }
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            onBlur={() => {
              if (url.trim() !== "") saveHook({ url: url.trim() });
            }}
          />
        )}
      </div>
      <p className="text-xs text-muted-foreground">
        {t(`usage.alerts.webhook.formatHints.${format}`)}
      </p>

      {format === "generic" && (
        <SecretInput
          label={t("usage.alerts.webhook.secret")}
          stored={webhook?.hasSecret ?? false}
          placeholder={t("usage.alerts.webhook.secretPlaceholder")}
          storedPlaceholder={t("usage.alerts.webhook.secretSet")}
          saveLabel={t("usage.alerts.webhook.saveSecret")}
          removeLabel={t("usage.alerts.webhook.removeSecret")}
          busy={saveWebhook.isPending}
          onSave={(secret) => saveHook({ secret })}
        />
      )}
      {(format === "telegram" || format === "ntfy") && (
        <SecretInput
          label={t(
            format === "telegram"
              ? "usage.alerts.webhook.botToken"
              : "usage.alerts.webhook.accessToken",
          )}
          stored={webhook?.hasToken ?? false}
          placeholder={t(
            format === "telegram"
              ? "usage.alerts.webhook.botToken"
              : "usage.alerts.webhook.accessTokenPlaceholder",
          )}
          storedPlaceholder={t("usage.alerts.webhook.secretSet")}
          saveLabel={t("usage.alerts.webhook.saveToken")}
          removeLabel={t("usage.alerts.webhook.removeToken")}
          busy={saveWebhook.isPending}
          onSave={(token) =>
            saveHook({
              token,
              ...(token === "" && format === "telegram" && { enabled: false }),
            })
          }
        />
      )}
      {format === "telegram" && (
        <Input
          aria-label={t("usage.alerts.webhook.chatId")}
          placeholder={t("usage.alerts.webhook.chatId")}
          value={shownChatId}
          onChange={(e) => setChatId(e.target.value)}
          onBlur={() => {
            if (chatId !== null && chatId.trim() !== webhook?.chatId) {
              saveHook({
                chatId: chatId.trim(),
                ...(chatId.trim() === "" && { enabled: false }),
              });
            }
          }}
        />
      )}

      <div className="grid grid-cols-2 gap-x-3 gap-y-1">
        {WEBHOOK_EVENTS.map((event) => (
          <label
            key={event}
            className="flex items-center gap-1.5 text-xs text-muted-foreground"
          >
            <input
              type="checkbox"
              aria-label={t(`activity.kindLabels.${event}`)}
              checked={events.has(event)}
              disabled={busy}
              onChange={(e) => toggleEvent(event, e.target.checked)}
            />
            {t(`activity.kindLabels.${event}`)}
          </label>
        ))}
      </div>
      <Button
        variant="outline"
        size="sm"
        disabled={!webhook?.enabled || testing}
        onClick={test}
      >
        {t("usage.alerts.webhook.test")}
      </Button>
    </div>
  );
}

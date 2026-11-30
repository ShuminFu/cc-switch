import { useId } from "react";
import { useTranslation } from "react-i18next";

/**
 * Red block listing env variables outside the provider allowlist (or runtime
 * injection variables for MCP servers) plus the extra consent checkbox the
 * import requires (CCS-407). The keys come from the backend
 * (`merge_deeplink_config` → `unusualEnvKeys`).
 */
export function UnusualEnvConsent({
  keys,
  checked,
  onCheckedChange,
}: {
  keys: string[];
  checked: boolean;
  onCheckedChange: (checked: boolean) => void;
}) {
  const { t } = useTranslation();
  const checkboxId = useId();
  if (keys.length === 0) return null;

  return (
    <div
      className="rounded-lg border border-red-300 bg-red-50 p-3 text-sm text-red-800 dark:border-red-800 dark:bg-red-950/40 dark:text-red-200"
      data-testid="unusual-env"
    >
      <div className="font-semibold">{t("deeplink.unusualEnv.title")}</div>
      <p className="mt-1 text-xs">{t("deeplink.unusualEnv.description")}</p>
      <ul className="mt-2 space-y-0.5 font-mono text-xs">
        {keys.map((key) => (
          <li key={key} className="break-all">
            {key}
          </li>
        ))}
      </ul>
      <label
        htmlFor={checkboxId}
        className="mt-3 flex items-start gap-2 text-xs font-medium"
      >
        <input
          id={checkboxId}
          type="checkbox"
          className="mt-0.5"
          checked={checked}
          onChange={(e) => onCheckedChange(e.target.checked)}
        />
        <span>{t("deeplink.unusualEnv.consent")}</span>
      </label>
    </div>
  );
}

/**
 * CCS-1317: installing an older version of an installed pack is confirmed
 * first; the backend refuses the downgrade without this confirmation.
 */
import { useTranslation } from "react-i18next";
import { Checkbox } from "@/components/ui/checkbox";
import type { PackSummary } from "@/lib/api/packs";

interface DowngradeConfirmProps {
  pack: PackSummary;
  confirmed: boolean;
  onConfirmedChange: (confirmed: boolean) => void;
}

export function DowngradeConfirm({
  pack,
  confirmed,
  onConfirmedChange,
}: DowngradeConfirmProps) {
  const { t } = useTranslation();
  if (!pack.downgrade) return null;
  return (
    <div
      role="alert"
      className="space-y-2 rounded-md bg-amber-50 p-2 text-xs text-amber-900 dark:bg-amber-900/20 dark:text-amber-100"
      data-testid="pack-downgrade"
    >
      <p>
        {t("packs.downgradeWarning", {
          installed: pack.installedVersion ?? "",
          version: pack.version,
        })}
      </p>
      <label className="flex items-center gap-2">
        <Checkbox
          checked={confirmed}
          onCheckedChange={(v) => onConfirmedChange(v === true)}
        />
        {t("packs.confirmDowngrade")}
      </label>
    </div>
  );
}

/** Whether the install button may be used for `pack`. */
export const installAllowed = (pack: PackSummary, confirmed: boolean) =>
  !pack.downgrade || confirmed;

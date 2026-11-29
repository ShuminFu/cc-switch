import { useTranslation } from "react-i18next";
import { ShieldCheck } from "lucide-react";
import { toast } from "sonner";
import { ToggleRow } from "@/components/ui/toggle-row";
import { useSaveSettingsMutation } from "@/lib/query/mutations";
import { useSettingsQuery } from "@/lib/query";
import { extractErrorMessage } from "@/utils/errorUtils";

/**
 * Daily signed pricing updates (CCS-310). `pricingAutoUpdate` is unset by
 * default, which means on; only an explicit `false` opts out.
 */
export function PricingAutoUpdateToggle() {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const save = useSaveSettingsMutation();
  const enabled = settings?.pricingAutoUpdate !== false;

  const handleChange = async (checked: boolean) => {
    if (!settings) return;
    try {
      // Sync credentials are saved through their own commands (as elsewhere).
      const { webdavSync: _webdavSync, ...rest } = settings;
      await save.mutateAsync({ ...rest, pricingAutoUpdate: checked });
    } catch (error) {
      toast.error(
        t("usage.pricingAutoUpdate.saveFailed", {
          error: extractErrorMessage(error),
        }),
      );
    }
  };

  return (
    <ToggleRow
      icon={<ShieldCheck className="h-4 w-4 text-emerald-500" />}
      title={t("usage.pricingAutoUpdate.title")}
      description={t("usage.pricingAutoUpdate.description")}
      checked={enabled}
      onCheckedChange={(checked) => void handleChange(checked)}
      disabled={!settings || save.isPending}
    />
  );
}

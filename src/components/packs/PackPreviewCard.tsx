/**
 * What a signed pack contains (CCS-735): vendor, signing key, presets per
 * app and usage scripts with the hosts they contact. Shown before install
 * (deep link / URL / file) and in the settings gallery.
 */
import { useTranslation } from "react-i18next";
import { ShieldCheck } from "lucide-react";
import type { PackSummary } from "@/lib/api/packs";

export function PackPreviewCard({ pack }: { pack: PackSummary }) {
  const { t } = useTranslation();
  const presetApps = Object.entries(pack.presets);
  return (
    <div className="space-y-2 text-sm" data-testid="pack-preview">
      <div>
        <p className="font-medium">
          {pack.name}{" "}
          <span className="text-muted-foreground">v{pack.version}</span>
        </p>
        <p className="text-xs text-muted-foreground">
          {t("packs.vendor", { vendor: pack.vendor })}
          {pack.homepage ? ` · ${pack.homepage}` : ""}
        </p>
        {pack.description && <p className="mt-1 text-xs">{pack.description}</p>}
      </div>
      <p className="flex items-center gap-1 text-xs text-emerald-700 dark:text-emerald-400">
        <ShieldCheck className="h-3.5 w-3.5" aria-hidden="true" />
        {t("packs.signedBy", {
          name: pack.signerName,
          keyId: pack.signerKeyId,
        })}
      </p>
      {presetApps.length > 0 && (
        <div className="text-xs">
          <p className="font-medium">{t("packs.presets")}</p>
          <ul className="list-disc pl-5">
            {presetApps.map(([app, names]) => (
              <li key={app}>
                <span className="font-mono">{app}</span>: {names.join(", ")}
              </li>
            ))}
          </ul>
        </div>
      )}
      {pack.usageScripts.length > 0 && (
        <div className="text-xs">
          <p className="font-medium">{t("packs.scripts")}</p>
          <ul className="list-disc pl-5">
            {pack.usageScripts.map((s) => (
              <li key={s.id}>
                {s.name}
                {s.hosts.length > 0 && (
                  <span className="text-muted-foreground">
                    {" "}
                    → {s.hosts.join(", ")}
                  </span>
                )}
              </li>
            ))}
          </ul>
          <p className="mt-1 text-muted-foreground">
            {t("packs.scriptsSandboxNote")}
          </p>
        </div>
      )}
    </div>
  );
}

import { ShieldAlert, ShieldCheck } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { DeepLinkSignatureStatus } from "@/lib/api/deeplink";

/**
 * SR-03: verified links (signed by a key in Settings → trusted deep link
 * keys) get a badge; unsigned links and links signed by an unknown key get a
 * warning. Tampered signed links never reach the dialog (the backend rejects
 * them).
 */
export function DeepLinkSignatureBadge({
  status,
  keyId,
}: {
  status?: DeepLinkSignatureStatus;
  keyId?: string;
}) {
  const { t } = useTranslation();
  if (status === "verified") {
    return (
      <div
        className="mt-2 inline-flex items-center gap-1.5 rounded-full border border-emerald-500/40 bg-emerald-500/10 px-2.5 py-0.5 text-xs font-medium text-emerald-700 dark:text-emerald-300"
        data-testid="deeplink-signature-verified"
        title={keyId ? t("deeplink.signature.keyId", { keyId }) : undefined}
      >
        <ShieldCheck className="size-3.5" />
        {t("deeplink.signature.verified")}
      </div>
    );
  }
  return (
    <div
      className="mt-2 flex items-start gap-1.5 rounded-md border border-amber-500/40 bg-amber-500/10 px-2.5 py-1.5 text-xs text-amber-700 dark:text-amber-300"
      data-testid="deeplink-signature-warning"
    >
      <ShieldAlert className="mt-0.5 size-3.5 shrink-0" />
      {status === "unknown_key"
        ? t("deeplink.signature.unknownKey")
        : t("deeplink.signature.unsigned")}
    </div>
  );
}

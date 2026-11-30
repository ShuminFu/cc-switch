import { useEffect, useState } from "react";
import { ShieldCheck } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Textarea } from "@/components/ui/textarea";
import { useSaveSettingsMutation } from "@/lib/query/mutations";
import { useSettingsQuery } from "@/lib/query/queries";

/** One key per line; blank lines and `untrusted comment:` lines are dropped. */
export function parseTrustedKeys(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line && !line.startsWith("untrusted comment:"));
}

/** SR-03: minisign public keys whose signed deep links show as verified. */
export function TrustedDeeplinkKeysSettings() {
  const { t } = useTranslation();
  const { data: settings } = useSettingsQuery();
  const save = useSaveSettingsMutation();
  const saved = (settings?.trustedDeeplinkKeys ?? []).join("\n");
  const [text, setText] = useState(saved);

  useEffect(() => setText(saved), [saved]);

  if (!settings) return null;
  const dirty = parseTrustedKeys(text).join("\n") !== saved;

  return (
    <section className="mt-6 space-y-2 rounded-lg border border-border/60 p-4">
      <div className="flex items-center gap-2">
        <ShieldCheck className="size-4 text-emerald-500" />
        <h4 className="text-sm font-medium">
          {t("settings.trustedDeeplinkKeys.title")}
        </h4>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("settings.trustedDeeplinkKeys.description")}
      </p>
      <Textarea
        aria-label={t("settings.trustedDeeplinkKeys.title")}
        className="font-mono text-xs"
        rows={3}
        placeholder="RWQ..."
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="flex justify-end">
        <Button
          size="sm"
          disabled={!dirty || save.isPending}
          onClick={() =>
            save.mutate({
              ...settings,
              trustedDeeplinkKeys: parseTrustedKeys(text),
            })
          }
        >
          {t("common.save")}
        </Button>
      </div>
    </section>
  );
}

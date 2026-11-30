import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { RotateCcwKey } from "lucide-react";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";

import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import {
  teamSyncApi,
  type KeyRotationResult,
  type KeyUsage,
} from "@/lib/api/teamSync";
import { extractErrorMessage } from "@/utils/errorUtils";

const KEY = ["apiKeyUsages"] as const;

/**
 * TS-07: replace one API key across every provider that uses it, after a
 * dry run listing the affected providers. Live configs are rewritten and
 * the old key is removed from the keychain.
 */
export function KeyRotationSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const { data: usages } = useQuery({
    queryKey: KEY,
    queryFn: teamSyncApi.listKeyUsages,
    enabled: open,
  });
  const [picked, setPicked] = useState<KeyUsage | null>(null);
  const [newKey, setNewKey] = useState("");
  const [dryRun, setDryRun] = useState<KeyRotationResult | null>(null);
  const [busy, setBusy] = useState(false);

  const close = () => {
    setOpen(false);
    setPicked(null);
    setNewKey("");
    setDryRun(null);
  };

  const preview = async (usage: KeyUsage) => {
    setPicked(usage);
    setDryRun(null);
    try {
      setDryRun(await teamSyncApi.rotateKey(usage.keyHash, "", true));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const rotate = async () => {
    if (!picked) return;
    setBusy(true);
    try {
      const r = await teamSyncApi.rotateKey(picked.keyHash, newKey, false);
      if (r.errors.length > 0) {
        toast.warning(
          t("teamSync.keys.partial", {
            count: r.updated,
            errors: r.errors.join("; "),
          }),
        );
      } else {
        toast.success(t("teamSync.keys.done", { count: r.updated }));
      }
      close();
      await queryClient.invalidateQueries();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="mt-6 space-y-2 rounded-lg border border-border/60 p-4">
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <RotateCcwKey className="size-4 text-amber-500" />
          <h4 className="text-sm font-medium">{t("teamSync.keys.title")}</h4>
        </div>
        <Button size="sm" variant="outline" onClick={() => setOpen(true)}>
          {t("teamSync.keys.open")}
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        {t("teamSync.keys.description")}
      </p>

      <Dialog open={open} onOpenChange={(o) => !o && close()}>
        <DialogContent className="max-w-2xl" zIndex="alert">
          <DialogHeader>
            <DialogTitle>{t("teamSync.keys.title")}</DialogTitle>
            <DialogDescription>{t("teamSync.keys.pick")}</DialogDescription>
          </DialogHeader>
          <div className="max-h-[55vh] space-y-3 overflow-y-auto px-6">
            {(usages ?? []).length === 0 && (
              <p className="text-sm text-muted-foreground">
                {t("teamSync.keys.none")}
              </p>
            )}
            <ul className="space-y-1">
              {(usages ?? []).map((u) => (
                <li key={u.keyHash}>
                  <Button
                    variant={
                      picked?.keyHash === u.keyHash ? "default" : "outline"
                    }
                    size="sm"
                    className="w-full justify-between"
                    onClick={() => void preview(u)}
                  >
                    <span className="font-mono">{u.masked}</span>
                    <span>
                      {t("teamSync.keys.usedBy", {
                        count: u.providers.length,
                      })}
                    </span>
                  </Button>
                </li>
              ))}
            </ul>
            {picked && dryRun && (
              <div className="space-y-2 border-t border-border/50 pt-3">
                <p className="text-sm font-medium">
                  {t("teamSync.keys.affected", {
                    count: dryRun.affected.length,
                  })}
                </p>
                <ul className="space-y-1 text-xs" data-testid="key-affected">
                  {dryRun.affected.map((p) => (
                    <li key={`${p.app}/${p.id}`}>
                      {p.name}{" "}
                      <span className="text-muted-foreground">
                        ({t(`apps.${p.app}`)} · {p.fields.join(", ")}
                        {p.isCurrent ? ` · ${t("teamSync.keys.current")}` : ""})
                      </span>
                    </li>
                  ))}
                </ul>
                <Input
                  type="password"
                  autoComplete="off"
                  aria-label={t("teamSync.keys.newKey")}
                  placeholder={t("teamSync.keys.newKey")}
                  value={newKey}
                  onChange={(e) => setNewKey(e.target.value)}
                />
              </div>
            )}
          </div>
          <DialogFooter>
            <Button variant="outline" onClick={close}>
              {t("common.cancel")}
            </Button>
            <Button
              disabled={!picked || !dryRun || !newKey.trim() || busy}
              onClick={() => void rotate()}
            >
              {t("teamSync.keys.rotate")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}

/**
 * One settings section for the minisign keys trusted to sign team bundles
 * and preset packs (CCS-1204). Removing a key revokes it for both purposes.
 */
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { KeyRound, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { trustApi, type TrustPurpose } from "@/lib/api/trust";
import { queryKeys } from "@/lib/query/keys";
import { trustedKeysOptions } from "@/lib/query/trustQueries";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { extractErrorMessage } from "@/utils/errorUtils";

const PURPOSES: TrustPurpose[] = ["bundle", "pack"];

export function TrustedKeysSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [name, setName] = useState("");
  const [publicKey, setPublicKey] = useState("");
  const [purpose, setPurpose] = useState<TrustPurpose>("pack");
  const purposeLabel = (p: TrustPurpose) =>
    p === "bundle"
      ? t("trustedKeys.purpose.bundle")
      : t("trustedKeys.purpose.pack");
  const { data: keys = [] } = useQuery(trustedKeysOptions());
  const refresh = async () => {
    await queryClient.invalidateQueries({ queryKey: queryKeys.trustedKeys });
    await queryClient.invalidateQueries({ queryKey: queryKeys.packs.all });
  };
  const add = useAppMutation({
    mutationFn: () => trustApi.add(name.trim(), publicKey.trim(), purpose),
    onSuccess: async () => {
      setName("");
      setPublicKey("");
      await refresh();
    },
    onError: (error) => toast.error(extractErrorMessage(error)),
  });
  const remove = useAppMutation({
    mutationFn: (keyId: string) => trustApi.remove(keyId),
    onSuccess: refresh,
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <div className="space-y-2" data-settings-anchor="trustedKeys">
      <div className="space-y-1">
        <Label className="flex items-center gap-1.5">
          <KeyRound className="h-3.5 w-3.5" aria-hidden="true" />
          {t("trustedKeys.title")}
        </Label>
        <p className="text-xs text-muted-foreground">{t("trustedKeys.hint")}</p>
      </div>
      {keys.length === 0 ? (
        <p className="text-xs text-muted-foreground">{t("trustedKeys.none")}</p>
      ) : (
        <ul className="space-y-1">
          {keys.map((key) => (
            <li
              key={key.keyId}
              className="flex flex-wrap items-center gap-2 rounded-md border px-2 py-1 text-xs"
              data-testid="trusted-key"
            >
              <span className="font-medium">{key.name}</span>
              <span className="font-mono text-muted-foreground">
                {key.keyId}
              </span>
              {key.purposes.map((p) => (
                <span
                  key={p}
                  className="rounded bg-muted px-1.5 py-0.5 text-[11px]"
                >
                  {purposeLabel(p)}
                </span>
              ))}
              {key.builtin ? (
                <span className="ml-auto text-muted-foreground">
                  {t("trustedKeys.builtin")}
                </span>
              ) : (
                <Button
                  size="icon"
                  variant="ghost"
                  className="ml-auto h-6 w-6"
                  aria-label={t("trustedKeys.remove", { name: key.name })}
                  onClick={() => remove.mutate(key.keyId)}
                >
                  <Trash2 className="h-3 w-3" />
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
      <div className="grid gap-2 sm:grid-cols-[1fr_2fr_auto_auto]">
        <Input
          className="h-8 text-xs"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder={t("trustedKeys.name")}
          aria-label={t("trustedKeys.name")}
        />
        <Input
          className="h-8 font-mono text-xs"
          value={publicKey}
          onChange={(e) => setPublicKey(e.target.value)}
          placeholder={t("trustedKeys.publicKey")}
          aria-label={t("trustedKeys.publicKey")}
        />
        <Select
          value={purpose}
          onValueChange={(v) => setPurpose(v as TrustPurpose)}
        >
          <SelectTrigger
            className="h-8 w-36 text-xs"
            aria-label={t("trustedKeys.purposeLabel")}
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {PURPOSES.map((p) => (
              <SelectItem key={p} value={p}>
                {purposeLabel(p)}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Button
          size="sm"
          variant="outline"
          className="h-8 text-xs"
          disabled={!name.trim() || !publicKey.trim() || add.isPending}
          onClick={() => add.mutate()}
        >
          {t("trustedKeys.add")}
        </Button>
      </div>
    </div>
  );
}

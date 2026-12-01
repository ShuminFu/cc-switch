import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { KeyRound } from "lucide-react";
import { useTranslation } from "react-i18next";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import { settingsApi } from "@/lib/api";
import { buildTeamJoinLink, collabApi } from "@/lib/api/collab";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

const KEY = ["teamSigningKey"] as const;

/**
 * CL-05: a team key pair kept in the keychain (passphrase-protected); sign
 * bundles on export and share the public key / join link (CL-04).
 */
export function TeamSigningSection() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: key } = useQuery({
    queryKey: KEY,
    queryFn: collabApi.signingKey,
  });
  const [passphrase, setPassphrase] = useState("");
  const [team, setTeam] = useState("");
  const [version, setVersion] = useState(1);
  const [bundleUrl, setBundleUrl] = useState("");
  const [busy, setBusy] = useState(false);

  const run = async (task: () => Promise<void>) => {
    setBusy(true);
    try {
      await task();
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const generate = () =>
    run(async () => {
      const next = await collabApi.generateSigningKey(passphrase, !!key);
      queryClient.setQueryData(KEY, next);
      toast.success(t("teamSync.signing.generated"));
    });

  const exportSigned = () =>
    run(async () => {
      const path = await settingsApi.saveFileDialog(
        `${team || "team"}-bundle.json`,
      );
      if (!path) return;
      const sig = await collabApi.exportSigned(team, version, path, passphrase);
      toast.success(t("teamSync.signing.exported", { path, sig }));
    });

  const signFile = () =>
    run(async () => {
      const path = await settingsApi.openFileDialog();
      if (!path) return;
      const sig = await collabApi.signFile(path, passphrase);
      toast.success(t("teamSync.signing.signed", { sig }));
    });

  const copy = async (text: string) => {
    await navigator.clipboard.writeText(text);
    toast.success(t("teamSync.signing.copied"));
  };

  const joinLink =
    key && bundleUrl.trim()
      ? buildTeamJoinLink(bundleUrl.trim(), key.publicKey, team)
      : "";

  return (
    <section
      className="space-y-2 rounded-lg border border-border/60 p-3"
      data-setting-id="teamSigning"
      aria-labelledby="team-signing-title"
    >
      <h4
        id="team-signing-title"
        className="flex items-center gap-2 text-sm font-medium"
      >
        <KeyRound className="size-4 text-orange-500" />
        {t("teamSync.signing.title")}
      </h4>
      <p className="text-xs text-muted-foreground">
        {t("teamSync.signing.description")}
      </p>
      <Input
        type="password"
        autoComplete="new-password"
        className="h-8 text-xs"
        aria-label={t("teamSync.signing.passphrase")}
        placeholder={t("teamSync.signing.passphrase")}
        value={passphrase}
        onChange={(e) => setPassphrase(e.target.value)}
      />
      {key ? (
        <div className="space-y-2">
          <p className="text-xs">
            {t("teamSync.signing.keyId", { id: key.keyId })}
          </p>
          <Textarea
            readOnly
            rows={2}
            className="font-mono text-xs"
            aria-label={t("teamSync.signing.publicKey")}
            value={key.publicKey}
          />
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              variant="outline"
              onClick={() => void copy(key.publicKey)}
            >
              {t("teamSync.signing.copyPublicKey")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={busy || passphrase.length < 8}
              onClick={() => void generate()}
            >
              {t("teamSync.signing.replace")}
            </Button>
          </div>
          <div className="flex flex-wrap gap-2">
            <Input
              className="h-8 w-48 text-xs"
              aria-label={t("teamSync.team.teamName")}
              placeholder={t("teamSync.team.teamName")}
              value={team}
              onChange={(e) => setTeam(e.target.value)}
            />
            <Input
              type="number"
              min={1}
              className="h-8 w-24 text-xs"
              aria-label={t("teamSync.team.bundleVersion")}
              value={version}
              onChange={(e) =>
                setVersion(Math.max(1, Number(e.target.value) || 1))
              }
            />
            <Button
              size="sm"
              disabled={busy || !team.trim() || !passphrase}
              onClick={() => void exportSigned()}
            >
              {t("teamSync.signing.exportSigned")}
            </Button>
            <Button
              size="sm"
              variant="outline"
              disabled={busy || !passphrase}
              onClick={() => void signFile()}
            >
              {t("teamSync.signing.signFile")}
            </Button>
          </div>
          <Input
            className="h-8 text-xs"
            aria-label={t("teamSync.signing.bundleUrl")}
            placeholder={t("teamSync.signing.bundleUrl")}
            value={bundleUrl}
            onChange={(e) => setBundleUrl(e.target.value)}
          />
          {joinLink && (
            <div className="flex items-center gap-2">
              <code className="min-w-0 flex-1 truncate text-xs">
                {joinLink}
              </code>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void copy(joinLink)}
              >
                {t("teamSync.signing.copyJoinLink")}
              </Button>
            </div>
          )}
        </div>
      ) : (
        <Button
          size="sm"
          disabled={busy || passphrase.length < 8}
          onClick={() => void generate()}
        >
          {t("teamSync.signing.generate")}
        </Button>
      )}
    </section>
  );
}

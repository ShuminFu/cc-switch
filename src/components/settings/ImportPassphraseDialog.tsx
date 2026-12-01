import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Lock } from "lucide-react";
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
import { Label } from "@/components/ui/label";
import type { PassphrasePrompt } from "@/hooks/useImportExport";

interface ImportPassphraseDialogProps {
  /** `null` = closed; `wrong` = the last passphrase did not decrypt it. */
  prompt: PassphrasePrompt;
  busy: boolean;
  onSubmit: (passphrase: string) => void | Promise<void>;
  onCancel: () => void;
}

/**
 * SEC-12: asks for the passphrase of an encrypted export before importing it.
 */
export function ImportPassphraseDialog({
  prompt,
  busy,
  onSubmit,
  onCancel,
}: ImportPassphraseDialogProps) {
  const { t } = useTranslation();
  const [passphrase, setPassphrase] = useState("");
  const open = prompt !== null;

  // A fresh prompt starts empty; a wrong passphrase is cleared for retyping.
  useEffect(() => {
    setPassphrase("");
  }, [prompt]);

  const submit = () => {
    if (passphrase && !busy) void onSubmit(passphrase);
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) onCancel();
      }}
    >
      <DialogContent className="max-w-md" zIndex="alert">
        <DialogHeader className="space-y-2 border-b-0 bg-transparent pb-0">
          <DialogTitle className="flex items-center gap-2 text-base font-semibold">
            <Lock className="h-4 w-4" />
            {t("settings.exportEncryption.importTitle")}
          </DialogTitle>
          <DialogDescription className="text-sm leading-relaxed">
            {t("settings.exportEncryption.importDescription")}
          </DialogDescription>
        </DialogHeader>
        <form
          className="space-y-2 px-6"
          onSubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <Label htmlFor="import-passphrase">
            {t("settings.exportEncryption.passphrase")}
          </Label>
          <Input
            id="import-passphrase"
            type="password"
            autoComplete="current-password"
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
          />
          {prompt === "wrong" && (
            <p role="alert" className="text-xs text-red-500">
              {t("settings.exportEncryption.wrong")}
            </p>
          )}
        </form>
        <DialogFooter className="flex gap-2 border-t-0 bg-transparent pt-2 sm:justify-end">
          <Button type="button" variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button type="button" disabled={!passphrase || busy} onClick={submit}>
            {t("settings.exportEncryption.submit")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

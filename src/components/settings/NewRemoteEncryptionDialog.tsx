/**
 * New sync remotes default to end-to-end encryption (CCS-914): saving a new
 * remote while this device has no passphrase asks for one, with an
 * explicit "sync without encryption" opt-out. Existing remotes never see
 * this dialog.
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Lock } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  MIN_SYNC_PASSPHRASE_LENGTH,
  passphraseError,
} from "./SyncSecurityPanels";

export interface NewRemoteEncryptionDialogProps {
  open: boolean;
  busy?: boolean;
  onEncrypt: (passphrase: string) => void;
  onOptOut: () => void;
  onCancel: () => void;
}

export function NewRemoteEncryptionDialog({
  open,
  busy,
  onEncrypt,
  onOptOut,
  onCancel,
}: NewRemoteEncryptionDialogProps) {
  const { t } = useTranslation();
  const [passphrase, setPassphrase] = useState("");
  const [confirm, setConfirm] = useState("");
  const error =
    passphrase || confirm ? passphraseError(passphrase, confirm) : null;
  const reset = () => {
    setPassphrase("");
    setConfirm("");
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          reset();
          onCancel();
        }
      }}
    >
      <DialogContent className="max-w-md" zIndex="alert">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Lock className="h-4 w-4" />
            {t("settings.syncEncryption.newRemote.title")}
          </DialogTitle>
          <DialogDescription>
            {t("settings.syncEncryption.newRemote.description")}
          </DialogDescription>
        </DialogHeader>
        <form
          className="space-y-3 px-6"
          onSubmit={(event) => {
            event.preventDefault();
            if (passphraseError(passphrase, confirm)) return;
            const value = passphrase;
            reset();
            onEncrypt(value);
          }}
        >
          <div className="space-y-1">
            <Label htmlFor="new-remote-passphrase">
              {t("settings.syncEncryption.passphrase")}
            </Label>
            <Input
              id="new-remote-passphrase"
              type="password"
              autoComplete="new-password"
              value={passphrase}
              onChange={(e) => setPassphrase(e.target.value)}
            />
          </div>
          <div className="space-y-1">
            <Label htmlFor="new-remote-passphrase-confirm">
              {t("settings.syncEncryption.confirmPassphrase")}
            </Label>
            <Input
              id="new-remote-passphrase-confirm"
              type="password"
              autoComplete="new-password"
              value={confirm}
              onChange={(e) => setConfirm(e.target.value)}
            />
          </div>
          {error && (
            <p className="text-xs text-destructive" role="alert">
              {t(error, { min: MIN_SYNC_PASSPHRASE_LENGTH })}
            </p>
          )}
          <p className="text-xs text-muted-foreground">
            {t("settings.syncEncryption.lossWarning")}
          </p>
          <DialogFooter className="flex flex-wrap gap-2 px-0 sm:justify-between">
            <Button
              type="button"
              variant="ghost"
              disabled={busy}
              onClick={() => {
                reset();
                onOptOut();
              }}
            >
              {t("settings.syncEncryption.newRemote.optOut")}
            </Button>
            <Button
              type="submit"
              disabled={busy || passphraseError(passphrase, confirm) !== null}
            >
              {t("settings.syncEncryption.newRemote.encrypt")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

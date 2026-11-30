import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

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

interface PassphraseDialogProps {
  open: boolean;
  title: string;
  description: string;
  confirmLabel: string;
  /** Ask twice (new passphrase). */
  confirmTwice?: boolean;
  busy?: boolean;
  onSubmit: (passphrase: string) => void;
  onCancel: () => void;
}

/** TS-05: enter a new sync passphrase (rotation) or the rotated one. */
export function PassphraseDialog({
  open,
  title,
  description,
  confirmLabel,
  confirmTwice,
  busy,
  onSubmit,
  onCancel,
}: PassphraseDialogProps) {
  const { t } = useTranslation();
  const [value, setValue] = useState("");
  const [repeat, setRepeat] = useState("");

  useEffect(() => {
    if (open) {
      setValue("");
      setRepeat("");
    }
  }, [open]);

  const tooShort = value.length > 0 && value.length < 8;
  const mismatch = !!confirmTwice && repeat.length > 0 && repeat !== value;
  const ready =
    value.length >= 8 && (!confirmTwice || repeat === value) && !busy;

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onCancel()}>
      <DialogContent className="max-w-md" zIndex="alert">
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
        </DialogHeader>
        <form
          className="space-y-2 px-6"
          onSubmit={(e) => {
            e.preventDefault();
            if (ready) onSubmit(value);
          }}
        >
          <Input
            type="password"
            autoComplete="new-password"
            aria-label={t("teamSync.passphrase.label")}
            placeholder={t("teamSync.passphrase.label")}
            value={value}
            onChange={(e) => setValue(e.target.value)}
          />
          {confirmTwice && (
            <Input
              type="password"
              autoComplete="new-password"
              aria-label={t("teamSync.passphrase.repeat")}
              placeholder={t("teamSync.passphrase.repeat")}
              value={repeat}
              onChange={(e) => setRepeat(e.target.value)}
            />
          )}
          {tooShort && (
            <p className="text-xs text-destructive">
              {t("settings.syncEncryption.tooShort")}
            </p>
          )}
          {mismatch && (
            <p className="text-xs text-destructive">
              {t("teamSync.passphrase.mismatch")}
            </p>
          )}
        </form>
        <DialogFooter>
          <Button variant="outline" onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button disabled={!ready} onClick={() => onSubmit(value)}>
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";

/** Asks to restart after a setting that only applies on restart. */
export function RestartPromptDialog({
  open,
  onLater,
  onNow,
}: {
  open: boolean;
  onLater: () => void;
  onNow: () => void;
}) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(next) => !next && onLater()}>
      <DialogContent zIndex="alert" className="max-w-md glass border-border">
        <DialogHeader>
          <DialogTitle>{t("settings.restartRequired")}</DialogTitle>
        </DialogHeader>
        <div className="px-6">
          <p className="text-sm text-muted-foreground">
            {t("settings.restartRequiredMessage")}
          </p>
        </div>
        <DialogFooter>
          <Button
            variant="ghost"
            onClick={onLater}
            className="hover:bg-muted/50"
          >
            {t("settings.restartLater")}
          </Button>
          <Button onClick={onNow} className="bg-primary hover:bg-primary/90">
            {t("settings.restartNow")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

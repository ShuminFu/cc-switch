import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { modLabel } from "@/lib/platform";

interface ShortcutsDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/** 快捷键速查表（UX-22），按 "?" 打开；修饰键按平台显示 */
export function ShortcutsDialog({ open, onOpenChange }: ShortcutsDialogProps) {
  const { t } = useTranslation();
  const mod = modLabel();
  const rows: Array<[string, string]> = [
    [`${mod} + K`, t("shortcuts.commandPalette")],
    [`${mod} + ,`, t("shortcuts.openSettings")],
    [`${mod} + F`, t("shortcuts.search")],
    [`${mod} + Enter`, t("shortcuts.submitWizard")],
    ["Esc", t("shortcuts.back")],
    ["?", t("shortcuts.showHelp")],
  ];

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-sm">
        <DialogHeader>
          <DialogTitle>{t("shortcuts.title")}</DialogTitle>
        </DialogHeader>
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 px-6 pb-6 text-sm">
          {rows.map(([keys, label]) => (
            <div key={keys} className="contents">
              <dt>
                <kbd className="rounded border border-border-default bg-muted px-1.5 py-0.5 font-mono text-xs">
                  {keys}
                </kbd>
              </dt>
              <dd className="text-muted-foreground">{label}</dd>
            </div>
          ))}
        </dl>
      </DialogContent>
    </Dialog>
  );
}

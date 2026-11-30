import { useTranslation } from "react-i18next";
import { Keyboard } from "lucide-react";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { SHORTCUTS, SHORTCUT_SCOPES, formatShortcut } from "@/lib/shortcuts";

export interface ShortcutCheatSheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
}

/** `?` cheat sheet listing the shortcut registry (CCS-725). */
export default function ShortcutCheatSheet({
  open,
  onOpenChange,
}: ShortcutCheatSheetProps) {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        zIndex="top"
        className="max-w-lg"
        onInteractOutside={() => onOpenChange(false)}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Keyboard className="h-5 w-5" aria-hidden="true" />
            {t("shortcuts.title")}
          </DialogTitle>
          <DialogDescription>{t("shortcuts.description")}</DialogDescription>
        </DialogHeader>
        <div className="space-y-4 overflow-y-auto px-6 pb-6">
          {SHORTCUT_SCOPES.map((scope) => {
            const items = SHORTCUTS.filter((s) => s.scope === scope);
            if (items.length === 0) return null;
            return (
              <section key={scope} aria-labelledby={`shortcut-scope-${scope}`}>
                <h3
                  id={`shortcut-scope-${scope}`}
                  className="mb-1 text-xs font-medium uppercase text-muted-foreground"
                >
                  {t(`shortcuts.scopes.${scope}`)}
                </h3>
                <dl className="divide-y divide-border rounded-md border border-border">
                  {items.map((shortcut) => (
                    <div
                      key={shortcut.id}
                      className="flex items-center justify-between gap-4 px-3 py-2 text-sm"
                    >
                      <dt>{t(shortcut.labelKey)}</dt>
                      <dd className="flex gap-1">
                        {shortcut.keys.map((combo) => (
                          <kbd
                            key={combo}
                            className="rounded border border-border bg-muted px-1.5 py-0.5 text-xs"
                          >
                            {formatShortcut(combo)}
                          </kbd>
                        ))}
                      </dd>
                    </div>
                  ))}
                </dl>
              </section>
            );
          })}
        </div>
      </DialogContent>
    </Dialog>
  );
}

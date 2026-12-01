import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";

export interface PaletteItem {
  /** 唯一 id（也是 cmdk 的 value） */
  id: string;
  label: string;
  /** 右侧的弱化说明（应用名、当前状态等），也参与搜索 */
  hint?: string;
  keywords?: string[];
  icon?: ReactNode;
  onSelect: () => void;
}

export interface PaletteGroup {
  id: string;
  heading: string;
  items: PaletteItem[];
}

interface CommandPaletteProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  groups: PaletteGroup[];
}

/**
 * 命令面板（UX-F2，⌘/Ctrl+K）。基于 cmdk：方向键选择、Enter 执行、Esc 关闭，
 * 输入即模糊过滤（匹配标题、说明与关键字）。选中后先关闭面板再执行动作。
 */
export function CommandPalette({
  open,
  onOpenChange,
  groups,
}: CommandPaletteProps) {
  const { t } = useTranslation();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        zIndex="top"
        className="max-w-lg gap-0 overflow-hidden p-0 top-[20%] translate-y-0"
        // 与普通对话框不同：点击面板外即关闭
        onInteractOutside={() => onOpenChange(false)}
      >
        <DialogTitle className="sr-only">
          {t("commandPalette.title")}
        </DialogTitle>
        <DialogDescription className="sr-only">
          {t("commandPalette.description")}
        </DialogDescription>
        <Command
          label={t("commandPalette.title")}
          className="[&_[cmdk-input-wrapper]]:h-11"
        >
          <CommandInput
            placeholder={t("commandPalette.placeholder")}
            aria-label={t("commandPalette.placeholder")}
          />
          <CommandList className="max-h-[min(60vh,420px)]">
            <CommandEmpty>{t("commandPalette.empty")}</CommandEmpty>
            {groups
              .filter((group) => group.items.length > 0)
              .map((group) => (
                <CommandGroup key={group.id} heading={group.heading}>
                  {group.items.map((item) => (
                    <CommandItem
                      key={item.id}
                      value={item.id}
                      keywords={[
                        item.label,
                        ...(item.hint ? [item.hint] : []),
                        ...(item.keywords ?? []),
                      ]}
                      onSelect={() => {
                        onOpenChange(false);
                        item.onSelect();
                      }}
                    >
                      {item.icon && (
                        <span
                          className="flex size-4 shrink-0 items-center justify-center text-muted-foreground"
                          aria-hidden
                        >
                          {item.icon}
                        </span>
                      )}
                      <span className="truncate">{item.label}</span>
                      {item.hint && (
                        <span className="ml-auto shrink-0 pl-2 text-xs text-muted-foreground">
                          {item.hint}
                        </span>
                      )}
                    </CommandItem>
                  ))}
                </CommandGroup>
              ))}
          </CommandList>
        </Command>
      </DialogContent>
    </Dialog>
  );
}

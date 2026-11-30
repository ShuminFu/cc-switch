import type { Ref } from "react";
import { useTranslation } from "react-i18next";
import { Search, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";

interface SessionSearchInputProps {
  inputRef: Ref<HTMLInputElement>;
  value: string;
  onChange: (value: string) => void;
  /** 关闭搜索框（不清空关键词） */
  onClose: () => void;
}

/**
 * 会话列表的搜索输入（REF-22：从 SessionManagerPage 拆出）。
 *
 * Escape 或点击 × ：关闭并清空；失焦且关键词为空：仅关闭。
 */
export function SessionSearchInput({
  inputRef,
  value,
  onChange,
  onClose,
}: SessionSearchInputProps) {
  const { t } = useTranslation();
  const closeAndClear = () => {
    onClose();
    onChange("");
  };

  return (
    <div className="relative flex-1">
      <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 size-3.5 text-muted-foreground" />
      <Input
        ref={inputRef}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder={t("sessionManager.searchPlaceholder")}
        className="h-8 pl-8 pr-8 text-sm"
        autoFocus
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            closeAndClear();
          }
        }}
        onBlur={() => {
          if (value.trim() === "") {
            onClose();
          }
        }}
      />
      <Button
        aria-label={t("a11y.closeSearch")}
        variant="ghost"
        size="icon"
        className="absolute right-1 top-1/2 -translate-y-1/2 size-6"
        onClick={closeAndClear}
      >
        <X className="size-3" />
      </Button>
    </div>
  );
}

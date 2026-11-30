import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Download, ListMinus, ListPlus, Tag, Trash2, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ConfirmDialog } from "@/components/ConfirmDialog";

interface ProviderBulkBarProps {
  selectedCount: number;
  totalCount: number;
  /** Failover actions only make sense where the proxy can take over. */
  supportsFailover: boolean;
  onSelectAll: () => void;
  onClear: () => void;
  onExit: () => void;
  onDelete: () => void;
  onFailover: (inQueue: boolean) => void;
  onExport: () => void;
  onTag: (add: string[], remove: string[]) => void;
}

function parseTags(text: string): string[] {
  return text
    .split(/[,\s]+/)
    .map((tag) => tag.replace(/^#/, "").trim())
    .filter(Boolean);
}

/** Toolbar for multi-selected providers (UX-05). */
export function ProviderBulkBar({
  selectedCount,
  totalCount,
  supportsFailover,
  onSelectAll,
  onClear,
  onExit,
  onDelete,
  onFailover,
  onExport,
  onTag,
}: ProviderBulkBarProps) {
  const { t } = useTranslation();
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [tagText, setTagText] = useState("");
  const none = selectedCount === 0;
  const tags = parseTags(tagText);

  return (
    <div
      role="toolbar"
      aria-label={t("ux.bulk.toolbarLabel")}
      className="sticky top-0 z-20 flex flex-wrap items-center gap-2 rounded-xl border border-border bg-background/95 p-2 shadow-sm backdrop-blur"
    >
      <span className="px-2 text-sm font-medium" aria-live="polite">
        {t("ux.bulk.selected", { count: selectedCount })}
      </span>
      <Button
        variant="ghost"
        size="sm"
        onClick={selectedCount === totalCount ? onClear : onSelectAll}
      >
        {selectedCount === totalCount
          ? t("ux.bulk.clearSelection")
          : t("ux.bulk.selectAll")}
      </Button>
      <div className="mx-1 h-5 w-px bg-border" aria-hidden="true" />
      <Button
        variant="ghost"
        size="sm"
        disabled={none}
        onClick={() => setConfirmDelete(true)}
        className="text-red-600 dark:text-red-400"
      >
        <Trash2 className="h-4 w-4" aria-hidden="true" />
        {t("ux.bulk.delete")}
      </Button>
      {supportsFailover && (
        <>
          <Button
            variant="ghost"
            size="sm"
            disabled={none}
            onClick={() => onFailover(true)}
          >
            <ListPlus className="h-4 w-4" aria-hidden="true" />
            {t("ux.bulk.addToFailover")}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={none}
            onClick={() => onFailover(false)}
          >
            <ListMinus className="h-4 w-4" aria-hidden="true" />
            {t("ux.bulk.removeFromFailover")}
          </Button>
        </>
      )}
      <Button variant="ghost" size="sm" disabled={none} onClick={onExport}>
        <Download className="h-4 w-4" aria-hidden="true" />
        {t("ux.bulk.export")}
      </Button>
      <div className="flex items-center gap-1">
        <Input
          value={tagText}
          onChange={(e) => setTagText(e.target.value)}
          placeholder={t("ux.tags.placeholder")}
          aria-label={t("ux.tags.inputLabel")}
          className="h-8 w-36"
        />
        <Button
          variant="ghost"
          size="sm"
          disabled={none || tags.length === 0}
          onClick={() => {
            onTag(tags, []);
            setTagText("");
          }}
        >
          <Tag className="h-4 w-4" aria-hidden="true" />
          {t("ux.tags.add")}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          disabled={none || tags.length === 0}
          onClick={() => {
            onTag([], tags);
            setTagText("");
          }}
        >
          {t("ux.tags.remove")}
        </Button>
      </div>
      <Button
        variant="ghost"
        size="icon"
        className="ml-auto"
        onClick={onExit}
        aria-label={t("ux.bulk.exit")}
        title={t("ux.bulk.exit")}
      >
        <X className="h-4 w-4" />
      </Button>
      <ConfirmDialog
        isOpen={confirmDelete}
        title={t("ux.bulk.deleteTitle")}
        message={t("ux.bulk.deleteMessage", { count: selectedCount })}
        onConfirm={() => {
          setConfirmDelete(false);
          onDelete();
        }}
        onCancel={() => setConfirmDelete(false)}
      />
    </div>
  );
}

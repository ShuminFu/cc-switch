import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogTitle,
} from "@/components/ui/dialog";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { mcpApi, uxApi, type AppId } from "@/lib/api";
import { search, type SearchItem, type SearchKind } from "@/lib/globalSearch";
import { useGlobalSearchIndex } from "@/hooks/useGlobalSearchIndex";
import { extractErrorMessage } from "@/utils/errorUtils";

const KIND_ORDER: SearchKind[] = [
  "provider",
  "mcp",
  "skill",
  "prompt",
  "agent",
  "command",
];

const itemKey = (item: SearchItem) =>
  `${item.kind}:${item.app ?? ""}:${item.id}`;

/** Replace an item's tags in the backend store that owns them. */
async function saveTags(item: SearchItem, tags: string[]) {
  switch (item.kind) {
    case "provider":
      await uxApi.updateProviderTags(
        item.app as AppId,
        [item.id],
        tags,
        item.tags,
      );
      return;
    case "mcp": {
      const servers = await mcpApi.getAllServers();
      const server = servers[item.id];
      if (server) await mcpApi.upsertUnifiedServer({ ...server, tags });
      return;
    }
    case "skill":
      await uxApi.setResourceTags("skill", item.id, tags);
      return;
    case "prompt":
      await uxApi.setResourceTags("prompt", `${item.app}/${item.id}`, tags);
      return;
    case "agent":
    case "command":
      // AG-06 / AG-07: library items carry no tags yet.
      return;
  }
}

interface GlobalSearchDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onOpenItem: (item: SearchItem) => void;
}

/** Search providers, MCP servers, skills and prompts with tag filters (UX-06). */
export function GlobalSearchDialog({
  open,
  onOpenChange,
  onOpenItem,
}: GlobalSearchDialogProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: index } = useGlobalSearchIndex(open);
  const [query, setQuery] = useState("");
  const [tagChips, setTagChips] = useState<string[]>([]);
  const [highlighted, setHighlighted] = useState("");
  const [tagDraft, setTagDraft] = useState("");

  useEffect(() => {
    if (!open) {
      setQuery("");
      setTagChips([]);
    }
  }, [open]);

  const results = useMemo(
    () =>
      index ? search(index, query, { extraTags: tagChips, limit: 100 }) : [],
    [index, query, tagChips],
  );
  const active = results.find((item) => itemKey(item) === highlighted);

  useEffect(() => {
    setTagDraft(active ? active.tags.join(", ") : "");
  }, [active]);

  const kindLabel = (kind: SearchKind) => t(`ux.search.kind.${kind}`);

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl overflow-hidden p-0" zIndex="top">
        <DialogTitle className="sr-only">{t("ux.search.title")}</DialogTitle>
        <DialogDescription className="sr-only">
          {t("ux.search.description")}
        </DialogDescription>
        <Command
          label={t("ux.search.title")}
          shouldFilter={false}
          value={highlighted}
          onValueChange={setHighlighted}
          loop
        >
          <CommandInput
            value={query}
            onValueChange={setQuery}
            placeholder={t("ux.search.placeholder")}
            aria-label={t("ux.search.placeholder")}
          />
          {index && index.allTags.length > 0 && (
            <div
              role="group"
              aria-label={t("ux.tags.filterLabel")}
              className="flex flex-wrap gap-1 border-b px-3 py-2"
            >
              {index.allTags.map((tag) => {
                const on = tagChips.includes(tag);
                return (
                  <Button
                    key={tag}
                    size="sm"
                    variant={on ? "secondary" : "ghost"}
                    aria-pressed={on}
                    className="h-6 px-2 text-xs"
                    onClick={() =>
                      setTagChips((prev) =>
                        on ? prev.filter((x) => x !== tag) : [...prev, tag],
                      )
                    }
                  >
                    #{tag}
                  </Button>
                );
              })}
            </div>
          )}
          <CommandList className="max-h-[360px]">
            {(query.trim() || tagChips.length > 0) && (
              <CommandEmpty>{t("ux.search.empty")}</CommandEmpty>
            )}
            {KIND_ORDER.map((kind) => {
              const items = results.filter((item) => item.kind === kind);
              if (items.length === 0) return null;
              return (
                <CommandGroup key={kind} heading={kindLabel(kind)}>
                  {items.map((item) => (
                    <CommandItem
                      key={itemKey(item)}
                      value={itemKey(item)}
                      onSelect={() => {
                        onOpenChange(false);
                        onOpenItem(item);
                      }}
                    >
                      <span className="truncate">{item.title}</span>
                      {item.app && (
                        <span className="text-xs text-muted-foreground">
                          {t(`apps.${item.app}`)}
                        </span>
                      )}
                      <span className="ml-auto flex gap-1">
                        {item.tags.map((tag) => (
                          <span
                            key={tag}
                            className="rounded bg-muted px-1 text-[10px] text-muted-foreground"
                          >
                            #{tag}
                          </span>
                        ))}
                      </span>
                    </CommandItem>
                  ))}
                </CommandGroup>
              );
            })}
          </CommandList>
        </Command>
        {active && (
          <form
            className="flex items-center gap-2 border-t px-3 py-2"
            onSubmit={(event) => {
              event.preventDefault();
              const tags = tagDraft
                .split(/[,\s]+/)
                .map((tag) => tag.replace(/^#/, "").trim())
                .filter(Boolean);
              void saveTags(active, tags)
                .then(async () => {
                  await queryClient.invalidateQueries({
                    queryKey: ["globalSearch"],
                  });
                  await queryClient.invalidateQueries({
                    queryKey: ["providers"],
                  });
                  toast.success(t("ux.tags.saved"));
                })
                .catch((error) => toast.error(extractErrorMessage(error)));
            }}
          >
            <label
              htmlFor="ux-search-tags"
              className="shrink-0 text-xs text-muted-foreground"
            >
              {t("ux.tags.editFor", { name: active.title })}
            </label>
            <Input
              id="ux-search-tags"
              value={tagDraft}
              onChange={(event) => setTagDraft(event.target.value)}
              placeholder={t("ux.tags.placeholder")}
              className="h-8"
            />
            <Button type="submit" size="sm">
              {t("common.save")}
            </Button>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { FolderPlus, History, Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Input } from "@/components/ui/input";
import { Textarea } from "@/components/ui/textarea";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  LIBRARY_APPS,
  libraryApi,
  type LibraryEntry,
  type LibraryKind,
  type LibraryVersion,
} from "@/lib/api/library";
import { settingsApi } from "@/lib/api";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";

const APP_LABELS: Record<string, string> = {
  claude: "Claude Code",
  codex: "Codex",
  gemini: "Gemini CLI",
  opencode: "OpenCode",
};

/** Apps with a per-project folder for the kind (Codex has none). */
const PROJECT_APPS: Record<LibraryKind, string[]> = {
  agent: ["claude", "opencode"],
  command: ["claude", "gemini"],
};

const TEMPLATES: Record<LibraryKind, string> = {
  agent:
    "---\nname: reviewer\ndescription: Reviews code for bugs and risky changes\n---\nYou are a careful code reviewer.\n",
  command:
    "---\ndescription: Explain the selected code\nargument-hint: [file]\n---\nExplain $ARGUMENTS step by step.\n",
};

interface Draft {
  id: string;
  name: string;
  content: string;
}

/**
 * AG-06 / AG-07: one library of subagents or slash commands, enabled per
 * app. CC Switch writes each enabled item into the app's folder and only
 * ever removes files it wrote.
 */
export function LibrarySection({ kind }: { kind: LibraryKind }) {
  const { t } = useTranslation();
  const [items, setItems] = useState<LibraryEntry[]>([]);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [versions, setVersions] = useState<LibraryVersion[]>([]);
  const prefix = `agentConfig.library.${kind}`;
  const apps = LIBRARY_APPS[kind];

  const run = useCallback(async (action: () => Promise<unknown>) => {
    try {
      await action();
      return true;
    } catch (error) {
      toast.error(extractErrorMessage(error), { error });
      return false;
    }
  }, []);

  const reload = useCallback(
    () => run(async () => setItems(await libraryApi.list(kind))),
    [kind, run],
  );

  useEffect(() => {
    void reload();
  }, [reload]);

  const openEditor = async (entry?: LibraryEntry) => {
    setDraft(
      entry
        ? { id: entry.id, name: entry.name, content: entry.content }
        : { id: "", name: "", content: TEMPLATES[kind] },
    );
    setVersions(entry ? await libraryApi.versions(kind, entry.id) : []);
  };

  const save = async () => {
    if (!draft) return;
    const ok = await run(() => libraryApi.save(kind, { ...draft, apps: [] }));
    if (ok) {
      setDraft(null);
      toast.success(t("agentConfig.library.saved", { name: draft.name }));
      await reload();
    }
  };

  const importFrom = async (app: string) => {
    await run(async () => {
      const r = await libraryApi.importFrom(kind, app);
      toast.success(
        t("agentConfig.library.imported", {
          count: r.imported.length,
          skipped: r.skipped.length,
        }),
      );
      if (r.errors.length > 0) toast.error(r.errors[0]);
    });
    await reload();
  };

  const addToProject = async (entry: LibraryEntry) => {
    const dir = await settingsApi.pickDirectory();
    if (!dir) return;
    const targets = PROJECT_APPS[kind].filter((a) => entry.apps.includes(a));
    const chosen = targets.length > 0 ? targets : [PROJECT_APPS[kind][0]];
    const ok = await run(async () => {
      for (const app of chosen) {
        await libraryApi.setInProject(kind, entry.id, app, dir, true);
      }
    });
    if (ok) toast.success(t("agentConfig.library.addedToProject", { dir }));
  };

  return (
    <section
      aria-labelledby={`library-${kind}`}
      className="rounded-xl border border-border bg-muted/30 p-4"
    >
      <div className="mb-1 flex items-center justify-between gap-2">
        <h2 id={`library-${kind}`} className="font-medium">
          {t(`${prefix}.title`)}
        </h2>
        <div className="flex flex-wrap gap-1.5">
          {apps.map((app) => (
            <Button
              key={app}
              size="sm"
              variant="ghost"
              className="h-7 text-xs"
              onClick={() => void importFrom(app)}
            >
              {t("agentConfig.library.importFrom", { app: APP_LABELS[app] })}
            </Button>
          ))}
          <Button
            size="sm"
            className="h-7 gap-1 text-xs"
            onClick={() => void openEditor()}
          >
            <Plus className="size-3" />
            {t("agentConfig.library.new")}
          </Button>
        </div>
      </div>
      <p className="mb-3 text-xs text-muted-foreground">
        {t(`${prefix}.description`, { args: "{{args}}" })}
      </p>
      {items.length === 0 && (
        <p className="text-sm text-muted-foreground">
          {t("agentConfig.library.empty")}
        </p>
      )}
      <ul className="space-y-2">
        {items.map((entry) => (
          <li
            key={entry.id}
            className="rounded-lg border border-border bg-background/60 p-3"
          >
            <div className="flex items-start gap-2">
              <div className="min-w-0 flex-1">
                <div className="font-mono text-sm font-medium">
                  {kind === "command" ? "/" : ""}
                  {entry.name}
                </div>
                {entry.description && (
                  <p className="truncate text-xs text-muted-foreground">
                    {entry.description}
                  </p>
                )}
              </div>
              <Button
                size="icon"
                variant="ghost"
                className="size-7"
                aria-label={t("agentConfig.library.addToProject")}
                title={t("agentConfig.library.addToProject")}
                onClick={() => void addToProject(entry)}
              >
                <FolderPlus className="size-3.5" />
              </Button>
              <Button
                size="icon"
                variant="ghost"
                className="size-7"
                aria-label={t("common.edit")}
                onClick={() => void openEditor(entry)}
              >
                <Pencil className="size-3.5" />
              </Button>
              <Button
                size="icon"
                variant="ghost"
                className="size-7"
                aria-label={t("common.delete")}
                onClick={() =>
                  void run(() => libraryApi.remove(kind, entry.id)).then(reload)
                }
              >
                <Trash2 className="size-3.5" />
              </Button>
            </div>
            <div className="mt-2 flex flex-wrap gap-4">
              {apps.map((app) => (
                <label key={app} className="flex items-center gap-1.5 text-xs">
                  <Switch
                    checked={entry.apps.includes(app)}
                    aria-label={t("agentConfig.library.enableFor", {
                      name: entry.name,
                      app: APP_LABELS[app],
                    })}
                    onCheckedChange={(on) =>
                      void run(() =>
                        libraryApi.setEnabled(kind, entry.id, app, on),
                      ).then(reload)
                    }
                  />
                  {APP_LABELS[app]}
                </label>
              ))}
            </div>
          </li>
        ))}
      </ul>

      <Dialog open={draft !== null} onOpenChange={(o) => !o && setDraft(null)}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>
              {draft?.id
                ? t("agentConfig.library.edit")
                : t(`${prefix}.newTitle`)}
            </DialogTitle>
          </DialogHeader>
          {draft && (
            <div className="space-y-3 px-6">
              <Input
                value={draft.name}
                aria-label={t("agentConfig.library.name")}
                placeholder={t("agentConfig.library.name")}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              />
              <Textarea
                value={draft.content}
                aria-label={t("agentConfig.library.content")}
                rows={14}
                className="font-mono text-xs"
                onChange={(e) =>
                  setDraft({ ...draft, content: e.target.value })
                }
              />
              {versions.length > 1 && (
                <div className="space-y-1">
                  <div className="flex items-center gap-1 text-xs font-medium">
                    <History className="size-3" />
                    {t("agentConfig.library.history")}
                  </div>
                  <ul className="max-h-32 space-y-1 overflow-auto text-xs">
                    {versions.map((v) => (
                      <li key={v.id} className="flex items-center gap-2">
                        <span className="flex-1 text-muted-foreground">
                          {new Date(v.createdAt).toLocaleString()} · {v.source}
                        </span>
                        <Button
                          size="sm"
                          variant="ghost"
                          className="h-6 text-xs"
                          onClick={() =>
                            setDraft({ ...draft, content: v.content })
                          }
                        >
                          {t("agentConfig.library.useVersion")}
                        </Button>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}
          <DialogFooter>
            <Button variant="outline" onClick={() => setDraft(null)}>
              {t("common.cancel")}
            </Button>
            <Button onClick={() => void save()}>{t("common.save")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  );
}

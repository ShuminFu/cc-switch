import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { providersApi, sessionsApi, type AppId } from "@/lib/api";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import type { SessionMeta } from "@/types";

/** Apps whose sessions can resume with another provider (AG-09). */
export const RESUME_PROVIDER_APPS: readonly string[] = [
  "claude",
  "codex",
  "gemini",
  "grokbuild",
];

interface ProviderOption {
  id: string;
  name: string;
}

/**
 * AG-09: resume the session with a chosen provider. The CLI is started
 * with that provider through the AG-02 launcher; the live config and the
 * active provider stay as they are.
 */
export function ResumeWithProviderMenu({ session }: { session: SessionMeta }) {
  const { t } = useTranslation();
  const [providers, setProviders] = useState<ProviderOption[] | null>(null);
  const [busy, setBusy] = useState(false);
  const app = session.providerId;

  if (!RESUME_PROVIDER_APPS.includes(app) || !session.resumeCommand) {
    return null;
  }

  const load = async (open: boolean) => {
    if (!open || providers) return;
    try {
      const all = await providersApi.getAll(app as AppId);
      setProviders(
        Object.values(all).map((p) => ({ id: p.id, name: p.name || p.id })),
      );
    } catch (error) {
      setProviders([]);
      toast.error(extractErrorMessage(error), { error });
    }
  };

  const resume = async (provider: ProviderOption) => {
    if (!session.resumeCommand) return;
    setBusy(true);
    try {
      await sessionsApi.launchWithProvider({
        app,
        providerId: provider.id,
        command: session.resumeCommand,
        cwd: session.projectDir ?? null,
      });
      toast.success(
        t("sessionManager.resumeWithProvider.launched", {
          name: provider.name,
        }),
      );
    } catch (error) {
      toast.error(
        t("sessionManager.resumeWithProvider.failed", {
          error: extractErrorMessage(error),
        }),
        { error },
      );
    } finally {
      setBusy(false);
    }
  };

  return (
    <DropdownMenu onOpenChange={(open) => void load(open)}>
      <DropdownMenuTrigger asChild>
        <Button
          size="sm"
          variant="outline"
          className="gap-1 px-2"
          disabled={busy}
          aria-label={t("sessionManager.resumeWithProvider.title")}
          title={t("sessionManager.resumeWithProvider.title")}
        >
          <ChevronDown className="size-3.5" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="max-h-80 overflow-y-auto">
        <DropdownMenuLabel>
          {t("sessionManager.resumeWithProvider.title")}
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        {providers === null ? (
          <DropdownMenuItem disabled>{t("common.loading")}</DropdownMenuItem>
        ) : providers.length === 0 ? (
          <DropdownMenuItem disabled>
            {t("sessionManager.resumeWithProvider.none")}
          </DropdownMenuItem>
        ) : (
          providers.map((p) => (
            <DropdownMenuItem key={p.id} onSelect={() => void resume(p)}>
              {p.name}
            </DropdownMenuItem>
          ))
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import { HooksSection } from "./HooksSection";
import { PermissionPresetsSection } from "./PermissionPresetsSection";
import { CodexProfilesSection } from "./CodexProfilesSection";
import { StatusLineToggle } from "./StatusLineToggle";
import { LibrarySection } from "./LibrarySection";
import { ProjectPinsSection } from "./ProjectPinsSection";

/**
 * Agent settings that live next to the provider in the CLI's own config:
 * Claude Code hooks (AG-05), permission / sandbox presets (AG-08), Codex
 * profiles (AG-04), and the subagent / slash-command libraries (AG-06,
 * AG-07). CC Switch keeps them across provider switches.
 */
export default function AgentConfigPage({ appId }: { appId: AppId }) {
  const { t } = useTranslation();
  const isClaude = appId === "claude";
  const isCodex = appId === "codex";
  return (
    <div className="flex flex-1 min-h-0 flex-col overflow-y-auto px-6 pb-16">
      <p className="mb-4 text-sm text-muted-foreground">
        {t("agentConfig.description")}
      </p>
      <div className="space-y-6">
        {isClaude && <HooksSection />}
        {isClaude && (
          <section
            aria-labelledby="agent-status-line-title"
            className="rounded-xl border border-border bg-muted/30 p-4 space-y-2"
          >
            <h2 id="agent-status-line-title" className="font-medium">
              {t("claudeConfig.statusLineTitle")}
            </h2>
            <p className="text-xs text-muted-foreground">
              {t("claudeConfig.statusLineDescription")}
            </p>
            <StatusLineToggle />
          </section>
        )}
        {(isClaude || isCodex) && (
          <PermissionPresetsSection app={isClaude ? "claude" : "codex"} />
        )}
        {isCodex && <CodexProfilesSection />}
        {(isClaude || isCodex || appId === "gemini") && <ProjectPinsSection />}
        {(isClaude || appId === "opencode") && <LibrarySection kind="agent" />}
        {(isClaude || isCodex || appId === "gemini") && (
          <LibrarySection kind="command" />
        )}
        {!["claude", "codex", "gemini", "opencode"].includes(appId) && (
          <p className="text-sm text-muted-foreground">
            {t("agentConfig.unsupported")}
          </p>
        )}
      </div>
    </div>
  );
}

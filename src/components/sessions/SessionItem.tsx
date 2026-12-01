import { ChevronRight, Clock, Pin } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { cn } from "@/lib/utils";
import { ProviderIcon } from "@/components/ProviderIcon";
import type { SessionMeta } from "@/types";
import type {
  SessionAnnotation,
  SessionCost,
  SessionSearchHit,
} from "@/lib/api/sessions";
import { SessionSearchSnippet } from "./SessionSearchSnippet";
import {
  formatRelativeTime,
  formatSessionTitle,
  getProviderIconName,
  getProviderLabel,
  getSessionKey,
  highlightText,
} from "./utils";

interface SessionItemProps {
  session: SessionMeta;
  isSelected: boolean;
  selectionMode: boolean;
  isChecked: boolean;
  isCheckDisabled?: boolean;
  searchQuery?: string;
  /** UX-11: best matching message when found by content search. */
  contentHit?: SessionSearchHit;
  /** UX-13: linked usage (cost) of this session. */
  cost?: SessionCost;
  /** AG-11: pin, note and tags. */
  annotation?: SessionAnnotation;
  onSelect: (key: string) => void;
  onToggleChecked: (checked: boolean) => void;
}

export function SessionItem({
  session,
  isSelected,
  selectionMode,
  isChecked,
  isCheckDisabled = false,
  searchQuery,
  contentHit,
  cost,
  annotation,
  onSelect,
  onToggleChecked,
}: SessionItemProps) {
  const { t } = useTranslation();
  const title = formatSessionTitle(session);
  const lastActive = session.lastActiveAt || session.createdAt || undefined;
  const sessionKey = getSessionKey(session);

  return (
    <div
      className={cn(
        "flex items-start gap-2 rounded-lg px-3 py-2.5 transition-all group",
        isSelected
          ? "bg-primary/10 border border-primary/30"
          : "hover:bg-muted/60 border border-transparent",
      )}
    >
      {selectionMode && (
        <div className="shrink-0 pt-0.5">
          <Checkbox
            checked={isChecked}
            disabled={isCheckDisabled}
            aria-label={t("sessionManager.selectForBatch")}
            onCheckedChange={(checked) => onToggleChecked(Boolean(checked))}
          />
        </div>
      )}
      <button
        type="button"
        onClick={() => onSelect(sessionKey)}
        className="min-w-0 flex-1 text-left"
      >
        <div className="flex items-center gap-2 mb-1">
          <Tooltip>
            <TooltipTrigger asChild>
              <span className="shrink-0">
                <ProviderIcon
                  icon={getProviderIconName(session.providerId)}
                  name={session.providerId}
                  size={18}
                />
              </span>
            </TooltipTrigger>
            <TooltipContent>
              {getProviderLabel(session.providerId, t)}
            </TooltipContent>
          </Tooltip>
          {annotation?.pinned && (
            <Pin
              className="size-3 shrink-0 text-primary"
              aria-label={t("sessionManager.annotations.pinned")}
            />
          )}
          <span className="text-sm font-medium line-clamp-2 flex-1">
            {searchQuery ? highlightText(title, searchQuery) : title}
          </span>
          <ChevronRight
            className={cn(
              "size-4 text-muted-foreground/50 shrink-0 transition-transform",
              isSelected && "text-primary rotate-90",
            )}
          />
        </div>

        {contentHit && (
          <div
            className="mb-1"
            data-testid="session-content-hit"
            title={t("sessionManager.contentMatches", {
              count: contentHit.matchCount,
            })}
          >
            <SessionSearchSnippet snippet={contentHit.snippet} />
          </div>
        )}
        <div className="flex items-center gap-1 text-[11px] text-muted-foreground">
          <Clock className="size-3" />
          <span>
            {lastActive
              ? formatRelativeTime(lastActive, t)
              : t("common.unknown")}
          </span>
          {cost && <SessionCostBadge cost={cost} />}
        </div>
        {annotation && annotation.tags.length > 0 && (
          <div className="mt-1 flex flex-wrap gap-1">
            {annotation.tags.map((tag) => (
              <span
                key={tag}
                className="rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground"
              >
                #{tag}
              </span>
            ))}
          </div>
        )}
      </button>
    </div>
  );
}

/** UX-13: cost of the usage rows linked to a session. */
function SessionCostBadge({ cost }: { cost: SessionCost }) {
  const { t } = useTranslation();
  const usd = Number(cost.totalCostUsd);
  const amount = Number.isFinite(usd)
    ? usd > 0 && usd < 0.01
      ? usd.toFixed(4)
      : usd.toFixed(2)
    : cost.totalCostUsd;
  return (
    <span
      className="ml-auto rounded bg-muted px-1.5 py-0.5 font-mono text-[10px] text-foreground/80"
      data-testid="session-cost"
      title={t("sessionManager.cost.tooltip", {
        requests: cost.requests,
        input: cost.inputTokens,
        output: cost.outputTokens,
        source: t(`sessionManager.cost.matchedBy.${cost.matchedBy}`),
      })}
    >
      {"$" + amount}
    </span>
  );
}

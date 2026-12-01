/**
 * Chat Completions conversion options of a Codex provider: prompt-cache
 * routing and the upstream's thinking / effort support.
 */
import { useTranslation } from "react-i18next";
import { FormLabel } from "@/components/ui/form";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import type { CodexChatReasoning, PromptCacheRoutingMode } from "@/types";

/** Thinking off also turns effort off; effort on implies thinking. */
export function withThinking(
  reasoning: CodexChatReasoning,
  checked: boolean,
): CodexChatReasoning {
  return {
    ...reasoning,
    supportsThinking: checked,
    supportsEffort: checked ? reasoning.supportsEffort : false,
  };
}

export function withEffort(
  reasoning: CodexChatReasoning,
  checked: boolean,
): CodexChatReasoning {
  return {
    ...reasoning,
    supportsThinking: checked ? true : reasoning.supportsThinking,
    supportsEffort: checked,
    effortParam: checked
      ? (reasoning.effortParam ?? "reasoning_effort")
      : "none",
  };
}

function ToggleField({
  label,
  hint,
  checked,
  onChange,
  bordered,
}: {
  label: string;
  hint: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  bordered?: boolean;
}) {
  return (
    <div
      className={
        bordered
          ? "flex items-center justify-between gap-4 border-t border-border-default pt-3"
          : "flex items-center justify-between gap-4"
      }
    >
      <div className="space-y-1">
        <FormLabel>{label}</FormLabel>
        <p className="text-xs leading-relaxed text-muted-foreground">{hint}</p>
      </div>
      <Switch checked={checked} onCheckedChange={onChange} aria-label={label} />
    </div>
  );
}

export function CodexReasoningSection({
  reasoning,
  onReasoningChange,
  promptCacheRouting,
  onPromptCacheRoutingChange,
}: {
  reasoning: CodexChatReasoning;
  onReasoningChange: (value: CodexChatReasoning) => void;
  promptCacheRouting: PromptCacheRoutingMode;
  onPromptCacheRoutingChange: (value: PromptCacheRoutingMode) => void;
}) {
  const { t } = useTranslation();
  const supportsThinking =
    reasoning.supportsThinking === true || reasoning.supportsEffort === true;
  return (
    <>
      <div className="space-y-2">
        <FormLabel>{t("codexConfig.promptCacheRoutingLabel")}</FormLabel>
        <Select
          value={promptCacheRouting}
          onValueChange={(value) =>
            onPromptCacheRoutingChange(value as PromptCacheRoutingMode)
          }
        >
          <SelectTrigger>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="auto">
              {t("codexConfig.promptCacheRoutingAuto")}
            </SelectItem>
            <SelectItem value="enabled">
              {t("codexConfig.promptCacheRoutingEnabled")}
            </SelectItem>
            <SelectItem value="disabled">
              {t("codexConfig.promptCacheRoutingDisabled")}
            </SelectItem>
          </SelectContent>
        </Select>
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t("codexConfig.promptCacheRoutingHint")}
        </p>
      </div>

      <div className="space-y-1">
        <FormLabel>{t("codexConfig.reasoningGroupTitle")}</FormLabel>
        <p className="text-xs leading-relaxed text-muted-foreground">
          {t("codexConfig.reasoningSectionHint")}
        </p>
      </div>

      <ToggleField
        label={t("codexConfig.reasoningModeToggle")}
        hint={t("codexConfig.reasoningModeHint")}
        checked={supportsThinking}
        onChange={(checked) =>
          onReasoningChange(withThinking(reasoning, checked))
        }
      />
      <ToggleField
        bordered
        label={t("codexConfig.reasoningEffortToggle")}
        hint={t("codexConfig.reasoningEffortHint")}
        checked={reasoning.supportsEffort === true}
        onChange={(checked) =>
          onReasoningChange(withEffort(reasoning, checked))
        }
      />
    </>
  );
}

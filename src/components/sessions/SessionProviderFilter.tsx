import { useTranslation } from "react-i18next";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";
import { ProviderIcon } from "@/components/ProviderIcon";
import type { ProviderFilter } from "./useSessionFilter";
import { getProviderIconName } from "./utils";

const PROVIDER_OPTIONS: {
  value: Exclude<ProviderFilter, "all">;
  icon: string;
  label: string;
}[] = [
  { value: "codex", icon: "openai", label: "Codex" },
  { value: "grokbuild", icon: "grok", label: "Grok Build" },
  { value: "claude", icon: "claude", label: "Claude Code" },
  { value: "opencode", icon: "opencode", label: "OpenCode" },
  { value: "openclaw", icon: "openclaw", label: "OpenClaw" },
  { value: "gemini", icon: "gemini", label: "Gemini CLI" },
];

/** Icon-only provider filter of the session list. */
export function SessionProviderFilter({
  value,
  onChange,
}: {
  value: ProviderFilter;
  onChange: (value: ProviderFilter) => void;
}) {
  const { t } = useTranslation();

  return (
    <Select
      value={value}
      onValueChange={(next) => onChange(next as ProviderFilter)}
    >
      <Tooltip>
        <TooltipTrigger asChild>
          <SelectTrigger
            className="size-7 p-0 justify-center border-0 bg-transparent hover:bg-muted"
            aria-label={t("sessionManager.providerFilterTooltip")}
          >
            <span className="sr-only">
              {t("sessionManager.providerFilterTooltip")}
            </span>
            <ProviderIcon
              icon={value === "all" ? "apps" : getProviderIconName(value)}
              name={value}
              size={14}
            />
          </SelectTrigger>
        </TooltipTrigger>
        <TooltipContent>
          {value === "all" ? t("sessionManager.providerFilterAll") : value}
        </TooltipContent>
      </Tooltip>
      <SelectContent>
        <SelectItem value="all">
          <div className="flex items-center gap-2">
            <ProviderIcon icon="apps" name="all" size={14} />
            <span>{t("sessionManager.providerFilterAll")}</span>
          </div>
        </SelectItem>
        {PROVIDER_OPTIONS.map((option) => (
          <SelectItem key={option.value} value={option.value}>
            <div className="flex items-center gap-2">
              <ProviderIcon icon={option.icon} name={option.value} size={14} />
              <span>{option.label}</span>
            </div>
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

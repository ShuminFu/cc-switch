import { useTranslation } from "react-i18next";
import { ProviderIcon } from "@/components/ProviderIcon";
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
import { getProviderIconName } from "./utils";

export type ProviderFilter =
  | "all"
  | "codex"
  | "grokbuild"
  | "claude"
  | "opencode"
  | "openclaw"
  | "gemini"
  | "hermes";

/** 菜单中的应用选项（顺序即显示顺序） */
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

interface ProviderFilterSelectProps {
  value: ProviderFilter;
  onChange: (value: ProviderFilter) => void;
}

/** 会话列表按应用筛选（REF-22：从 SessionManagerPage 拆出，选项改为数据表） */
export function ProviderFilterSelect({
  value,
  onChange,
}: ProviderFilterSelectProps) {
  const { t } = useTranslation();
  const tooltip = t("sessionManager.providerFilterTooltip", {
    defaultValue: "供应商筛选",
  });

  return (
    <Select
      value={value}
      onValueChange={(next) => onChange(next as ProviderFilter)}
    >
      <Tooltip>
        <TooltipTrigger asChild>
          <SelectTrigger
            className="size-7 p-0 justify-center border-0 bg-transparent hover:bg-muted"
            aria-label={tooltip}
          >
            <span className="sr-only">{tooltip}</span>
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

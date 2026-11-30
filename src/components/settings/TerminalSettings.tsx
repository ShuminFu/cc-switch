import { useTranslation } from "react-i18next";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { isMac, isWindows, isLinux } from "@/lib/platform";
import { Input } from "@/components/ui/input";
import { isValidResumeTemplate } from "@/components/sessions/utils";

// Terminal options per platform
const MACOS_TERMINALS = [
  { value: "terminal", labelKey: "settings.terminal.options.macos.terminal" },
  { value: "iterm2", labelKey: "settings.terminal.options.macos.iterm2" },
  { value: "alacritty", labelKey: "settings.terminal.options.macos.alacritty" },
  { value: "kitty", labelKey: "settings.terminal.options.macos.kitty" },
  { value: "ghostty", labelKey: "settings.terminal.options.macos.ghostty" },
  { value: "wezterm", labelKey: "settings.terminal.options.macos.wezterm" },
  { value: "kaku", labelKey: "settings.terminal.options.macos.kaku" },
  { value: "warp", labelKey: "settings.terminal.options.macos.warp" },
] as const;

const WINDOWS_TERMINALS = [
  { value: "cmd", labelKey: "settings.terminal.options.windows.cmd" },
  {
    value: "powershell",
    labelKey: "settings.terminal.options.windows.powershell",
  },
  { value: "wt", labelKey: "settings.terminal.options.windows.wt" },
] as const;

const LINUX_TERMINALS = [
  {
    value: "gnome-terminal",
    labelKey: "settings.terminal.options.linux.gnomeTerminal",
  },
  { value: "konsole", labelKey: "settings.terminal.options.linux.konsole" },
  {
    value: "xfce4-terminal",
    labelKey: "settings.terminal.options.linux.xfce4Terminal",
  },
  { value: "alacritty", labelKey: "settings.terminal.options.linux.alacritty" },
  { value: "kitty", labelKey: "settings.terminal.options.linux.kitty" },
  { value: "ghostty", labelKey: "settings.terminal.options.linux.ghostty" },
] as const;

// Get terminals for the current platform
function getTerminalOptions() {
  if (isMac()) {
    return MACOS_TERMINALS;
  }
  if (isWindows()) {
    return WINDOWS_TERMINALS;
  }
  if (isLinux()) {
    return LINUX_TERMINALS;
  }
  // Fallback to macOS options
  return MACOS_TERMINALS;
}

// Get default terminal for the current platform
function getDefaultTerminal(): string {
  if (isMac()) {
    return "terminal";
  }
  if (isWindows()) {
    return "cmd";
  }
  if (isLinux()) {
    return "gnome-terminal";
  }
  return "terminal";
}

export interface TerminalSettingsProps {
  value?: string;
  onChange: (value: string) => void;
  resumeTemplates?: Record<string, string>;
  onResumeTemplatesChange?: (templates: Record<string, string>) => void;
}

/** 可自定义恢复命令的 CLI 及其默认命令（FEAT-04） */
const RESUME_TEMPLATE_APPS: { id: string; label: string; example: string }[] = [
  { id: "claude", label: "Claude Code", example: "claude --resume {id}" },
  { id: "codex", label: "Codex", example: "codex resume {id}" },
  { id: "gemini", label: "Gemini CLI", example: "gemini --resume {id}" },
  { id: "grokbuild", label: "Grok Build", example: "grok --resume {id}" },
  { id: "opencode", label: "OpenCode", example: "opencode -s {id}" },
];

export function TerminalSettings({
  value,
  onChange,
  resumeTemplates,
  onResumeTemplatesChange,
}: TerminalSettingsProps) {
  const { t } = useTranslation();
  const terminals = getTerminalOptions();
  const defaultTerminal = getDefaultTerminal();

  // Use value or default
  const currentValue = value || defaultTerminal;

  return (
    <section className="space-y-2">
      <header className="space-y-1">
        <h3 className="text-sm font-medium">{t("settings.terminal.title")}</h3>
        <p className="text-xs text-muted-foreground">
          {t("settings.terminal.description")}
        </p>
      </header>
      <Select value={currentValue} onValueChange={onChange}>
        <SelectTrigger className="w-[200px]">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {terminals.map((terminal) => (
            <SelectItem key={terminal.value} value={terminal.value}>
              {t(terminal.labelKey)}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <p className="text-xs text-muted-foreground">
        {t("settings.terminal.fallbackHint")}
      </p>
      {onResumeTemplatesChange && (
        <div className="space-y-2 pt-2">
          <h4 className="text-xs font-medium">
            {t("settings.terminal.resumeTemplates")}
          </h4>
          <p className="text-xs text-muted-foreground">
            {t("settings.terminal.resumeTemplatesHint")}
          </p>
          {RESUME_TEMPLATE_APPS.map((app) => (
            <label key={app.id} className="flex items-center gap-2 text-xs">
              <span className="w-24 shrink-0 text-muted-foreground">
                {app.label}
              </span>
              <Input
                className="h-8 font-mono text-xs"
                placeholder={app.example}
                defaultValue={resumeTemplates?.[app.id] ?? ""}
                aria-invalid={
                  !!resumeTemplates?.[app.id] &&
                  !isValidResumeTemplate(resumeTemplates[app.id])
                }
                onBlur={(event) => {
                  const next = { ...(resumeTemplates ?? {}) };
                  const text = event.target.value.trim();
                  if (text) next[app.id] = text;
                  else delete next[app.id];
                  onResumeTemplatesChange(next);
                }}
              />
            </label>
          ))}
        </div>
      )}
    </section>
  );
}

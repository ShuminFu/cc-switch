import { Eye, EyeOff, ExternalLink } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { settingsApi } from "@/lib/api";

interface TextFieldProps {
  id: string;
  label: React.ReactNode;
  value: string | undefined;
  onChange: (value: string) => void;
  placeholder?: string;
  /** Renders a password input with a show/hide toggle. */
  secret?: { visible: boolean; onToggle: () => void };
}

/** Labelled text input used by every usage-template credential field. */
export function TextField({
  id,
  label,
  value,
  onChange,
  placeholder,
  secret,
}: TextFieldProps) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2">
      <Label htmlFor={id}>{label}</Label>
      <div className="relative">
        <Input
          id={id}
          type={secret && !secret.visible ? "password" : "text"}
          value={value || ""}
          onChange={(e) => onChange(e.target.value)}
          placeholder={placeholder}
          autoComplete="off"
          className="border-white/10"
        />
        {secret && value && (
          <button
            type="button"
            onClick={secret.onToggle}
            className="absolute inset-y-0 right-0 flex items-center pr-3 text-muted-foreground hover:text-foreground transition-colors"
            aria-label={
              secret.visible ? t("apiKeyInput.hide") : t("apiKeyInput.show")
            }
          >
            {secret.visible ? <EyeOff size={16} /> : <Eye size={16} />}
          </button>
        )}
      </div>
    </div>
  );
}

interface SectionHeaderProps {
  hint: string;
  linkLabel?: string;
  url?: string;
}

/** "Credentials" heading with an explanation and an optional console link. */
export function CredentialSectionHeader({
  hint,
  linkLabel,
  url,
}: SectionHeaderProps) {
  const { t } = useTranslation();
  return (
    <div>
      <h4 className="text-sm font-medium text-foreground">
        {t("usageScript.credentialsConfig")}
      </h4>
      <p className="text-xs text-muted-foreground mt-1 leading-relaxed">
        {hint}
      </p>
      {url && (
        <p className="text-xs text-muted-foreground mt-1.5">
          {linkLabel}{" "}
          <button
            type="button"
            onClick={() => settingsApi.openExternal(url)}
            className="inline-flex items-center gap-1 text-blue-400 dark:text-blue-500 hover:text-blue-500 dark:hover:text-blue-400 transition-colors break-all align-baseline underline-offset-2 hover:underline"
          >
            {url}
            <ExternalLink size={12} className="shrink-0" />
          </button>
        </p>
      )}
    </div>
  );
}

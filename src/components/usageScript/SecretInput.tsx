import { Eye, EyeOff } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";

interface SecretInputProps {
  id: string;
  value: string | undefined;
  onChange: (value: string) => void;
  placeholder?: string;
  visible: boolean;
  onToggleVisible: () => void;
}

/** Password-style input with a show/hide toggle shown once a value exists. */
export function SecretInput({
  id,
  value,
  onChange,
  placeholder,
  visible,
  onToggleVisible,
}: SecretInputProps) {
  const { t } = useTranslation();
  return (
    <div className="relative">
      <Input
        id={id}
        type={visible ? "text" : "password"}
        value={value || ""}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        autoComplete="off"
        className="border-white/10"
      />
      {value && (
        <button
          type="button"
          onClick={onToggleVisible}
          className="absolute inset-y-0 right-0 flex items-center pr-3 text-muted-foreground hover:text-foreground transition-colors"
          aria-label={visible ? t("apiKeyInput.hide") : t("apiKeyInput.show")}
        >
          {visible ? <EyeOff size={16} /> : <Eye size={16} />}
        </button>
      )}
    </div>
  );
}

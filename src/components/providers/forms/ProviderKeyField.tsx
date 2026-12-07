import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import {
  getProviderKeyInlineIssues,
  sanitizeProviderKeyInput,
} from "./helpers/validateProviderKey";

/** Already-translated strings for the field (each app has its own i18n keys). */
export interface ProviderKeyFieldI18n {
  label: string;
  placeholder: string;
  hint: string;
  lockedHint: string;
  invalid: string;
  duplicate: string;
}

export interface ProviderKeyFieldProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  i18n: ProviderKeyFieldI18n;
  existingKeys: readonly string[];
  /** The key is already in the app's live config and cannot change. */
  locked: boolean;
  /** The locked state is still being resolved. */
  lockLoading: boolean;
}

/**
 * Required provider-key input for the additive apps (OpenCode, OpenClaw,
 * Hermes). Typed input is lowercased and stripped of invalid characters;
 * the invalid and duplicate messages can show together, otherwise the hint
 * (or the locked hint) is shown.
 */
export function ProviderKeyField({
  id,
  value,
  onChange,
  i18n,
  existingKeys,
  locked,
  lockLoading,
}: ProviderKeyFieldProps) {
  const { invalid, duplicate } = getProviderKeyInlineIssues(value, {
    existingKeys,
    locked,
  });

  return (
    <div className="space-y-2">
      <Label htmlFor={id}>
        {i18n.label}
        <span className="text-destructive ml-1">*</span>
      </Label>
      <Input
        id={id}
        value={value}
        onChange={(e) => onChange(sanitizeProviderKeyInput(e.target.value))}
        placeholder={i18n.placeholder}
        disabled={locked || lockLoading}
        className={duplicate || invalid ? "border-destructive" : ""}
      />
      {duplicate && (
        <p className="text-xs text-destructive">{i18n.duplicate}</p>
      )}
      {invalid && <p className="text-xs text-destructive">{i18n.invalid}</p>}
      {!duplicate && !invalid && (
        <p className="text-xs text-muted-foreground">
          {locked ? i18n.lockedHint : i18n.hint}
        </p>
      )}
    </div>
  );
}

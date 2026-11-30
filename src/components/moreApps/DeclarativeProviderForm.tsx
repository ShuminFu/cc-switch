import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import type { AppSpec, DeclarativeProvider } from "@/lib/api/declarativeApps";

interface Props {
  spec: AppSpec;
  initial?: DeclarativeProvider;
  onSave: (provider: DeclarativeProvider) => Promise<void>;
  onCancel: () => void;
}

const FIELD_LABEL_KEYS: Record<string, string> = {
  apiKey: "moreApps.fields.apiKey",
  baseUrl: "moreApps.fields.baseUrl",
  model: "moreApps.fields.model",
};

function newId(): string {
  return `p-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 6)}`;
}

/** Add / edit a provider of a declarative app (PL-06). */
export function DeclarativeProviderForm({
  spec,
  initial,
  onSave,
  onCancel,
}: Props) {
  const { t } = useTranslation();
  const [name, setName] = useState(initial?.name ?? "");
  const [values, setValues] = useState<Record<string, string>>(
    initial?.values ?? {},
  );
  const [saving, setSaving] = useState(false);

  const applyPreset = (index: string) => {
    const preset = spec.presets[Number(index)];
    if (!preset) return;
    setName(preset.name);
    setValues((prev) => ({ ...prev, ...preset.values }));
  };

  const missing = spec.provider.fields.some(
    (f) => f.required && !(values[f.key] ?? "").trim(),
  );

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      await onSave({
        id: initial?.id ?? newId(),
        name: name.trim(),
        values: Object.fromEntries(
          Object.entries(values).filter(([, v]) => v.trim() !== ""),
        ),
      });
    } finally {
      setSaving(false);
    }
  };

  return (
    <form
      onSubmit={submit}
      className="space-y-3 rounded-lg border border-border-default p-3"
      aria-label={t(initial ? "moreApps.editProvider" : "moreApps.addProvider")}
    >
      {!initial && spec.presets.length > 0 && (
        <div className="space-y-1">
          <Label htmlFor={`${spec.id}-preset`}>{t("moreApps.preset")}</Label>
          <select
            id={`${spec.id}-preset`}
            className="h-9 w-full rounded-md border border-input bg-background px-2 text-sm"
            defaultValue=""
            onChange={(e) => applyPreset(e.target.value)}
          >
            <option value="">{t("moreApps.presetCustom")}</option>
            {spec.presets.map((p, i) => (
              <option key={p.name} value={i}>
                {p.name}
              </option>
            ))}
          </select>
        </div>
      )}
      <div className="space-y-1">
        <Label htmlFor={`${spec.id}-name`}>{t("moreApps.name")}</Label>
        <Input
          id={`${spec.id}-name`}
          value={name}
          onChange={(e) => setName(e.target.value)}
          required
        />
      </div>
      {spec.provider.fields.map((field) => (
        <div key={field.key} className="space-y-1">
          <Label htmlFor={`${spec.id}-${field.key}`}>
            {t(FIELD_LABEL_KEYS[field.key] ?? field.key)}
            {field.required ? " *" : ""}
          </Label>
          <Input
            id={`${spec.id}-${field.key}`}
            type={field.key === "apiKey" ? "password" : "text"}
            autoComplete="off"
            placeholder={field.placeholder}
            value={values[field.key] ?? ""}
            onChange={(e) =>
              setValues((prev) => ({ ...prev, [field.key]: e.target.value }))
            }
          />
        </div>
      ))}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" size="sm" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button
          type="submit"
          size="sm"
          disabled={saving || missing || !name.trim()}
        >
          {t("common.save")}
        </Button>
      </div>
    </form>
  );
}

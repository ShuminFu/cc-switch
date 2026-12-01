/** Form fields of the WebDAV and S3 sync backends (CCS-609). */
import type { ReactNode } from "react";
import { Info } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  S3_PRESETS,
  WEBDAV_PRESETS,
  detectWebdavPreset,
} from "@/config/syncPresets";
import type { SyncBackendState } from "@/hooks/useSyncBackend";

function FieldRow({
  label,
  hint,
  alignTop,
  children,
}: {
  label: string;
  hint?: string;
  alignTop?: boolean;
  children: ReactNode;
}) {
  return (
    <div className={`flex ${alignTop ? "items-start" : "items-center"} gap-4`}>
      <label className="w-40 text-xs font-medium text-foreground shrink-0">
        {label}
        {hint && (
          <span className="block text-[10px] font-normal text-muted-foreground">
            {hint}
          </span>
        )}
      </label>
      {children}
    </div>
  );
}

function PresetSelect({
  label,
  value,
  presets,
  onChange,
  disabled,
}: {
  label: string;
  value: string;
  presets: { id: string; label: string }[];
  onChange: (id: string) => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  return (
    <FieldRow label={label}>
      <Select value={value} onValueChange={onChange} disabled={disabled}>
        <SelectTrigger aria-label={label} className="text-xs flex-1">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {presets.map((preset) => (
            <SelectItem key={preset.id} value={preset.id}>
              {t(preset.label)}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </FieldRow>
  );
}

function PresetHint({ hint }: { hint?: string }) {
  const { t } = useTranslation();
  if (!hint) return null;
  return (
    <div className="flex items-start gap-2 pl-44 text-xs text-muted-foreground">
      <Info className="h-3.5 w-3.5 shrink-0 mt-0.5" />
      <span>{t(hint)}</span>
    </div>
  );
}

function SwitchRow({
  label,
  hint,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  hint: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled: boolean;
}) {
  return (
    <FieldRow label={label} hint={hint} alignTop>
      <div className="pt-1">
        <Switch
          checked={checked}
          onCheckedChange={onChange}
          aria-label={label}
          disabled={disabled}
        />
      </div>
    </FieldRow>
  );
}

/** Text input bound to one form field. */
function TextField({
  onChange,
  ...props
}: {
  value: string;
  onChange: (value: string) => void;
} & Omit<React.ComponentPropsWithoutRef<typeof Input>, "onChange" | "value">) {
  return (
    <Input
      {...props}
      onChange={(e) => onChange(e.target.value)}
      className="text-xs flex-1"
    />
  );
}

export function WebdavSyncFields({
  backend,
}: {
  backend: SyncBackendState<"webdav">;
}) {
  const { t } = useTranslation();
  const { form, presetId, updateField, isBusy } = backend;
  const preset = WEBDAV_PRESETS.find((p) => p.id === presetId);
  const text = (
    field: "baseUrl" | "username" | "password" | "remoteRoot" | "profile",
  ) =>
    ({
      value: form[field],
      onChange: (value: string) => updateField(field, value),
      disabled: isBusy,
    }) as const;

  return (
    <>
      <PresetSelect
        label={t("settings.webdavSync.presets.label")}
        value={presetId}
        presets={WEBDAV_PRESETS}
        onChange={backend.selectPreset}
        disabled={isBusy}
      />
      <FieldRow label={t("settings.webdavSync.baseUrl")}>
        <TextField
          {...text("baseUrl")}
          // Editing the URL away from the preset's host turns it into "custom".
          onBlur={() => {
            if (presetId === "custom") return;
            if (detectWebdavPreset(form.baseUrl) !== presetId) {
              backend.setPresetId("custom");
            }
          }}
          placeholder={t("settings.webdavSync.baseUrlPlaceholder")}
        />
      </FieldRow>
      <FieldRow label={t("settings.webdavSync.username")}>
        <TextField
          {...text("username")}
          placeholder={t("settings.webdavSync.usernamePlaceholder")}
        />
      </FieldRow>
      <FieldRow label={t("settings.webdavSync.password")}>
        <TextField
          {...text("password")}
          type="password"
          autoComplete="off"
          placeholder={t("settings.webdavSync.passwordPlaceholder")}
        />
      </FieldRow>
      <PresetHint hint={preset?.hint} />
      <FieldRow
        label={t("settings.webdavSync.remoteRoot")}
        hint={t("settings.webdavSync.remoteRootDefault")}
      >
        <TextField {...text("remoteRoot")} placeholder="cc-switch-sync" />
      </FieldRow>
      <FieldRow
        label={t("settings.webdavSync.profile")}
        hint={t("settings.webdavSync.profileDefault")}
      >
        <TextField {...text("profile")} placeholder="default" />
      </FieldRow>
      <SwitchRow
        label={t("settings.webdavSync.autoSync")}
        hint={t("settings.webdavSync.autoSyncHint")}
        checked={form.autoSync}
        onChange={backend.setAutoSync}
        disabled={isBusy}
      />
      {/^http:\/\//i.test(form.baseUrl.trim()) && (
        <SwitchRow
          label={t("settings.webdavSync.allowInsecureHttp")}
          hint={t("settings.webdavSync.allowInsecureHttpHint")}
          checked={form.allowInsecureHttp}
          onChange={(checked) => updateField("allowInsecureHttp", checked)}
          disabled={isBusy}
        />
      )}
    </>
  );
}

type S3TextField =
  | "region"
  | "bucket"
  | "accessKeyId"
  | "secretAccessKey"
  | "endpoint"
  | "remoteRoot"
  | "profile";

export function S3SyncFields({ backend }: { backend: SyncBackendState<"s3"> }) {
  const { t } = useTranslation();
  const { form, presetId, updateField, isBusy } = backend;
  const preset = S3_PRESETS.find((p) => p.id === presetId);
  const text = (field: S3TextField) =>
    ({
      value: form[field],
      onChange: (value: string) => updateField(field, value),
      disabled: isBusy,
    }) as const;

  return (
    <>
      <PresetSelect
        label={t("settings.s3Sync.presets.label")}
        value={presetId}
        presets={S3_PRESETS}
        onChange={backend.selectPreset}
        disabled={isBusy}
      />
      <PresetHint hint={preset?.hint} />
      <FieldRow label={t("settings.s3Sync.region")}>
        <TextField
          {...text("region")}
          placeholder={preset?.regionPlaceholder ?? "us-east-1"}
        />
      </FieldRow>
      <FieldRow label={t("settings.s3Sync.bucket")}>
        <TextField
          {...text("bucket")}
          placeholder={t("settings.s3Sync.bucketPlaceholder")}
        />
      </FieldRow>
      <FieldRow label={t("settings.s3Sync.accessKeyId")}>
        <TextField
          {...text("accessKeyId")}
          placeholder={t("settings.s3Sync.accessKeyIdPlaceholder")}
        />
      </FieldRow>
      <FieldRow label={t("settings.s3Sync.secretAccessKey")}>
        <TextField
          {...text("secretAccessKey")}
          type="password"
          autoComplete="off"
          placeholder={t("settings.s3Sync.secretAccessKeyPlaceholder")}
        />
      </FieldRow>
      <FieldRow
        label={t("settings.s3Sync.endpoint")}
        hint={t("settings.s3Sync.endpointHint")}
      >
        <TextField
          {...text("endpoint")}
          placeholder={t("settings.s3Sync.endpointPlaceholder")}
        />
      </FieldRow>
      <FieldRow
        label={t("settings.s3Sync.remoteRoot")}
        hint={t("settings.s3Sync.remoteRootDefault")}
      >
        <TextField {...text("remoteRoot")} placeholder="cc-switch-sync" />
      </FieldRow>
      <FieldRow
        label={t("settings.s3Sync.profile")}
        hint={t("settings.s3Sync.profileDefault")}
      >
        <TextField {...text("profile")} placeholder="default" />
      </FieldRow>
      <SwitchRow
        label={t("settings.s3Sync.autoSync")}
        hint={t("settings.s3Sync.autoSyncHint")}
        checked={form.autoSync}
        onChange={backend.setAutoSync}
        disabled={isBusy}
      />
      <SwitchRow
        label={t("settings.s3Sync.enabled")}
        hint={t("settings.s3Sync.enabledHint")}
        checked={form.enabled}
        onChange={(checked) => updateField("enabled", checked)}
        disabled={isBusy}
      />
    </>
  );
}

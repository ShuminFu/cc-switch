import { useTranslation } from "react-i18next";
import { S3_PRESETS } from "@/config/syncPresets";
import {
  SyncPresetField,
  SyncPresetHint,
  SyncSwitchField,
  SyncTextField,
} from "./SyncFieldRow";

export interface S3FormValues {
  region: string;
  bucket: string;
  accessKeyId: string;
  secretAccessKey: string;
  endpoint: string;
  remoteRoot: string;
  profile: string;
  autoSync: boolean;
  enabled: boolean;
}

export type S3TextField = Exclude<keyof S3FormValues, "autoSync" | "enabled">;
export type S3ToggleField = "autoSync" | "enabled";

interface S3FieldsProps {
  values: S3FormValues;
  presetId: string;
  disabled: boolean;
  onPresetChange: (id: string) => void;
  onFieldChange: (field: S3TextField, value: string) => void;
  onToggleChange: (field: S3ToggleField, checked: boolean) => void;
}

/** S3 连接配置字段（REF-21：自 WebdavSyncSection 拆出，状态仍由页面持有） */
export function S3Fields({
  values,
  presetId,
  disabled,
  onPresetChange,
  onFieldChange,
  onToggleChange,
}: S3FieldsProps) {
  const { t } = useTranslation();
  const p = "settings.s3Sync";
  const preset = S3_PRESETS.find((x) => x.id === presetId);
  return (
    <div className="space-y-3">
      <SyncPresetField
        label={t(`${p}.presets.label`)}
        value={presetId}
        options={S3_PRESETS.map((x) => ({ id: x.id, label: t(x.label) }))}
        onChange={onPresetChange}
        disabled={disabled}
      />
      {preset?.hint && <SyncPresetHint text={t(preset.hint)} />}
      <SyncTextField
        label={t(`${p}.region`)}
        value={values.region}
        onChange={(v) => onFieldChange("region", v)}
        placeholder={preset?.regionPlaceholder ?? "us-east-1"}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.bucket`)}
        value={values.bucket}
        onChange={(v) => onFieldChange("bucket", v)}
        placeholder={t(`${p}.bucketPlaceholder`)}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.accessKeyId`)}
        value={values.accessKeyId}
        onChange={(v) => onFieldChange("accessKeyId", v)}
        placeholder={t(`${p}.accessKeyIdPlaceholder`)}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.secretAccessKey`)}
        value={values.secretAccessKey}
        onChange={(v) => onFieldChange("secretAccessKey", v)}
        placeholder={t(`${p}.secretAccessKeyPlaceholder`)}
        disabled={disabled}
        secret
      />
      <SyncTextField
        label={t(`${p}.endpoint`)}
        hint={t(`${p}.endpointHint`)}
        value={values.endpoint}
        onChange={(v) => onFieldChange("endpoint", v)}
        placeholder={t(`${p}.endpointPlaceholder`)}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.remoteRoot`)}
        hint={t(`${p}.remoteRootDefault`)}
        value={values.remoteRoot}
        onChange={(v) => onFieldChange("remoteRoot", v)}
        placeholder="cc-switch-sync"
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.profile`)}
        hint={t(`${p}.profileDefault`)}
        value={values.profile}
        onChange={(v) => onFieldChange("profile", v)}
        placeholder="default"
        disabled={disabled}
      />
      <SyncSwitchField
        label={t(`${p}.autoSync`)}
        hint={t(`${p}.autoSyncHint`)}
        checked={values.autoSync}
        onChange={(c) => onToggleChange("autoSync", c)}
        disabled={disabled}
      />
      <SyncSwitchField
        label={t(`${p}.enabled`)}
        hint={t(`${p}.enabledHint`)}
        checked={values.enabled}
        onChange={(c) => onToggleChange("enabled", c)}
        disabled={disabled}
      />
    </div>
  );
}

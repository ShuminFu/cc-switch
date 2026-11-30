import { useTranslation } from "react-i18next";
import { WEBDAV_PRESETS } from "@/config/syncPresets";
import {
  SyncPresetField,
  SyncPresetHint,
  SyncSwitchField,
  SyncTextField,
} from "./SyncFieldRow";

export interface WebdavFormValues {
  baseUrl: string;
  username: string;
  password: string;
  remoteRoot: string;
  profile: string;
  autoSync: boolean;
}

export type WebdavTextField = Exclude<keyof WebdavFormValues, "autoSync">;

interface WebdavFieldsProps {
  form: WebdavFormValues;
  presetId: string;
  disabled: boolean;
  onPresetChange: (id: string) => void;
  onFieldChange: (field: WebdavTextField, value: string) => void;
  onBaseUrlBlur: () => void;
  onAutoSyncChange: (checked: boolean) => void;
}

/** WebDAV 连接配置字段（REF-21：自 WebdavSyncSection 拆出，状态仍由页面持有） */
export function WebdavFields({
  form,
  presetId,
  disabled,
  onPresetChange,
  onFieldChange,
  onBaseUrlBlur,
  onAutoSyncChange,
}: WebdavFieldsProps) {
  const { t } = useTranslation();
  const p = "settings.webdavSync";
  const hint = WEBDAV_PRESETS.find((x) => x.id === presetId)?.hint;
  return (
    <div className="space-y-3">
      <SyncPresetField
        label={t(`${p}.presets.label`)}
        value={presetId}
        options={WEBDAV_PRESETS.map((x) => ({ id: x.id, label: t(x.label) }))}
        onChange={onPresetChange}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.baseUrl`)}
        value={form.baseUrl}
        onChange={(v) => onFieldChange("baseUrl", v)}
        onBlur={onBaseUrlBlur}
        placeholder={t(`${p}.baseUrlPlaceholder`)}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.username`)}
        value={form.username}
        onChange={(v) => onFieldChange("username", v)}
        placeholder={t(`${p}.usernamePlaceholder`)}
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.password`)}
        value={form.password}
        onChange={(v) => onFieldChange("password", v)}
        placeholder={t(`${p}.passwordPlaceholder`)}
        disabled={disabled}
        secret
      />
      {hint && <SyncPresetHint text={t(hint)} />}
      <SyncTextField
        label={t(`${p}.remoteRoot`)}
        hint={t(`${p}.remoteRootDefault`)}
        value={form.remoteRoot}
        onChange={(v) => onFieldChange("remoteRoot", v)}
        placeholder="cc-switch-sync"
        disabled={disabled}
      />
      <SyncTextField
        label={t(`${p}.profile`)}
        hint={t(`${p}.profileDefault`)}
        value={form.profile}
        onChange={(v) => onFieldChange("profile", v)}
        placeholder="default"
        disabled={disabled}
      />
      <SyncSwitchField
        label={t(`${p}.autoSync`)}
        hint={t(`${p}.autoSyncHint`)}
        checked={form.autoSync}
        onChange={onAutoSyncChange}
        disabled={disabled}
      />
    </div>
  );
}

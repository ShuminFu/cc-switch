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
import { WEBDAV_PRESETS } from "./syncPresets";
import { SyncActions, SyncStatus } from "./SyncActions";
import { SyncFormRow, SyncPresetHint } from "./SyncFormRow";
import type { WebdavSyncState } from "./useWebdavSyncState";

export function WebdavForm({ state }: { state: WebdavSyncState }) {
  const { t } = useTranslation();
  const { backend, form, updateField } = state;
  const isLoading = backend.isLoading;

  return (
    <div className="space-y-4 rounded-lg border border-border bg-muted/40 p-6">
      {/* Config fields */}
      <div className="space-y-3">
        {/* Service preset selector */}
        <SyncFormRow label={t("settings.webdavSync.presets.label")}>
          <Select
            value={state.presetId}
            onValueChange={state.handlePresetChange}
            disabled={isLoading}
          >
            <SelectTrigger
              aria-label={t("settings.webdavSync.presets.label")}
              className="text-xs flex-1"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {WEBDAV_PRESETS.map((preset) => (
                <SelectItem key={preset.id} value={preset.id}>
                  {t(preset.label)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </SyncFormRow>

        {/* Server URL */}
        <SyncFormRow label={t("settings.webdavSync.baseUrl")}>
          <Input
            aria-label={t("settings.webdavSync.baseUrl")}
            value={form.baseUrl}
            onChange={(e) => updateField("baseUrl", e.target.value)}
            onBlur={state.handleBaseUrlBlur}
            placeholder={t("settings.webdavSync.baseUrlPlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Username */}
        <SyncFormRow label={t("settings.webdavSync.username")}>
          <Input
            aria-label={t("settings.webdavSync.username")}
            value={form.username}
            onChange={(e) => updateField("username", e.target.value)}
            placeholder={t("settings.webdavSync.usernamePlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Password */}
        <SyncFormRow label={t("settings.webdavSync.password")}>
          <Input
            aria-label={t("settings.webdavSync.password")}
            type="password"
            value={form.password}
            onChange={(e) => updateField("password", e.target.value)}
            placeholder={t("settings.webdavSync.passwordPlaceholder")}
            className="text-xs flex-1"
            autoComplete="off"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Preset hint */}
        {state.activePreset?.hint && (
          <SyncPresetHint>{t(state.activePreset.hint)}</SyncPresetHint>
        )}

        {/* Remote Root */}
        <SyncFormRow
          label={t("settings.webdavSync.remoteRoot")}
          hint={t("settings.webdavSync.remoteRootDefault")}
        >
          <Input
            aria-label={t("settings.webdavSync.remoteRoot")}
            value={form.remoteRoot}
            onChange={(e) => updateField("remoteRoot", e.target.value)}
            placeholder="cc-switch-sync"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Profile */}
        <SyncFormRow
          label={t("settings.webdavSync.profile")}
          hint={t("settings.webdavSync.profileDefault")}
        >
          <Input
            aria-label={t("settings.webdavSync.profile")}
            value={form.profile}
            onChange={(e) => updateField("profile", e.target.value)}
            placeholder="default"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        <SyncFormRow
          label={t("settings.webdavSync.autoSync")}
          hint={t("settings.webdavSync.autoSyncHint")}
          align="start"
        >
          <div className="pt-1">
            <Switch
              checked={form.autoSync}
              onCheckedChange={state.handleAutoSyncChange}
              aria-label={t("settings.webdavSync.autoSync")}
              disabled={isLoading}
            />
          </div>
        </SyncFormRow>
      </div>

      <SyncStatus
        backend={backend}
        lastSyncDisplay={state.lastSyncDisplay}
        showAutoSyncError={state.showAutoSyncError}
        showConflict={state.showConflict}
        lastError={state.lastError}
      />

      <SyncActions backend={backend} hasSavedConfig={state.hasSavedConfig} />
    </div>
  );
}

import {
  Link2,
  UploadCloud,
  DownloadCloud,
  Save,
  Check,
  Info,
} from "lucide-react";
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
import { ActionButton } from "./ActionButton";
import { WEBDAV_PRESETS } from "./presets";
import type { WebdavSyncFormState } from "./useWebdavSyncForm";

interface WebdavSyncFormProps {
  state: WebdavSyncFormState;
}

/** WebDAV connection form, save status and upload/download buttons. */
export function WebdavSyncForm({ state }: WebdavSyncFormProps) {
  const { t } = useTranslation();
  const {
    actionState,
    dirty,
    justSaved,
    form,
    presetId,
    activePreset,
    updateField,
    handlePresetChange,
    handleBaseUrlBlur,
    handleAutoSyncChange,
    handleTest,
    handleSave,
    handleUploadClick,
    handleDownloadClick,
    isLoading,
    hasSavedConfig,
    lastSyncDisplay,
    lastError,
    showAutoSyncError,
  } = state;

  return (
    <div className="space-y-4 rounded-lg border border-border bg-muted/40 p-6">
      {/* Config fields */}
      <div className="space-y-3">
        {/* Service preset selector */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.presets.label")}
          </label>
          <Select
            value={presetId}
            onValueChange={handlePresetChange}
            disabled={isLoading}
          >
            <SelectTrigger className="text-xs flex-1">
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
        </div>

        {/* Server URL */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.baseUrl")}
          </label>
          <Input
            value={form.baseUrl}
            onChange={(e) => updateField("baseUrl", e.target.value)}
            onBlur={handleBaseUrlBlur}
            placeholder={t("settings.webdavSync.baseUrlPlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        {/* Username */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.username")}
          </label>
          <Input
            value={form.username}
            onChange={(e) => updateField("username", e.target.value)}
            placeholder={t("settings.webdavSync.usernamePlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        {/* Password */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.password")}
          </label>
          <Input
            type="password"
            value={form.password}
            onChange={(e) => updateField("password", e.target.value)}
            placeholder={t("settings.webdavSync.passwordPlaceholder")}
            className="text-xs flex-1"
            autoComplete="off"
            disabled={isLoading}
          />
        </div>

        {/* Preset hint */}
        {activePreset?.hint && (
          <div className="flex items-start gap-2 pl-44 text-xs text-muted-foreground">
            <Info className="h-3.5 w-3.5 shrink-0 mt-0.5" />
            <span>{t(activePreset.hint)}</span>
          </div>
        )}

        {/* Remote Root */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.remoteRoot")}
            <span className="block text-[10px] font-normal text-muted-foreground">
              {t("settings.webdavSync.remoteRootDefault")}
            </span>
          </label>
          <Input
            value={form.remoteRoot}
            onChange={(e) => updateField("remoteRoot", e.target.value)}
            placeholder="cc-switch-sync"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        {/* Profile */}
        <div className="flex items-center gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.profile")}
            <span className="block text-[10px] font-normal text-muted-foreground">
              {t("settings.webdavSync.profileDefault")}
            </span>
          </label>
          <Input
            value={form.profile}
            onChange={(e) => updateField("profile", e.target.value)}
            placeholder="default"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </div>

        <div className="flex items-start gap-4">
          <label className="w-40 text-xs font-medium text-foreground shrink-0">
            {t("settings.webdavSync.autoSync")}
            <span className="block text-[10px] font-normal text-muted-foreground">
              {t("settings.webdavSync.autoSyncHint")}
            </span>
          </label>
          <div className="pt-1">
            <Switch
              checked={form.autoSync}
              onCheckedChange={handleAutoSyncChange}
              aria-label={t("settings.webdavSync.autoSync")}
              disabled={isLoading}
            />
          </div>
        </div>
      </div>

      {/* Last sync time */}
      {lastSyncDisplay && (
        <p className="text-xs text-muted-foreground">
          {t("settings.webdavSync.lastSync", { time: lastSyncDisplay })}
        </p>
      )}
      {showAutoSyncError && (
        <div className="rounded-lg border border-red-300/70 bg-red-50/80 px-3 py-2 text-xs text-red-900 dark:border-red-500/50 dark:bg-red-950/30 dark:text-red-200">
          <p className="font-medium">
            {t("settings.webdavSync.autoSyncLastErrorTitle")}
          </p>
          <p className="mt-1 break-all whitespace-pre-wrap">{lastError}</p>
          <p className="mt-1 text-[11px] text-red-700/90 dark:text-red-300/80">
            {t("settings.webdavSync.autoSyncLastErrorHint")}
          </p>
        </div>
      )}

      {/* Config buttons + save status */}
      <div className="flex flex-wrap items-center gap-3 pt-2">
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={handleTest}
          actionState={actionState}
          targetState="testing"
          icon={Link2}
          activeLabel={t("settings.webdavSync.testing")}
          idleLabel={t("settings.webdavSync.test")}
        />
        <ActionButton
          type="button"
          variant="outline"
          size="sm"
          onClick={handleSave}
          actionState={actionState}
          targetState="saving"
          icon={Save}
          activeLabel={t("settings.webdavSync.saving")}
          idleLabel={t("settings.webdavSync.save")}
        />

        {/* Save status indicator */}
        {dirty && (
          <span className="inline-flex items-center gap-1.5 text-xs text-amber-500 dark:text-amber-400 animate-in fade-in duration-200">
            <span className="h-1.5 w-1.5 rounded-full bg-amber-500 dark:bg-amber-400" />
            {t("settings.webdavSync.unsaved")}
          </span>
        )}
        {!dirty && justSaved && (
          <span className="inline-flex items-center gap-1.5 text-xs text-emerald-600 dark:text-emerald-400 animate-in fade-in duration-200">
            <Check className="h-3 w-3" />
            {t("settings.webdavSync.saved")}
          </span>
        )}
      </div>

      {/* Sync buttons */}
      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-4">
        <ActionButton
          type="button"
          size="sm"
          onClick={handleUploadClick}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="uploading"
          alsoActiveFor={["fetching_remote"]}
          icon={UploadCloud}
          activeLabel={
            actionState === "fetching_remote"
              ? t("settings.webdavSync.fetchingRemote")
              : t("settings.webdavSync.uploading")
          }
          idleLabel={t("settings.webdavSync.upload")}
        />
        <ActionButton
          type="button"
          variant="secondary"
          size="sm"
          onClick={handleDownloadClick}
          disabled={!hasSavedConfig}
          actionState={actionState}
          targetState="downloading"
          alsoActiveFor={["fetching_remote"]}
          icon={DownloadCloud}
          activeLabel={
            actionState === "fetching_remote"
              ? t("settings.webdavSync.fetchingRemote")
              : t("settings.webdavSync.downloading")
          }
          idleLabel={t("settings.webdavSync.download")}
        />
      </div>
      {!hasSavedConfig && (
        <p className="text-xs text-muted-foreground">
          {t("settings.webdavSync.saveBeforeSync")}
        </p>
      )}
    </div>
  );
}

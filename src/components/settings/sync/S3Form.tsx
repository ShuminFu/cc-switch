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
import { S3_PRESETS } from "./syncPresets";
import { SyncActions, SyncStatus } from "./SyncActions";
import { SyncFormRow, SyncPresetHint } from "./SyncFormRow";
import type { S3SyncState } from "./useS3SyncState";

export function S3Form({ state }: { state: S3SyncState }) {
  const { t } = useTranslation();
  const { backend, form, updateField, updateToggle } = state;
  const isLoading = backend.isLoading;

  return (
    <div className="space-y-4 rounded-lg border border-border bg-muted/40 p-6">
      <div className="space-y-3">
        {/* S3 preset selector */}
        <SyncFormRow label={t("settings.s3Sync.presets.label")}>
          <Select
            value={state.presetId}
            onValueChange={state.handlePresetChange}
            disabled={isLoading}
          >
            <SelectTrigger
              aria-label={t("settings.s3Sync.presets.label")}
              className="text-xs flex-1"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {S3_PRESETS.map((preset) => (
                <SelectItem key={preset.id} value={preset.id}>
                  {t(preset.label)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </SyncFormRow>

        {/* Preset hint */}
        {state.activePreset?.hint && (
          <SyncPresetHint>{t(state.activePreset.hint)}</SyncPresetHint>
        )}

        {/* Region */}
        <SyncFormRow label={t("settings.s3Sync.region")}>
          <Input
            aria-label={t("settings.s3Sync.region")}
            value={form.region}
            onChange={(e) => updateField("region", e.target.value)}
            placeholder={state.activePreset?.regionPlaceholder ?? "us-east-1"}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Bucket */}
        <SyncFormRow label={t("settings.s3Sync.bucket")}>
          <Input
            aria-label={t("settings.s3Sync.bucket")}
            value={form.bucket}
            onChange={(e) => updateField("bucket", e.target.value)}
            placeholder={t("settings.s3Sync.bucketPlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Access Key ID */}
        <SyncFormRow label={t("settings.s3Sync.accessKeyId")}>
          <Input
            aria-label={t("settings.s3Sync.accessKeyId")}
            value={form.accessKeyId}
            onChange={(e) => updateField("accessKeyId", e.target.value)}
            placeholder={t("settings.s3Sync.accessKeyIdPlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Secret Access Key */}
        <SyncFormRow label={t("settings.s3Sync.secretAccessKey")}>
          <Input
            aria-label={t("settings.s3Sync.secretAccessKey")}
            type="password"
            value={form.secretAccessKey}
            onChange={(e) => updateField("secretAccessKey", e.target.value)}
            placeholder={t("settings.s3Sync.secretAccessKeyPlaceholder")}
            className="text-xs flex-1"
            autoComplete="off"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Endpoint (optional) */}
        <SyncFormRow
          label={t("settings.s3Sync.endpoint")}
          hint={t("settings.s3Sync.endpointHint")}
        >
          <Input
            aria-label={t("settings.s3Sync.endpoint")}
            value={form.endpoint}
            onChange={(e) => updateField("endpoint", e.target.value)}
            placeholder={t("settings.s3Sync.endpointPlaceholder")}
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Remote Root */}
        <SyncFormRow
          label={t("settings.s3Sync.remoteRoot")}
          hint={t("settings.s3Sync.remoteRootDefault")}
        >
          <Input
            aria-label={t("settings.s3Sync.remoteRoot")}
            value={form.remoteRoot}
            onChange={(e) => updateField("remoteRoot", e.target.value)}
            placeholder="cc-switch-sync"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Profile */}
        <SyncFormRow
          label={t("settings.s3Sync.profile")}
          hint={t("settings.s3Sync.profileDefault")}
        >
          <Input
            aria-label={t("settings.s3Sync.profile")}
            value={form.profile}
            onChange={(e) => updateField("profile", e.target.value)}
            placeholder="default"
            className="text-xs flex-1"
            disabled={isLoading}
          />
        </SyncFormRow>

        {/* Auto Sync toggle */}
        <SyncFormRow
          label={t("settings.s3Sync.autoSync")}
          hint={t("settings.s3Sync.autoSyncHint")}
          align="start"
        >
          <div className="pt-1">
            <Switch
              checked={form.autoSync}
              onCheckedChange={(checked) => updateToggle("autoSync", checked)}
              aria-label={t("settings.s3Sync.autoSync")}
              disabled={isLoading}
            />
          </div>
        </SyncFormRow>

        {/* Enabled toggle */}
        <SyncFormRow
          label={t("settings.s3Sync.enabled")}
          hint={t("settings.s3Sync.enabledHint")}
          align="start"
        >
          <div className="pt-1">
            <Switch
              checked={form.enabled}
              onCheckedChange={(checked) => updateToggle("enabled", checked)}
              aria-label={t("settings.s3Sync.enabled")}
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

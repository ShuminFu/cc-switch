/**
 * Settings → Advanced (CCS-1209): accordion of directories, data,
 * backups, lifecycle, packs, cloud sync, connectivity checks and logs.
 */
import { lazy, Suspense } from "react";
import { m } from "framer-motion";
import { useTranslation } from "react-i18next";
import {
  Cloud,
  Database,
  FlaskConical,
  FolderSearch,
  HardDriveDownload,
  History,
  Package,
  ScrollText,
} from "lucide-react";
import { Accordion } from "@/components/ui/accordion";
import { SettingsAccordionSection } from "@/components/settings/SettingsAccordionSection";
import { DirectorySettings } from "@/components/settings/DirectorySettings";
import { ImportExportSection } from "@/components/settings/ImportExportSection";
import { BackupListSection } from "@/components/settings/BackupListSection";
import { PackGallerySlot } from "@/components/packs/PackGallerySlot";
import { WebdavSyncSection } from "@/components/settings/WebdavSyncSection";
import { ConnectivityCheckConfigPanel } from "@/components/usage/ConnectivityCheckConfigPanel";
import { LogConfigPanel } from "@/components/settings/LogConfigPanel";
import { withFeatureLocale } from "@/i18n/featureLocales";
import type { UseSettingsResult } from "@/hooks/useSettings";
import type { UseImportExportResult } from "@/hooks/useImportExport";
import type { SettingsTabProps } from "./types";

// CCS-715/716/717/723: lazy, with its feature locale.
const ConfigLifecycleSection = lazy(
  withFeatureLocale("lifecycle", () =>
    import("@/components/settings/ConfigLifecycleSection").then((mod) => ({
      default: mod.ConfigLifecycleSection,
    })),
  ),
);

export type AdvancedTabProps = SettingsTabProps & {
  openSections: string[];
  onOpenSectionsChange: (sections: string[]) => void;
  dirs: Pick<
    UseSettingsResult,
    | "appConfigDir"
    | "resolvedDirs"
    | "updateAppConfigDir"
    | "browseAppConfigDir"
    | "resetAppConfigDir"
    | "updateDirectory"
    | "browseDirectory"
    | "resetDirectory"
  >;
  importExport: UseImportExportResult;
};

export default function AdvancedTab({
  settings,
  onAutoSave,
  openSections,
  onOpenSectionsChange,
  dirs,
  importExport,
}: AdvancedTabProps) {
  const { t } = useTranslation();
  return (
    <m.div
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.3 }}
      className="space-y-4"
    >
      <Accordion
        type="multiple"
        value={openSections}
        onValueChange={onOpenSectionsChange}
        className="w-full space-y-4"
      >
        <SettingsAccordionSection
          value="directory"
          anchor="configDir"
          icon={FolderSearch}
          iconClass="text-primary"
          title={t("settings.advanced.configDir.title")}
          description={t("settings.advanced.configDir.description")}
        >
          <DirectorySettings
            appConfigDir={dirs.appConfigDir}
            resolvedDirs={dirs.resolvedDirs}
            onAppConfigChange={dirs.updateAppConfigDir}
            onBrowseAppConfig={dirs.browseAppConfigDir}
            onResetAppConfig={dirs.resetAppConfigDir}
            claudeDir={settings.claudeConfigDir}
            codexDir={settings.codexConfigDir}
            geminiDir={settings.geminiConfigDir}
            grokDir={settings.grokConfigDir}
            opencodeDir={settings.opencodeConfigDir}
            openclawDir={settings.openclawConfigDir}
            hermesDir={settings.hermesConfigDir}
            onDirectoryChange={dirs.updateDirectory}
            onBrowseDirectory={dirs.browseDirectory}
            onResetDirectory={dirs.resetDirectory}
          />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="data"
          icon={Database}
          iconClass="text-blue-500"
          title={t("settings.advanced.data.title")}
          description={t("settings.advanced.data.description")}
        >
          <ImportExportSection
            status={importExport.status}
            selectedFile={importExport.selectedFile}
            errorMessage={importExport.errorMessage}
            backupId={importExport.backupId}
            isImporting={importExport.isImporting}
            onSelectFile={importExport.selectImportFile}
            onImport={importExport.importConfig}
            onExport={importExport.exportConfig}
            onClear={importExport.clearSelection}
          />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="backup"
          icon={HardDriveDownload}
          iconClass="text-amber-500"
          title={t("settings.advanced.backup.title")}
          description={t("settings.advanced.backup.description")}
        >
          <BackupListSection
            backupIntervalHours={settings.backupIntervalHours}
            backupRetainCount={settings.backupRetainCount}
            backupRemoteUpload={settings.backupRemoteUpload}
            onSettingsChange={(updates) => onAutoSave(updates)}
          />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="configLifecycle"
          icon={History}
          iconClass="text-violet-500"
          title={t("settings.lifecycle.title")}
          description={t("settings.lifecycle.description")}
        >
          <Suspense fallback={null}>
            <ConfigLifecycleSection
              settings={settings}
              onAutoSave={onAutoSave}
            />
          </Suspense>
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="presetPacks"
          icon={Package}
          iconClass="text-violet-500"
          title={t("packs.title")}
          description={t("packs.description")}
        >
          <PackGallerySlot />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="cloudSync"
          icon={Cloud}
          iconClass="text-blue-500"
          title={t("settings.advanced.cloudSync.title")}
          description={t("settings.advanced.cloudSync.description")}
        >
          <WebdavSyncSection
            config={settings.webdavSync}
            s3Config={settings.s3Sync}
            settings={settings}
            onAutoSave={onAutoSave}
          />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="connectivityCheck"
          icon={FlaskConical}
          iconClass="text-emerald-500"
          title={t("settings.advanced.connectivityCheck.title")}
          description={t("settings.advanced.connectivityCheck.description")}
        >
          <ConnectivityCheckConfigPanel />
        </SettingsAccordionSection>

        <SettingsAccordionSection
          value="logConfig"
          icon={ScrollText}
          iconClass="text-cyan-500"
          title={t("settings.advanced.logConfig.title")}
          description={t("settings.advanced.logConfig.description")}
        >
          <LogConfigPanel />
        </SettingsAccordionSection>
      </Accordion>
    </m.div>
  );
}

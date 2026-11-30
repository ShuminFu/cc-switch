import { useCallback, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { motion } from "framer-motion";
import {
  Download,
  ExternalLink,
  Github,
  Globe,
  Info,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { settingsApi } from "@/lib/api";
import { useUpdate } from "@/contexts/UpdateContext";
import { extractErrorMessage } from "@/utils/errorUtils";
import appIcon from "@/assets/icons/app-icon.png";
import { UpdateChannelSelect } from "../UpdateChannelSelect";
import { useAppVersion } from "./useToolVersions";

/** App identity, version, project links and the app update flow. */
export function UpdateCard({ isPortable }: { isPortable: boolean }) {
  const { t } = useTranslation();
  const { version, isLoading: isLoadingVersion } = useAppVersion();
  const [isDownloading, setIsDownloading] = useState(false);
  const { hasUpdate, updateInfo, checkUpdate, resetDismiss, isChecking } =
    useUpdate();

  const handleOpenReleaseNotes = useCallback(async () => {
    try {
      const targetVersion = updateInfo?.availableVersion ?? version ?? "";
      const displayVersion = targetVersion.startsWith("v")
        ? targetVersion
        : targetVersion
          ? `v${targetVersion}`
          : "";

      if (!displayVersion) {
        await settingsApi.openExternal(
          "https://github.com/farion1231/cc-switch/releases",
        );
        return;
      }

      await settingsApi.openExternal(
        `https://github.com/farion1231/cc-switch/releases/tag/${displayVersion}`,
      );
    } catch {
      toast.error(t("settings.openReleaseNotesFailed"));
    }
  }, [t, updateInfo?.availableVersion, version]);

  const handleCheckUpdate = useCallback(async () => {
    if (hasUpdate) {
      if (isPortable) {
        try {
          await settingsApi.checkUpdates();
        } catch {
          // The external updater reports its own errors.
        }
        return;
      }

      setIsDownloading(true);
      try {
        resetDismiss();
        const installed = await settingsApi.installUpdateAndRestart();
        if (!installed) {
          toast.success(t("settings.upToDate"), { closeButton: true });
        }
      } catch (error) {
        toast.error(t("settings.updateFailed"), {
          description: extractErrorMessage(error) || undefined,
          closeButton: true,
        });
        try {
          await settingsApi.checkUpdates();
        } catch {
          // Already reported above.
        }
      } finally {
        setIsDownloading(false);
      }
      return;
    }

    try {
      const available = await checkUpdate();
      if (!available) {
        toast.success(t("settings.upToDate"), { closeButton: true });
      }
    } catch {
      toast.error(t("settings.checkUpdateFailed"));
    }
  }, [checkUpdate, hasUpdate, isPortable, resetDismiss, t]);

  // CCS-801: a new channel may offer a different (or no) update.
  const handleChannelChanged = useCallback(() => {
    resetDismiss();
    checkUpdate().catch(() => {
      // Background re-check; the update banner simply stays as it was.
    });
  }, [checkUpdate, resetDismiss]);

  const displayVersion = version ?? t("common.unknown");

  return (
    <motion.div
      initial={{ opacity: 0, scale: 0.98 }}
      animate={{ opacity: 1, scale: 1 }}
      transition={{ duration: 0.3, delay: 0.1 }}
      className="rounded-xl border border-border bg-gradient-to-br from-card/80 to-card/40 p-6 space-y-5 shadow-sm"
    >
      <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex items-center gap-8">
          <div className="flex flex-col items-center gap-2">
            <div className="flex items-center gap-2">
              <img src={appIcon} alt="CC Switch" className="h-5 w-5" />
              <h4 className="text-lg font-semibold text-foreground">
                CC Switch
              </h4>
            </div>
            <div className="flex items-center gap-2">
              <Badge variant="outline" className="gap-1.5 bg-background/80">
                <span className="text-muted-foreground">
                  {t("common.version")}
                </span>
                {isLoadingVersion ? (
                  <Loader2 className="h-3 w-3 animate-spin" />
                ) : (
                  <span className="font-medium">{`v${displayVersion}`}</span>
                )}
              </Badge>
              {isPortable && (
                <Badge variant="secondary" className="gap-1.5">
                  <Info className="h-3 w-3" />
                  {t("settings.portableMode")}
                </Badge>
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => settingsApi.openExternal("https://ccswitch.io")}
            className="h-8 gap-1.5 text-xs"
          >
            <Globe className="h-3.5 w-3.5" />
            {t("settings.officialWebsite")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() =>
              settingsApi.openExternal(
                "https://github.com/farion1231/cc-switch",
              )
            }
            className="h-8 gap-1.5 text-xs"
          >
            <Github className="h-3.5 w-3.5" />
            {t("settings.github")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={handleOpenReleaseNotes}
            className="h-8 gap-1.5 text-xs"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            {t("settings.releaseNotes")}
          </Button>
          {!isPortable && (
            <UpdateChannelSelect
              disabled={isChecking || isDownloading}
              onChanged={handleChannelChanged}
            />
          )}
          <Button
            type="button"
            size="sm"
            onClick={handleCheckUpdate}
            disabled={isChecking || isDownloading}
            className="h-8 gap-1.5 text-xs"
          >
            {isDownloading ? (
              <>
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                {t("settings.updating")}
              </>
            ) : hasUpdate ? (
              <>
                <Download className="h-3.5 w-3.5" />
                {t("settings.updateTo", {
                  version: updateInfo?.availableVersion ?? "",
                })}
              </>
            ) : isChecking ? (
              <>
                <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                {t("settings.checking")}
              </>
            ) : (
              <>
                <RefreshCw className="h-3.5 w-3.5" />
                {t("settings.checkForUpdates")}
              </>
            )}
          </Button>
        </div>
      </div>

      {hasUpdate && updateInfo && (
        <motion.div
          initial={{ opacity: 0, height: 0 }}
          animate={{ opacity: 1, height: "auto" }}
          className="rounded-lg bg-primary/10 border border-primary/20 px-4 py-3 text-sm"
        >
          <p className="font-medium text-primary mb-1">
            {t("settings.updateAvailable", {
              version: updateInfo.availableVersion,
            })}
          </p>
          {updateInfo.notes && (
            <p className="text-muted-foreground line-clamp-3 leading-relaxed">
              {updateInfo.notes}
            </p>
          )}
        </motion.div>
      )}
    </motion.div>
  );
}

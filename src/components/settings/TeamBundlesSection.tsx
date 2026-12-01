/**
 * Signed team bundles (CCS-723): export a selection of providers, MCP
 * servers, prompts and routing rules (CCS-702) signed with this device's minisign key; import with
 * signature verification and the deep-link review (CCS-407).
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { Upload } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { settingsApi } from "@/lib/api";
import { teamBundlesApi, type TeamBundlePreview } from "@/lib/api/teamBundles";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  BundleExportPanel,
  type BundleExportPanelProps,
} from "./BundleExportPanel";
import { BundleImportReview } from "./BundleImportReview";
import { TrustedKeysList } from "./TrustedKeysList";

export function TeamBundlesSection(props: BundleExportPanelProps = {}) {
  const { t } = useTranslation();
  const [review, setReview] = useState<{
    path: string;
    preview: TeamBundlePreview;
  } | null>(null);

  const openBundle = useAppMutation({
    mutationFn: async () => {
      const path = await settingsApi.openFileDialog();
      if (!path) return null;
      return { path, preview: await teamBundlesApi.preview(path) };
    },
    onSuccess: (result) => result && setReview(result),
    onError: (error) => toast.error(extractErrorMessage(error)),
  });

  return (
    <div className="space-y-3" data-settings-anchor="teamBundles">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="space-y-1">
          <Label>{t("settings.lifecycle.bundles")}</Label>
          <p className="text-xs text-muted-foreground">
            {t("teamBundles.hint")}
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          disabled={openBundle.isPending}
          onClick={() => openBundle.mutate()}
        >
          <Upload className="mr-1 h-3.5 w-3.5" />
          {t("teamBundles.openBundle")}
        </Button>
      </div>

      <BundleExportPanel {...props} />
      <TrustedKeysList />

      {review && (
        <BundleImportReview
          path={review.path}
          preview={review.preview}
          onClose={() => setReview(null)}
        />
      )}
    </div>
  );
}

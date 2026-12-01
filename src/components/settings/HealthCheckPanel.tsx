import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  FileArchive,
  Loader2,
  MinusCircle,
  RefreshCw,
  XCircle,
} from "lucide-react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import { healthApi, type HealthCheck } from "@/lib/api/health";
import { proxyApi } from "@/lib/api/proxy";
import { extractErrorMessage } from "@/utils/errorUtils";
import { queryKeys } from "@/lib/query/keys";
import {
  SecretVaultStatusLine,
  useSecretVaultStatus,
} from "./SecretVaultStatusLine";

function StatusIcon({ status }: { status: HealthCheck["status"] }) {
  switch (status) {
    case "ok":
      return <CheckCircle2 className="h-4 w-4 text-green-600" />;
    case "warn":
      return <AlertTriangle className="h-4 w-4 text-yellow-500" />;
    case "error":
      return <XCircle className="h-4 w-4 text-red-500" />;
    default:
      return <MinusCircle className="h-4 w-4 text-muted-foreground" />;
  }
}

/** FEAT-08: one place to see what is wrong with the local setup */
export function HealthCheckPanel() {
  const { t } = useTranslation();
  const { data, isFetching, refetch } = useQuery({
    queryKey: queryKeys.healthCheck,
    queryFn: () => healthApi.run(),
    staleTime: 0,
  });

  const applyFix = async (fix: string) => {
    try {
      if (fix === "fixPermissions") {
        const n = await healthApi.fixPermissions();
        toast.success(t("settings.health.fixedPermissions", { count: n }));
      } else if (fix === "startProxy") {
        await proxyApi.startProxyServer();
        toast.success(t("settings.health.proxyStarted"));
      }
    } catch (error) {
      toast.error(extractErrorMessage(error));
    } finally {
      void refetch();
    }
  };

  const copyReport = async () => {
    try {
      const text = await healthApi.reportText();
      await navigator.clipboard.writeText(text);
      toast.success(t("settings.health.reportCopied"));
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  // UX-04: vault / keychain state next to the backend checks
  const { data: vault, refetch: refetchVault } = useSecretVaultStatus();
  const vaultProblem =
    vault !== undefined &&
    (vault.mode === "keyUnavailable" || vault.unresolvedReferences > 0);

  /** FEAT-12: redacted health report + log tails + crash summary, zipped. */
  const exportDiagnostics = async () => {
    try {
      const path = await healthApi.exportDiagnostics();
      if (path) {
        toast.success(t("settings.health.diagnosticsSaved", { path }));
      }
    } catch (error) {
      toast.error(extractErrorMessage(error));
    }
  };

  const problems =
    (data?.checks.filter((c) => c.status === "warn" || c.status === "error")
      .length ?? 0) + (vaultProblem ? 1 : 0);

  return (
    <div className="space-y-3">
      <div className="flex items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">
          {data
            ? problems === 0
              ? t("settings.health.allGood")
              : t("settings.health.problems", { count: problems })
            : t("settings.health.running")}
        </p>
        <div className="flex gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => void copyReport()}
          >
            <Copy className="mr-1 h-3.5 w-3.5" />
            {t("settings.health.copyReport")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => void exportDiagnostics()}
          >
            <FileArchive className="mr-1 h-3.5 w-3.5" />
            {t("settings.health.exportDiagnostics")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={isFetching}
            onClick={() => {
              void refetch();
              void refetchVault();
            }}
          >
            {isFetching ? (
              <Loader2 className="mr-1 h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="mr-1 h-3.5 w-3.5" />
            )}
            {t("settings.health.rerun")}
          </Button>
        </div>
      </div>
      <ul className="divide-y divide-border/50 rounded-lg border">
        {data?.checks.map((check) => (
          <li key={check.id} className="flex items-start gap-3 px-3 py-2">
            <StatusIcon status={check.status} />
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">
                {t(`settings.health.checks.${check.id}`, {
                  defaultValue: check.id,
                })}
              </p>
              <p className="text-xs text-muted-foreground break-all">
                {check.detail}
              </p>
            </div>
            {check.fix && (
              <Button
                type="button"
                size="sm"
                variant="secondary"
                onClick={() => void applyFix(check.fix!)}
              >
                {t(`settings.health.fix.${check.fix}`, {
                  defaultValue: check.fix,
                })}
              </Button>
            )}
          </li>
        ))}
        {vault && (
          <li
            className="flex items-start gap-3 px-3 py-2"
            data-testid="health-secret-vault"
          >
            <StatusIcon status={vaultProblem ? "warn" : "ok"} />
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">
                {t("settings.health.checks.secretVault")}
              </p>
              <SecretVaultStatusLine status={vault} />
            </div>
          </li>
        )}
      </ul>
    </div>
  );
}

import { invoke } from "@tauri-apps/api/core";

export type HealthCheckStatus = "ok" | "warn" | "error" | "skipped";

export interface HealthCheck {
  id: string;
  status: HealthCheckStatus;
  detail: string;
  fix?: "fixPermissions" | "startProxy" | string;
}

export interface HealthReport {
  appVersion: string;
  os: string;
  generatedAt: string;
  checks: HealthCheck[];
}

/** FEAT-08: configuration doctor */
export const healthApi = {
  run(): Promise<HealthReport> {
    return invoke("run_health_check");
  },
  reportText(): Promise<string> {
    return invoke("get_health_report_text");
  },
  fixPermissions(): Promise<number> {
    return invoke("fix_secret_file_permissions");
  },
  /** FEAT-12: save a redacted diagnostics zip; `null` when cancelled */
  exportDiagnostics(): Promise<string | null> {
    return invoke("export_diagnostics");
  },
};

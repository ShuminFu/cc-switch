import { useTranslation } from "react-i18next";
import type { AppId } from "@/lib/api";
import type { ConfigFileStatus, ConfigLocation } from "@/lib/api/doctor";
import { getAppLabel } from "@/config/appConfig";
import type { DoctorSeverity } from "@/lib/api/doctor";
import { SeverityIcon } from "./SeverityIcon";

/** 单个文件的整体状态（与后端 location_checks 的判定一致） */
function fileSeverity(file: ConfigFileStatus): DoctorSeverity {
  if (file.brokenSymlink || file.parses === false) return "error";
  if (file.tooPermissive || file.hasBom) return "warning";
  if (file.hasCrlf) return "info";
  return "ok";
}

const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/** LIVE-F4：各应用解析出的配置目录、来源与文件状态 */
export function ConfigLocationsTable({
  locations,
}: {
  locations: ConfigLocation[];
}) {
  const { t } = useTranslation();

  const fileFlags = (file: ConfigFileStatus): string[] => {
    const flags: string[] = [];
    if (!file.exists) flags.push(t("doctor.locations.missing"));
    if (file.symlinkTarget)
      flags.push(t("doctor.locations.symlink", { target: file.symlinkTarget }));
    if (file.mode !== null) flags.push(file.mode.toString(8).padStart(3, "0"));
    if (file.hasBom) flags.push("BOM");
    if (file.hasCrlf) flags.push("CRLF");
    if (file.parses === true) flags.push(t("doctor.locations.parses"));
    if (file.parses === false) flags.push(t("doctor.locations.parseError"));
    return flags;
  };

  return (
    <section className="space-y-2">
      <h4 className="text-sm font-semibold">{t("doctor.locations.title")}</h4>
      <p className="text-xs text-muted-foreground">
        {t("doctor.locations.description")}
      </p>
      <div className="divide-y divide-border/60 rounded-lg border border-border/60">
        {locations.map((loc) => (
          <div key={loc.app} className="space-y-1 p-3 text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-sm font-medium">
                {getAppLabel(loc.app as AppId)}
              </span>
              <span className="rounded bg-muted px-1.5 py-0.5">
                {loc.source === "env"
                  ? t("doctor.locations.source.env", { name: loc.envVar ?? "" })
                  : t(`doctor.locations.source.${loc.source}`)}
              </span>
              {!loc.dirExists && (
                <span className="text-muted-foreground">
                  {t("doctor.locations.notInstalled")}
                </span>
              )}
            </div>
            <p className="break-all font-mono text-muted-foreground">
              {loc.dir}
              {loc.dirSymlinkTarget ? ` → ${loc.dirSymlinkTarget}` : ""}
            </p>
            {loc.files.length > 0 && (
              <ul className="space-y-0.5 pl-1">
                {loc.files.map((file) => (
                  <li
                    key={file.path}
                    className="flex flex-wrap items-center gap-1.5"
                    title={file.parseError ?? file.path}
                  >
                    <SeverityIcon
                      severity={file.exists ? fileSeverity(file) : "info"}
                      className="h-3.5 w-3.5"
                    />
                    <span className="font-mono">{fileName(file.path)}</span>
                    <span className="text-muted-foreground">
                      {fileFlags(file).join(" · ")}
                    </span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ))}
      </div>
    </section>
  );
}

import { commands as doctorCommands } from "./bindings/doctor";
import { unwrap } from "@/lib/api/invoke";

/** 由 Rust 生成（UX-F6 / LIVE-F4 / PLAT-F1 – F6） */
export type DoctorReport = import("./bindings/doctor").DoctorReport;
export type DoctorCheck = import("./bindings/doctor").DoctorCheck;
export type DoctorFix = import("./bindings/doctor").DoctorFix;
export type DoctorSeverity = import("./bindings/doctor").DoctorSeverity;
export type DoctorCategory = import("./bindings/doctor").DoctorCategory;
export type ConfigLocation = import("./bindings/doctor").ConfigLocation;
export type ConfigFileStatus = import("./bindings/doctor").ConfigFileStatus;
export type LogQuery = import("./bindings/doctor").LogQuery;
export type LogTail = import("./bindings/doctor").LogTail;
export type LogLine = import("./bindings/doctor").LogLine;
export type BundleSummary = import("./bindings/doctor").BundleSummary;
export type CrashReport = import("./bindings/doctor").CrashReport;

export const doctorApi = {
  /** 运行全部只读检查 */
  async run(): Promise<DoctorReport> {
    return await unwrap(doctorCommands.runDoctor());
  },

  /** 后端修复（chmod / 规范化 / 打开文件或目录 / 修复自启 / 窗口居中）；返回提示信息（如备份路径） */
  async applyFix(
    fix: DoctorFix,
    target?: string | null,
  ): Promise<string | null> {
    return await unwrap(doctorCommands.applyDoctorFix(fix, target ?? null));
  },

  /** 已脱敏的日志尾部（PLAT-F2） */
  async readLog(query: LogQuery): Promise<LogTail> {
    return await unwrap(doctorCommands.readAppLog(query));
  },

  /** 导出已脱敏的诊断包（PLAT-F1） */
  async exportBundle(
    path: string,
    toolVersions: unknown | null,
  ): Promise<BundleSummary> {
    return await unwrap(
      doctorCommands.exportDiagnosticsBundle(
        path,
        (toolVersions ?? null) as never,
      ),
    );
  },

  /** 崩溃日志尾部与预填的 GitHub issue 链接（PLAT-F4） */
  async getCrashReport(summary: string): Promise<CrashReport> {
    return await unwrap(doctorCommands.getCrashReport(summary));
  },

  /** 托盘健康徽标（PLAT-F3 / PLAT-F5）；summary 为空时清除 */
  async setTrayHealth(
    level: DoctorSeverity,
    summary: string | null,
  ): Promise<void> {
    await unwrap(doctorCommands.setTrayHealth(level, summary));
  },
};

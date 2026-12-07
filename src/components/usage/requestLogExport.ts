/** Save-dialog filter for the request log CSV export. */
export const REQUEST_LOG_CSV_DIALOG_FILTERS = [
  { name: "CSV", extensions: ["csv"] },
];

/** Default export file name, `cc-switch-requests-YYYYMMDD.csv` (local date). */
export function requestLogCsvFileName(now: Date): string {
  const stamp = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, "0")}${String(now.getDate()).padStart(2, "0")}`;
  return `cc-switch-requests-${stamp}.csv`;
}

/**
 * Twin of the backend path rule (`resolve_csv_export_path`): the base name
 * must end in `.csv` (any case) and be more than just `.csv`. Linux GTK save
 * dialogs do not append the extension, so a bare name is rejected here
 * instead of being rewritten.
 */
export function isCsvPath(path: string): boolean {
  const baseName = path.slice(
    Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1,
  );
  return baseName.length > ".csv".length && /\.csv$/i.test(baseName);
}

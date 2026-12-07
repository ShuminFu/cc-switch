import { describe, expect, it } from "vitest";
import {
  isCsvPath,
  REQUEST_LOG_CSV_DIALOG_FILTERS,
  requestLogCsvFileName,
} from "@/components/usage/requestLogExport";

describe("requestLogExport", () => {
  it("builds the default file name from the local date", () => {
    expect(requestLogCsvFileName(new Date(2026, 11, 7))).toBe(
      "cc-switch-requests-20261207.csv",
    );
    expect(requestLogCsvFileName(new Date(2027, 0, 3, 23, 59))).toBe(
      "cc-switch-requests-20270103.csv",
    );
  });

  it("offers a CSV filter to the save dialog", () => {
    expect(REQUEST_LOG_CSV_DIALOG_FILTERS).toEqual([
      { name: "CSV", extensions: ["csv"] },
    ]);
  });

  it("accepts .csv paths in any case", () => {
    expect(isCsvPath("/d/a.csv")).toBe(true);
    expect(isCsvPath("C:\\d\\a.CSV")).toBe(true);
    expect(isCsvPath("/d/a.Csv")).toBe(true);
  });

  it("rejects paths without a .csv file name", () => {
    expect(isCsvPath("/d/a")).toBe(false);
    expect(isCsvPath("/d/a.txt")).toBe(false);
    expect(isCsvPath("/d/.csv")).toBe(false);
    expect(isCsvPath("/d.csv/a")).toBe(false);
    expect(isCsvPath("C:\\d.csv\\a")).toBe(false);
    expect(isCsvPath("")).toBe(false);
  });
});

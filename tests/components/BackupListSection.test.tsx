import { render, screen, fireEvent } from "@testing-library/react";
import { describe, it, expect, vi } from "vitest";
import "@testing-library/jest-dom";

import { BackupListSection } from "@/components/settings/BackupListSection";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import ja from "@/i18n/locales/ja.json";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock("@/hooks/useBackupManager", () => ({
  useBackupManager: () => ({
    backups: [],
    isLoading: false,
    create: vi.fn(),
    isCreating: false,
    restore: vi.fn(),
    isRestoring: false,
    rename: vi.fn(),
    isRenaming: false,
    remove: vi.fn(),
    isDeleting: false,
  }),
}));

vi.mock("@/components/ui/select", () => ({
  Select: ({ value, onValueChange, children }: any) => (
    <select
      value={value}
      onChange={(event) => onValueChange?.(event.target.value)}
    >
      {children}
    </select>
  ),
  SelectTrigger: ({ children }: any) => <>{children}</>,
  SelectValue: () => null,
  SelectContent: ({ children }: any) => <>{children}</>,
  SelectItem: ({ value, children }: any) => (
    <option value={value}>{children}</option>
  ),
}));

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ open, children }: any) => (open ? <div>{children}</div> : null),
  DialogContent: ({ children }: any) => <div>{children}</div>,
  DialogDescription: ({ children }: any) => <div>{children}</div>,
  DialogFooter: ({ children }: any) => <div>{children}</div>,
  DialogHeader: ({ children }: any) => <div>{children}</div>,
  DialogTitle: ({ children }: any) => <h2>{children}</h2>,
}));

function getUsageLogRetainSelect(): HTMLSelectElement {
  const selects = screen.getAllByRole("combobox") as HTMLSelectElement[];
  const select = selects.find((candidate) =>
    Array.from(candidate.options).some((option) => option.value === "365"),
  );
  if (!select) throw new Error("usage log retention select not rendered");
  return select;
}

describe("BackupListSection usage log retention", () => {
  it("defaults to 30 days and offers 30-365 day presets", () => {
    render(<BackupListSection onSettingsChange={vi.fn()} />);

    const select = getUsageLogRetainSelect();
    expect(select.value).toBe("30");
    expect(Array.from(select.options).map((option) => option.value)).toEqual([
      "30",
      "60",
      "90",
      "180",
      "365",
    ]);
    expect(
      screen.getByText("settings.backupManager.usageLogRetainLabel"),
    ).toBeInTheDocument();
    expect(
      screen.getByText("settings.backupManager.usageLogRetainHint"),
    ).toBeInTheDocument();
  });

  it("reflects the saved value and reports changes as a number", () => {
    const onSettingsChange = vi.fn();
    render(
      <BackupListSection
        usageLogRetainDays={90}
        onSettingsChange={onSettingsChange}
      />,
    );

    const select = getUsageLogRetainSelect();
    expect(select.value).toBe("90");

    fireEvent.change(select, { target: { value: "180" } });
    expect(onSettingsChange).toHaveBeenCalledWith({ usageLogRetainDays: 180 });
  });

  it("shows the effective retention for hand-edited values", () => {
    const { rerender } = render(
      <BackupListSection usageLogRetainDays={45} onSettingsChange={vi.fn()} />,
    );
    let select = getUsageLogRetainSelect();
    expect(select.value).toBe("45");
    expect(Array.from(select.options).map((option) => option.value)).toEqual([
      "30",
      "45",
      "60",
      "90",
      "180",
      "365",
    ]);

    rerender(
      <BackupListSection usageLogRetainDays={7} onSettingsChange={vi.fn()} />,
    );
    select = getUsageLogRetainSelect();
    expect(select.value).toBe("30");
    expect(select.options).toHaveLength(5);

    rerender(
      <BackupListSection
        usageLogRetainDays={1000}
        onSettingsChange={vi.fn()}
      />,
    );
    select = getUsageLogRetainSelect();
    expect(select.value).toBe("365");
    expect(select.options).toHaveLength(5);
  });

  it("has translations for the new keys in every locale", () => {
    for (const locale of [en, zh, zhTW, ja]) {
      const backupManager = locale.settings.backupManager as Record<
        string,
        string
      >;
      expect(backupManager.usageLogRetainLabel).toBeTruthy();
      expect(backupManager.usageLogRetainHint).toBeTruthy();
    }
    expect(zh.settings.backupManager.usageLogRetainHint).not.toBe(
      en.settings.backupManager.usageLogRetainHint,
    );
  });
});

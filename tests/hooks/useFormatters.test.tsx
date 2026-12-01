import { act, render, renderHook, screen } from "@testing-library/react";
import i18n from "i18next";
import { afterEach, describe, expect, it } from "vitest";
import { useFormatters } from "@/hooks/useFormatters";
import { appLocale } from "@/lib/intlFormat";

describe("formatting follows the app language (CCS-1039)", () => {
  afterEach(async () => {
    await i18n.changeLanguage("zh");
  });

  it("groups 1.234 in a German UI", async () => {
    await act(async () => {
      await i18n.changeLanguage("de");
    });
    const { result } = renderHook(() => useFormatters());
    expect(result.current.locale).toBe("de");
    expect(result.current.number(1234)).toBe("1.234");
    expect(appLocale()).toBe("de");
    expect((1234567).toLocaleString(appLocale())).toBe("1.234.567");
  });

  it("re-formats when the language changes", async () => {
    function Count() {
      const fmt = useFormatters();
      return <span>{fmt.number(1234.5)}</span>;
    }
    await act(async () => {
      await i18n.changeLanguage("en");
    });
    render(<Count />);
    expect(screen.getByText("1,234.5")).toBeInTheDocument();
    await act(async () => {
      await i18n.changeLanguage("de");
    });
    expect(screen.getByText("1.234,5")).toBeInTheDocument();
  });
});

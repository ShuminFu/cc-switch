import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import i18n from "i18next";
import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { UniversalProviderPanel } from "@/components/universal/UniversalProviderPanel";
import { UniversalProviderFormModal } from "@/components/universal/UniversalProviderFormModal";
import { universalProvidersApi } from "@/lib/api/providers";
import { toast } from "sonner";
import en from "@/i18n/locales/en.json";
import ja from "@/i18n/locales/ja.json";
import zh from "@/i18n/locales/zh.json";
import zhTW from "@/i18n/locales/zh-TW.json";
import type { UniversalProvider, UniversalProvidersMap } from "@/types";
import { UUID_V4_RE, hideRandomUUID } from "../utils/hideRandomUUID";

// framer-motion measures layout via window.scrollTo, which jsdom does not implement.
window.scrollTo = vi.fn() as unknown as typeof window.scrollTo;

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

vi.mock("@/components/JsonEditor", () => ({ default: () => null }));

const gateway: UniversalProvider = {
  id: "gateway-1",
  name: "官方网关",
  providerType: "newapi",
  apps: { claude: true, codex: true, gemini: false },
  baseUrl: "https://gw.example.com",
  apiKey: "sk-test",
  models: { codex: { model: "gpt-5.5", reasoningEffort: "high" } },
  createdAt: 1,
};

beforeAll(() => {
  i18n.addResourceBundle("zh", "translation", zh, true, true);
  i18n.addResourceBundle("ja", "translation", ja, true, true);
});

afterEach(async () => {
  // Unmount before restoring the API spies or switching the language back:
  // the panel reloads its list when `t` changes.
  cleanup();
  vi.restoreAllMocks();
  await i18n.changeLanguage("zh");
});

afterAll(() => {
  i18n.removeResourceBundle("ja", "translation");
});

describe("localized copy names (CCS-237)", () => {
  it.each([
    ["en", en, "官方 copy"],
    ["zh", zh, "官方 副本"],
    ["zh-TW", zhTW, "官方 副本"],
    ["ja", ja, "官方 のコピー"],
  ] as const)("common.copyName in %s", (lng, bundle, expected) => {
    i18n.addResourceBundle(lng, "translation", bundle, true, true);
    expect(i18n.t("common.copyName", { lng, name: "官方" })).toBe(expected);
  });

  it("names a duplicated universal provider with the UI language's suffix", async () => {
    const getAll = vi
      .spyOn(universalProvidersApi, "getAll")
      .mockResolvedValue({ [gateway.id]: gateway });
    const upsert = vi
      .spyOn(universalProvidersApi, "upsert")
      .mockResolvedValue(true);
    const sync = vi
      .spyOn(universalProvidersApi, "sync")
      .mockResolvedValue(true);

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle(zh.universalProvider.duplicate));

    // The handler upserts, syncs, then reloads the list.
    await waitFor(() => expect(getAll).toHaveBeenCalledTimes(2));
    expect(upsert).toHaveBeenCalledTimes(1);
    const copy = upsert.mock.calls[0][0];
    expect(sync).toHaveBeenCalledWith(copy.id);
    expect(copy.name).toBe("官方网关 副本");
    expect(copy.id).not.toBe(gateway.id);
  });

  it("translates the Codex Reasoning Effort label", async () => {
    await i18n.changeLanguage("ja");
    render(
      <UniversalProviderFormModal
        isOpen
        onClose={vi.fn()}
        onSave={vi.fn()}
        editingProvider={gateway}
      />,
    );

    expect(
      screen.getByText(ja.universalProvider.reasoningEffort),
    ).toBeInTheDocument();
    expect(screen.queryByText("Reasoning Effort")).not.toBeInTheDocument();
  });
});

describe("universal providers without crypto.randomUUID (CCS-241)", () => {
  let restore: () => void;

  beforeEach(() => {
    restore = hideRandomUUID();
  });

  afterEach(() => {
    restore();
  });

  it("creates a universal provider with a generated id", () => {
    const onSave = vi.fn();
    render(
      <UniversalProviderFormModal isOpen onClose={vi.fn()} onSave={onSave} />,
    );
    const field = (id: string) => document.getElementById(id)!;
    fireEvent.change(field("name"), { target: { value: "My Gateway" } });
    fireEvent.change(field("baseUrl"), {
      target: { value: "https://gw.example.com" },
    });
    fireEvent.change(field("apiKey"), { target: { value: "sk-typed" } });

    fireEvent.click(screen.getByRole("button", { name: zh.common.add }));

    expect(onSave).toHaveBeenCalledTimes(1);
    expect(onSave.mock.calls[0][0]).toMatchObject({ name: "My Gateway" });
    expect(onSave.mock.calls[0][0].id).toMatch(UUID_V4_RE);
  });

  it("duplicates a universal provider with a generated id", async () => {
    const getAll = vi
      .spyOn(universalProvidersApi, "getAll")
      .mockResolvedValue({ [gateway.id]: gateway });
    const upsert = vi
      .spyOn(universalProvidersApi, "upsert")
      .mockResolvedValue(true);
    vi.spyOn(universalProvidersApi, "sync").mockResolvedValue(true);

    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle(zh.universalProvider.duplicate));

    await waitFor(() => expect(getAll).toHaveBeenCalledTimes(2));
    expect(upsert).toHaveBeenCalledTimes(1);
    expect(upsert.mock.calls[0][0].id).toMatch(UUID_V4_RE);
  });
});

describe("card order (CCS-231)", () => {
  const provider = (
    id: string,
    sortIndex: number | undefined,
    createdAt: number | undefined,
  ): UniversalProvider => ({
    ...gateway,
    id,
    name: `Provider ${id}`,
    sortIndex,
    createdAt,
  });

  const providers = [
    provider("late", undefined, 30),
    provider("second", 1, 50),
    provider("early", undefined, 10),
    provider("first", 0, 90),
    provider("tie-b", undefined, 20),
    provider("tie-a", undefined, 20),
  ];
  const expectedOrder = [
    "Provider first",
    "Provider second",
    "Provider early",
    "Provider tie-a",
    "Provider tie-b",
    "Provider late",
  ];

  const asMap = (list: UniversalProvider[]): UniversalProvidersMap =>
    Object.fromEntries(list.map((p) => [p.id, p]));

  const renderedNames = () =>
    screen
      .getAllByRole("heading", { level: 3 })
      .map((heading) => heading.textContent);

  it("shows the cards in sortIndex, createdAt, id order whatever order the map arrives in", async () => {
    const getAll = vi
      .spyOn(universalProvidersApi, "getAll")
      .mockResolvedValue(asMap(providers));
    const { unmount } = render(<UniversalProviderPanel />);
    await waitFor(() => expect(renderedNames()).toEqual(expectedOrder));
    unmount();

    getAll.mockResolvedValue(asMap([...providers].reverse()));
    render(<UniversalProviderPanel />);
    await waitFor(() => expect(renderedNames()).toEqual(expectedOrder));
  });
});

describe("universal provider confirm dialogs (CCS-278)", () => {
  const actions = [
    {
      action: "delete",
      openTitle: zh.common.delete,
      confirmName: zh.common.delete,
    },
    {
      action: "sync",
      openTitle: zh.universalProvider.sync,
      confirmName: zh.universalProvider.syncConfirm,
    },
  ] as const;

  const openConfirm = async (openTitle: string, confirmName: string) => {
    vi.spyOn(universalProvidersApi, "getAll").mockResolvedValue({
      [gateway.id]: gateway,
    });
    render(<UniversalProviderPanel />);
    fireEvent.click(await screen.findByTitle(openTitle));
    const dialog = screen.getByRole("dialog");
    return {
      dialog,
      confirm: within(dialog).getByRole("button", { name: confirmName }),
    };
  };

  it.each(actions)(
    "$action runs once while the confirm button is disabled and closes on success",
    async ({ action, openTitle, confirmName }) => {
      let finish!: (value: boolean) => void;
      const request = vi
        .spyOn(universalProvidersApi, action)
        .mockReturnValue(new Promise<boolean>((res) => (finish = res)));
      const { dialog, confirm } = await openConfirm(openTitle, confirmName);

      fireEvent.click(confirm);
      fireEvent.click(confirm);

      expect(request).toHaveBeenCalledTimes(1);
      expect(request).toHaveBeenCalledWith(gateway.id);
      expect(confirm).toBeDisabled();
      expect(dialog).toBeInTheDocument();

      await act(async () => {
        finish(true);
      });
      await waitFor(() =>
        expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
      );
      expect(toast.success).toHaveBeenCalledTimes(1);
    },
  );

  it.each(actions)(
    "$action keeps the dialog open with the button enabled after a failure",
    async ({ action, openTitle, confirmName }) => {
      vi.spyOn(console, "error").mockImplementation(() => {});
      const request = vi
        .spyOn(universalProvidersApi, action)
        .mockRejectedValue(new Error("backend busy"));
      const { dialog, confirm } = await openConfirm(openTitle, confirmName);

      fireEvent.click(confirm);

      await waitFor(() => expect(toast.error).toHaveBeenCalledTimes(1));
      expect(dialog).toBeInTheDocument();
      expect(confirm).toBeEnabled();
      expect(request).toHaveBeenCalledTimes(1);
    },
  );
});

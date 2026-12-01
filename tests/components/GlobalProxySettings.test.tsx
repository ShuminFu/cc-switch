import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import { GlobalProxySettings } from "@/components/settings/GlobalProxySettings";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

const mutateAsyncMock = vi.fn();
const testMutateAsyncMock = vi.fn();
const scanMutateAsyncMock = vi.fn();

vi.mock("@/hooks/useGlobalProxy", () => ({
  useGlobalProxyUrl: () => ({
    data: "http://127.0.0.1:7890",
    isLoading: false,
  }),
  useSetGlobalProxyUrl: () => ({
    mutateAsync: mutateAsyncMock,
    isPending: false,
  }),
  useTestProxy: () => ({
    mutateAsync: testMutateAsyncMock,
    isPending: false,
  }),
  useScanProxies: () => ({
    mutateAsync: scanMutateAsyncMock,
    isPending: false,
  }),
}));

describe("GlobalProxySettings", () => {
  beforeEach(() => {
    mutateAsyncMock.mockReset();
    testMutateAsyncMock.mockReset();
    scanMutateAsyncMock.mockReset();
  });

  it("renders proxy URL input with saved value", async () => {
    render(<GlobalProxySettings />);

    const urlInput = screen.getByPlaceholderText(
      "http://127.0.0.1:7890 / socks5://127.0.0.1:1080",
    );
    // URL 对象会在末尾添加斜杠
    await waitFor(() => expect(urlInput).toHaveValue("http://127.0.0.1:7890/"));
  });

  const urlInput = () =>
    screen.getByPlaceholderText(
      "http://127.0.0.1:7890 / socks5://127.0.0.1:1080",
    );
  const loaded = () =>
    waitFor(() => expect(urlInput()).toHaveValue("http://127.0.0.1:7890/"));

  it("has no Save button; commits the URL on blur (UX-08)", async () => {
    mutateAsyncMock.mockResolvedValue(undefined);
    render(<GlobalProxySettings />);
    await loaded();
    expect(screen.queryByRole("button", { name: "common.save" })).toBeNull();

    fireEvent.change(urlInput(), {
      target: { value: "http://localhost:8080" },
    });
    // not saved mid-typing: the proxy applies to every request at once
    expect(mutateAsyncMock).not.toHaveBeenCalled();
    fireEvent.blur(urlInput());

    await waitFor(() => expect(mutateAsyncMock).toHaveBeenCalledTimes(1));
    // 没有用户名时，URL 不经过 URL 对象解析，所以没有尾部斜杠
    expect(mutateAsyncMock).toHaveBeenCalledWith("http://localhost:8080");
    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(
        "common.autoSave.saved",
      ),
    );
  });

  it("does not save an unchanged URL on blur", async () => {
    render(<GlobalProxySettings />);
    await loaded();
    fireEvent.blur(urlInput());
    await Promise.resolve();
    expect(mutateAsyncMock).not.toHaveBeenCalled();
  });

  it("commits on Enter", async () => {
    mutateAsyncMock.mockResolvedValue(undefined);
    render(<GlobalProxySettings />);
    await loaded();
    fireEvent.change(urlInput(), {
      target: { value: "socks5://127.0.0.1:1080" },
    });
    fireEvent.keyDown(urlInput(), { key: "Enter" });
    await waitFor(() =>
      expect(mutateAsyncMock).toHaveBeenCalledWith("socks5://127.0.0.1:1080"),
    );
  });

  it("an invalid URL is marked and blocks the save", async () => {
    render(<GlobalProxySettings />);
    await loaded();
    fireEvent.change(urlInput(), { target: { value: "ftp://host:21" } });
    expect(urlInput()).toHaveAttribute("aria-invalid", "true");
    expect(urlInput()).toHaveAccessibleDescription(
      "settings.globalProxy.invalidUrl",
    );
    fireEvent.blur(urlInput());
    await Promise.resolve();
    expect(mutateAsyncMock).not.toHaveBeenCalled();
  });

  it("shows a failed save inline", async () => {
    mutateAsyncMock.mockRejectedValue(new Error("unreachable"));
    render(<GlobalProxySettings />);
    await loaded();
    fireEvent.change(urlInput(), {
      target: { value: "http://10.0.0.1:3128" },
    });
    fireEvent.blur(urlInput());
    await waitFor(() =>
      expect(screen.getByRole("status")).toHaveTextContent(
        "common.autoSave.failed",
      ),
    );
  });

  it("saves an edit still in the field when unmounted", async () => {
    mutateAsyncMock.mockResolvedValue(undefined);
    const { unmount } = render(<GlobalProxySettings />);
    await loaded();
    fireEvent.change(urlInput(), {
      target: { value: "http://127.0.0.1:8888" },
    });
    unmount();
    await waitFor(() =>
      expect(mutateAsyncMock).toHaveBeenCalledWith("http://127.0.0.1:8888"),
    );
  });

  it("clears proxy URL when clear button is clicked", async () => {
    render(<GlobalProxySettings />);

    const urlInput = screen.getByPlaceholderText(
      "http://127.0.0.1:7890 / socks5://127.0.0.1:1080",
    );

    // Wait for initial value to load
    await waitFor(() => expect(urlInput).toHaveValue("http://127.0.0.1:7890/"));

    // Click clear button
    const clearButton = screen.getByTitle("settings.globalProxy.clear");
    fireEvent.click(clearButton);

    expect(urlInput).toHaveValue("");
    // clearing is an explicit action: saved at once (direct connection)
    await waitFor(() => expect(mutateAsyncMock).toHaveBeenCalledWith(""));
  });
});

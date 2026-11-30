import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  HERMES_WEB_OFFLINE_ERROR,
  hermesKeys,
  invalidateHermesProviderCaches,
  useHermesLiveProviderIds,
  useHermesMemory,
  useHermesMemoryLimits,
  useHermesModelConfig,
  useOpenHermesWebUI,
  useSaveHermesMemory,
  useToggleHermesMemoryEnabled,
} from "@/hooks/useHermes";
import { createQueryWrapper } from "../utils/queryWrapper";

const hermesApi = vi.hoisted(() => ({
  getModelConfig: vi.fn(),
  getMemory: vi.fn(),
  getMemoryLimits: vi.fn(),
  setMemory: vi.fn(),
  setMemoryEnabled: vi.fn(),
  openWebUI: vi.fn(),
}));
const providersApi = vi.hoisted(() => ({
  getHermesLiveProviderIds: vi.fn(),
}));
const toastError = vi.fn();

vi.mock("@/lib/api/hermes", () => ({ hermesApi }));
vi.mock("@/lib/api/providers", () => ({ providersApi }));
vi.mock("sonner", () => ({
  toast: { error: (...args: unknown[]) => toastError(...args) },
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("useHermes hooks", () => {
  beforeEach(() => {
    Object.values(hermesApi).forEach((fn) => fn.mockReset());
    providersApi.getHermesLiveProviderIds.mockReset();
  });

  it("loads live ids, model config, memory and limits", async () => {
    providersApi.getHermesLiveProviderIds.mockResolvedValue(["p1"]);
    hermesApi.getModelConfig.mockResolvedValue({ provider: "p1" });
    hermesApi.getMemory.mockResolvedValue("# notes");
    hermesApi.getMemoryLimits.mockResolvedValue({ memoryEnabled: true });
    const { wrapper } = createQueryWrapper();

    const ids = renderHook(() => useHermesLiveProviderIds(true), { wrapper });
    const model = renderHook(() => useHermesModelConfig(true), { wrapper });
    const memory = renderHook(() => useHermesMemory("user", true), {
      wrapper,
    });
    const limits = renderHook(() => useHermesMemoryLimits(true), { wrapper });

    await waitFor(() => expect(ids.result.current.data).toEqual(["p1"]));
    await waitFor(() =>
      expect(model.result.current.data).toEqual({ provider: "p1" }),
    );
    await waitFor(() => expect(memory.result.current.data).toBe("# notes"));
    expect(hermesApi.getMemory).toHaveBeenCalledWith("user");
    await waitFor(() =>
      expect(limits.result.current.data).toEqual({ memoryEnabled: true }),
    );
  });

  it("invalidates provider caches in parallel", async () => {
    const { queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    await invalidateHermesProviderCaches(queryClient);
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: hermesKeys.liveProviderIds,
    });
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: hermesKeys.modelConfig,
    });
  });

  it("saves memory, refreshes it and toasts failures", async () => {
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useSaveHermesMemory(), { wrapper });

    hermesApi.setMemory.mockResolvedValueOnce(undefined);
    await act(() =>
      result.current.mutateAsync({ kind: "memory", content: "hello" }),
    );
    expect(hermesApi.setMemory).toHaveBeenCalledWith("memory", "hello");
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: hermesKeys.memory("memory"),
    });

    hermesApi.setMemory.mockRejectedValueOnce(new Error("disk full"));
    await act(async () => {
      await expect(
        result.current.mutateAsync({ kind: "memory", content: "x" }),
      ).rejects.toThrow();
    });
    expect(toastError).toHaveBeenCalledWith("hermes.memory.saveFailed", {
      description: "disk full",
    });
  });

  it("toggles memory and refreshes limits", async () => {
    const { wrapper, queryClient } = createQueryWrapper();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const { result } = renderHook(() => useToggleHermesMemoryEnabled(), {
      wrapper,
    });

    hermesApi.setMemoryEnabled.mockResolvedValueOnce(undefined);
    await act(() =>
      result.current.mutateAsync({ kind: "user", enabled: false }),
    );
    expect(hermesApi.setMemoryEnabled).toHaveBeenCalledWith("user", false);
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: hermesKeys.memoryLimits,
    });

    hermesApi.setMemoryEnabled.mockRejectedValueOnce("nope");
    await act(async () => {
      await expect(
        result.current.mutateAsync({ kind: "user", enabled: true }),
      ).rejects.toBe("nope");
    });
    expect(toastError).toHaveBeenCalledWith("hermes.memory.toggleFailed", {
      description: "nope",
    });
  });

  describe("useOpenHermesWebUI", () => {
    it("opens the web UI at the given path", async () => {
      hermesApi.openWebUI.mockResolvedValue(undefined);
      const { result } = renderHook(() => useOpenHermesWebUI());
      await act(() => result.current("/sessions"));
      expect(hermesApi.openWebUI).toHaveBeenCalledWith("/sessions");
      expect(toastError).not.toHaveBeenCalled();
    });

    it("calls onOffline instead of toasting when the dashboard is down", async () => {
      hermesApi.openWebUI.mockRejectedValue(HERMES_WEB_OFFLINE_ERROR);
      const onOffline = vi.fn();
      const { result } = renderHook(() => useOpenHermesWebUI(onOffline));
      await act(() => result.current());
      expect(onOffline).toHaveBeenCalledTimes(1);
      expect(toastError).not.toHaveBeenCalled();
    });

    it("toasts offline and generic failures", async () => {
      const { result } = renderHook(() => useOpenHermesWebUI());

      hermesApi.openWebUI.mockRejectedValueOnce(HERMES_WEB_OFFLINE_ERROR);
      await act(() => result.current());
      expect(toastError).toHaveBeenCalledWith("hermes.webui.offline");

      hermesApi.openWebUI.mockRejectedValueOnce(new Error("no browser"));
      await act(() => result.current());
      expect(toastError).toHaveBeenCalledWith("hermes.webui.openFailed", {
        description: "no browser",
      });
    });
  });
});

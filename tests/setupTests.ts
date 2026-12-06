import "@testing-library/jest-dom";
import { afterAll, afterEach, beforeAll, vi } from "vitest";
import { cleanup } from "@testing-library/react";
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { server } from "./msw/server";
import { resetProviderState } from "./msw/state";
import "./msw/tauriMocks";

const TAURI_ORIGIN = "http://tauri.local";

/**
 * Tauri commands invoked without a matching MSW handler since the last check.
 * Such an invoke used to reject silently and push the test down an error path
 * nobody meant to exercise, so it now fails the test instead.
 */
const unhandledTauriCommands: string[] = [];

beforeAll(async () => {
  server.listen({
    onUnhandledRequest(request, print) {
      const url = new URL(request.url);
      if (url.origin !== TAURI_ORIGIN) {
        print.warning();
        return;
      }
      const command = url.pathname.slice(1);
      unhandledTauriCommands.push(command);
      // Reject the invoke right away instead of letting it reach the network.
      throw new Error(`No MSW handler for Tauri command "${command}"`);
    },
  });
  await i18n.use(initReactI18next).init({
    lng: "zh",
    fallbackLng: "zh",
    resources: {
      zh: { translation: {} },
      en: { translation: {} },
    },
    interpolation: {
      escapeValue: false,
    },
  });
});

afterEach(() => {
  cleanup();
  resetProviderState();
  server.resetHandlers();
  vi.clearAllMocks();

  const unhandled = unhandledTauriCommands.splice(0);
  if (unhandled.length > 0) {
    throw new Error(
      `Tauri command(s) invoked without an MSW handler: ${[...new Set(unhandled)].join(", ")}. ` +
        "Add a default handler to tests/msw/handlers.ts or a test-specific one via server.use().",
    );
  }
});

afterAll(() => {
  server.close();
});

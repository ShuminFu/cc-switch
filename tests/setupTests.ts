import "@testing-library/jest-dom";
import { afterAll, afterEach, beforeAll, beforeEach, vi } from "vitest";
import { cleanup, configure } from "@testing-library/react";
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { server } from "./msw/server";
import { resetProviderState } from "./msw/state";
import {
  assertNoUnmockedIpc,
  rejectRealRequest,
  takeRealRequests,
  takeUnmockedIpc,
} from "./msw/unmockedIpc";
import { failTauriListen } from "./msw/tauriMocks";

// CCS-1103: views render with the test instance's copy (keys unless a
// test loads English), not with the real `views` feature locale.
vi.mock("@/i18n/lazyView", async () => {
  const { lazy } = await import("react");
  return { lazyView: lazy };
});

// CCS-1402: one async budget for findBy*/waitFor instead of ad-hoc timeouts.
configure({ asyncUtilTimeout: 3000 });

beforeAll(async () => {
  server.listen({ onUnhandledRequest: rejectRealRequest });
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

beforeEach(() => {
  // IPC calls a previous test left in flight are not this test's.
  takeUnmockedIpc();
});

afterEach(() => {
  cleanup();
  resetProviderState();
  server.resetHandlers();
  vi.clearAllMocks();
  failTauriListen(null);
  assertNoUnmockedIpc();
});

afterAll(() => {
  server.close();
  // A request that outlived its test still counts against the file.
  const late = takeRealRequests();
  if (late.length > 0) {
    throw new Error(`real network requests: ${late.join(", ")}`);
  }
});

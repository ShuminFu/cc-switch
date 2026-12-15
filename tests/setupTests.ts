import "@testing-library/jest-dom";
import { afterAll, afterEach, beforeAll, vi } from "vitest";
import { cleanup } from "@testing-library/react";
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import en from "@/i18n/locales/en.json";
import { server } from "./msw/server";
import { resetProviderState } from "./msw/state";
import "./msw/tauriMocks";
import { unknownDomPropName } from "./unknownDomProps";

// Every invoke that reaches MSW without a handler fails the test that made it
// (TEST-40). With `"warn"` the invoke merely rejected and components rendered
// their error branch while assertions still passed. Add a handler in
// tests/msw/handlers.ts, or a per-test override via tests/msw/invokeRecorder.ts.
const unhandledInvokes: string[] = [];

// A component prop forwarded to a DOM element (React's "does not recognize
// the `x` prop on a DOM element" warning) fails the test that rendered it
// (CCS-028), so such warnings cannot pile up in the output again.
const unknownDomProps: string[] = [];
const originalConsoleError = console.error;
console.error = (...args: unknown[]) => {
  const prop = unknownDomPropName(args);
  if (prop !== null) unknownDomProps.push(prop);
  originalConsoleError(...args);
};

beforeAll(async () => {
  server.listen({
    onUnhandledRequest(request, print) {
      const url = new URL(request.url);
      if (url.host === "tauri.local") {
        unhandledInvokes.push(url.pathname.replace(/^\//, ""));
      }
      print.warning();
    },
  });
  await i18n.use(initReactI18next).init({
    lng: "en",
    fallbackLng: "en",
    // Real English strings (TEST-13): tests assert what users see, and a
    // key that disappears from en.json renders as the raw key and fails.
    resources: {
      en: { translation: en },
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
  const unknownProps = unknownDomProps.splice(0);
  if (unknownProps.length > 0) {
    throw new Error(
      `Unknown DOM prop(s) forwarded to an element: ${[...new Set(unknownProps)].join(", ")}. ` +
        "Destructure them out before spreading props onto a DOM element.",
    );
  }
  const unhandled = unhandledInvokes.splice(0);
  if (unhandled.length > 0) {
    throw new Error(
      `Unmocked Tauri invoke(s): ${[...new Set(unhandled)].join(", ")}. ` +
        "Add a handler in tests/msw/handlers.ts or mock it in the test.",
    );
  }
});

afterAll(() => {
  server.close();
});

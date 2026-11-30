import { describe, expect, it } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import type { ReactNode } from "react";
import { RollbackSettings } from "@/components/settings/extensions/RollbackSettings";
import { server } from "../msw/server";

const wrap = (ui: ReactNode) =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      {ui}
    </QueryClientProvider>,
  );

const info = {
  version: "3.16.2",
  createdAt: 1_700_000_000_000,
  schemaVersion: 23,
  currentSchemaVersion: 23,
  compatible: true,
};

describe("PL-10 rollback", () => {
  it("rolls back after confirmation", async () => {
    let calls = 0;
    server.use(
      http.post("http://tauri.local/get_rollback_info", () =>
        HttpResponse.json(info),
      ),
      http.post("http://tauri.local/rollback_to_previous_version", () => {
        calls += 1;
        return HttpResponse.json(true);
      }),
    );
    wrap(<RollbackSettings />);
    fireEvent.click(
      await screen.findByRole("button", {
        name: "settings.extensions.rollback.button",
      }),
    );
    fireEvent.click(await screen.findByRole("button", { name: /confirm/i }));
    await waitFor(() => expect(calls).toBe(1));
  });

  it("explains why a newer database blocks the rollback", async () => {
    server.use(
      http.post("http://tauri.local/get_rollback_info", () =>
        HttpResponse.json({
          ...info,
          currentSchemaVersion: 24,
          compatible: false,
        }),
      ),
    );
    wrap(<RollbackSettings />);
    expect(
      await screen.findByText("settings.extensions.rollback.incompatible"),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "settings.extensions.rollback.button",
      }),
    ).toBeDisabled();
  });

  it("says when no previous version is kept", async () => {
    server.use(
      http.post("http://tauri.local/get_rollback_info", () =>
        HttpResponse.json(null),
      ),
    );
    wrap(<RollbackSettings />);
    expect(
      await screen.findByText("settings.extensions.rollback.none"),
    ).toBeInTheDocument();
  });
});

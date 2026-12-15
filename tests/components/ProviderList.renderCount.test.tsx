import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ProviderList } from "@/components/providers/ProviderList";
import type { Provider } from "@/types";
import { server } from "../msw/server";
import { TAURI_ENDPOINT } from "../msw/unhandledInvokes";
import { createTestQueryClient } from "../utils/testQueryClient";

/**
 * CCS-292: typing in the provider search re-renders the list, not the cards
 * whose props did not change. Real dnd-kit and drag-sort hook; the card only
 * counts its renders.
 */

const cardRenders = new Map<string, number>();

vi.mock("@/components/providers/ProviderCard", () => ({
  ProviderCard: ({ provider }: { provider: Provider }) => {
    cardRenders.set(provider.id, (cardRenders.get(provider.id) ?? 0) + 1);
    return <div data-testid={`card-${provider.id}`}>{provider.name}</div>;
  },
}));

const providers: Record<string, Provider> = Object.fromEntries(
  [
    ["alpha", "Alpha Provider"],
    ["beta", "Beta Provider"],
    ["gamma", "Gamma Relay"],
  ].map(([id, name], index) => [
    id,
    { id, name, settingsConfig: {}, sortIndex: index } satisfies Provider,
  ]),
);

beforeEach(() => {
  cardRenders.clear();
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_auto_failover_enabled`, () =>
      HttpResponse.json(false),
    ),
  );
});

const settle = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });

describe("ProviderList search renders (CCS-292)", () => {
  it("does not re-render cards whose props did not change while typing", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <ProviderList
          providers={providers}
          currentProviderId="alpha"
          appId="claude"
          onSwitch={vi.fn()}
          onEdit={vi.fn()}
          onDelete={vi.fn()}
          onDuplicate={vi.fn()}
          onOpenWebsite={vi.fn()}
        />
      </QueryClientProvider>,
    );
    await settle();
    const before = new Map(cardRenders);
    expect([...before.keys()].sort()).toEqual(["alpha", "beta", "gamma"]);

    fireEvent.keyDown(window, { key: "f", ctrlKey: true });
    const search = await screen.findByRole("textbox");
    for (const value of ["p", "pr", "pro", "provider"]) {
      fireEvent.change(search, { target: { value } });
      await settle();
    }

    expect(screen.queryByTestId("card-gamma")).not.toBeInTheDocument();
    expect(cardRenders.get("alpha")).toBe(before.get("alpha"));
    expect(cardRenders.get("beta")).toBe(before.get("beta"));
  });
});

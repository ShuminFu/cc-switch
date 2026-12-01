/**
 * CCS-1204: one settings section lists the keys trusted for team bundles and
 * for preset packs; removing a key calls the store once (it is revoked for
 * both purposes).
 */
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import type { TrustedSigningKey } from "@/lib/api/trust";
import { TrustedKeysSection } from "@/components/settings/TrustedKeysSection";
import { createTestQueryClient } from "../utils/testQueryClient";
import { useEnLocale } from "../utils/enLocale";

let keys: TrustedSigningKey[] = [
  {
    name: "CC Switch",
    keyId: "C8028C9A573928E3",
    publicKey: "x",
    purposes: ["pack"],
    builtin: true,
  },
  {
    name: "Team lead",
    keyId: "0123456789ABCDEF",
    publicKey: "y",
    purposes: ["bundle", "pack"],
    builtin: false,
  },
  {
    name: "Relay vendor",
    keyId: "FEDCBA9876543210",
    publicKey: "z",
    purposes: ["pack"],
    builtin: false,
  },
];

const remove = vi.fn(async (keyId: string) => {
  keys = keys.filter((k) => k.keyId !== keyId);
  return true;
});

vi.mock("@/lib/api/trust", () => ({
  trustApi: {
    list: vi.fn(async () => keys),
    add: vi.fn(async () => keys),
    remove: (keyId: string) => remove(keyId),
  },
}));

describe("TrustedKeysSection (CCS-1204)", () => {
  useEnLocale(["trustedKeys"]);

  it("lists bundle and pack keys in one section and revokes a key for both", async () => {
    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <TrustedKeysSection />
      </QueryClientProvider>,
    );
    const rows = await screen.findAllByTestId("trusted-key");
    expect(rows).toHaveLength(3);
    expect(rows[1]).toHaveTextContent("Team bundles");
    expect(rows[1]).toHaveTextContent("Preset packs");
    expect(rows[0]).toHaveTextContent("Built-in");
    // The built-in key cannot be removed.
    expect(
      screen.queryByRole("button", { name: "Remove CC Switch" }),
    ).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Remove Team lead" }));
    await waitFor(() =>
      expect(remove).toHaveBeenCalledWith("0123456789ABCDEF"),
    );
    await waitFor(() =>
      expect(screen.getAllByTestId("trusted-key")).toHaveLength(2),
    );
    expect(screen.queryByText("Team lead")).toBeNull();
  });
});

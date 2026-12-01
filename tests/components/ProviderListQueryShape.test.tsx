import { useState } from "react";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import { useProvidersQuery } from "@/lib/query/queries";
import { TeamBundlesSection } from "@/components/settings/TeamBundlesSection";
import { createTestQueryClient } from "../utils/testQueryClient";
import { server } from "../msw/server";

/** Reads the main provider list the way the provider view does. */
function MainList() {
  const { data } = useProvidersQuery("claude");
  return (
    <div data-testid="main-list">
      <span data-testid="current">{data?.currentProviderId ?? "none"}</span>
      {Object.values(data?.providers ?? {}).map((p) => (
        <span key={p.id}>{p.name}</span>
      ))}
    </div>
  );
}

function Harness({ bundlesFirst }: { bundlesFirst: boolean }) {
  const [showOther, setShowOther] = useState(false);
  const first = bundlesFirst ? <TeamBundlesSection /> : <MainList />;
  const second = bundlesFirst ? <MainList /> : <TeamBundlesSection />;
  return (
    <>
      {first}
      <button onClick={() => setShowOther(true)}>open</button>
      {showOther && second}
    </>
  );
}

const expectMainList = async () => {
  const main = await screen.findByTestId("main-list");
  await waitFor(() => {
    expect(within(main).getByText("Claude Default")).toBeInTheDocument();
    expect(within(main).getByText("Claude Custom")).toBeInTheDocument();
    expect(within(main).getByTestId("current")).toHaveTextContent("claude-1");
  });
};

const expectBundleChecklist = async () => {
  await screen.findByRole("textbox", { name: "teamBundles.name" });
  const labels = screen
    .getAllByText(/Claude (Default|Custom)/)
    .filter((el) => el.tagName === "LABEL");
  expect(labels.map((l) => l.textContent)).toEqual(
    expect.arrayContaining([
      expect.stringContaining("Claude Default"),
      expect.stringContaining("Claude Custom"),
    ]),
  );
};

describe("one result shape per provider-list key (CCS-904)", () => {
  it.each([
    ["the provider list, then team bundles", false],
    ["team bundles, then the provider list", true],
  ])("%s for the same app share the cache", async (_label, bundlesFirst) => {
    // With a signing key the export checklist is shown.
    server.use(
      http.post("http://tauri.local/get_bundle_signing_key", () =>
        HttpResponse.json({ publicKey: "pk", keyId: "ABCD" }),
      ),
    );
    const client = createTestQueryClient();
    render(
      <QueryClientProvider client={client}>
        <Harness bundlesFirst={bundlesFirst} />
      </QueryClientProvider>,
    );

    if (!bundlesFirst) await expectMainList();
    fireEvent.click(screen.getByRole("button", { name: "open" }));
    await expectMainList();
    await waitFor(() => expectBundleChecklist());
  });
});

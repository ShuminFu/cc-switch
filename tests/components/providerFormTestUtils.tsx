import { render, screen, waitFor, fireEvent } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps } from "react";
import { expect, vi } from "vitest";
import {
  ProviderForm,
  type ProviderFormValues,
} from "@/components/providers/forms/ProviderForm";
import type { AppId } from "@/lib/api";
import { setSettings } from "../msw/state";
import { createTestQueryClient } from "../utils/testQueryClient";

export type ProviderFormInitialData = ComponentProps<
  typeof ProviderForm
>["initialData"];

/** Render a ProviderForm for characterization tests (REF-10/11). */
export function renderProviderForm(
  appId: AppId,
  initialData?: ProviderFormInitialData,
  options: { providerId?: string } = {},
) {
  // Skip the one-time "common config" notice dialog.
  setSettings({ commonConfigConfirmed: true });
  const onSubmit = vi.fn<(values: ProviderFormValues) => void>();
  const queryClient = createTestQueryClient();
  const providerId =
    options.providerId ?? (initialData ? `${appId}-1` : undefined);
  const view = render(
    <QueryClientProvider client={queryClient}>
      <ProviderForm
        appId={appId}
        providerId={providerId}
        submitLabel="保存"
        onSubmit={onSubmit}
        onCancel={vi.fn()}
        initialData={initialData}
      />
    </QueryClientProvider>,
  );
  const rerender = (
    nextInitialData: ProviderFormInitialData,
    nextProviderId?: string,
  ) =>
    view.rerender(
      <QueryClientProvider client={queryClient}>
        <ProviderForm
          appId={appId}
          providerId={nextProviderId}
          submitLabel="保存"
          onSubmit={onSubmit}
          onCancel={vi.fn()}
          initialData={nextInitialData}
        />
      </QueryClientProvider>,
    );
  return { onSubmit, rerender };
}

export function clickSave() {
  fireEvent.click(screen.getByRole("button", { name: "保存" }));
}

/** Submit and return the single payload passed to onSubmit. */
export async function submitAndGetPayload(
  onSubmit: ReturnType<typeof renderProviderForm>["onSubmit"],
): Promise<ProviderFormValues> {
  clickSave();
  await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  return onSubmit.mock.calls[0][0];
}

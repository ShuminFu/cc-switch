import { MutationCache, type Mutation } from "@tanstack/react-query";
import i18next from "i18next";
import { toast } from "sonner";
import { backendErrorText } from "@/utils/errorUtils";

/**
 * Global mutation error policy (CCS-615).
 *
 * Every failed mutation is reported as a toast: the localized text of a
 * known `AppError` code (CCS-129), else the backend message. A mutation
 * whose own `onError` — or every caller — already shows the failure sets
 * `meta: { silent: true }` so the user does not get the message twice.
 */
declare module "@tanstack/react-query" {
  interface Register {
    mutationMeta: {
      /** The failure is already shown by the mutation or its callers. */
      silent?: boolean;
      /** i18n key of a toast title giving the failure context. */
      errorTitleKey?: string;
    };
  }
}

/** Meta of a mutation that reports its own failures. */
export const SILENT_MUTATION = { silent: true } as const;

type AnyMutation = Mutation<unknown, unknown, unknown, unknown>;

export function reportMutationError(error: unknown, mutation: AnyMutation) {
  const meta = mutation.options.meta;
  if (meta?.silent) return;
  const t = i18next.t.bind(i18next);
  const text = backendErrorText(error, t) || t("common.unknown");
  if (meta?.errorTitleKey) {
    toast.error(t(meta.errorTitleKey), { description: text });
  } else {
    toast.error(text);
  }
}

export function createMutationCache() {
  return new MutationCache({
    onError: (error, _variables, _context, mutation) =>
      reportMutationError(error, mutation as AnyMutation),
  });
}

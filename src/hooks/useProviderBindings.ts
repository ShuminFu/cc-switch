/**
 * Project bindings of one provider (CCS-1020): the delete confirmation
 * lists them, since deleting the provider removes them together with the
 * keys they wrote into the projects.
 */
import { useQuery } from "@tanstack/react-query";
import type { TFunction } from "i18next";
import { providersApi, type AppId } from "@/lib/api";
import type { ProjectBinding } from "@/lib/api/providers";
import { queryKeys } from "@/lib/query/keys";

/** Bindings of `providerId` for `app`; none (and no query) without an id. */
export function useProviderBindings(
  app: AppId,
  providerId: string | undefined,
): ProjectBinding[] {
  const { data } = useQuery({
    queryKey: queryKeys.projectBindings,
    queryFn: () => providersApi.listProjectBindings(),
    enabled: Boolean(providerId),
  });
  if (!providerId) return [];
  return (data ?? []).filter(
    (binding) => binding.app === app && binding.providerId === providerId,
  );
}

/** The confirmation text of deleting a provider with `bindings`. */
export function bindingsDeleteNote(
  bindings: ProjectBinding[],
  t: TFunction,
): string {
  if (bindings.length === 0) return "";
  return `\n\n${t("confirm.deleteProviderBindings", {
    n: bindings.length,
    paths: bindings.map((b) => b.path).join("\n"),
  })}`;
}

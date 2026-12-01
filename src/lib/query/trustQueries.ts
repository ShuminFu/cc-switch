/** Query of the shared trust store (CCS-1204); kept out of the entry graph. */
import { queryOptions } from "@tanstack/react-query";
import { trustApi } from "@/lib/api/trust";
import { queryKeys } from "./keys";

export const trustedKeysOptions = () =>
  queryOptions({
    queryKey: queryKeys.trustedKeys,
    queryFn: () => trustApi.list(),
  });

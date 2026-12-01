/** Queries of the full backup section (CCS-1318); kept out of the entry graph. */
import { queryOptions } from "@tanstack/react-query";
import { fullBackupApi } from "@/lib/api/fullBackup";
import { queryKeys } from "./keys";

export const unresolvedKeyRefsOptions = () =>
  queryOptions({
    queryKey: queryKeys.unresolvedKeyRefs,
    queryFn: () => fullBackupApi.unresolvedKeys(),
  });

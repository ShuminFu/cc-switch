/** Query options of the operation dry run (CCS-1303). */
import { queryOptions } from "@tanstack/react-query";
import { providersApi } from "@/lib/api";
import type { PreviewOp } from "@/lib/api/providers";
import { queryKeys } from "./keys";

/**
 * What `op` would write, never cached: the files and rows can change at
 * any time, and a stale preview would show the wrong diff.
 */
export const operationPreviewOptions = (op: PreviewOp, reveal = false) =>
  queryOptions({
    queryKey: queryKeys.operationPreview(op, reveal),
    queryFn: () => providersApi.previewOperation(op, reveal),
    gcTime: 0,
    staleTime: 0,
    retry: false,
  });

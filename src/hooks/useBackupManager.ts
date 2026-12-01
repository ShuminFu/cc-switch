import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAppMutation } from "@/lib/query/useAppMutation";
import { backupsApi } from "@/lib/api";
import { queryKeys } from "@/lib/query/keys";
import { invalidateAfterDataReplace } from "@/lib/query/invalidation";
import { SILENT_MUTATION } from "@/lib/query/mutationErrors";

export function useBackupManager() {
  const queryClient = useQueryClient();

  const {
    data: backups = [],
    isLoading,
    refetch,
  } = useQuery({
    queryKey: queryKeys.dbBackups,
    queryFn: () => backupsApi.listDbBackups(),
  });

  const createMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: () => backupsApi.createDbBackup(),
    onSuccess: () => refetch(),
  });

  const restoreMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: (filename: string) => backupsApi.restoreDbBackup(filename),
    onSuccess: async () => {
      // Everything backed by the restored database (CCS-1037).
      await invalidateAfterDataReplace(queryClient);
      // Refetch backup list
      await refetch();
    },
  });

  const renameMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: ({
      oldFilename,
      newName,
    }: {
      oldFilename: string;
      newName: string;
    }) => backupsApi.renameDbBackup(oldFilename, newName),
    onSuccess: () => refetch(),
  });

  const deleteMutation = useAppMutation({
    meta: SILENT_MUTATION,
    mutationFn: (filename: string) => backupsApi.deleteDbBackup(filename),
    onSuccess: () => refetch(),
  });

  return {
    backups,
    isLoading,
    create: createMutation.mutateAsync,
    isCreating: createMutation.isPending,
    restore: restoreMutation.mutateAsync,
    isRestoring: restoreMutation.isPending,
    rename: renameMutation.mutateAsync,
    isRenaming: renameMutation.isPending,
    remove: deleteMutation.mutateAsync,
    isDeleting: deleteMutation.isPending,
  };
}

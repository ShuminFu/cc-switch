import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";

interface ProviderBulkActionsProps {
  /** Selected providers, in list order. */
  selected: Provider[];
  isBulkBusy: boolean;
  /** False for the provider in use and read-only entries (never bulk-deleted). */
  isBulkDeletable: (provider: Provider) => boolean;
  /** Absent: the list offers no bulk delete. */
  onBulkDelete?: (providers: Provider[]) => void;
  /** Failover queue bulk actions, shown only while failover mode is on. */
  failover?: {
    isInQueue: (providerId: string) => boolean;
    run: (providerIds: string[], enabled: boolean) => Promise<unknown>;
  };
  /** Called after an action ran (clears the selection). */
  onDone: () => void;
}

/**
 * UX-07: bulk actions of the provider list — add to / remove from the
 * failover queue, and delete through the undoable-delete flow. The provider
 * in use is always skipped by delete, and the confirmation says so.
 */
export function ProviderBulkActions({
  selected,
  isBulkBusy,
  isBulkDeletable,
  onBulkDelete,
  failover,
  onDone,
}: ProviderBulkActionsProps) {
  const { t } = useTranslation();
  const [confirmOpen, setConfirmOpen] = useState(false);
  const deletable = selected.filter(isBulkDeletable);
  const skipped = selected.length - deletable.length;

  const notInQueue = failover
    ? selected.filter((p) => !failover.isInQueue(p.id)).map((p) => p.id)
    : [];
  const inQueue = failover
    ? selected.filter((p) => failover.isInQueue(p.id)).map((p) => p.id)
    : [];

  const runFailover = async (ids: string[], enabled: boolean) => {
    if (!failover) return;
    await failover.run(ids, enabled);
    onDone();
  };

  return (
    <>
      {failover && (
        <>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 text-xs"
            disabled={isBulkBusy || notInQueue.length === 0}
            onClick={() => void runFailover(notInQueue, true)}
          >
            {t("provider.bulk.addToFailover")}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 text-xs"
            disabled={isBulkBusy || inQueue.length === 0}
            onClick={() => void runFailover(inQueue, false)}
          >
            {t("provider.bulk.removeFromFailover")}
          </Button>
        </>
      )}
      {onBulkDelete && (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-7 text-xs text-destructive"
          disabled={isBulkBusy || deletable.length === 0}
          title={
            deletable.length === 0 ? t("provider.bulk.nothingDeletable") : ""
          }
          onClick={() => setConfirmOpen(true)}
        >
          {t("list.deleteSelected")}
        </Button>
      )}
      {onBulkDelete && (
        <ConfirmDialog
          isOpen={confirmOpen}
          title={t("provider.bulk.deleteTitle")}
          message={
            skipped > 0
              ? `${t("provider.bulk.deleteMessage", { count: deletable.length })} ${t("provider.bulk.deleteSkipped", { count: skipped })}`
              : t("provider.bulk.deleteMessage", { count: deletable.length })
          }
          onConfirm={() => {
            setConfirmOpen(false);
            onBulkDelete(deletable);
            onDone();
          }}
          onCancel={() => setConfirmOpen(false)}
        />
      )}
    </>
  );
}

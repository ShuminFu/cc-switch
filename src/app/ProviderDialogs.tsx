import { lazy, Suspense } from "react";
import { useTranslation } from "react-i18next";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import type { useProviderActions } from "@/hooks/useProviderActions";
import { useLastValidValue } from "@/hooks/useLastValidValue";
import { AddProviderDialog } from "@/components/providers/AddProviderDialog";
import { EditProviderDialog } from "@/components/providers/EditProviderDialog";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import type { ProviderConfirmAction } from "./useProviderListActions";

// 用量脚本弹窗较重（含编辑器），按需加载（PERF-01）
const UsageScriptModal = lazy(() => import("@/components/UsageScriptModal"));

type ProviderActions = ReturnType<typeof useProviderActions>;

interface ProviderDialogsProps {
  appId: AppId;
  isProxyTakeover: boolean;
  addOpen: boolean;
  onAddOpenChange: (open: boolean) => void;
  addProvider: ProviderActions["addProvider"];
  editingProvider: Provider | null;
  onEditClose: () => void;
  updateProvider: ProviderActions["updateProvider"];
  usageProvider: Provider | null;
  onUsageClose: () => void;
  saveUsageScript: ProviderActions["saveUsageScript"];
  confirmAction: ProviderConfirmAction | null;
  onConfirm: () => void;
  onConfirmCancel: () => void;
}

/**
 * 供应商相关弹窗：新增、编辑、用量脚本、删除 / 移除确认（REF-20：自 App.tsx 拆出）。
 * 编辑与用量弹窗在关闭动画期间保留最后一个供应商（`useLastValidValue`）。
 */
export function ProviderDialogs({
  appId,
  isProxyTakeover,
  addOpen,
  onAddOpenChange,
  addProvider,
  editingProvider,
  onEditClose,
  updateProvider,
  usageProvider,
  onUsageClose,
  saveUsageScript,
  confirmAction,
  onConfirm,
  onConfirmCancel,
}: ProviderDialogsProps) {
  const { t } = useTranslation();
  const lastEditing = useLastValidValue(editingProvider);
  const lastUsage = useLastValidValue(usageProvider);
  const isRemove = confirmAction?.action === "remove";

  return (
    <>
      <AddProviderDialog
        open={addOpen}
        onOpenChange={onAddOpenChange}
        appId={appId}
        onSubmit={addProvider}
      />

      <EditProviderDialog
        open={Boolean(editingProvider)}
        provider={lastEditing}
        onOpenChange={(open) => {
          if (!open) onEditClose();
        }}
        onSubmit={async ({ provider, originalId }) => {
          await updateProvider(provider, originalId);
          onEditClose();
        }}
        appId={appId}
        isProxyTakeover={isProxyTakeover}
      />

      {lastUsage && (
        <Suspense fallback={null}>
          <UsageScriptModal
            key={lastUsage.id}
            provider={lastUsage}
            appId={appId}
            isOpen={Boolean(usageProvider)}
            onClose={onUsageClose}
            onSave={(script) => {
              if (usageProvider) {
                void saveUsageScript(usageProvider, script);
              }
            }}
          />
        </Suspense>
      )}

      <ConfirmDialog
        isOpen={Boolean(confirmAction)}
        title={
          isRemove ? t("confirm.removeProvider") : t("confirm.deleteProvider")
        }
        message={
          confirmAction
            ? t(
                isRemove
                  ? "confirm.removeProviderMessage"
                  : "confirm.deleteProviderMessage",
                { name: confirmAction.provider.name },
              )
            : ""
        }
        onConfirm={onConfirm}
        onCancel={onConfirmCancel}
      />
    </>
  );
}

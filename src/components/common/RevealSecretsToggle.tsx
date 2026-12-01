/**
 * "Reveal secrets" toggle of the switch preview and history diff (CCS-907).
 * Keys are masked by the backend; revealing refetches with `reveal: true`
 * after a confirmation. Copy lives in the `lifecycle` feature locale.
 */
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Eye, EyeOff } from "lucide-react";
import { Button } from "@/components/ui/button";
import { ConfirmDialog } from "@/components/ConfirmDialog";

interface RevealSecretsToggleProps {
  revealed: boolean;
  onChange: (revealed: boolean) => void;
  disabled?: boolean;
}

export function RevealSecretsToggle({
  revealed,
  onChange,
  disabled,
}: RevealSecretsToggleProps) {
  const { t } = useTranslation();
  const [confirming, setConfirming] = useState(false);

  return (
    <>
      <Button
        type="button"
        size="sm"
        variant="ghost"
        disabled={disabled}
        aria-pressed={revealed}
        onClick={() => (revealed ? onChange(false) : setConfirming(true))}
      >
        {revealed ? (
          <EyeOff className="mr-1 h-3.5 w-3.5" />
        ) : (
          <Eye className="mr-1 h-3.5 w-3.5" />
        )}
        {t(revealed ? "secretReveal.hide" : "secretReveal.reveal")}
      </Button>
      <ConfirmDialog
        isOpen={confirming}
        variant="info"
        zIndex="top"
        title={t("secretReveal.confirmTitle")}
        message={t("secretReveal.confirmMessage")}
        confirmText={t("secretReveal.confirm")}
        onConfirm={() => {
          setConfirming(false);
          onChange(true);
        }}
        onCancel={() => setConfirming(false)}
      />
    </>
  );
}

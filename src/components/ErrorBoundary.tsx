import { Component, type ErrorInfo, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { AlertTriangle } from "lucide-react";
import { getVersion } from "@tauri-apps/api/app";
import { Button } from "@/components/ui/button";
import { buildDiagnostics } from "@/lib/diagnostics";
import { copyText } from "@/lib/clipboard";
import { logError } from "@/lib/log";

/**
 * Error boundary (CCS-526). `scope="app"` wraps the whole window and offers a
 * full reload; `scope="view"` wraps one page in `AppViewRouter` so a render
 * error there leaves the header/navigation usable and can be retried in place.
 */
interface ErrorBoundaryProps {
  scope: "app" | "view";
  /** Shown in diagnostics, e.g. the view name. */
  name?: string;
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: unknown;
  componentStack?: string;
}

export class ErrorBoundary extends Component<
  ErrorBoundaryProps,
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    return { error: error ?? new Error("Unknown render error") };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    logError(
      `[ErrorBoundary:${this.props.scope}${this.props.name ? `:${this.props.name}` : ""}]`,
      error,
    );
    this.setState({ componentStack: info.componentStack ?? undefined });
  }

  private reset = () => {
    this.setState({ error: null, componentStack: undefined });
  };

  render() {
    if (this.state.error === null) return this.props.children;
    return (
      <ErrorFallback
        scope={this.props.scope}
        name={this.props.name}
        error={this.state.error}
        componentStack={this.state.componentStack}
        onReset={this.reset}
      />
    );
  }
}

async function readAppVersion(): Promise<string | undefined> {
  try {
    return await getVersion();
  } catch {
    return undefined;
  }
}

function ErrorFallback({
  scope,
  name,
  error,
  componentStack,
  onReset,
}: {
  scope: "app" | "view";
  name?: string;
  error: unknown;
  componentStack?: string;
  onReset: () => void;
}) {
  const { t } = useTranslation();
  const message = error instanceof Error ? error.message : String(error);

  const copyDiagnostics = async () => {
    const text = buildDiagnostics({
      error,
      scope: name ? `${scope}:${name}` : scope,
      appVersion: await readAppVersion(),
      componentStack,
    });
    try {
      await copyText(text);
      toast.success(t("errorBoundary.copied"));
    } catch (e) {
      logError("Failed to copy diagnostics", e);
      toast.error(t("errorBoundary.copyFailed"));
    }
  };

  return (
    <div
      role="alert"
      className={
        scope === "app"
          ? "flex h-screen flex-col items-center justify-center gap-4 bg-background p-8 text-center text-foreground"
          : "flex flex-1 flex-col items-center justify-center gap-4 p-8 text-center"
      }
    >
      <AlertTriangle className="h-10 w-10 text-amber-500" aria-hidden />
      <div className="space-y-1">
        <h2 className="text-lg font-semibold">
          {scope === "app"
            ? t("errorBoundary.appTitle")
            : t("errorBoundary.viewTitle")}
        </h2>
        <p className="max-w-lg break-words text-sm text-muted-foreground">
          {message}
        </p>
      </div>
      <div className="flex gap-2">
        <Button
          onClick={() =>
            scope === "app" ? window.location.reload() : onReset()
          }
        >
          {scope === "app"
            ? t("errorBoundary.reloadApp")
            : t("errorBoundary.reloadView")}
        </Button>
        <Button variant="outline" onClick={() => void copyDiagnostics()}>
          {t("errorBoundary.copyDiagnostics")}
        </Button>
      </div>
    </div>
  );
}

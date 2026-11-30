// DX-09: the app's toast API. Same as sonner's `toast`, except that error
// toasts show the backend error code (with a manual link and a copy button)
// when the error they display carries one. Import `toast` from here, not
// from "sonner" (enforced by eslint).
import { isValidElement, type ReactNode } from "react";
import { toast as sonnerToast, type ExternalToast } from "sonner";
import { ErrorToastDetails } from "@/components/ErrorToastDetails";
import { getErrorCode } from "@/lib/tauri";
import { takeRecentErrorCode } from "@/lib/errors/errorCodes";

export interface ErrorToastOptions extends ExternalToast {
  /** The error being reported; its code is shown when it has one. */
  error?: unknown;
}

const textOf = (node: ReactNode | (() => ReactNode)): string => {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textOf).join(" ");
  if (isValidElement(node)) {
    return textOf((node.props as { children?: ReactNode }).children);
  }
  return "";
};

function error(message: ReactNode, data?: ErrorToastOptions) {
  const { error: source, ...rest } = data ?? {};
  const shown = `${textOf(message)}\n${textOf(rest.description)}`;
  const code =
    (source !== undefined ? getErrorCode(source) : undefined) ??
    takeRecentErrorCode(shown);
  if (!code) {
    // Unchanged call (keeps the exact arguments callers and tests expect).
    return data === undefined
      ? sonnerToast.error(message)
      : sonnerToast.error(message, rest);
  }
  const description =
    typeof rest.description === "function"
      ? rest.description()
      : rest.description;
  return sonnerToast.error(message, {
    // Room to read the code / click the link.
    duration: Math.max(rest.duration ?? 0, 6000),
    ...rest,
    description: (
      <ErrorToastDetails
        code={code}
        message={shown.trim()}
        description={description}
      />
    ),
  });
}

type SonnerToast = typeof sonnerToast;

type AppToast = Omit<SonnerToast, "error"> & {
  (...args: Parameters<SonnerToast>): ReturnType<SonnerToast>;
  error: typeof error;
};

// A live proxy (not a copy) so every other method is sonner's own, including
// when tests mock or spy on sonner after this module was loaded.
export const toast = new Proxy(
  (...args: Parameters<SonnerToast>) => sonnerToast(...args),
  {
    get(_target, prop) {
      if (prop === "error") return error;
      return Reflect.get(sonnerToast, prop);
    },
  },
) as AppToast;

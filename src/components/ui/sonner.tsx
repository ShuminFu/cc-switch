import { Toaster as SonnerToaster } from "sonner";
import { useTheme } from "@/components/theme-provider";
import { useDisplayPrefs } from "@/components/DisplayPrefsProvider";
import { cn } from "@/lib/utils";

export function Toaster() {
  const { theme } = useTheme();
  // AX-01: toasts appear and leave without sliding when motion is reduced.
  const { reducedMotion } = useDisplayPrefs();

  // 将应用主题映射到 Sonner 的主题
  // 如果是 "system"，Sonner 会自己处理
  const sonnerTheme = theme === "system" ? "system" : theme;

  return (
    <SonnerToaster
      position="top-center"
      richColors
      theme={sonnerTheme}
      toastOptions={{
        duration: 2000,
        classNames: {
          toast: cn(
            "group rounded-md border bg-background text-foreground shadow-lg",
            reducedMotion && "!transition-none !animate-none",
          ),
          title: "text-sm font-semibold",
          description: "text-sm text-muted-foreground",
          closeButton:
            "absolute right-2 top-2 rounded-full p-1 text-muted-foreground transition-colors hover:bg-muted hover:text-foreground",
          actionButton:
            "rounded-md bg-primary px-3 py-1 text-xs font-medium text-primary-foreground transition-colors hover:bg-primary/90",
        },
      }}
    />
  );
}

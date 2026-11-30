// DX-03: global decorator for every Ladle story.
//
// - Mocks Tauri IPC: every command resolves to `null` unless a story sets an
//   answer with `setMockCommand` (./mockIpc.ts), so components that query the backend
//   render their empty/loading state instead of throwing.
// - Wraps stories in the same providers as src/main.tsx (react-query, theme,
//   i18n, toaster).
import type { GlobalProvider } from "@ladle/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";
import "../src/index.css";
import "@/i18n";
import { ThemeProvider } from "@/components/theme-provider";
import { Toaster } from "@/components/ui/sonner";
import "./mockIpc";

export const Provider: GlobalProvider = ({ children }) => {
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: { queries: { retry: false, staleTime: Infinity } },
      }),
  );
  return (
    <QueryClientProvider client={client}>
      <ThemeProvider defaultTheme="light" storageKey="ladle-theme">
        <div className="min-h-screen bg-background p-6 text-foreground">
          {children}
        </div>
        <Toaster />
      </ThemeProvider>
    </QueryClientProvider>
  );
};

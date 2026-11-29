import { createContext, useContext, useEffect, useId } from "react";

/**
 * Unsaved-changes guard (CCS-123).
 *
 * `FullScreenPanel` provides a registry; any form rendered inside it can call
 * `useDirtyGuard(isDirty)` to report whether it has unsaved changes. When the
 * user tries to close the panel (back button / Escape) while any registered
 * form is dirty, the panel asks for confirmation before closing.
 */
export interface DirtyGuardRegistry {
  setDirty: (id: string, dirty: boolean) => void;
}

export const DirtyGuardContext = createContext<DirtyGuardRegistry | null>(null);

export function useDirtyGuard(isDirty: boolean): void {
  const registry = useContext(DirtyGuardContext);
  const id = useId();

  useEffect(() => {
    if (!registry) return;
    registry.setDirty(id, isDirty);
  }, [registry, id, isDirty]);

  useEffect(() => {
    if (!registry) return;
    return () => registry.setDirty(id, false);
  }, [registry, id]);
}

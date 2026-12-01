import { commands } from "@/types/generated/commands";
import type { PinMode } from "@/types/generated/PinMode";
import type { PinOutcome } from "@/types/generated/PinOutcome";
import type { ProjectPin } from "@/types/generated/ProjectPin";

export type { PinMode, PinOutcome, ProjectPin };

/** AG-01: pin a provider per project without switching the global config. */
export const projectPinsApi = {
  list: (projectDir: string) => commands.listProjectPins({ projectDir }),
  pin: (projectDir: string, app: string, provider: string) =>
    commands.pinProjectProvider({ projectDir, app, provider }),
  unpin: (projectDir: string, app: string) =>
    commands.unpinProjectProvider({ projectDir, app }),
};

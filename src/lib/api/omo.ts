import { commands } from "@/types/generated/commands";
import type { OmoLocalFileData } from "@/types/omo";

export const omoApi = {
  readLocalFile: (): Promise<OmoLocalFileData> => commands.readOmoLocalFile(),
  getCurrentOmoProviderId: (): Promise<string> =>
    commands.getCurrentOmoProviderId(),
  disableCurrentOmo: (): Promise<void> => commands.disableCurrentOmo(),
};

export const omoSlimApi = {
  readLocalFile: (): Promise<OmoLocalFileData> =>
    commands.readOmoSlimLocalFile(),
  getCurrentProviderId: (): Promise<string> =>
    commands.getCurrentOmoSlimProviderId(),
  disableCurrent: (): Promise<void> => commands.disableCurrentOmoSlim(),
};

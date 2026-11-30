import { commands as omoCommands } from "./bindings/omo";
import { unwrap, unwrapAs } from "@/lib/api/invoke";
import type { OmoLocalFileData } from "@/types/omo";

export const omoApi = {
  readLocalFile: (): Promise<OmoLocalFileData> =>
    unwrapAs(omoCommands.readOmoLocalFile()),
  getCurrentOmoProviderId: (): Promise<string> =>
    unwrap(omoCommands.getCurrentOmoProviderId()),
  disableCurrentOmo: (): Promise<void> =>
    unwrap(omoCommands.disableCurrentOmo()),
};

export const omoSlimApi = {
  readLocalFile: (): Promise<OmoLocalFileData> =>
    unwrapAs(omoCommands.readOmoSlimLocalFile()),
  getCurrentProviderId: (): Promise<string> =>
    unwrap(omoCommands.getCurrentOmoSlimProviderId()),
  disableCurrent: (): Promise<void> =>
    unwrap(omoCommands.disableCurrentOmoSlim()),
};

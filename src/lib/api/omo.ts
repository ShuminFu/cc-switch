import { typedInvoke } from "./commands";
import type { OmoLocalFileData } from "@/types/omo";

export const omoApi = {
  readLocalFile: (): Promise<OmoLocalFileData> =>
    typedInvoke("read_omo_local_file"),
  getCurrentOmoProviderId: (): Promise<string> =>
    typedInvoke("get_current_omo_provider_id"),
  disableCurrentOmo: (): Promise<void> => typedInvoke("disable_current_omo"),
};

export const omoSlimApi = {
  readLocalFile: (): Promise<OmoLocalFileData> =>
    typedInvoke("read_omo_slim_local_file"),
  getCurrentProviderId: (): Promise<string> =>
    typedInvoke("get_current_omo_slim_provider_id"),
  disableCurrent: (): Promise<void> => typedInvoke("disable_current_omo_slim"),
};

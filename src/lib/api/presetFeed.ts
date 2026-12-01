import {
  commands as presetFeedCommands,
  type PresetFeedStatus,
} from "./bindings/preset_feed";
import { unwrap } from "@/lib/api/invoke";

export type { PresetFeedStatus };

/** Signed remote preset feed (FEAT-05). */
export const presetFeedApi = {
  getStatus: (): Promise<PresetFeedStatus> =>
    unwrap(presetFeedCommands.getPresetFeedStatus()),
  checkNow: (): Promise<PresetFeedStatus> =>
    unwrap(presetFeedCommands.checkPresetFeedNow()),
};

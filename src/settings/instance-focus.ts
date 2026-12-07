// Shared focus so the notes chrome can open Settings on the Instance pane.

import { signal } from "nsh";
import { Shell } from "nsvim-native";

export const showInstanceSettings = signal(false);

/** Opens Settings focused on server profiles / connect. */
export function openInstanceSettings() {
  Shell.openSettings();
  showInstanceSettings.set(true);
}

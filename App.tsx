// Panda Note entry. Rust owns the editor's state (`ext/nsvim-native`): `Workspace` makes the
// session and takes every key, and the modules of `nsvim-native` give the screens the parts of
// the state they show. The screens are here and under `src/`.

import { mount, signal, View } from "nsh";
import { currentWindow, isAvailable as hasWindows } from "nsh/desktop";
import { Shell, Workspace, type ScreenState } from "nsvim-native";
import { Settings } from "./src/settings/Settings";
import { PandaDesktop } from "./src/panda";
import { Overlays } from "./src/overlays/Overlays";

function App() {
  const screen = signal<ScreenState>({ setup: false, settings: false, tree: false });
  Shell.onChange((s) => screen.set(s));
  // The window stays open on a close press (Workspace sets closeOnPress false): the app
  // decides whether it quits. The web and the terminal have no window, and currentWindow()
  // throws there.
  if (hasWindows) currentWindow().on("closePress", () => Shell.closeRequested());
  return (
    <Workspace>
      <View class="flex-1 min-h-0">
        <PandaDesktop />
        <If when={!hasWindows || currentWindow().state()?.focused !== false}>
          <Overlays />
        </If>
        <If when={screen().settings}>
          <Settings />
        </If>
      </View>
    </Workspace>
  );
}

mount(App);

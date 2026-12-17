// The command line under the status line: the `:`, `/` or `?` input with its caret, else a
// message, an error or the mode, and the pending keys or a button that shows the keys. Rust
// gives what it shows (`Cmdline` in nsvim-native).

import { effect, signal, Text, View } from "nsh";
import { Menu, MenuItem } from "nsh/base";
import { Cmdline, type CommandState, Panda, Shell, Status, type StatusState } from "nsvim-native";
import { type FontState, Line, useFont } from "./font";
import { ModeBadge } from "./status-line";

/** The size of the command line's text, in points. */
const SIZE = 12.5;

/** The colour and weight of each kind of message. */
const TONE = {
  quiet: { class: "shrink truncate text-muted-foreground", id: "message" },
  error: { class: "shrink truncate text-destructive", id: "error" },
  mode: { class: "shrink truncate font-bold text-foreground", id: "message" },
} as const;

/** The command line. It shows always in vim, and in the classic keymap only for a command or
 * a message. */
export function CommandLine(props: {
  showMode?: boolean;
  saveStatus?: string;
  saveConflict?: boolean;
  workspaceStatus?: string;
  capturesWaiting?: number;
  testID?: string;
} = {}) {
  const font = useFont();
  // Vim is the default keymap: the line shows from the first frame, so the text area keeps
  // its height.
  const command = signal<CommandState>({
    shows: true,
    typing: false,
    before: "",
    after: "",
    text: "",
    tone: "quiet",
    hint: "none",
    pending: "",
  });
  Cmdline.onChange((c) => command.set(c));
  const status = signal<StatusState | null>(null);
  effect(() => Status.onChange((s) => status.set(s)));
  return (
    <If when={command().shows || props.workspaceStatus !== undefined || !!props.saveStatus}>
      <View class="h-6 self-stretch shrink-0 flex-row items-center gap-2 overflow-hidden border-t border-border pr-2 bg-background" testID={props.testID ?? "command-line"}>
        <If when={props.showMode && status()?.badge}>
          {(badge) => (
            <ModeBadge font={font} badge={badge()} color={status()?.modeColor ?? "primary"} />
          )}
        </If>
        <If when={command().typing} else={<Message font={font} command={command()} />}>
          <View class="min-w-0 flex-1 flex-row items-center">
            <Line font={font} size={SIZE} mono class="text-foreground" testID="command-input">
              {command().before}
            </Line>
            <View class="bg-primary" style={{ width: 1.5, height: 15 }} testID="command-caret" />
            <Line font={font} size={SIZE} mono class="text-foreground" testID="command-after">
              {command().after}
            </Line>
          </View>
        </If>
        <If when={!!props.workspaceStatus || !!props.capturesWaiting}>
          <View class="max-w-[45%] min-w-0 shrink flex-row items-center gap-2 border-l border-border pl-2">
            <If when={!!props.workspaceStatus}>
              <Text class="min-w-0 shrink truncate text-xs text-muted-foreground" testID="panda-workspace-status">{props.workspaceStatus}</Text>
            </If>
            <If when={!!props.capturesWaiting}>
              <Text class="min-w-0 shrink truncate text-xs text-muted-foreground">
                {`${props.capturesWaiting} ${props.capturesWaiting === 1 ? "capture" : "captures"} waiting to sync`}
              </Text>
            </If>
          </View>
        </If>
        <If when={!!props.saveStatus}>
          <If when={props.saveConflict} else={
            <Text class={`w-44 max-w-[45%] shrink-0 truncate border-l border-border pl-2 text-right text-xs ${props.saveStatus === "Save failed" ? "text-destructive" : "text-muted-foreground"}`}
              testID="panda-note-save-status">
              {`Autosave · ${props.saveStatus}`}
            </Text>
          }>
            <Menu
              placement="top"
              align="end"
              offset={4}
              popupClass="p-[4px] rounded-(--radius) bg-muted border border-border shadow-lg"
              popupStyle={{ width: 260 }}
              onClose={() => Shell.focusKeys()}
              trigger={
                <View role="button" accessibilityLabel="Resolve sync conflict" testID="panda-note-resolve-conflict"
                  class="w-44 max-w-[45%] shrink-0 cursor-pointer truncate border-l border-border pl-2 text-right text-xs text-destructive hover:bg-destructive/10">
                  <Text class="truncate text-right text-xs text-destructive">{`Autosave · ${props.saveStatus}`}</Text>
                </View>
              }>
              <MenuItem class="flex-row h-[24px] px-[8px] rounded-(--radius) items-center hover:bg-surface-raised focus:bg-surface-raised"
                onSelect={() => Panda.resolveConflict(true)}>
                <Text class="flex-1 text-sm text-foreground">Use my version</Text>
              </MenuItem>
              <MenuItem class="flex-row h-[24px] px-[8px] rounded-(--radius) items-center hover:bg-surface-raised focus:bg-surface-raised"
                onSelect={() => Panda.resolveConflict(false)}>
                <Text class="flex-1 text-sm text-foreground">Use server version</Text>
              </MenuItem>
            </Menu>
          </If>
        </If>
      </View>
    </If>
  );
}

/** A message, an error or the mode, then the hint at the end. */
function Message(props: { font: () => FontState; command: CommandState }) {
  return (
    <View class="min-w-0 flex-1 flex-row items-center">
      <Line font={props.font} size={SIZE} mono class={TONE[props.command.tone].class} testID={TONE[props.command.tone].id}>
        {props.command.text}
      </Line>
      <View class="flex-1" />
      <If when={props.command.hint === "leader"}>
        <Line font={props.font} size={SIZE} mono class="text-foreground" testID="pending">
          {"<Space>"}
        </Line>
      </If>
      <If when={props.command.hint === "pending"}>
        <Line font={props.font} size={SIZE} mono class="text-foreground" testID="pending">
          {props.command.pending}
        </Line>
      </If>
      <If when={props.command.hint === "keys"}>
        <View
          class="justify-center self-stretch px-1 cursor-pointer hover:bg-surface-raised"
          role="button"
          accessibilityLabel="Show the keys"
          onPress={() => {
            Cmdline.showKeys();
            Shell.focusKeys();
          }}
        >
          <Line font={props.font} size={12} mono class="text-text-faint">
            {"Space for keys"}
          </Line>
        </View>
      </If>
    </View>
  );
}

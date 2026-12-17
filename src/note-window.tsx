import { effect, keymap, signal, Text, View } from "nsh";
import { Button, Input, Toggle, Tooltip, type Placement } from "nsh/base";
import { currentWindow, Window, type WindowRef } from "nsh/desktop";
import { FloatingEditor, Icon, Panda, Shell, TextArea, type PandaViewState } from "nsvim-native";
import { CommandLine } from "./command-line";
import { NoteActions, NoteToolButton } from "./note-actions";
import { NotePreview } from "./note-preview";
import { Overlays } from "./overlays/Overlays";
import { DRAG } from "./title-bar";

const WINDOW_BUTTON = "h-7 shrink-0 flex-row items-center justify-center gap-1.5 rounded-(--radius) hover:bg-muted";
const EDITOR_WINDOW_ID = "floating-note-editor";
export const POP_OUT_SHORTCUT = "mod+shift+o";
const PIN_WINDOW_SHORTCUT = "mod+shift+t";

export function WindowShortcutHint(props: { label: string; shortcut: string; placement?: Placement }) {
  return (
    <Tooltip placement={props.placement} class="rounded-(--radius) border border-border bg-popover px-2 py-1">
      <Text class="text-xs text-popover-foreground">{props.label} · {keymap.label(props.shortcut)}</Text>
    </Tooltip>
  );
}

export function NoteWindowHeader(props: {
  title: string;
  closeLabel: string;
  closeTestID: string;
  onClose: () => void;
  editTitle?: (title: string) => void;
  initialPinned?: boolean;
  pinCommand?: () => number;
  actions?: JSX.Element;
}) {
  const win = currentWindow();
  const pinned = signal(props.initialPinned ?? false);
  const setPinned = (pressed: boolean) => {
    win.set({ level: pressed ? "floating" : "normal" });
    pinned.set(pressed);
  };
  const togglePin = () => setPinned(!pinned());
  const pinCommand = props.pinCommand;
  if (pinCommand) {
    let handled = pinCommand();
    effect(() => {
      const seq = pinCommand();
      if (seq && seq !== handled) {
        handled = seq;
        togglePin();
      }
    });
  }
  effect(() => keymap.bind(PIN_WINDOW_SHORTCUT, togglePin, { when: "always", scope: "window", overFocused: true }));
  return (
    <View class="h-10 shrink-0 flex-row items-center gap-2 border-b border-border bg-background px-2">
      <If when={props.editTitle}>
        {(editTitle) => (
          <Input value={props.title} onChange={({ value }) => editTitle()(value)} onSubmit={() => Shell.focusKeys()}
            placeholder="Untitled" accessibilityLabel="Note title" testID="floating-note-title"
            class="h-7 min-w-0 flex-[2] rounded-(--radius) bg-background px-2 text-sm font-medium text-foreground" />
        )}
      </If>
      <View desktop={DRAG} class="min-w-8 flex-1 self-stretch justify-center px-2">
        <If when={!props.editTitle}>
          <Text class="truncate text-sm font-medium text-foreground">{props.title}</Text>
        </If>
      </View>
      <Toggle
        pressed={pinned()}
        onChange={({ pressed }) => setPinned(pressed)}
        accessibilityLabel="Always on top"
        tooltip={<WindowShortcutHint label="Always on top" shortcut={PIN_WINDOW_SHORTCUT} placement="bottom" />}
        testID="window-always-on-top"
        class={`${WINDOW_BUTTON} px-2 aria-pressed:bg-accent`}
      >
        <Icon name="pin" size={16} class={pinned() ? "text-accent-foreground" : "text-muted-foreground"} />
        <Text class={`text-xs ${pinned() ? "text-accent-foreground" : "text-muted-foreground"}`}>Always on top</Text>
      </Toggle>
      <Button onPress={props.onClose} accessibilityLabel={props.closeLabel} testID={props.closeTestID}
        tooltip={props.editTitle ? <WindowShortcutHint label={props.closeLabel} shortcut={POP_OUT_SHORTCUT} placement="bottom" /> : undefined}
        class={`${WINDOW_BUTTON} w-8 active:bg-surface-raised`}>
        <Icon name="x" size={17} class="text-foreground" />
      </Button>
      {props.actions}
    </View>
  );
}

export function dockNoteWindow(win: WindowRef, mainWindow: WindowRef) {
  win.close();
  mainWindow.focus();
  Shell.focusKeys();
}

export function openNoteWindow(state: () => PandaViewState, mainWindow: WindowRef, onClose: () => void, initialPinned = false) {
  const memoId = state().activeMemoId;
  const serverUrl = state().serverUrl;
  const isCurrent = () => state().activeMemoId === memoId && state().serverUrl === serverUrl && !state().showingTodos;
  return Window.open(() => {
    const win = currentWindow();
    const dock = () => dockNoteWindow(win, mainWindow);
    const preview = signal(false);
    function togglePreview() {
      preview.set(!preview());
      if (!preview()) {
        if (state().editorDocId === 0) Panda.bindEditor();
        Shell.focusKeys();
      }
    }
    let handledPreview = state().uiCommandSeq;
    effect(() => {
      const { uiCommand, uiCommandSeq } = state();
      if (uiCommandSeq === handledPreview) return;
      handledPreview = uiCommandSeq;
      if (uiCommand === "preview" && win.state()?.focused && isCurrent()) togglePreview();
      // `:wq` in this window saves the note and asks to dock here, rather than quitting the app.
      if (uiCommand === "close-popup" && win.state()?.focused && isCurrent()) dock();
    });
    effect(() => keymap.bind(POP_OUT_SHORTCUT, dock, { when: "always", scope: "window", overFocused: true }));
    effect(() => win.on("close", onClose));
    effect(() => {
      if (isCurrent()) win.set({ title: state().activeTitle.trim() || "Untitled" });
      else win.close();
    });
    return (
      <FloatingEditor>
        <View class="relative min-h-0 flex-1 bg-background" testID="floating-note">
          <NoteWindowHeader title={state().activeTitle} closeLabel="Return to main window" closeTestID="floating-note-close"
            onClose={dock} editTitle={(title) => Panda.editFloatingTitle(serverUrl, memoId, title)} initialPinned={initialPinned}
            pinCommand={() => state().uiCommand === "pin-note-window" ? state().uiCommandSeq : 0}
            actions={
              <View class="shrink-0 flex-row items-center gap-1">
                <NoteToolButton
                  icon={preview() ? "pencil" : "eye"}
                  label={preview() ? "Edit" : "Preview"}
                  testID="floating-note-preview-toggle"
                  active={preview()}
                  tooltipPlacement="bottom"
                  onPress={togglePreview}
                />
                <NoteActions memoId={memoId} testID="floating-note-actions" focusEditor={false} tooltipPlacement="bottom" />
              </View>
            } />
          <View class="min-h-0 flex-1 px-4 pb-2 pt-3" testID="floating-note-editor">
            <If when={isCurrent() && state().editorDocId > 0 && !preview()}>
              <TextArea doc={state().editorDocId} />
            </If>
            <If when={isCurrent() && preview()}>
              <NotePreview state={state} testID="floating-note-preview" />
            </If>
          </View>
          <CommandLine showMode={!preview()} saveStatus={state().saveStatus} saveConflict={state().conflict} />
          <If when={win.state()?.focused}>
            <Overlays />
          </If>
        </View>
      </FloatingEditor>
    );
  }, {
    id: EDITOR_WINDOW_ID,
    kind: "normal",
    level: initialPinned ? "floating" : "normal",
    frame: "none",
    titleBar: { style: "hidden" },
    title: state().activeTitle.trim() || "Untitled",
    defaultSize: { width: 600, height: 480 },
    minSize: { width: 360, height: 280 },
    defaultPosition: "center",
    restoreBounds: true,
    activate: true,
    resizable: true,
  });
}

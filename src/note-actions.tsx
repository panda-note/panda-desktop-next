import { keymap, Text, type ViewRef } from "nsh";
import { Button, Tooltip, type Placement } from "nsh/base";
import { Icon, Panda, Shell, type IconName } from "nsvim-native";

export function NoteToolButton(props: {
  icon: IconName;
  label: string;
  testID: string;
  onPress: () => void | Promise<void>;
  active?: boolean;
  shortcut?: string;
  /** The side the hint goes on. A row along the top edge passes `"bottom"`, so a hint never
   * covers the window controls above it. */
  tooltipPlacement?: Placement;
  buttonRef?: (ref: ViewRef) => void;
}) {
  return (
    <Button
      ref={props.buttonRef}
      onPress={props.onPress}
      selected={props.active}
      accessibilityLabel={props.label}
      tooltip={<Tooltip placement={props.tooltipPlacement} class="rounded-(--radius) border border-border bg-popover px-2 py-1">
        <Text class="text-xs text-popover-foreground">{props.label}{props.shortcut ? ` · ${keymap.label(props.shortcut)}` : ""}</Text>
      </Tooltip>}
      class="size-7 shrink-0 items-center justify-center rounded-(--radius) hover:bg-primary/12 selected:bg-primary/20"
      testID={props.testID}
    >
      <Icon name={props.icon} size={16} class={props.active ? "text-accent-foreground" : "text-foreground"} />
    </Button>
  );
}

export function NoteActions(props: { memoId: string; testID?: string; focusEditor?: boolean; tooltipPlacement?: Placement }) {
  let trigger: ViewRef | undefined;
  return (
    <NoteToolButton
      buttonRef={(button) => { trigger = button; }}
      tooltipPlacement={props.tooltipPlacement}
      onPress={async () => {
        const id = props.memoId;
        const anchor = await trigger?.measure();
        if (!anchor || props.memoId !== id) return;
        if (props.focusEditor !== false) Shell.focusKeys();
        Panda.contextMenu("note-more", id, anchor.pagePosition.x, anchor.pagePosition.y + anchor.bounds.size.height);
      }}
      testID={props.testID ?? "panda-note-actions"}
      icon="ellipsis"
      label="More"
    />
  );
}

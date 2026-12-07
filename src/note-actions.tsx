import { Text, type ViewRef } from "nsh";
import { Button, Tooltip } from "nsh/base";
import { Icon, Panda, Shell, type IconName } from "nsvim-native";

export function NoteToolButton(props: {
  icon: IconName;
  label: string;
  testID: string;
  onPress: () => void | Promise<void>;
  active?: boolean;
  buttonRef?: (ref: ViewRef) => void;
}) {
  return (
    <Button
      ref={props.buttonRef}
      onPress={props.onPress}
      selected={props.active}
      accessibilityLabel={props.label}
      tooltip={<Tooltip class="rounded-(--radius) border border-border bg-popover px-2 py-1">
        <Text class="text-xs text-popover-foreground">{props.label}</Text>
      </Tooltip>}
      class="size-7 shrink-0 items-center justify-center rounded-(--radius) hover:bg-muted selected:bg-accent"
      testID={props.testID}
    >
      <Icon name={props.icon} size={16} class={props.active ? "text-accent-foreground" : "text-foreground"} />
    </Button>
  );
}

export function NoteActions(props: { memoId: string; testID?: string; focusEditor?: boolean }) {
  let trigger: ViewRef | undefined;
  return (
    <NoteToolButton
      buttonRef={(button) => { trigger = button; }}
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

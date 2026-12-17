import { effect, keymap, Overlay, signal, Text, View, type InputRef } from "nsh";
import { Button, Input } from "nsh/base";
import { Panda, type PandaViewState } from "nsvim-native";

/// The text prompt drawn in the app window. The system dialog has no text
/// field on Windows, so rename/notebook prompts use this overlay instead.
export function PromptOverlay(props: { state: () => PandaViewState }) {
  let field: InputRef | undefined;
  const value = signal("");
  let handled = 0;
  let focused = false;
  let unbindEscape: (() => void) | undefined;

  function close(accepted: boolean) {
    if (!focused) return;
    focused = false;
    unbindEscape?.();
    unbindEscape = undefined;
    Panda.answerPrompt(accepted && value().trim() ? value().trim() : null);
  }

  effect(() => {
    const prompt = props.state().prompt;
    if (handled === prompt.seq) return;
    const opening = prompt.seq > handled;
    handled = prompt.seq;
    if (!opening || !prompt.confirmLabel) {
      focused = false;
      return;
    }
    value.set(prompt.value);
    focused = true;
    queueMicrotask(() => field?.focus());
    unbindEscape = keymap.bind("escape", () => close(false), { when: "always", forFocus: true });
  });

  const prompt = () => props.state().prompt;

  return (
    <If when={!!prompt().confirmLabel && prompt().seq > 0}>
      <Overlay class="inset-0 flex-col items-center justify-center bg-background/50" testID="panda-prompt">
        <View class="absolute inset-0" onPress={() => close(false)} />
        <View class="w-[420px] max-w-[92%] overflow-hidden rounded-(--radius) border border-border bg-popover p-4 shadow-lg">
          <Text class="text-base font-semibold text-foreground">{prompt().title}</Text>
          <If when={!!prompt().description}>
            <Text class="pt-1 text-sm text-muted-foreground">{prompt().description}</Text>
          </If>
          <Input
            ref={(node) => { field = node; }}
            value={value()}
            onChange={({ value: next }) => value.set(next)}
            onSubmit={() => close(true)}
            autoFocus
            placeholder={prompt().description}
            accessibilityLabel={prompt().title}
            testID="panda-prompt-input"
            class="mt-3 h-9 w-full rounded-(--radius) border border-input bg-background px-3 text-sm text-foreground"
          />
          <View class="mt-4 flex-row justify-end gap-2">
            <Button onPress={() => close(false)} testID="panda-prompt-cancel"
              class="h-8 flex-row items-center justify-center rounded-(--radius) border border-border px-4 text-sm text-foreground hover:bg-muted">
              <Text>{prompt().cancelLabel}</Text>
            </Button>
            <Button onPress={() => close(true)} testID="panda-prompt-confirm"
              disabled={!value().trim()}
              class="h-8 flex-row items-center justify-center rounded-(--radius) bg-primary px-4 text-sm text-primary-foreground hover:opacity-90">
              <Text>{prompt().confirmLabel}</Text>
            </Button>
          </View>
        </View>
      </Overlay>
    </If>
  );
}

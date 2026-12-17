// The task popup behind `SPC t`. It searches the tasks that are loaded for this instance and
// offers to create a task with the text that was typed. The inline "Add a task" field stays in
// the task list for quick capture; this popup is the command-style way in.

import { effect, keymap, Overlay, Scroll, signal, Text, View, type InputRef } from "nsh";
import { Button, Input } from "nsh/base";
import { Icon, Panda, Shell, type PandaViewState } from "nsvim-native";
import { searchNavigation, SearchResult } from "./search-navigation";

export function TodoSearchPopup(props: { state: () => PandaViewState }) {
  const open = signal(false);
  const query = signal("");
  let field: InputRef | undefined;
  let handled = 0;

  const rows = () => {
    const q = query().trim().toLowerCase();
    const todos = props.state().todos;
    if (!q) return todos.slice(0, 50);
    return todos
      .filter((todo) => todo.title.toLowerCase().includes(q) || todo.note.toLowerCase().includes(q))
      .slice(0, 50);
  };

  function dismiss(restoreFocus = false) {
    if (!open()) return;
    open.set(false);
    query.set("");
    navigation.stop();
    navigation.reset();
    if (restoreFocus) Shell.focusKeys();
  }

  function openTodo(id: string) {
    dismiss();
    Panda.openTodo(id);
    Shell.focusKeys();
  }

  function create() {
    const title = query().trim();
    if (!title) return;
    dismiss();
    Panda.addTodo(title);
    Shell.focusKeys();
  }

  // With no matching row, Enter creates the task instead of doing nothing.
  const navigation = searchNavigation(rows, openTodo, create);

  effect(() => {
    const seq = props.state().todoComposerSeq;
    if (handled === seq) return;
    handled = seq;
    if (!seq) return;
    open.set(true);
    navigation.start();
    queueMicrotask(() => field?.focus());
  });

  effect(() => {
    if (!open()) return;
    const off = [
      keymap.bind("escape", () => dismiss(true), { when: "always", forFocus: true }),
      keymap.bind("ctrl+enter", create, { when: "always", forFocus: true }),
    ];
    return () => off.forEach((stop) => stop());
  });

  return (
    <If when={open()}>
      <Overlay class="inset-0 flex-col items-center bg-background/50" onCancel={() => dismiss(true)} testID="panda-todo-search-popup">
        <View class="absolute inset-0" onPress={() => dismiss(true)} />
        <View class="h-[25%] shrink-0" />
        <View class="w-[440px] max-w-[92%] shrink-0 overflow-hidden rounded-(--radius) border border-border bg-popover shadow-lg">
          <Input
            ref={(node) => { field = node; }}
            value={query()}
            onChange={({ value }) => { query.set(value); navigation.reset(); }}
            onFocus={() => navigation.start()}
            onBlur={() => navigation.stop()}
            autoFocus
            placeholder="Search tasks or create one"
            accessibilityLabel="Search tasks"
            testID="panda-todo-search-input"
            class="h-9 shrink-0 border-b border-border bg-background px-3 text-sm text-foreground"
          />
          <Scroll class="max-h-96 shrink-0 p-1">
            <Each of={rows()} key={(todo) => todo.id}>
              {(todo) => (
                <SearchResult highlighted={navigation.selectedId() === todo().id}>
                  <Button
                    onPress={() => openTodo(todo().id)}
                    selected={navigation.selectedId() === todo().id}
                    accessibilityLabel={todo().title}
                    class="mb-0.5 w-full flex-row items-center gap-2 rounded-(--radius) px-2 py-1.5 text-left hover:bg-primary/12 selected:bg-primary/20"
                  >
                    <Icon
                      name={todo().completed ? "circleCheck" : "circle"}
                      size={14}
                      class={todo().completed ? "shrink-0 text-muted-foreground" : "shrink-0 text-foreground"}
                    />
                    <View class="min-w-0 flex-1">
                      <Text class={`truncate text-sm ${todo().completed ? "text-muted-foreground line-through" : "text-popover-foreground"}`}>
                        {todo().title}
                      </Text>
                      <If when={!!todo().note}>
                        <Text class="truncate text-[11px] text-muted-foreground">{todo().note}</Text>
                      </If>
                    </View>
                    <If when={!!todo().dueDate}>
                      <Text class="shrink-0 text-xs text-muted-foreground">{todo().dueDate}</Text>
                    </If>
                  </Button>
                </SearchResult>
              )}
            </Each>
            <If when={!rows().length}>
              <Text class="px-3 py-3 text-sm text-muted-foreground">
                {query().trim() ? "No matching tasks" : "No tasks yet"}
              </Text>
            </If>
          </Scroll>
          <If when={!!query().trim()}>
            <Button
              onPress={create}
              testID="panda-todo-search-create"
              class="w-full flex-row items-center gap-2 border-t border-border px-3 py-2 text-left hover:bg-primary/12"
            >
              <Icon name="plus" size={14} class="shrink-0 text-foreground" />
              <Text class="min-w-0 flex-1 truncate text-sm text-foreground">{`Create task “${query().trim()}”`}</Text>
              <Text class="shrink-0 text-xs text-muted-foreground">{keymap.label("ctrl+enter")}</Text>
            </Button>
          </If>
        </View>
      </Overlay>
    </If>
  );
}

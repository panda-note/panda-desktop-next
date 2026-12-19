import { effect, Overlay, Scroll, signal, Text, View, windowSize, type ViewRef } from "nsh";
import { Button, Input, Menu, MenuItem, Select } from "nsh/base";
import { Icon, Panda, Shell, TextArea, type PandaTodo, type PandaViewState } from "nsvim-native";
import { searchNavigation, SearchResult } from "./search-navigation";

const input = "h-8 rounded-(--radius) border border-input bg-background px-2 text-sm text-foreground";
const popup = "min-w-36 p-1 rounded-(--radius) border border-border bg-popover shadow-md";
const control = "h-8 flex-row items-center gap-2 rounded-(--radius) border border-border px-3 hover:bg-muted";
const priorities = [
  { value: "0", title: "None" },
  { value: "1", title: "P1" },
  { value: "2", title: "P2" },
  { value: "3", title: "P3" },
];

function press(action: () => void) {
  return () => {
    action();
    Shell.focusKeys();
  };
}

export function TaskRow(props: { todo: PandaTodo; selected: boolean; trash: boolean }) {
  const toggle = () => props.trash ? Panda.restoreTodo(props.todo.id) : Panda.toggleTodo(props.todo.id);
  return (
    <View
      class="mx-2 my-0.5 min-h-12 flex-row items-center rounded-[6px]"
      classList={{ "bg-primary/12": props.selected, "hover:bg-muted": !props.selected }}
    >
      <Button
        onPress={press(toggle)}
        accessibilityLabel={props.trash ? "Restore task" : props.todo.completed ? "Reopen task" : "Complete task"}
        accessibilityState={{ checked: props.trash ? undefined : props.todo.completed }}
        class="w-10 h-10 shrink-0 items-center justify-center rounded-(--radius) hover:bg-primary/12"
      >
        <If when={props.trash} else={
          <View class={`size-4 items-center justify-center rounded-(--radius) border ${props.todo.completed ? "border-primary bg-primary" : "border-muted-foreground"}`}>
            <If when={props.todo.completed}><Icon name="check" size={11} class="text-primary-foreground" /></If>
          </View>
        }>
          <Icon name="rotateCcw" size={14} class="text-muted-foreground" />
        </If>
      </Button>
      <Button
        onPress={press(() => Panda.selectTodo(props.todo.id))}
        selected={props.selected}
        accessibilityLabel={props.todo.title}
        testID={`task-${props.todo.id}`}
        class="min-w-0 min-h-12 flex-1 justify-center gap-0.5 pr-2 py-1.5"
      >
        <Text class={`truncate text-sm ${props.todo.completed ? "text-muted-foreground line-through" : "text-foreground"}`}>{props.todo.title}</Text>
        <If when={props.todo.dueDate || props.todo.priority > 0}>
          <View class="flex-row gap-2 items-center">
            <If when={props.todo.dueDate}><Text class="text-xs text-muted-foreground">{props.todo.dueDate}</Text></If>
            <If when={props.todo.priority > 0}><Text class="text-xs text-muted-foreground">{priorities[props.todo.priority]?.title}</Text></If>
          </View>
        </If>
      </Button>
    </View>
  );
}

export function TodoDetail(props: { state: () => PandaViewState }) {
  const s = props.state;
  const deleted = () => s().todoFilter === "trash";
  const task = () => s().todos.find((row) => row.id === s().activeTodoId);
  return (
    <If when={task()} else={
      <View class="flex-1 items-center justify-center px-5">
        <Text class="text-sm text-muted-foreground">Choose a task.</Text>
      </View>
    }>
      <View class="min-h-0 flex-1 items-center px-5 pt-4 pb-3" testID="panda-task-detail">
        <View class="min-h-0 w-full max-w-[800px] flex-1">
          <View class="flex-row gap-3 items-center pb-2">
            <If when={task()?.completed}>
              <Icon name="check" size={16} class="text-primary" />
            </If>
            <Input
              value={s().activeTodoTitle}
              onChange={({ value }) => Panda.editTodoTitle(value)}
              onSubmit={() => Shell.focusKeys()}
              readOnly={deleted()}
              placeholder="Task title"
              accessibilityLabel="Task title"
              class="h-10 flex-1 min-w-0 rounded-(--radius) border border-background focus:border-input text-lg font-semibold text-foreground"
            />
            <If when={deleted()} else={
              <>
                <Button onPress={press(() => Panda.saveTodo())} disabled={!s().todoDirty || s().todoSaving} class="h-8 justify-center rounded-(--radius) bg-primary px-3 disabled:opacity-50" testID="task-save">
                  <Text class="text-sm font-medium text-primary-foreground">{s().todoSaving ? "Saving…" : "Save"}</Text>
                </Button>
                <Menu
                  offset={4}
                  popupClass={popup}
                  onClose={() => Shell.focusKeys()}
                  trigger={<View class={control}><Text class="text-sm text-muted-foreground">More</Text></View>}
                >
                  <MenuItem class="px-3 py-2 rounded-(--radius) hover:bg-muted focus:bg-muted" onSelect={() => Panda.trashTodo(s().activeTodoId)}>
                    <Text class="text-sm text-destructive">Move to trash</Text>
                  </MenuItem>
                </Menu>
              </>
            }>
              <Button onPress={press(() => Panda.restoreTodo(s().activeTodoId))} class={control}>
                <Text class="text-sm text-foreground">Restore</Text>
              </Button>
            </If>
          </View>
          <View class="flex-row flex-wrap gap-3 border-b border-border pb-3">
            <View class="w-32 gap-1">
              <Text class="text-xs text-muted-foreground">Due date</Text>
              <Input value={s().activeTodoDueDate} onChange={({ value }) => Panda.editTodoDueDate(value)} readOnly={deleted()} placeholder="YYYY-MM-DD" accessibilityLabel="Due date" class={input} />
            </View>
            <View class="w-28 gap-1">
              <Text class="text-xs text-muted-foreground">Priority</Text>
              <TaskSelect name="Priority" disabled={deleted()} value={s().activeTodoPriority} options={priorities} pick={Panda.editTodoPriority} />
            </View>
            <View class="min-w-32 max-w-72 flex-1 gap-1">
              <Text class="text-xs text-muted-foreground">Linked note</Text>
              <LinkedNotePicker state={s} disabled={deleted()} />
            </View>
          </View>
          <View class="h-10 flex-row shrink-0 items-center justify-between">
            <Text class="text-xs font-medium text-muted-foreground">Notes</Text>
            <If when={s().todoDirty && !s().todoSaving}>
              <Text class="text-xs text-muted-foreground">Unsaved changes</Text>
            </If>
          </View>
          <If when={s().todoEditorDocId > 0} else={
            <Scroll class="flex-1 min-h-0">
              <Text class="text-sm text-foreground">{s().activeTodoNote}</Text>
            </Scroll>
          }>
            <Each of={[s().todoEditorDocId]} key={(id: number) => id}>
              {(id) => <View class="flex-1 min-h-0" testID="panda-task-editor"><TextArea doc={id()} /></View>}
            </Each>
          </If>
        </View>
      </View>
    </If>
  );
}

export function LinkedNotePicker(props: { state: () => PandaViewState; disabled: boolean }) {
  const open = signal(false);
  const query = signal("");
  const anchor = signal<ViewRef | null>(null);
  const results = signal<{ id: string; title: string }[]>([]);
  const loading = signal(false);
  const failed = signal(false);
  const linkedTitle = signal<{ id: string; title: string } | null>(null);
  const selectedId = () => props.state().activeTodoLinkedMemoId;
  const title = () => {
    const id = selectedId();
    return props.state().memos.find((memo) => memo.id === id)?.title
      ?? (linkedTitle()?.id === id ? linkedTitle()?.title : undefined)
      ?? (id ? "Current linked note" : "None");
  };
  const navigation = searchNavigation(results, pick);
  let owner: { server: string; todo: string } | null = null;

  function close(restoreFocus = true) {
    owner = null;
    open.set(false);
    navigation.stop();
    navigation.reset();
    if (restoreFocus) Shell.focusKeys();
  }

  function pick(id: string) {
    if (!owner || props.state().serverUrl !== owner.server || props.state().activeTodoId !== owner.todo || props.disabled) return;
    linkedTitle.set(results().find((item) => item.id === id) ?? null);
    Panda.editTodoLinkedMemo(owner.server, owner.todo, id);
    close();
  }

  effect(() => {
    if (!open()) return;
    const state = props.state();
    if (!owner || state.serverUrl !== owner.server || state.activeTodoId !== owner.todo || props.disabled) {
      close(false);
    }
  });

  effect(() => {
    if (!open() || !owner) return;
    const server = owner.server;
    const value = query().trim();
    let current = true;
    results.set([]);
    loading.set(true);
    failed.set(false);
    navigation.reset();
    const timer = setTimeout(async () => {
      let hits;
      try {
        hits = await Panda.findLinkedNotes(server, value);
      } catch {
        hits = null;
      }
      if (!current) return;
      results.set(hits ?? []);
      failed.set(hits == null);
      loading.set(false);
    }, value ? 140 : 0);
    return () => { current = false; clearTimeout(timer); };
  });

  return (
    <View ref={(node) => anchor.set(node)}>
      <Button accessibilityLabel="Linked note" disabled={props.disabled}
        onPress={() => {
          const state = props.state();
          owner = { server: state.serverUrl, todo: state.activeTodoId };
          query.set("");
          open.set(true);
        }}
        class={`${input} flex-row items-center gap-2`}>
        <Text class="min-w-0 flex-1 truncate text-sm text-foreground">{title()}</Text>
        <Icon name="chevronDown" size={13} class="text-muted-foreground" />
      </Button>
      <If when={open() && anchor()}>
        <Overlay anchor={anchor()} placement="bottom" align="start" offset={4} margin={8}
          onCancel={() => close()} onPressOutside={() => close(false)}
          style={{ width: Math.min(288, windowSize().width * 0.9) }}
          class={`${popup} overflow-hidden`} testID="todo-linked-note-picker">
          <Input value={query()} onChange={({ value }) => query.set(value)}
            onFocus={navigation.start} onBlur={navigation.stop} autoFocus placeholder="Search all notes"
            accessibilityLabel="Search all notes to link" class={input} />
          <Scroll class="max-h-64">
            <Each of={results()} key={(hit: { id: string }) => hit.id}>
              {(hit) => (
                <SearchResult highlighted={navigation.selectedId() === hit().id}>
                  <Button onPress={() => pick(hit().id)} selected={navigation.selectedId() === hit().id}
                    class="w-full rounded-(--radius) px-2 py-2 text-left hover:bg-primary/12 selected:bg-primary/20">
                    <Text class="truncate text-sm text-popover-foreground">{hit().title}</Text>
                  </Button>
                </SearchResult>
              )}
            </Each>
            <If when={!results().length}>
              <Text class="px-2 py-2 text-xs text-muted-foreground">
                {loading() ? "Searching…" : failed() ? "Search unavailable" : "No matching notes"}
              </Text>
            </If>
          </Scroll>
          <If when={!!selectedId()}>
            <Button onPress={() => pick("")} class="w-full rounded-(--radius) px-2 py-2 text-left hover:bg-muted">
              <Text class="text-sm text-popover-foreground">Remove link</Text>
            </Button>
          </If>
        </Overlay>
      </If>
    </View>
  );
}

function TaskSelect(props: { name: string; disabled: boolean; value: string; options: { value: string; title: string }[]; pick: (value: string) => void }) {
  return (
    <Select
      accessibilityLabel={props.name}
      disabled={props.disabled}
      items={props.options}
      value={props.value}
      onChange={({ value }) => { if (value) props.pick(value); }}
      onClose={() => Shell.focusKeys()}
      offset={4}
      popupClass={popup}
      itemClass="rounded-(--radius) focus:bg-accent selected:font-medium"
      renderItem={(item) => <Text class="px-2 py-1.5 text-sm text-popover-foreground">{item.title}</Text>}
      trigger={
        <View class={`${input} flex-row items-center gap-2`}>
          <Text class="min-w-0 flex-1 truncate text-sm text-foreground">{props.options.find((item) => item.value === props.value)?.title ?? "None"}</Text>
          <Icon name="chevronDown" size={13} class="text-muted-foreground" />
        </View>
      }
    />
  );
}

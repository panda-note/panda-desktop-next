import { effect, keymap, Scroll, signal, Text, UrlScheme, View, type ContextMenuEvent, type InputRef } from "nsh";
import { Button, Input } from "nsh/base";
import { currentWindow, GlobalShortcut, isAvailable as hasWindows, Window, type WindowRef } from "nsh/desktop";
import { Icon, Panda, type PandaViewState, Shell, TextArea } from "nsvim-native";
import { AppTitleBar } from "./app-title-bar";
import { CommandLine } from "./command-line";
import { GlobalNoteSearch } from "./global-note-search";
import { NoteActions, NoteToolButton } from "./note-actions";
import { NotePreview } from "./note-preview";
import { NoteWindowHeader, openNoteWindow, POP_OUT_SHORTCUT } from "./note-window";
import { searchNavigation, SearchResult } from "./search-navigation";
import { openInstanceSettings } from "./settings/instance-focus";
import { TaskRow, TodoDetail } from "./todo-detail";

const blank: PandaViewState = {
  confirmPermanentDelete: true, journalFolder: "Journal", showMenus: false, serverUrl: "", serverProfiles: [],
  instanceBusy: false, instanceStatus: "", connected: false, cachedWorkspace: false, capturesWaiting: 0, loading: false, syncing: false,
  status: "Connect to your Panda Server", notebooks: [], memos: [], todos: [], todoFilter: "all",
  activeTodoId: "", activeTodoTitle: "", activeTodoNote: "", activeTodoDueDate: "", activeTodoPriority: "",
  activeTodoLinkedMemoId: "", todoEditorDocId: 0, todoDirty: false, todoSaving: false, selectedNotebook: "",
  tags: [], selectedTag: "", pinnedOnly: false, archivedOnly: false, trash: false, search: "",
  globalSearch: { query: "", results: [], loading: false, localOnly: false }, showingTodos: false,
  todoComposerSeq: 0, uiCommand: "", uiCommandSeq: 0, hasActiveMemo: false, activeMemoId: "", activeNotebookId: "",
  activeTitle: "", activeTags: "", markdown: "", saving: false, saveStatus: "", conflict: false, editorDocId: 0,
};

type Notebook = PandaViewState["notebooks"][number];
type NotebookNode = Notebook & { children: NotebookNode[] };

function notebookTree(rows: Notebook[]): NotebookNode[] {
  const sorted = [...rows].sort((a, b) => a.sortOrder - b.sortOrder || a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
  const byId = new Map(sorted.map((row) => [row.id, { ...row, children: [] as NotebookNode[] }]));
  const roots: NotebookNode[] = [];
  for (const node of byId.values()) {
    const parent = byId.get(node.parentId);
    const seen = new Set([node.id]);
    let ancestor = parent;
    while (ancestor && !seen.has(ancestor.id)) {
      seen.add(ancestor.id);
      ancestor = byId.get(ancestor.parentId);
    }
    if (parent && !ancestor) parent.children.push(node);
    else roots.push(node);
  }
  return roots;
}

function context(target: string, id: string, event: ContextMenuEvent) {
  Panda.contextMenu(target, id, event.pagePosition.x, event.pagePosition.y);
}

const captureShortcut = "ctrl+shift+space";

function QuickCaptureWindow() {
  const win = currentWindow();
  const body = signal("");
  const saving = signal(false);
  const error = signal("");
  async function submit() {
    if (!body().trim() || saving()) return;
    saving.set(true);
    error.set("");
    try {
      const message = await Panda.quickCapture(body());
      if (message) error.set(message);
      else win.close();
    } catch {
      error.set("Could not save this capture");
    } finally {
      saving.set(false);
    }
  }
  effect(() => keymap.bind("ctrl+enter", submit, { when: "always", scope: "window" }));
  return (
    <View class="min-h-0 flex-1 bg-background">
      <NoteWindowHeader title="Quick Capture" closeLabel="Close Quick Capture" closeTestID="quick-capture-close" onClose={() => win.close()} />
      <View class="min-h-0 flex-1 gap-3 p-4">
        <Input value={body()} onChange={({ value }) => body.set(value)} autoFocus multiline
          testID="quick-capture-body" accessibilityLabel="Quick capture content" placeholder="Capture a note…"
          class="min-h-0 flex-1 rounded-(--radius) border border-input bg-background p-3 text-sm text-foreground" />
        <If when={!!error()}><Text class="text-xs text-destructive">{error()}</Text></If>
        <Button onPress={submit} disabled={!body().trim() || saving()} testID="quick-capture-submit"
          class="h-8 items-center justify-center self-end rounded-(--radius) bg-primary px-4 disabled:opacity-50">
          <Text class="text-sm font-medium text-primary-foreground">{saving() ? "Saving…" : "Capture"}</Text>
        </Button>
      </View>
    </View>
  );
}

function openCapture() {
  if (hasWindows) Window.open(QuickCaptureWindow, {
    id: "quick-capture", kind: "panel", frame: "none", titleBar: { style: "hidden" },
    title: "Quick Capture", defaultSize: { width: 640, height: 360 }, defaultPosition: "center",
    closeOnEscape: true, activate: true, resizable: true,
  });
}

export function PandaDesktop() {
  const state = signal<PandaViewState>(blank);
  const preview = signal(false);
  const collapsed = signal<Record<string, boolean>>({});
  const draft = signal("");
  const taskQuery = signal("");
  const editTags = signal(false);
  const tags = signal("");
  const popout = signal<WindowRef | null>(null);
  const mainWindow = hasWindows ? currentWindow() : null;
  let todoInput: InputRef | undefined;
  let handledComposer = 0;
  let handledCommand = 0;

  const tasks = () => state().todos.filter((todo) => todo.title.toLowerCase().includes(taskQuery().trim().toLowerCase()));
  const taskNav = searchNavigation(tasks, (id) => { Panda.selectTodo(id); Shell.focusKeys(); });
  const openNote = (id: string) => { Panda.showTodos(false); Panda.openMemo(id); Shell.focusKeys(); };
  const enterSource = () => {
    if (state().editorDocId === 0) Panda.bindEditor();
    Shell.focusKeys();
  };
  const togglePreview = () => {
    preview.set(!preview());
    if (!preview()) enterSource();
  };
  const popOut = (pinned = false) => {
    if (!mainWindow || !state().hasActiveMemo || state().trash || state().showingTodos) return;
    const existing = popout();
    if (existing) { existing.focus(); return; }
    if (state().editorDocId === 0) Panda.bindEditor();
    popout.set(openNoteWindow(state, mainWindow, () => popout.set(null), pinned));
  };
  const focusTodoComposer = () => {
    const current = state().todoComposerSeq;
    if (!todoInput || !current || current === handledComposer || !state().showingTodos) return;
    handledComposer = current;
    todoInput.focus();
  };

  Panda.onChange((next) => {
    const previous = state();
    if (next.activeMemoId !== previous.activeMemoId || next.serverUrl !== previous.serverUrl) {
      preview.set(false);
      editTags.set(false);
    }
    if (next.serverUrl !== previous.serverUrl) collapsed.set({});
    state.set(next);
    if (handledCommand === next.uiCommandSeq) return;
    handledCommand = next.uiCommandSeq;
    switch (next.uiCommand) {
      case "instance": openInstanceSettings(); break;
      case "capture": openCapture(); break;
      case "preview": if (!popout()?.state()?.focused) togglePreview(); break;
      case "pop-out-note": popOut(); break;
      case "pin-note-window": if (!popout()) popOut(true); break;
      case "edit-tags": tags.set(next.activeTags); editTags.set(true); break;
    }
  });
  effect(focusTodoComposer);
  effect(() => keymap.bind("mod+shift+n", () => Panda.composeTodo(), { when: "always" }));
  effect(() => keymap.bind("mod+n", () => { if (state().connected && !state().trash) Panda.createMemo(); }));
  effect(() => keymap.bind("mod+shift+j", () => Panda.openToday(), { when: "always" }));
  if (mainWindow) {
    effect(() => keymap.bind(POP_OUT_SHORTCUT, () => {
      if (mainWindow.state()?.focused !== false) popOut();
    }, { when: "always", scope: "app", overFocused: true }));
  }
  effect(() => {
    if (!hasWindows) return;
    const stopKey = keymap.bind(captureShortcut, openCapture, { when: "always" });
    const stopScheme = UrlScheme.on("open", ({ url }) => {
      if (/^panda-note:\/\/capture\/?(?:\?.*)?$/i.test(url)) openCapture();
    });
    GlobalShortcut.register(captureShortcut, openCapture);
    return () => { stopKey(); stopScheme(); GlobalShortcut.unregister(captureShortcut); };
  });

  const nav = (label: string, id: string, selected: boolean, action: () => void) => (
    <Button selected={selected} onPress={action} onContextMenu={(event) => context("notes", id, event)}
      testID={`panda-nav-${id}`} class="h-7 flex-row items-center rounded-(--radius) px-2 hover:bg-muted selected:bg-accent">
      <Text class="text-sm text-foreground">{label}</Text>
    </Button>
  );

  const renderNotebook = (node: () => NotebookNode, depth: number): JSX.Element => (
    <View>
      <View onContextMenu={(event) => context("notebook", node().id, event)} class="h-7 min-w-0 flex-row items-center"
        style={{ paddingLeft: depth * 12 }}>
        <If when={!!node().children.length} else={<View class="w-5" />}>
          <Button accessibilityLabel={`${collapsed()[node().id] ? "Expand" : "Collapse"} ${node().name}`}
            class="size-5 items-center justify-center rounded hover:bg-muted"
            onPress={() => collapsed.set({ ...collapsed(), [node().id]: !collapsed()[node().id] })}>
            <Icon name={collapsed()[node().id] ? "chevronRight" : "chevronDown"} size={12} class="text-muted-foreground" />
          </Button>
        </If>
        <Button selected={state().selectedNotebook === node().id} onPress={() => Panda.filterNotebook(node().id)}
          class="min-w-0 flex-1 flex-row items-center gap-1.5 rounded-(--radius) px-1 hover:bg-muted selected:bg-accent">
          <Icon name="notebook" size={14} class="text-muted-foreground" />
          <Text class="min-w-0 flex-1 truncate text-sm text-foreground">{node().name}</Text>
        </Button>
      </View>
      <If when={!collapsed()[node().id]}>
        <Each of={node().children} key={(child: NotebookNode) => child.id}>{(child) => renderNotebook(child, depth + 1)}</Each>
      </If>
    </View>
  );

  const addTodo = () => {
    const title = draft().trim();
    if (!state().connected || !title || state().loading) return;
    Panda.addTodo(title);
    draft.set("");
    Shell.focusKeys();
  };

  const workspaceStatus = () => {
    const { instanceBusy, instanceStatus, syncing, status } = state();
    if (instanceBusy && instanceStatus.startsWith("Connecting")) return instanceStatus;
    if (syncing) return "Syncing…";
    return ["Connected", "Saving", "Saved"].includes(status) ? "" : status;
  };

  return (
    <View class="min-h-0 flex-1 bg-background">
      <AppTitleBar showMenus={state().showMenus}
        search={<GlobalNoteSearch state={state} onSelect={(hit) => openNote(hit.id)} />} />
      <View class="min-h-0 flex-1 flex-row">
        <View class="w-[210px] shrink-0 border-r border-border bg-muted/30">
          <View class="h-9 flex-row gap-1 border-b border-border p-1">
            <Button selected={!state().showingTodos} onPress={() => Panda.showTodos(false)} class="flex-1 items-center justify-center rounded selected:bg-accent hover:bg-muted">
              <Text class="text-sm text-foreground">Notes</Text>
            </Button>
            <Button selected={state().showingTodos} onPress={() => Panda.showTodos(true)} class="flex-1 items-center justify-center rounded selected:bg-accent hover:bg-muted">
              <Text class="text-sm text-foreground">Todos</Text>
            </Button>
          </View>
          <Scroll class="min-h-0 flex-1 p-1">
            <If when={state().showingTodos} else={
              <>
                {nav("All Notes", "all", !state().selectedNotebook && !state().selectedTag && !state().pinnedOnly && !state().archivedOnly && !state().trash, () => Panda.filterNotebook(""))}
                {nav("Pinned", "pinned", state().pinnedOnly, () => Panda.showPinned(true))}
                <View class="mt-2 h-7 flex-row items-center justify-between px-2">
                  <Text class="text-xs text-muted-foreground">Notebooks</Text>
                  <NoteToolButton icon="plus" label="New notebook" testID="panda-new-notebook" onPress={() => Panda.promptNotebook()} />
                </View>
                <Each of={notebookTree(state().notebooks)} key={(row: NotebookNode) => row.id}>{(row) => renderNotebook(row, 0)}</Each>
                <If when={!!state().tags.length}>
                  <Text class="px-2 pb-1 pt-3 text-xs text-muted-foreground">Tags</Text>
                  <Each of={state().tags} key="index">{(tag) => nav(`# ${tag()}`, `tag:${tag()}`, state().selectedTag === tag(), () => Panda.filterTag(tag()))}</Each>
                </If>
                {nav("Archive", "archive", state().archivedOnly, () => Panda.showArchived(true))}
                {nav("Trash", "trash", state().trash, () => Panda.showTrash(true))}
              </>
            }>
              <Each of={["all", "inbox", "today", "upcoming", "completed", "trash"]} key={(filter: string) => filter}>
                {(filter) => <Button onPress={() => Panda.filterTodos(filter())} selected={state().todoFilter === filter()}
                  onContextMenu={(event) => context("tasks", filter(), event)}
                  class="h-7 items-start justify-center rounded px-2 hover:bg-muted selected:bg-accent">
                  <Text class="text-sm capitalize text-foreground">{filter()}</Text>
                </Button>}
              </Each>
            </If>
          </Scroll>
        </View>
        <View class="w-[300px] shrink-0 border-r border-border">
          <View class="h-10 flex-row items-center gap-1 border-b border-border px-2"
            onContextMenu={(event) => context(state().showingTodos ? "tasks" : "notes", "", event)}>
            <Text class="min-w-0 flex-1 truncate px-1 text-sm font-medium text-foreground">{state().showingTodos ? "Todos" : "Notes"}</Text>
            <If when={state().showingTodos} else={
              <>
                <NoteToolButton icon="pencil" label="Quick Capture" testID="panda-capture" onPress={openCapture} />
                <NoteToolButton icon="plus" label="New note" testID="panda-new-note" onPress={() => { if (!state().trash) Panda.createMemo(); }} />
              </>
            }>
              <NoteToolButton icon="plus" label="New Todo" testID="panda-new-todo-button" onPress={() => Panda.composeTodo()} />
            </If>
          </View>
          <If when={state().showingTodos}>
            <View class="gap-2 p-2">
              <Input value={taskQuery()} onChange={({ value }) => { taskQuery.set(value); taskNav.reset(); }}
                onFocus={taskNav.start} onBlur={taskNav.stop} placeholder="Search tasks" testID="panda-task-search"
                class="h-8 rounded border border-input px-2 text-xs text-foreground" />
              <If when={state().todoFilter !== "trash" && state().connected}>
                <View class="flex-row gap-1">
                  <Input ref={(input) => { todoInput = input; focusTodoComposer(); }} value={draft()}
                    onChange={({ value }) => draft.set(value)} onSubmit={addTodo} placeholder="Add a task"
                    accessibilityLabel="New Todo" testID="panda-new-todo" class="h-8 flex-1 rounded border border-input px-2 text-xs text-foreground" />
                  <Button onPress={addTodo} class="h-8 justify-center rounded bg-secondary px-2"><Text class="text-xs text-foreground">Add</Text></Button>
                </View>
              </If>
            </View>
          </If>
          <Scroll class="min-h-0 flex-1">
            <If when={state().showingTodos} else={
              <Each of={state().memos} key={(memo: PandaViewState["memos"][number]) => memo.id}>
                {(memo) => <View onContextMenu={(event) => context("note", memo().id, event)} class="border-b border-border p-1">
                  <Button accessibilityLabel={memo().title} selected={state().activeMemoId === memo().id}
                    onPress={() => openNote(memo().id)} class="w-full gap-1 rounded-(--radius) px-2 py-2 text-left hover:bg-muted selected:bg-accent">
                    <Text class="truncate text-sm font-medium text-foreground">{memo().title}</Text>
                    <Text class="truncate text-xs text-muted-foreground">{memo().excerpt}</Text>
                  </Button>
                </View>}
              </Each>
            }>
              <Each of={tasks()} key={(task: PandaViewState["todos"][number]) => task.id}>
                {(task) => <SearchResult highlighted={taskNav.selectedId() === task().id} onContextMenu={(event) => context("task", task().id, event)}>
                  <TaskRow todo={task()} selected={(taskNav.selectedId() || state().activeTodoId) === task().id} trash={state().todoFilter === "trash"} />
                </SearchResult>}
              </Each>
            </If>
          </Scroll>
        </View>
        <View class="min-w-0 flex-1">
          <If when={state().showingTodos} else={
            <If when={state().hasActiveMemo} else={
              <View class="flex-1 items-center justify-center gap-3">
                <Text class="text-sm text-muted-foreground">{state().serverUrl ? "Choose a note or create one" : "Connect to your Panda Server"}</Text>
                <If when={!state().connected}><Button onPress={openInstanceSettings} class="rounded bg-accent px-3 py-2"><Text class="text-sm text-foreground">Instance settings</Text></Button></If>
              </View>
            }>
              <View class="h-11 shrink-0 flex-row items-center gap-1 border-b border-border px-4">
                <Input value={state().activeTitle} onChange={({ value }) => Panda.editTitle(value)} readOnly={state().trash}
                  placeholder="Untitled" accessibilityLabel="Note title" testID="panda-note-title"
                  class="h-8 min-w-0 flex-1 rounded px-1 text-base font-semibold text-foreground" />
                <NoteToolButton icon={preview() ? "pencil" : "eye"} label={preview() ? "Edit" : "Preview"}
                  testID="panda-preview-toggle" active={preview()} onPress={togglePreview} />
                <If when={!!mainWindow && !state().trash}>
                  <NoteToolButton icon="arrowRight" label="Open in floating window" testID="panda-note-pop-out" onPress={() => popOut()} />
                </If>
                <NoteActions memoId={state().activeMemoId} />
              </View>
              <If when={editTags()}>
                <View class="flex-row items-center gap-2 border-b border-border px-4 py-1">
                  <Input value={tags()} onChange={({ value }) => tags.set(value)} accessibilityLabel="Note tags"
                    class="h-7 min-w-0 flex-1 rounded border border-input px-2 text-xs" />
                  <Button onPress={() => { Panda.updateTags(tags()); editTags.set(false); Shell.focusKeys(); }} class="px-2 py-1">
                    <Text class="text-xs text-foreground">Save tags</Text>
                  </Button>
                </View>
              </If>
              <View class="min-h-0 flex-1 items-center px-4 py-2">
                <View class="min-h-0 w-full max-w-[800px] flex-1">
                  <If when={state().editorDocId > 0 && !state().trash}>
                    <TextArea doc={state().editorDocId} shown={!preview() && !popout()} />
                  </If>
                  <If when={preview() || state().trash}>
                    <NotePreview state={state} testID="panda-note-preview" />
                  </If>
                </View>
              </View>
            </If>
          }>
            <TodoDetail state={state} />
          </If>
        </View>
      </View>
      <CommandLine testID="panda-status-bar" showMode={(state().showingTodos || state().hasActiveMemo) && !preview() && !popout()}
        workspaceStatus={workspaceStatus()} capturesWaiting={state().capturesWaiting}
        saveStatus={state().hasActiveMemo && !state().showingTodos && !popout() ? state().saveStatus : ""}
        saveConflict={state().conflict} />
    </View>
  );
}

import { colorScheme, effect, keymap, Scroll, signal, Text, UrlScheme, View, type ContextMenuEvent, type InputRef } from "nsh";
import { Button, Input } from "nsh/base";
import { currentWindow, GlobalShortcut, isAvailable as hasWindows, Window, type WindowRef } from "nsh/desktop";
import { CaptureEditor, Icon, Panda, type IconName, type PandaViewState, Shell, TextArea } from "nsvim-native";
import { AppTitleBar } from "./app-title-bar";
import { CommandLine } from "./command-line";
import { GlobalNoteSearch } from "./global-note-search";
import { NoteActions, NoteToolButton } from "./note-actions";
import { NotePreview } from "./note-preview";
import { NoteWindowHeader, openNoteWindow, POP_OUT_SHORTCUT } from "./note-window";
import { PromptOverlay } from "./prompt";
import { searchNavigation, SearchResult } from "./search-navigation";
import { openInstanceSettings } from "./settings/instance-focus";
import { TaskRow, TodoDetail } from "./todo-detail";
import { TodoSearchPopup } from "./todo-search";

const blank: PandaViewState = {
  confirmPermanentDelete: true, journalFolder: "Journal", showMenus: false, serverUrl: "", serverProfiles: [],
  instanceBusy: false, instanceStatus: "", connected: false, cachedWorkspace: false, capturesWaiting: 0, loading: false, syncing: false,
  status: "Connect to your Panda Server", notebooks: [], memos: [], todos: [], todoFilter: "all",
  activeTodoId: "", activeTodoTitle: "", activeTodoNote: "", activeTodoDueDate: "", activeTodoPriority: "",
  activeTodoLinkedMemoId: "", todoEditorDocId: 0, todoDirty: false, todoSaving: false, selectedNotebook: "",
  tags: [], selectedTag: "", pinnedOnly: false, archivedOnly: false, trash: false, search: "",
  globalSearch: { query: "", results: [], loading: false, localOnly: false, todos: [] }, showingTodos: false,
  todoComposerSeq: 0, uiCommand: "", uiCommandSeq: 0,
  prompt: { seq: 0, title: "", description: "", value: "", confirmLabel: "", cancelLabel: "" },
  hasActiveMemo: false, activeMemoId: "", activeNotebookId: "",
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
const TODO_FILTERS: { id: string; label: string; icon: IconName }[] = [
  { id: "all", label: "All Tasks", icon: "listTodo" },
  { id: "inbox", label: "Inbox", icon: "inbox" },
  { id: "today", label: "Today", icon: "calendarDays" },
  { id: "upcoming", label: "Upcoming", icon: "calendarClock" },
  { id: "completed", label: "Completed", icon: "circleCheck" },
  { id: "trash", label: "Trash", icon: "trash" },
];

function collectionTitle(view: PandaViewState): string {
  if (view.showingTodos) return TODO_FILTERS.find((item) => item.id === view.todoFilter)?.label ?? "Todos";
  if (view.trash) return "Trash";
  if (view.archivedOnly) return "Archive";
  if (view.pinnedOnly) return "Pinned";
  if (view.selectedTag) return `#${view.selectedTag}`;
  return view.notebooks.find((item) => item.id === view.selectedNotebook)?.name ?? "All Notes";
}

function shortDate(value: string): string {
  if (!value) return "";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n: number) => String(n).padStart(2, "0");
  const day = `${pad(date.getMonth() + 1)}/${pad(date.getDate())}`;
  return date.getFullYear() === new Date().getFullYear() ? day : `${date.getFullYear()}/${day}`;
}

function QuickCaptureWindow() {
  const win = currentWindow();
  const view = signal<PandaViewState | null>(null);
  const saving = signal(false);
  const error = signal("");
  // The capture is a vim buffer of its own: the window draws the editor Rust fills, so the
  // keys (and the mode) are the editor's. It binds when the window opens.
  effect(() => Panda.onChange((next) => view.set(next)));
  effect(() => { Panda.bindCapture(); });
  effect(() => win.on("close", () => Panda.closeCapture()));
  const doc = () => view()?.captureDoc ?? 0;
  async function submit() {
    if (saving()) return;
    const text = await Panda.captureText();
    if (!text.trim()) return;
    saving.set(true);
    error.set("");
    try {
      const message = await Panda.quickCapture(text);
      if (message) error.set(message);
      else win.close();
    } catch {
      error.set("Could not save this capture");
    } finally {
      saving.set(false);
    }
  }
  // The editor's hidden input has the keys while a capture is typed, so the binding comes
  // before it: Enter with Ctrl takes the capture instead of inserting a line.
  effect(() => keymap.bind("ctrl+enter", submit, { when: "always", scope: "window", overFocused: true }));
  // `:wq` here writes the capture and closes this window; `:q` only closes it. Neither quits
  // the app, which is what a quit would do if it reached the main window.
  let handledQuit = 0;
  effect(() => {
    const next = view();
    if (!next || next.uiCommandSeq === handledQuit) return;
    handledQuit = next.uiCommandSeq;
    if (next.uiCommand === "capture-submit") void submit();
    else if (next.uiCommand === "capture-close") win.close();
  });
  return (
    <CaptureEditor>
      <View class="min-h-0 flex-1 bg-background">
        <NoteWindowHeader title="Quick Capture" closeLabel="Close Quick Capture" closeTestID="quick-capture-close" onClose={() => win.close()} />
        <View class="min-h-0 flex-1 px-4 pb-2 pt-3" testID="quick-capture-body">
          <If when={doc() > 0}>
            <TextArea doc={doc()} />
          </If>
        </View>
        <If when={!!error()}>
          <Text class="shrink-0 px-4 pb-1 text-xs text-destructive" testID="quick-capture-error">{error()}</Text>
        </If>
        {/* The status line of the editor: the vim mode, its messages, and the key that takes
            the capture. There is no button; a capture is written as a note is. */}
        <CommandLine showMode testID="quick-capture-status"
          workspaceStatus={saving() ? "Saving…" : `${keymap.label("ctrl+enter")} to capture`} />
      </View>
    </CaptureEditor>
  );
}

function openCapture() {
  if (!hasWindows) return;
  // Bind the capture buffer before the window exists: it then draws the buffer at once, and a
  // key typed as the window opens cannot land in the note behind it.
  Panda.bindCapture();
  Window.open(QuickCaptureWindow, {
    // A normal window takes the keyboard. A panel may open without activating, and then the
    // keys (and the input method) go to the note behind it.
    id: "quick-capture", kind: "normal", frame: "none", titleBar: { style: "hidden" },
    title: "Quick Capture", defaultSize: { width: 640, height: 360 }, defaultPosition: "center",
    // Escape is the editor's key here (it leaves Insert mode), so the window does not close on it.
    activate: true, focusable: true, resizable: true, taskbar: false, closeOnEscape: false,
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
  // The tags editor opens over the note: a press on Save keeps what was typed, anything else
  // leaves the note's tags as they were.
  const closeTags = () => {
    editTags.set(false);
    Shell.focusKeys();
  };
  const saveTags = () => {
    Panda.updateTags(tags());
    closeTags();
  };
  const popOut = (pinned = false) => {
    if (!mainWindow || !state().hasActiveMemo || state().trash || state().showingTodos) return;
    const existing = popout();
    if (existing) { existing.focus(); return; }
    if (state().editorDocId === 0) Panda.bindEditor();
    popout.set(openNoteWindow(state, mainWindow, () => popout.set(null), pinned));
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
      case "toggle-todos": Panda.showTodos(!state().showingTodos); Shell.focusKeys(); break;
      case "toggle-theme": Panda.setTheme(colorScheme() === "dark" ? "light" : "dark"); Shell.focusKeys(); break;
    }
  });
  // Escape leaves the tags editor and keeps the note's tags as they were.
  effect(() => {
    if (!editTags()) return;
    return keymap.bind("escape", closeTags);
  });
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

  const nav = (label: string, icon: IconName, id: string, selected: boolean, action: () => void) => (
    <Button selected={selected} onPress={action} onContextMenu={(event) => context("notes", id, event)}
      testID={`panda-nav-${id}`} class="h-7 flex-row items-center gap-2 rounded-(--radius) px-2 hover:bg-primary/10 selected:bg-primary/15">
      <Icon name={icon} size={14} class="shrink-0 text-muted-foreground" />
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
          class="min-w-0 flex-1 flex-row items-center gap-1.5 rounded-(--radius) px-1 hover:bg-primary/10 selected:bg-primary/15">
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
    // Keep the caret in the composer so several tasks can be added in a row.
    todoInput?.focus();
  };

  // What autosave says about the open note. The workspace status stays quiet while it shows,
  // so the bar does not say "Synced" beside "Autosave · Saved".
  const saveStatus = () =>
    state().hasActiveMemo && !state().showingTodos && !popout() ? state().saveStatus : "";

  const workspaceStatus = () => {
    const { instanceBusy, instanceStatus, syncing, status } = state();
    if (instanceBusy && instanceStatus.startsWith("Connecting")) return instanceStatus;
    if (syncing) return "Syncing…";
    if (status === "Synced" && saveStatus()) return "";
    return ["Connected", "Saving", "Saved"].includes(status) ? "" : status;
  };

  return (
    <View class="min-h-0 flex-1 bg-background">
      <AppTitleBar showMenus={state().showMenus}
        search={<GlobalNoteSearch state={state} onSelect={(hit) => openNote(hit.id)} />} />
      <View class="min-h-0 flex-1 flex-row">
        <View class="w-[210px] shrink-0 border-r border-border bg-muted">
          <View class="h-11 flex-row items-center gap-1 border-b border-border px-2">
            <Button selected={!state().showingTodos} onPress={() => Panda.showTodos(false)} class="h-7 flex-1 flex-row items-center justify-center gap-1.5 rounded-[6px] selected:bg-background hover:bg-primary/10">
              <Icon name="notebook" size={15} class={!state().showingTodos ? "text-primary" : "text-muted-foreground"} />
              <Text class={!state().showingTodos ? "text-sm font-semibold text-primary" : "text-sm text-muted-foreground"}>Notes</Text>
            </Button>
            <Button selected={state().showingTodos} onPress={() => Panda.showTodos(true)} class="h-7 flex-1 flex-row items-center justify-center gap-1.5 rounded-[6px] selected:bg-background hover:bg-primary/10">
              <Icon name="listTodo" size={15} class={state().showingTodos ? "text-primary" : "text-muted-foreground"} />
              <Text class={state().showingTodos ? "text-sm font-semibold text-primary" : "text-sm text-muted-foreground"}>Todos</Text>
            </Button>
          </View>
          <Scroll class="min-h-0 flex-1 p-2">
            <If when={state().showingTodos} else={
              <>
                {nav("All Notes", "notebook", "all", !state().selectedNotebook && !state().selectedTag && !state().pinnedOnly && !state().archivedOnly && !state().trash, () => Panda.filterNotebook(""))}
                {nav("Pinned", "pin", "pinned", state().pinnedOnly, () => Panda.showPinned(true))}
                <View class="mt-3 h-7 flex-row items-center justify-between px-2">
                  <Text class="text-xs font-semibold text-muted-foreground">Notebooks</Text>
                  <NoteToolButton icon="plus" label="New notebook" testID="panda-new-notebook" onPress={() => Panda.promptNotebook()} />
                </View>
                <Each of={notebookTree(state().notebooks)} key={(row: NotebookNode) => row.id}>{(row) => renderNotebook(row, 0)}</Each>
                <If when={!!state().tags.length}>
                  <Text class="px-2 pb-1 pt-3 text-xs font-semibold text-muted-foreground">Tags</Text>
                  <View class="flex-row flex-wrap gap-1 px-2">
                    <Each of={state().tags} key="index">{(tag) =>
                      <Button selected={state().selectedTag === tag()} onPress={() => Panda.filterTag(tag())}
                        onContextMenu={(event) => context("notes", `tag:${tag()}`, event)}
                        testID={`panda-nav-tag:${tag()}`}
                        class="h-6 max-w-[178px] flex-row items-center gap-1 rounded-[6px] bg-background px-1.5 hover:bg-primary/10 selected:bg-primary/15">
                        <Icon name="hash" size={12} class="shrink-0 text-muted-foreground" />
                        <Text class="truncate text-xs text-foreground">{tag()}</Text>
                      </Button>}
                    </Each>
                  </View>
                </If>
                {nav("Archive", "archive", "archive", state().archivedOnly, () => Panda.showArchived(true))}
                {nav("Trash", "trash", "trash", state().trash, () => Panda.showTrash(true))}
              </>
            }>
              <Each of={TODO_FILTERS} key={(filter: (typeof TODO_FILTERS)[number]) => filter.id}>{(filter) =>
                <Button onPress={() => Panda.filterTodos(filter().id)} selected={state().todoFilter === filter().id}
                  onContextMenu={(event) => context("tasks", filter().id, event)}
                  class="h-7 flex-row items-center gap-2 rounded px-2 hover:bg-primary/10 selected:bg-primary/15">
                  <Icon name={filter().icon} size={14} class="shrink-0 text-muted-foreground" />
                  <Text class="text-sm text-foreground">{filter().label}</Text>
                </Button>}
              </Each>
            </If>
          </Scroll>
        </View>
        <View class="w-[300px] shrink-0 border-r border-border bg-background">
          <View class="h-11 flex-row items-center gap-1 border-b border-border px-2"
            onContextMenu={(event) => context(state().showingTodos ? "tasks" : "notes", "", event)}>
            <Text class="min-w-0 shrink truncate pl-1 text-sm font-semibold text-foreground">{collectionTitle(state())}</Text>
            <Text class="shrink-0 px-1 text-xs text-muted-foreground">{state().showingTodos ? tasks().length : state().memos.length}</Text>
            <View class="flex-1" />
            <If when={state().showingTodos} else={
              <>
                <NoteToolButton icon="zap" label="Quick Capture" testID="panda-capture" onPress={openCapture} />
                <NoteToolButton icon="plus" label="New note" testID="panda-new-note" onPress={() => { if (!state().trash) Panda.createMemo(); }} />
              </>
            }>
              <NoteToolButton icon="plus" label="New Todo" testID="panda-new-todo-button" onPress={() => todoInput?.focus()} />
            </If>
          </View>
          <If when={state().showingTodos}>
            <View class="gap-2 p-2">
              <Input value={taskQuery()} onChange={({ value }) => { taskQuery.set(value); taskNav.reset(); }}
                onFocus={taskNav.start} onBlur={taskNav.stop} placeholder="Search tasks" testID="panda-task-search"
                class="h-8 rounded border border-input px-2 text-xs text-foreground" />
              <If when={state().todoFilter !== "trash" && state().connected}>
                <View class="flex-row gap-1">
                  <Input ref={(input) => { todoInput = input; }} value={draft()}
                    onChange={({ value }) => draft.set(value)} onSubmit={addTodo} placeholder="Add a task"
                    accessibilityLabel="New Todo" testID="panda-new-todo" class="h-8 flex-1 rounded border border-input px-2 text-xs text-foreground" />
                  <Button onPress={addTodo} class="h-8 justify-center rounded bg-secondary px-2"><Text class="text-xs text-foreground">Add</Text></Button>
                </View>
              </If>
            </View>
          </If>
          <Scroll class="min-h-0 flex-1 py-1">
            <If when={state().showingTodos} else={
              <Each of={state().memos} key={(memo: PandaViewState["memos"][number]) => memo.id}>
                {(memo) => <View onContextMenu={(event) => context("note", memo().id, event)} class="px-2 py-0.5">
                  <Button accessibilityLabel={memo().title} selected={state().activeMemoId === memo().id}
                    onPress={() => openNote(memo().id)} class="w-full flex-row items-center gap-2 rounded-[6px] py-2 pr-2 text-left"
                    classList={{ "bg-primary/12": state().activeMemoId === memo().id, "hover:bg-muted": state().activeMemoId !== memo().id }}>
                    <View class="w-[3px] h-7 rounded-[2px]" classList={{ "bg-primary": state().activeMemoId === memo().id }} />
                    <View class="min-w-0 flex-1 gap-1">
                      <View class="flex-row items-center gap-1.5">
                        <If when={memo().isPinned}><Icon name="pin" size={12} class="shrink-0 text-primary" /></If>
                        <Text class="min-w-0 flex-1 truncate text-sm font-semibold text-foreground">{memo().title || "Untitled"}</Text>
                        <Text class="shrink-0 text-[11px] text-muted-foreground">{shortDate(memo().updatedAt)}</Text>
                      </View>
                      <If when={!!memo().excerpt}>
                        <Text class="truncate text-xs text-muted-foreground">{memo().excerpt}</Text>
                      </If>
                    </View>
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
        <View class="min-w-0 flex-1 bg-background">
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
                  testID="panda-preview-toggle" active={preview()} tooltipPlacement="bottom" onPress={togglePreview} />
                <If when={!!mainWindow && !state().trash}>
                  <NoteToolButton icon="pictureInPicture" label="Open in floating window" shortcut={POP_OUT_SHORTCUT}
                    testID="panda-note-pop-out" tooltipPlacement="bottom" onPress={() => popOut()} />
                </If>
                <NoteActions memoId={state().activeMemoId} tooltipPlacement="bottom" />
              </View>
              <If when={editTags()}>
                <View class="flex-row items-center gap-2 border-b border-border px-4 py-1" testID="panda-note-tags-editor">
                  <Input value={tags()} onChange={({ value }) => tags.set(value)} accessibilityLabel="Note tags" autoFocus
                    onSubmit={saveTags} testID="panda-note-tags"
                    class="h-7 min-w-0 flex-1 rounded border border-input px-2 text-xs text-foreground" />
                  <Button onPress={saveTags} testID="panda-note-tags-save"
                    class="h-7 items-center justify-center rounded-(--radius) px-2 hover:bg-primary/12">
                    <Text class="text-xs text-foreground">Save tags</Text>
                  </Button>
                  <Button onPress={closeTags} accessibilityLabel="Close the tags editor" testID="panda-note-tags-close"
                    class="size-7 shrink-0 items-center justify-center rounded-(--radius) hover:bg-primary/12">
                    <Icon name="x" size={14} class="text-muted-foreground" />
                  </Button>
                </View>
              </If>
              <View class="min-h-0 flex-1 items-center px-5 py-3">
                <View class="min-h-0 w-full max-w-[800px] flex-1">
                  <If when={!!popout()}>
                    <View class="h-full items-center justify-center gap-3" testID="panda-note-popped-hint">
                      <Text class="text-sm text-muted-foreground">This note is open in a floating window.</Text>
                      <Button onPress={() => popout()?.focus()} class="rounded-(--radius) bg-accent px-3 py-2">
                        <Text class="text-sm text-foreground">Back to floating window · {keymap.label(POP_OUT_SHORTCUT)}</Text>
                      </Button>
                    </View>
                  </If>
                  <If when={state().editorDocId > 0 && !state().trash && !preview() && !popout()}>
                    <TextArea doc={state().editorDocId} />
                  </If>
                  <If when={(preview() || state().trash) && !popout()}>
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
        saveStatus={saveStatus()}
        saveConflict={state().conflict} />
      <PromptOverlay state={state} />
      <TodoSearchPopup state={state} />
    </View>
  );
}

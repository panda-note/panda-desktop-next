import { Clipboard, keymap, Scroll, signal, Text, View } from "nsh";
import { Button, Input, RichEditor, TextView, createRichEditor, setBlockType, toggleMark, wrapIn, wrapInList } from "nsh/base";
import { Panda, type PandaViewState, Shell } from "nsvim-native";

const blank: PandaViewState = {
  confirmPermanentDelete: true,
  serverUrl: "",
  serverProfiles: [],
  connected: false,
  loading: false,
  status: "Connect to your Panda Server",
  notebooks: [],
  memos: [],
  todos: [],
  todoFilter: "all",
  activeTodoId: "",
  activeTodoTitle: "",
  activeTodoNote: "",
  activeTodoDueDate: "",
  activeTodoPriority: "",
  activeTodoLinkedMemoId: "",
  selectedNotebook: "",
  tags: [],
  selectedTag: "",
  pinnedOnly: false,
  archivedOnly: false,
  trash: false,
  search: "",
  showingTodos: false,
  hasActiveMemo: false,
  activeMemoId: "",
  activeNotebookId: "",
  activeTitle: "",
  activeTags: "",
  markdown: "",
  saving: false,
  conflict: false,
};

function cleanMarkdown(markdown: string) {
  const lines = markdown.split("\n").map((line) => line.trimEnd());
  const cleaned: string[] = [];
  for (const line of lines) {
    if (!line.trim() && !cleaned.at(-1)?.trim()) continue;
    cleaned.push(line);
  }
  const result = cleaned.join("\n").trim();
  return result ? `${result}\n` : "";
}

function press(action: () => void) {
  return () => {
    action();
    Shell.focusKeys();
  };
}

export function PandaDesktop(props: { onOpenEditor: () => void }) {
  const state = signal<PandaViewState>(blank);
  const server = signal("");
  const token = signal("");
  const sessionTokens = new Map<string, string>();
  const search = signal("");
  const todoSearch = signal("");
  const todoDraft = signal("");
  const notebookDraft = signal("");
  const notebookName = signal("");
  const attachmentPath = signal("");
  const preview = signal(false);
  const tagDraft = signal("");
  const tagMemo = signal("");
  const confirmPermanentDelete = signal("");
  const confirmNotebookDelete = signal("");
  const quickCaptureOpen = signal(false);
  const preferencesOpen = signal(false);
  const quickCaptureTitle = signal("");
  const quickCaptureMarkdown = signal("");
  const richEditor = createRichEditor({ content: "", format: "markdown", plugins: ["starter", "markdown"] });
  const activeEditorMemo = signal("");
  const syncingEditorMarkdown = signal<string | null>(null);
  keymap.bind("mod+n", () => { if (state().connected) Panda.createMemo(); });
  keymap.bind("mod+r", () => { if (state().connected) Panda.refresh(); });
  keymap.bind("ctrl+shift+space", () => { if (state().connected) quickCaptureOpen.set(true); });
  keymap.bind("ctrl+shift+v", async () => {
    const image = await Clipboard.readImage();
    if (image) Panda.uploadClipboardImage(image.url);
  });
  Panda.onChange((next) => {
    state.set(next);
    if (next.activeMemoId !== activeEditorMemo() || richEditor.getMarkdown() !== next.markdown) {
      syncingEditorMarkdown.set(next.markdown);
      richEditor.setContent(next.markdown, "markdown");
      activeEditorMemo.set(next.activeMemoId);
    }
    if (next.serverUrl && !server()) server.set(next.serverUrl);
    if (next.search !== search()) search.set(next.search);
    if (!next.loading && next.status === "Quick capture saved") {
      quickCaptureTitle.set("");
      quickCaptureMarkdown.set("");
      quickCaptureOpen.set(false);
    }
    if (next.activeMemoId !== tagMemo()) {
      tagMemo.set(next.activeMemoId);
      tagDraft.set(next.activeTags);
    }
  });

  return (
    <View class="flex-1 min-h-0 bg-background">
      <View class="h-11 shrink-0 flex-row items-center gap-3 border-b border-border px-4">
        <Text class="text-base font-semibold text-foreground">Panda Desktop Next</Text>
        <Text class="text-xs text-muted-foreground">{state().status}</Text>
        <View class="flex-1" />
        <Button onPress={press(props.onOpenEditor)} class="h-7 rounded-(--radius) px-2 hover:bg-muted">
          <Text class="text-xs text-muted-foreground">Code editor</Text>
        </Button>
        <Button onPress={press(() => Shell.openSettings())} class="h-7 rounded-(--radius) px-2 hover:bg-muted">
          <Text class="text-xs text-muted-foreground">Settings</Text>
        </Button>
        <Button onPress={press(() => preferencesOpen.set(!preferencesOpen()))} class="h-7 rounded-(--radius) px-2 hover:bg-muted">
          <Text class="text-xs text-muted-foreground">Panda settings</Text>
        </Button>
        <Button onPress={press(() => quickCaptureOpen.set(!quickCaptureOpen()))} disabled={!state().connected} class="h-7 rounded-(--radius) px-2 hover:bg-muted disabled:opacity-40">
          <Text class="text-xs text-muted-foreground">Quick capture</Text>
        </Button>
        <If when={state().saving}>
          <Text class="text-xs text-muted-foreground">Saving</Text>
        </If>
        <If when={state().conflict}>
          <Text class="text-xs text-destructive">Conflict copy created</Text>
        </If>
        <Button onPress={press(() => Panda.createMemo())} disabled={!state().connected || state().loading || state().trash} class="h-7 rounded-(--radius) bg-primary px-3 disabled:opacity-40">
          <Text class="text-xs font-medium text-primary-foreground">New note</Text>
        </Button>
      </View>

      <If when={preferencesOpen()}>
        <View class="shrink-0 flex-row items-center gap-3 border-b border-border bg-muted/30 px-4 py-2">
          <Text class="text-xs font-semibold text-foreground">Panda workspace</Text>
          <Button onPress={press(() => Panda.setConfirmPermanentDelete(!state().confirmPermanentDelete))} class="rounded-(--radius) px-2 py-1 hover:bg-muted">
            <Text class="text-xs text-muted-foreground">{state().confirmPermanentDelete ? "✓ Confirm permanent deletion" : "Permanent deletion confirmation off"}</Text>
          </Button>
          <Text class="text-xs text-muted-foreground">Ctrl+Shift+Space Quick Capture · Ctrl+Shift+V paste image · Mod+N new note · Mod+R refresh</Text>
        </View>
      </If>

      <If when={quickCaptureOpen()}>
        <View class="shrink-0 gap-2 border-b border-border bg-muted/30 px-4 py-3">
          <View class="flex-row items-center gap-2">
            <Text class="w-24 text-xs font-semibold text-muted-foreground">Quick capture</Text>
            <Input value={quickCaptureTitle()} onChange={({ value }) => quickCaptureTitle.set(value)} placeholder="Title (optional)" class="h-8 flex-1 rounded-(--radius) border border-input bg-background px-2 text-sm text-foreground" accessibilityLabel="Quick capture title" />
          <Button onPress={press(() => Panda.quickCapture(quickCaptureTitle(), quickCaptureMarkdown()))} disabled={!state().connected || state().loading || !quickCaptureMarkdown().trim()} class="h-8 rounded-(--radius) bg-primary px-3 disabled:opacity-40">
              <Text class="text-xs font-medium text-primary-foreground">Save</Text>
            </Button>
            <Button onPress={press(() => quickCaptureOpen.set(false))} class="h-8 rounded-(--radius) px-2 hover:bg-muted">
              <Text class="text-xs text-muted-foreground">Close</Text>
            </Button>
          </View>
          <Input value={quickCaptureMarkdown()} onChange={({ value }) => quickCaptureMarkdown.set(value)} multiline autoFocus={quickCaptureOpen()} placeholder="Capture an idea, task, or note…" class="min-h-20 rounded-(--radius) border border-input bg-background px-3 py-2 text-sm text-foreground" accessibilityLabel="Quick capture content" />
        </View>
      </If>

      <View class="flex-1 min-h-0 flex-row">
        <View class="w-[210px] shrink-0 border-r border-border bg-muted/30">
          <View class="h-10 flex-row items-center px-3">
            <Text class="text-xs font-semibold uppercase text-muted-foreground">Workspace</Text>
          </View>
          <View class="gap-1 px-2 pb-2">
            <Button onPress={press(() => Panda.showTodos(false))} class={`h-8 items-start justify-center rounded-(--radius) px-2 ${!state().showingTodos ? "bg-accent" : "hover:bg-muted"}`}>
              <Text class={`text-sm ${!state().showingTodos ? "text-accent-foreground" : "text-foreground"}`}>Notes</Text>
            </Button>
            <Button onPress={press(() => Panda.showTodos(true))} class={`h-8 items-start justify-center rounded-(--radius) px-2 ${state().showingTodos ? "bg-accent" : "hover:bg-muted"}`}>
              <Text class={`text-sm ${state().showingTodos ? "text-accent-foreground" : "text-foreground"}`}>Tasks</Text>
            </Button>
          </View>
          <If when={!state().showingTodos}>
            <View class="flex-row items-center justify-between px-3 pb-1 pt-2">
              <Text class="text-xs font-semibold uppercase text-muted-foreground">Notebooks</Text>
              <Button onPress={press(() => Panda.createNotebook(notebookDraft(), ""))} accessibilityLabel="Create notebook" class="rounded-(--radius) px-2 py-1 hover:bg-muted">
                <Text class="text-xs text-muted-foreground">+ New</Text>
              </Button>
            </View>
            <View class="flex-row gap-1 px-2 pb-2">
              <Input value={notebookDraft()} onChange={({ value }) => notebookDraft.set(value)} onSubmit={() => { Panda.createNotebook(notebookDraft(), ""); notebookDraft.set(""); }} placeholder="Notebook name" class="h-7 flex-1 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" accessibilityLabel="New notebook name" />
            </View>
            <If when={!!state().selectedNotebook}>
              <View class="flex-row gap-1 px-2 pb-2">
                <Input value={notebookName()} onChange={({ value }) => notebookName.set(value)} placeholder="Rename selected" class="h-7 flex-1 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" accessibilityLabel="Rename selected notebook" />
                <Button onPress={press(() => { Panda.renameNotebook(state().selectedNotebook, notebookName()); notebookName.set(""); })} class="h-7 items-center justify-center rounded-(--radius) bg-secondary px-2">
                  <Text class="text-[10px] text-secondary-foreground">Rename</Text>
                </Button>
                <Button onPress={press(() => {
                  if (confirmNotebookDelete() === state().selectedNotebook) {
                    Panda.deleteNotebook(state().selectedNotebook);
                    confirmNotebookDelete.set("");
                  } else {
                    confirmNotebookDelete.set(state().selectedNotebook);
                  }
                })} disabled={state().loading} class="h-7 items-center justify-center rounded-(--radius) px-2 hover:bg-destructive/10 disabled:opacity-40">
                  <Text class="text-[10px] text-destructive">{confirmNotebookDelete() === state().selectedNotebook ? "Confirm" : "Delete"}</Text>
                </Button>
              </View>
              <Button onPress={press(() => { Panda.createNotebook(notebookDraft(), state().selectedNotebook); notebookDraft.set(""); })} disabled={!notebookDraft().trim()} class="mx-2 mb-2 h-7 items-center justify-center rounded-(--radius) bg-secondary px-2 disabled:opacity-40">
                <Text class="text-[10px] text-secondary-foreground">Add child notebook</Text>
              </Button>
            </If>
          <Scroll class="flex-1 px-2">
            <Button onPress={press(() => Panda.filterNotebook(""))} class={`h-8 flex-row items-center rounded-(--radius) px-2 ${!state().trash && !state().archivedOnly && !state().selectedNotebook && !state().selectedTag && !state().pinnedOnly ? "bg-accent" : "hover:bg-muted"}`}>
              <Text class={`text-sm ${!state().trash && !state().archivedOnly && !state().selectedNotebook && !state().selectedTag && !state().pinnedOnly ? "text-accent-foreground" : "text-foreground"}`}>All notes</Text>
            </Button>
            <Button onPress={press(() => Panda.showPinned(!state().pinnedOnly))} class={`h-8 flex-row items-center rounded-(--radius) px-2 ${state().pinnedOnly ? "bg-accent" : "hover:bg-muted"}`}>
              <Text class={`text-sm ${state().pinnedOnly ? "text-accent-foreground" : "text-foreground"}`}>Pinned</Text>
            </Button>
            <Button onPress={press(() => Panda.showArchived(!state().archivedOnly))} class={`h-8 flex-row items-center rounded-(--radius) px-2 ${state().archivedOnly ? "bg-accent" : "hover:bg-muted"}`}>
              <Text class={`text-sm ${state().archivedOnly ? "text-accent-foreground" : "text-foreground"}`}>Archive</Text>
            </Button>
            <Button onPress={press(() => Panda.showTrash(!state().trash))} class={`h-8 flex-row items-center rounded-(--radius) px-2 ${state().trash ? "bg-accent" : "hover:bg-muted"}`}>
              <Text class={`text-sm ${state().trash ? "text-accent-foreground" : "text-foreground"}`}>Trash</Text>
            </Button>
            <Each of={state().notebooks} key={(notebook: PandaViewState["notebooks"][number]) => notebook.id}>
              {(notebook) => (
                <View class={`h-8 flex-row items-center rounded-(--radius) ${state().selectedNotebook === notebook().id ? "bg-accent" : "hover:bg-muted"}`}>
                  <Button onPress={press(() => { Panda.filterNotebook(notebook().id); notebookName.set(notebook().name); })} class="min-w-0 flex-1 flex-row items-center justify-between px-2">
                    <Text class={`truncate text-sm ${state().selectedNotebook === notebook().id ? "text-accent-foreground" : "text-foreground"}`}>{`${"  ".repeat(notebook().depth)}${notebook().name}`}</Text>
                    <Text class="text-xs text-muted-foreground">{String(notebook().memoCount)}</Text>
                  </Button>
                  <View class="flex-row pr-1">
                    <Button onPress={press(() => Panda.moveNotebook(notebook().id, -1))} accessibilityLabel={`Move ${notebook().name} up`} disabled={state().loading} class="rounded px-1 hover:bg-background disabled:opacity-30">
                      <Text class="text-[10px] text-muted-foreground">↑</Text>
                    </Button>
                    <Button onPress={press(() => Panda.moveNotebook(notebook().id, 1))} accessibilityLabel={`Move ${notebook().name} down`} disabled={state().loading} class="rounded px-1 hover:bg-background disabled:opacity-30">
                      <Text class="text-[10px] text-muted-foreground">↓</Text>
                    </Button>
                  </View>
                </View>
              )}
            </Each>
            <If when={state().tags.length > 0}>
              <Text class="px-2 pb-1 pt-4 text-xs font-semibold uppercase text-muted-foreground">Tags</Text>
              <Each of={state().tags} key="index">
                {(tag) => (
                  <Button onPress={press(() => Panda.filterTag(tag()))} class={`h-7 flex-row items-center rounded-(--radius) px-2 ${state().selectedTag === tag() ? "bg-accent" : "hover:bg-muted"}`}>
                    <Text class={`truncate text-xs ${state().selectedTag === tag() ? "text-accent-foreground" : "text-muted-foreground"}`}>{`# ${tag()}`}</Text>
                  </Button>
                )}
              </Each>
            </If>
          </Scroll>
          </If>
          <View class="gap-2 border-t border-border p-3">
            <Text class="text-xs font-medium text-muted-foreground">Server address</Text>
            <Input value={server()} onChange={({ value }) => { server.set(value); token.set(sessionTokens.get(value.trim()) ?? ""); }} placeholder="http://127.0.0.1:8787/api/v1" class="h-8 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" />
            <Text class="text-xs font-medium text-muted-foreground">API token</Text>
            <Input value={token()} onChange={({ value }) => { token.set(value); sessionTokens.set(server().trim(), value); }} masked placeholder="Paste an API token" class="h-8 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" />
            <Button onPress={press(() => Panda.connect(server().trim(), token().trim()))} disabled={state().loading || !server().trim()} class="h-8 items-center justify-center rounded-(--radius) bg-secondary px-3 disabled:opacity-40">
              <Text class="text-sm text-secondary-foreground">{state().connected ? "Reconnect" : "Connect"}</Text>
            </Button>
            <If when={state().serverProfiles.length > 1}>
              <Text class="text-[10px] font-medium text-muted-foreground">Recent servers</Text>
              <View class="flex-row flex-wrap gap-1">
                <Each of={state().serverProfiles} key={(url: string) => url}>
                  {(url) => (
                    <Button onPress={press(() => { server.set(url()); token.set(sessionTokens.get(url()) ?? ""); })} class="max-w-full rounded-(--radius) px-1.5 py-1 hover:bg-muted">
                      <Text class="max-w-40 truncate text-[10px] text-muted-foreground">{url()}</Text>
                    </Button>
                  )}
                </Each>
              </View>
            </If>
            <Text class="text-xs text-muted-foreground">API tokens are saved in the operating system credential store.</Text>
          </View>
        </View>

        <View class="w-[300px] shrink-0 border-r border-border">
          <View class="h-10 flex-row items-center justify-between border-b border-border px-3">
            <Text class="text-xs font-semibold uppercase text-muted-foreground">{state().showingTodos ? "Tasks" : state().trash ? "Trash" : state().archivedOnly ? "Archive" : "Notes"}</Text>
            <Text class="text-xs text-muted-foreground">{String(state().showingTodos ? state().todos.filter((todo) => todo.title.toLowerCase().includes(todoSearch().trim().toLowerCase())).length : state().memos.length)}</Text>
            <Button onPress={press(() => state().showingTodos ? Panda.filterTodos(state().todoFilter) : Panda.refresh())} accessibilityLabel={state().showingTodos ? "Refresh tasks" : "Refresh notes"} disabled={state().loading} class="rounded-(--radius) px-2 py-1 hover:bg-muted disabled:opacity-40">
              <Text class="text-xs text-muted-foreground">Refresh</Text>
            </Button>
          </View>
          <If when={!state().showingTodos}>
            <View class="px-2 py-2">
              <Input value={search()} onChange={({ value }) => { search.set(value); Panda.search(value); }} placeholder="Search notes" class="h-8 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" accessibilityLabel="Search notes" />
            </View>
          </If>
          <If when={state().showingTodos}>
            <View class="px-2 py-2">
              <Input value={todoSearch()} onChange={({ value }) => todoSearch.set(value)} placeholder="Search tasks" class="h-8 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" accessibilityLabel="Search tasks" />
            </View>
            <View class="flex-row flex-wrap gap-1 px-2 pt-2">
              <Each of={["all", "inbox", "today", "upcoming", "completed", "trash"]} key={(filter: string) => filter}>
                {(filter) => (
                  <Button onPress={press(() => Panda.filterTodos(filter()))} class={`rounded-(--radius) px-2 py-1 ${state().todoFilter === filter() ? "bg-accent" : "hover:bg-muted"}`}>
                    <Text class={`text-[10px] ${state().todoFilter === filter() ? "text-accent-foreground" : "text-muted-foreground"}`}>{filter()}</Text>
                  </Button>
                )}
              </Each>
            </View>
            <View class="flex-row gap-1 px-2 py-2">
              <Input value={todoDraft()} onChange={({ value }) => todoDraft.set(value)} onSubmit={() => { Panda.addTodo(todoDraft()); todoDraft.set(""); }} placeholder="Add a task" class="h-8 flex-1 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" />
              <Button onPress={press(() => { Panda.addTodo(todoDraft()); todoDraft.set(""); })} class="h-8 items-center justify-center rounded-(--radius) bg-secondary px-2">
                <Text class="text-xs text-secondary-foreground">Add</Text>
              </Button>
            </View>
          </If>
          <Scroll class="flex-1">
            <If when={!state().showingTodos}>
            <Each of={state().memos} key={(memo: PandaViewState["memos"][number]) => memo.id}>
              {(memo) => (
                <View class="flex-row items-center border-b border-border px-2 py-2">
                  <Button onPress={press(() => state().trash ? Panda.restoreMemo(memo().id) : Panda.openMemo(memo().id))} class="flex-1 min-w-0 gap-1 rounded-(--radius) px-1 py-1 text-left hover:bg-muted">
                    <Text class="truncate text-sm font-medium text-foreground">{memo().title}</Text>
                    <Text class="max-h-9 text-xs text-muted-foreground">{memo().excerpt}</Text>
                    <If when={!!memo().updatedAt}><Text class="text-[10px] text-muted-foreground">{memo().updatedAt}</Text></If>
                  </Button>
                  <If when={!state().trash}>
                    <Button onPress={press(() => Panda.togglePin(memo().id))} accessibilityLabel={memo().isPinned ? "Unpin note" : "Pin note"} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-muted">
                      <Text class="text-[10px] text-muted-foreground">{memo().isPinned ? "Pinned" : "Pin"}</Text>
                    </Button>
                  </If>
                  <If when={state().trash}>
                    <Button onPress={press(() => Panda.restoreMemo(memo().id))} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-muted">
                      <Text class="text-[10px] text-muted-foreground">Restore</Text>
                    </Button>
                    <Button onPress={press(() => {
                      if (!state().confirmPermanentDelete || confirmPermanentDelete() === memo().id) {
                        Panda.deleteMemoPermanently(memo().id);
                        confirmPermanentDelete.set("");
                      } else {
                        confirmPermanentDelete.set(memo().id);
                      }
                    })} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-destructive/10">
                      <Text class="text-[10px] text-destructive">{confirmPermanentDelete() === memo().id ? "Delete forever?" : "Delete"}</Text>
                    </Button>
                  </If>
                  <If when={!state().trash}>
                    <Button onPress={press(() => Panda.toggleArchive(memo().id))} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-muted">
                      <Text class="text-[10px] text-muted-foreground">{memo().isArchived ? "Unarchive" : "Archive"}</Text>
                    </Button>
                    <Button onPress={press(() => Panda.trashMemo(memo().id))} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-muted">
                      <Text class="text-[10px] text-muted-foreground">Trash</Text>
                    </Button>
                  </If>
                </View>
              )}
            </Each>
            <If when={!state().memos.length && state().connected}>
              <Text class="p-4 text-sm text-muted-foreground">No notes in this notebook yet.</Text>
            </If>
            <If when={!state().connected}>
              <Text class="p-4 text-sm text-muted-foreground">Connect to Panda Server to load your notes.</Text>
            </If>
            </If>
            <If when={state().showingTodos}>
              <Each of={state().todos.filter((todo) => todo.title.toLowerCase().includes(todoSearch().trim().toLowerCase()))} key={(todo: PandaViewState["todos"][number]) => todo.id}>
                {(todo) => (
                  <View class="flex-row items-center border-b border-border">
                    <Button onPress={press(() => Panda.toggleTodo(todo().id))} disabled={state().todoFilter === "trash"} accessibilityLabel={todo().completed ? "Reopen task" : "Complete task"} class="min-h-10 shrink-0 items-center justify-center px-3 hover:bg-muted disabled:opacity-60">
                      <View class={`size-4 items-center justify-center rounded-(--radius) border ${todo().completed ? "border-primary bg-primary" : "border-input bg-background"}`}>
                        <If when={todo().completed}><Text class="text-[10px] text-primary-foreground">Done</Text></If>
                      </View>
                    </Button>
                    <Button onPress={press(() => Panda.selectTodo(todo().id))} class={`min-h-10 flex-1 flex-row items-center gap-2 px-1 py-2 text-left hover:bg-muted ${state().activeTodoId === todo().id ? "bg-accent" : ""}`}>
                      <View class="flex-1 min-w-0">
                        <Text class={`text-sm ${todo().completed ? "text-muted-foreground line-through" : "text-foreground"}`}>{todo().title}</Text>
                        <If when={!!todo().dueDate}><Text class="text-[10px] text-muted-foreground">{`Due ${todo().dueDate}`}</Text></If>
                        <If when={!!todo().note}><Text class="truncate text-[10px] text-muted-foreground">{todo().note}</Text></If>
                      </View>
                      <If when={todo().priority > 0}><Text class="text-[10px] text-muted-foreground">{`P${todo().priority}`}</Text></If>
                    </Button>
                    <If when={state().todoFilter === "trash"}>
                      <Button onPress={press(() => Panda.restoreTodo(todo().id))} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-muted">
                        <Text class="text-[10px] text-muted-foreground">Restore</Text>
                      </Button>
                    </If>
                    <If when={state().todoFilter !== "trash"}>
                      <Button onPress={press(() => Panda.trashTodo(todo().id))} class="shrink-0 rounded-(--radius) px-2 py-1 hover:bg-muted">
                        <Text class="text-[10px] text-muted-foreground">Trash</Text>
                      </Button>
                    </If>
                  </View>
                )}
              </Each>
              <If when={state().connected && state().todos.length > 0 && !state().todos.some((todo) => todo.title.toLowerCase().includes(todoSearch().trim().toLowerCase()))}>
                <Text class="p-4 text-sm text-muted-foreground">No tasks match this search.</Text>
              </If>
              <If when={!state().connected}><Text class="p-4 text-sm text-muted-foreground">Connect to Panda Server to load tasks.</Text></If>
            </If>
          </Scroll>
        </View>

        <View class="flex-1 min-w-0">
          <If when={state().showingTodos} else={<If when={state().hasActiveMemo} else={<View class="flex-1 items-center justify-center"><Text class="text-sm text-muted-foreground">Choose a note or create one.</Text></View>}>
            <View class="h-12 shrink-0 justify-center border-b border-border px-5">
              <Input value={state().activeTitle || "Untitled"} onChange={({ value }) => Panda.editTitle(value)} placeholder="Untitled" class="h-9 rounded-(--radius) bg-background text-base font-semibold text-foreground" accessibilityLabel="Note title" testID="panda-note-title" />
            </View>
            <View class="h-10 shrink-0 flex-row items-center gap-2 border-b border-border px-5">
              <Text class="text-xs text-muted-foreground">Tags</Text>
              <Input value={tagDraft()} onChange={({ value }) => tagDraft.set(value)} placeholder="tag-one, tag-two" class="h-7 flex-1 rounded-(--radius) bg-background text-xs text-foreground" accessibilityLabel="Comma-separated note tags" />
              <Button onPress={press(() => Panda.updateTags(tagDraft()))} class="rounded-(--radius) px-2 py-1 hover:bg-muted">
                <Text class="text-xs text-muted-foreground">Save tags</Text>
              </Button>
              <Button onPress={press(() => Panda.trashMemo(state().activeMemoId))} class="rounded-(--radius) px-2 py-1 hover:bg-muted">
                <Text class="text-xs text-muted-foreground">Move to trash</Text>
              </Button>
              <Button onPress={press(() => preview.set(!preview()))} class="rounded-(--radius) px-2 py-1 hover:bg-muted">
                <Text class="text-xs text-muted-foreground">{preview() ? "Edit" : "Preview"}</Text>
              </Button>
            </View>
            <View class="min-h-9 shrink-0 flex-row flex-wrap items-center gap-1 border-b border-border px-5 py-1">
              <Text class="mr-1 text-xs text-muted-foreground">Markdown</Text>
              <Each of={[
                ["H1", () => richEditor.run(setBlockType("heading", { level: 1 }))],
                ["H2", () => richEditor.run(setBlockType("heading", { level: 2 }))],
                ["Bold", () => richEditor.run(toggleMark("bold"))],
                ["Italic", () => richEditor.run(toggleMark("italic"))],
                ["Code", () => richEditor.run(toggleMark("code"))],
                ["Quote", () => richEditor.run(wrapIn("blockquote"))],
                ["List", () => richEditor.run(wrapInList("bulletList"))],
                ["Link", () => richEditor.insertContent("[link text](https://)", "markdown")],
              ]} key={(item: (string | (() => boolean))[]) => String(item[0])}>
                {(item) => (
                  <Button onPress={() => {
                    const act = item()[1] as () => void;
                    act();
                    const markdown = richEditor.getMarkdown();
                    syncingEditorMarkdown.set(markdown);
                    Panda.edit(markdown);
                    richEditor.focus();
                  }} class="rounded-(--radius) px-2 py-1 hover:bg-muted">
                    <Text class="text-[10px] text-muted-foreground">{item()[0]}</Text>
                  </Button>
                )}
              </Each>
              <Button onPress={() => {
                const markdown = cleanMarkdown(richEditor.getMarkdown());
                syncingEditorMarkdown.set(markdown);
                richEditor.setContent(markdown, "markdown");
                Panda.edit(markdown);
                richEditor.focus();
              }} class="rounded-(--radius) px-2 py-1 hover:bg-muted">
                <Text class="text-[10px] text-muted-foreground">Clean Markdown</Text>
              </Button>
            </View>
            <View class="shrink-0 flex-row items-center gap-2 border-b border-border px-5 py-1.5">
              <Text class="text-xs text-muted-foreground">Attachment path</Text>
              <Input value={attachmentPath()} onChange={({ value }) => attachmentPath.set(value)} placeholder="/path/to/file.png" class="h-7 flex-1 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" accessibilityLabel="File path to upload as an attachment" />
              <Button onPress={press(() => Panda.uploadAttachment(attachmentPath()))} disabled={state().loading || !attachmentPath().trim()} class="rounded-(--radius) bg-secondary px-2 py-1 disabled:opacity-40">
                <Text class="text-[10px] text-secondary-foreground">Upload</Text>
              </Button>
              <Button onPress={async () => {
                const image = await Clipboard.readImage();
                if (image) Panda.uploadClipboardImage(image.url);
              }} disabled={!state().hasActiveMemo || state().loading} class="rounded-(--radius) bg-secondary px-2 py-1 disabled:opacity-40">
                <Text class="text-[10px] text-secondary-foreground">Paste image (Ctrl+Shift+V)</Text>
              </Button>
            </View>
            <View class="min-h-9 shrink-0 flex-row flex-wrap items-center gap-1 border-b border-border px-5 py-1">
              <Text class="mr-1 text-xs text-muted-foreground">Move to</Text>
              <Each of={state().notebooks} key={(notebook: PandaViewState["notebooks"][number]) => notebook.id}>
                {(notebook) => (
                  <If when={notebook().id !== state().activeNotebookId}>
                    <Button onPress={press(() => Panda.moveMemo(notebook().id))} disabled={state().loading} class="rounded-(--radius) px-2 py-1 hover:bg-muted disabled:opacity-40">
                      <Text class="text-xs text-muted-foreground">{notebook().name}</Text>
                    </Button>
                  </If>
                )}
              </Each>
            </View>
            <If when={preview()} else={<RichEditor
                editor={richEditor}
                onChange={() => {
                  const markdown = richEditor.getMarkdown();
                  if (syncingEditorMarkdown() === markdown) {
                    syncingEditorMarkdown.set(null);
                    return;
                  }
                  Panda.edit(markdown);
                }}
                class="flex-1 min-h-0 bg-background"
                classes={{ root: "flex-1 min-h-0", content: "min-h-full px-6 py-5 font-mono text-sm leading-6 text-foreground", nodes: { heading: "font-semibold text-foreground", blockquote: "border-l-2 border-primary pl-3 text-muted-foreground", codeBlock: "rounded-(--radius) bg-muted p-3 font-mono text-xs text-foreground" }, marks: { bold: "font-semibold", italic: "italic", code: "rounded bg-muted px-1 font-mono text-sm" } }}
                placeholder="Write in Markdown…"
                accessibilityLabel="Note in Markdown"
                testID="panda-note-editor"
              />}>
              <Scroll class="flex-1 min-h-0 bg-background px-6 py-5">
                <TextView markdown={state().markdown} selectable links="open" class="text-sm leading-6 text-foreground" classes={{ heading1: "mb-3 text-2xl font-semibold", heading2: "mb-3 text-xl font-semibold", heading3: "mb-2 text-lg font-semibold", paragraph: "mb-3", quote: "mb-3 border-l-2 border-primary pl-3 italic text-muted-foreground", code: "rounded-(--radius) bg-muted px-1 font-mono text-xs", codeBlock: "mb-3 rounded-(--radius) bg-muted p-3 font-mono text-xs", list: "mb-3", table: "mb-3 border border-border", tableCell: "border border-border px-2 py-1" }} />
              </Scroll>
            </If>
          </If>}>
            <If when={state().activeTodoId} else={<View class="flex-1 items-center justify-center"><Text class="text-sm text-muted-foreground">Choose a task to view or edit its details.</Text></View>}>
              <View class="h-12 shrink-0 flex-row items-center justify-between border-b border-border px-5">
                <Text class="text-xs font-semibold uppercase text-muted-foreground">Task details</Text>
                <Button onPress={press(() => Panda.saveTodo())} class="rounded-(--radius) bg-primary px-3 py-1">
                  <Text class="text-xs font-medium text-primary-foreground">Save task</Text>
                </Button>
              </View>
              <View class="gap-3 p-5">
                <Input value={state().activeTodoTitle} onChange={({ value }) => Panda.editTodoTitle(value)} placeholder="Task title" class="h-9 rounded-(--radius) border border-input bg-background px-2 text-sm text-foreground" accessibilityLabel="Task title" />
                <View class="flex-row gap-3">
                  <View class="flex-1 gap-1">
                    <Text class="text-xs text-muted-foreground">Due date</Text>
                    <Input value={state().activeTodoDueDate} onChange={({ value }) => Panda.editTodoDueDate(value)} placeholder="YYYY-MM-DD" class="h-8 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" />
                  </View>
                  <View class="w-24 gap-1">
                    <Text class="text-xs text-muted-foreground">Priority (0–3)</Text>
                    <Input value={state().activeTodoPriority} onChange={({ value }) => Panda.editTodoPriority(value)} placeholder="0" class="h-8 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground" />
                  </View>
                </View>
                <Text class="text-xs text-muted-foreground">Notes</Text>
                <Input value={state().activeTodoNote} onChange={({ value }) => Panda.editTodoNote(value)} multiline class="min-h-32 flex-1 rounded-(--radius) border border-input bg-background px-3 py-2 text-sm text-foreground" accessibilityLabel="Task notes" />
                <Text class="text-xs text-muted-foreground">Linked note</Text>
                <View class="flex-row flex-wrap gap-1">
                  <Button onPress={press(() => Panda.editTodoLinkedMemo(""))} class={`rounded-(--radius) px-2 py-1 ${!state().activeTodoLinkedMemoId ? "bg-accent" : "hover:bg-muted"}`}>
                    <Text class="text-xs text-muted-foreground">None</Text>
                  </Button>
                  <Each of={state().memos} key={(memo: PandaViewState["memos"][number]) => memo.id}>
                    {(memo) => (
                      <Button onPress={press(() => Panda.editTodoLinkedMemo(memo().id))} class={`rounded-(--radius) px-2 py-1 ${state().activeTodoLinkedMemoId === memo().id ? "bg-accent" : "hover:bg-muted"}`}>
                        <Text class="max-w-40 truncate text-xs text-muted-foreground">{memo().title}</Text>
                      </Button>
                    )}
                  </Each>
                </View>
              </View>
            </If>
          </If>
        </View>
      </View>
    </View>
  );
}

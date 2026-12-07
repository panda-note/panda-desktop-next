import { effect, keymap, Overlay, Scroll, signal, Text, View, type InputRef, type ViewRef } from "nsh";
import { Button, Input } from "nsh/base";
import { Panda, Shell, type PandaViewState } from "nsvim-native";
import { searchNavigation, SearchResult } from "./search-navigation";

type Hit = PandaViewState["globalSearch"]["results"][number];
type SearchSurface = "header" | "popup";

function notebookPath(notebooks: PandaViewState["notebooks"], id: string) {
  const parts: string[] = [];
  const seen = new Set<string>();
  while (id && !seen.has(id)) {
    seen.add(id);
    const notebook = notebooks.find((item) => item.id === id);
    if (!notebook) break;
    parts.unshift(notebook.name);
    id = notebook.parentId;
  }
  return parts.join(" / ");
}

export function GlobalNoteSearch(props: { state: () => PandaViewState; onSelect: (hit: Hit) => void }) {
  const query = signal("");
  const surface = signal<SearchSurface | null>(null);
  const focused = signal<SearchSurface | null>(null);
  const anchor = signal<ViewRef | null>(null);
  let popupInput: InputRef | undefined;
  const search = () => props.state().globalSearch;
  const results = () => search().query === query().trim() ? search().results : [];
  const searching = () => search().query !== query().trim() || search().loading;

  function dismiss(restoreFocus = false) {
    if (query()) Panda.searchGlobal("");
    query.set("");
    surface.set(null);
    focused.set(null);
    navigation.stop();
    navigation.reset();
    if (restoreFocus) Shell.focusKeys();
  }

  function select(hit: Hit) {
    dismiss();
    props.onSelect(hit);
  }

  const navigation = searchNavigation(results, (id) => {
    const hit = results().find((row) => row.id === id);
    if (hit) select(hit);
  });

  const showPopup = () => {
    if (surface() === "popup") popupInput?.focus();
    else surface.set("popup");
  };
  effect(() => keymap.bind("mod+shift+f", showPopup, { when: "always" }));

  function changeQuery({ value }: { value: string }) {
    query.set(value);
    navigation.reset();
    Panda.searchGlobal(value);
  }

  function focusInput(source: SearchSurface) {
    if (source === "header" && surface() === "popup") return;
    surface.set(source);
    focused.set(source);
    navigation.start();
  }

  function blurInput(source: SearchSurface) {
    if (focused() !== source) return;
    focused.set(null);
    navigation.stop();
  }

  effect(() => {
    if (!focused()) return;
    return keymap.bind("escape", () => dismiss(true), { when: "always", forFocus: true });
  });

  let handled = 0;
  effect(() => {
    const { uiCommand, uiCommandSeq } = props.state();
    if (handled === uiCommandSeq) return;
    handled = uiCommandSeq;
    if (uiCommand === "search-notes") {
      showPopup();
    } else if (uiCommand === "instance-changed" || uiCommand === "close-note-search" || uiCommand === "today-journal") {
      dismiss();
    }
  });

  function Results() {
    return (
      <>
        <Scroll class="max-h-96 p-1">
          <Each of={results()} key={(hit: Hit) => hit.id}>
            {(hit) => (
              <SearchResult highlighted={navigation.selectedId() === hit().id}>
                <Button
                  onPress={() => select(hit())}
                  selected={navigation.selectedId() === hit().id}
                  accessibilityLabel={hit().title}
                  class="mb-0.5 w-full gap-0.5 rounded-(--radius) px-2 py-2 text-left hover:bg-muted selected:bg-accent"
                >
                  <Text class="truncate text-sm font-medium text-popover-foreground">{hit().title}</Text>
                  <If when={!!hit().excerpt}>
                    <Text class="truncate text-xs text-muted-foreground">{hit().excerpt}</Text>
                  </If>
                  <If when={!!hit().notebookId}>
                    <Text class="truncate text-[11px] text-muted-foreground">{notebookPath(props.state().notebooks, hit().notebookId)}</Text>
                  </If>
                </Button>
              </SearchResult>
            )}
          </Each>
          <If when={!results().length}>
            <Text class="px-3 py-3 text-sm text-muted-foreground">
              {searching() ? "Searching…" : search().localOnly ? "No matches on this device" : "No matching notes"}
            </Text>
          </If>
        </Scroll>
        <If when={results().length > 0 && search().localOnly && !searching()}>
          <Text class="border-t border-border px-3 py-1.5 text-xs text-muted-foreground">Showing notes saved on this device</Text>
        </If>
      </>
    );
  }

  return (
    <View ref={(node) => anchor.set(node)} class="w-72 min-w-32 max-w-[48%] shrink" desktop={{ windowDrag: false }}>
      <Input
        value={surface() === "header" ? query() : ""}
        readOnly={surface() === "popup"}
        onChange={changeQuery}
        onFocus={() => focusInput("header")}
        onBlur={() => blurInput("header")}
        placeholder="Search all notes"
        accessibilityLabel="Search all notes"
        testID="panda-search"
        class="h-7 rounded-(--radius) border border-input bg-background px-2 text-xs text-foreground"
      />
      <If when={surface() === "header" && !!query().trim() && anchor()}>
        <Overlay
          anchor={anchor()}
          placement="bottom"
          align="end"
          offset={5}
          margin={8}
          onPressOutside={() => dismiss()}
          onCancel={() => dismiss(true)}
          class="w-[370px] max-w-[92vw] overflow-hidden rounded-(--radius) border border-border bg-popover shadow-lg"
          testID="panda-note-search"
        >
          <Results />
        </Overlay>
      </If>
      <If when={surface() === "popup"}>
        <Overlay class="inset-0 items-center bg-background/50" onCancel={() => dismiss(true)} testID="panda-search-popup">
          <View class="absolute inset-0" onPress={() => dismiss(true)} />
          <View class="mt-16 w-[440px] max-w-[92%] overflow-hidden rounded-(--radius) border border-border bg-popover shadow-lg">
            <Input
              ref={(node) => { popupInput = node; }}
              value={query()}
              onChange={changeQuery}
              onFocus={() => focusInput("popup")}
              onBlur={() => blurInput("popup")}
              autoFocus
              placeholder="Search all notes"
              accessibilityLabel="Search all notes in popup"
              testID="panda-search-popup-input"
              class="h-9 border-b border-border bg-background px-3 text-sm text-foreground"
            />
            <If when={!!query().trim()}>
              <Results />
            </If>
          </View>
        </Overlay>
      </If>
    </View>
  );
}

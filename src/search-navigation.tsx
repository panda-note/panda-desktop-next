import { effect, keymap, signal, View, type ContextMenuEvent, type ViewRef } from "nsh";

export function searchNavigation(
  results: () => readonly { id: string }[],
  select: (id: string) => void,
  onEmpty?: () => void,
) {
  const chosen = signal("");
  const active = signal(false);
  const selectedId = () => {
    if (!active()) return "";
    const rows = results();
    return rows.some(({ id }) => id === chosen()) ? chosen() : rows[0]?.id ?? "";
  };

  function move(step: number, wrap: boolean) {
    const rows = results();
    if (rows.length === 0) return;
    const index = rows.findIndex(({ id }) => id === selectedId());
    const next = wrap ? (index + step + rows.length) % rows.length : Math.max(0, Math.min(rows.length - 1, index + step));
    chosen.set(rows[next].id);
  }

  effect(() => {
    if (!active() || !results().length) return;
    // Native inputs own raw key events. Bind while this input has the focus.
    const navigation = { when: "always", forFocus: true, repeat: true } as const;
    const stop = [
      keymap.bind("up", () => move(-1, false), navigation),
      keymap.bind("down", () => move(1, false), navigation),
      keymap.bind("tab", () => move(1, true), navigation),
      keymap.bind("shift+tab", () => move(-1, true), navigation),
      keymap.bind("enter", () => {
        const id = selectedId();
        if (id) select(id);
        else onEmpty?.();
      }, { when: "always", forFocus: true }),
    ];
    return () => stop.forEach((off) => off());
  });

  return {
    selectedId,
    reset: () => chosen.set(""),
    start: () => active.set(true),
    stop: () => active.set(false),
  };
}

export function SearchResult(props: {
  highlighted: boolean;
  onContextMenu?: (event: ContextMenuEvent) => void;
  children?: JSX.Element;
}) {
  let node: ViewRef | undefined;
  const reveal = () => {
    if (props.highlighted) node?.reveal({ vertical: "nearest", animated: false });
  };
  effect(reveal);
  return <View
    ref={(ref) => { node = ref; reveal(); }}
    onContextMenu={props.onContextMenu}
  >{props.children}</View>;
}

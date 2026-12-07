import { effect, Image, Scroll, signal, View, type ContextMenuEvent } from "nsh";
import { TextView, type TextViewImage } from "nsh/base";
import { Panda, type PandaViewState } from "nsvim-native";

function PreviewImage(props: { image: TextViewImage; server: string; connected: boolean }) {
  const src = signal("");
  effect(() => {
    const url = props.image.src;
    const server = props.server;
    const connected = props.connected;
    let active = true;
    src.set("");
    if (server && /(?:^|\/)resources\/[A-Za-z0-9_-]+\/blob(?:\?|$)/.test(url)) {
      void Panda.fetchImage(server, url).then((image) => {
        if (active && props.connected === connected) src.set(image);
      }).catch(() => {});
    } else {
      src.set(url);
    }
    return () => { active = false; };
  });
  return (
    <If when={!!src()}>
      <Image src={src()} accessibilityLabel={props.image.alt} resizeMode="contain" class="my-2 max-w-full" />
    </If>
  );
}

export function NotePreview(props: { state: () => PandaViewState; testID: string }) {
  let selection = "";
  const menu = (event: ContextMenuEvent) => {
    Panda.previewMenu(props.state().activeMemoId, selection, event.pagePosition.x, event.pagePosition.y);
  };
  return (
    <Scroll class="min-h-0 flex-1 bg-background px-2 pb-3" onContextMenu={menu}>
      <View selectable onSelectionChange={(event) => { selection = event.text; }} onContextMenu={menu} testID={props.testID}>
        <TextView
          markdown={props.state().markdown} links="open" options={{ images: true, html: true }}
          class="text-sm leading-6 text-foreground"
          classes={{
            heading1: "mb-3 text-2xl font-semibold", heading2: "mb-3 text-xl font-semibold",
            heading3: "mb-2 text-lg font-semibold", paragraph: "mb-3",
            quote: "mb-3 border-l-2 border-primary pl-3 italic text-muted-foreground",
            code: "rounded-(--radius) bg-muted px-1 font-mono text-xs",
            codeBlock: "mb-3 rounded-(--radius) bg-muted p-3 font-mono text-xs",
            list: "mb-3", table: "mb-3 border border-border", tableCell: "border border-border px-2 py-1",
            image: "my-2 max-w-full rounded-(--radius)",
          }}
          renderImage={(image) => <PreviewImage image={image} server={props.state().serverUrl} connected={props.state().connected} />}
        />
      </View>
    </Scroll>
  );
}

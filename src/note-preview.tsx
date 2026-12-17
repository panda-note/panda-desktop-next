import { effect, Image, Scroll, signal, View, type ContextMenuEvent } from "nsh";
import { TextView, type TextViewImage } from "nsh/base";
import { Panda, type PandaViewState } from "nsvim-native";

function PreviewImage(props: { image: TextViewImage; server: string; connected: boolean }) {
  const src = signal("");
  const ratio = signal(0);
  effect(() => {
    const url = props.image.src;
    const server = props.server;
    let active = true;
    src.set("");
    ratio.set(0);
    // A bare Image has no box of its own, so ask for the decoded size and give it a width
    // with the same aspect ratio. Private blobs need the instance's token; fetch them through
    // the app. If that fails, fall back to the raw URL so an external image still shows.
    const show = (value: string) => {
      if (!active) return;
      src.set(value);
      void Image.getSize(value).then((size) => {
        if (active && size.width > 0 && size.height > 0) ratio.set(size.width / size.height);
      }).catch(() => {});
    };
    if (server && /(?:^|\/)resources\/[A-Za-z0-9_-]+\/blob(?:\?|$)/.test(url)) {
      void Panda.fetchImage(server, url).then((image) => show(image || url)).catch(() => show(url));
    } else {
      show(url);
    }
    return () => { active = false; };
  });
  return (
    <If when={!!src()}>
      <Image src={src()} accessibilityLabel={props.image.alt} testID="panda-preview-image"
        style={{ width: "100%", aspectRatio: ratio() || undefined, height: ratio() ? undefined : 240, objectFit: "contain" }}
        class="my-2 max-w-full rounded-(--radius)" />
    </If>
  );
}

export function NotePreview(props: { state: () => PandaViewState; testID: string }) {
  let selection = "";
  const menu = (event: ContextMenuEvent) => {
    Panda.previewMenu(props.state().activeMemoId, selection, event.pagePosition.x, event.pagePosition.y);
  };
  // Reading uses the editor's own type: the same family, size and row height as the Source
  // view, so a switch between them does not move or resize a single line. Headings keep their
  // levels through modest relative sizes instead of jumping to a display scale.
  const font = () => props.state().editorFont;
  const size = () => font().size || 14;
  const row = () => font().rowHeight || Math.round(size() * 1.7);
  const em = (factor: number) => `${Math.round(size() * factor)}px`;
  return (
    <Scroll class="min-h-0 flex-1 bg-background px-2 pb-3" onContextMenu={menu}>
      <View selectable onSelectionChange={(event) => { selection = event.text; }} onContextMenu={menu} testID={props.testID}>
        <TextView
          markdown={props.state().markdown} links="open" options={{ images: true, html: true }}
          class="text-foreground"
          styles={{
            root: {
              ...(font().family ? { fontFamily: font().family } : {}),
              fontSize: `${size()}px`,
              lineHeight: `${row()}px`,
            },
            heading1: { fontSize: em(1.5), lineHeight: `${Math.round(row() * 1.4)}px` },
            heading2: { fontSize: em(1.3), lineHeight: `${Math.round(row() * 1.3)}px` },
            heading3: { fontSize: em(1.12), lineHeight: `${Math.round(row() * 1.2)}px` },
            heading4: { fontSize: `${size()}px` },
            heading5: { fontSize: `${size()}px` },
            heading6: { fontSize: `${size()}px` },
            code: { fontSize: em(0.94) },
            codeBlock: { fontSize: em(0.94) },
          }}
          classes={{
            heading1: "mb-3 font-semibold", heading2: "mb-2 font-semibold", heading3: "mb-2 font-semibold",
            paragraph: "mb-3",
            quote: "mb-3 border-l-2 border-primary pl-3 italic text-muted-foreground",
            code: "rounded-(--radius) bg-muted px-1 font-mono",
            codeBlock: "mb-3 rounded-(--radius) bg-muted p-3 font-mono",
            list: "mb-3", table: "mb-3 border border-border", tableCell: "border border-border px-2 py-1",
            image: "my-2 max-w-full rounded-(--radius)",
          }}
          renderImage={(image) => <PreviewImage image={image} server={props.state().serverUrl} connected={props.state().connected} />}
        />
      </View>
    </Scroll>
  );
}

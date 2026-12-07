import { Text, View } from "nsh";
import { Button } from "nsh/base";
import { Icon, MainMenu } from "nsvim-native";
import { MainMenuBar } from "./main-menu";
import { Controls, DRAG } from "./title-bar";

export function AppTitleBar(props: {
  showMenus: boolean;
  loading: boolean;
  status: string;
  search: JSX.Element;
}) {
  const menuAvailable = MainMenu.shown();
  const showMenuBar = () => menuAvailable && props.showMenus;
  const menuFont = () => ({ family: "system-ui", size: 12 });
  const statusText = () => {
    if (props.loading && !props.status.startsWith("Connecting")) return "Syncing…";
    return ["Connected", "Saving", "Saved"].includes(props.status) ? "" : props.status;
  };

  return (
    <View
      class="h-9 shrink-0 flex-row items-center gap-1 border-b border-border bg-background px-1"
      testID="panda-title-bar"
    >
      <Controls side="left" />
      <If when={menuAvailable}>
        <Button
          onPress={() => MainMenu.pick("cmd:show-menus")}
          accessibilityLabel="Main menu"
          accessibilityState={{ expanded: showMenuBar() }}
          testID="main-menu"
          class={`h-7 w-9 shrink-0 items-center justify-center rounded-(--radius) ${showMenuBar() ? "bg-muted" : "hover:bg-muted"}`}
        >
          <Icon name="menu" size={16} class="text-muted-foreground" />
        </Button>
      </If>
      <If when={showMenuBar()} else={
        <Text class="shrink-0 px-2 text-sm font-semibold text-foreground">Panda Note</Text>
      }>
        <MainMenuBar font={menuFont} />
      </If>
      <View class="min-w-0 flex-1 self-stretch flex-row items-center px-2" desktop={DRAG}>
        <If when={!!statusText()}>
          <Text class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">{statusText()}</Text>
        </If>
      </View>
      {props.search}
      <Controls side="right" />
    </View>
  );
}

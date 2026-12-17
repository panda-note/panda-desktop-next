import { effect, signal, Text, View } from "nsh";
import { Button, Input } from "nsh/base";
import { Icon, Panda, type PandaViewState, Shell } from "nsvim-native";
import { Check } from "../controls";

type Instance = PandaViewState["serverProfiles"][number];
const field = "h-9 rounded-(--radius) border border-input bg-background px-3 text-sm text-foreground";
const secondary = "h-8 shrink-0 items-center justify-center rounded-(--radius) border border-border px-3 hover:bg-muted disabled:opacity-45";
const primary = "h-9 shrink-0 items-center justify-center rounded-(--radius) bg-primary px-4 disabled:opacity-45";

function press(action: () => void) {
  return () => {
    action();
    Shell.focusKeys();
  };
}

export function InstanceSettings() {
  const instances = signal<Instance[]>([]);
  const active = signal("");
  const busy = signal(false);
  const status = signal("");
  const editing = signal<Instance | null>(null);
  const adding = signal(false);
  const removing = signal("");
  const name = signal("");
  const url = signal("");
  const token = signal("");
  const username = signal("");
  const password = signal("");
  const login = signal(false);
  const savedToken = signal(false);
  const form = () => adding() || !!editing();

  function clearCredentials() {
    token.set("");
    username.set("");
    password.set("");
  }

  function start(row?: Instance) {
    editing.set(row ?? null);
    adding.set(!row);
    removing.set("");
    name.set(row?.name ?? "");
    url.set(row?.url ?? "");
    login.set(false);
    clearCredentials();
  }

  function closeForm() {
    editing.set(null);
    adding.set(false);
    clearCredentials();
  }

  effect(() => Panda.onChange((next) => {
    const wasBusy = busy();
    instances.set(next.serverProfiles);
    active.set(next.connected ? next.serverUrl : "");
    busy.set(next.instanceBusy);
    status.set(next.instanceStatus);
    if (wasBusy && !next.instanceBusy && (next.instanceStatus.startsWith("Connected to ") || next.instanceStatus === "Instance renamed")) {
      closeForm();
    }
  }));

  effect(() => {
    const original = editing()?.url;
    savedToken.set(false);
    if (!original || original !== url().trim()) return;
    let current = true;
    void Panda.hasSavedToken(original).then((saved) => {
      if (current) savedToken.set(saved);
    });
    return () => { current = false; };
  });

  const canRename = () => editing()?.url === url().trim() && !login() && !token().trim();
  const canSave = () => !busy() && !!name().trim() && !!url().trim()
    && (canRename() || (login() ? !!username().trim() && !!password() : !!token().trim()));

  function save() {
    if (!canSave()) return;
    const previous = editing()?.url ?? "";
    if (canRename()) Panda.renameInstance(previous, name());
    else Panda.connectInstance(previous, name(), url(), login() ? "" : token(), login() ? username() : "", login() ? password() : "");
  }

  return (
    <View class="gap-4" testID="settings-instance">
      <View class="flex-row items-center justify-between gap-3">
        <Text class="text-xl font-semibold text-foreground">Instances</Text>
        <Button class={primary} onPress={press(() => start())} disabled={busy()} testID="instance-add">
          <Text class="text-sm font-medium text-primary-foreground">Add instance</Text>
        </Button>
      </View>
      <View class="rounded-(--radius) border border-border bg-background" testID="instance-list">
        <If when={!instances().length}>
          <Text class="px-4 py-3 text-sm text-muted-foreground">No saved instances</Text>
        </If>
        <Each of={instances()} key={(row: Instance) => row.url}>
          {(row) => {
            const connected = () => row().url === active();
            return (
              <View class="gap-2 border-b border-border px-2" classList={{ "bg-muted": connected() }}>
                <View class="flex-row items-center gap-1">
                <Button
                  class="min-w-0 min-h-12 flex-1 flex-row items-center gap-3 px-2 py-2 text-left"
                  selected={connected()}
                  disabled={busy() || connected()}
                  accessibilityLabel={`${row().name}${connected() ? ", connected" : ", connect"}`}
                  onPress={press(() => Panda.connect(row().url, ""))}
                >
                  <Icon name="server" size={16} class="shrink-0 text-muted-foreground" />
                  <View class="min-w-0 flex-1 gap-0.5">
                    <Text class="truncate text-sm font-medium text-foreground">{row().name}</Text>
                    <Text class="truncate text-xs text-muted-foreground">{row().url}</Text>
                  </View>
                  <If when={connected()}>
                    <Text class="shrink-0 text-xs font-medium text-primary">Connected</Text>
                  </If>
                </Button>
                <Button
                  accessibilityLabel={`Edit ${row().name}`}
                  testID={`instance-edit-${row().url}`}
                  class="h-8 w-8 shrink-0 items-center justify-center rounded-(--radius) hover:bg-surface-raised"
                  disabled={busy()}
                  onPress={press(() => start(row()))}
                >
                  <Icon name="pencil" size={14} class="text-muted-foreground" />
                </Button>
                <If when={connected()} else={
                  <Button
                    accessibilityLabel={`Remove ${row().name}`}
                    testID={`instance-remove-${row().url}`}
                    class="h-8 w-8 shrink-0 items-center justify-center rounded-(--radius) hover:bg-surface-raised"
                    disabled={busy()}
                    onPress={press(() => removing.set(row().url))}
                  >
                    <Icon name="trash" size={14} class="text-muted-foreground" />
                  </Button>
                }>
                  <Button class={secondary} disabled={busy()} onPress={press(() => Panda.disconnectInstance())}>
                    <Text class="text-xs text-foreground">Disconnect</Text>
                  </Button>
                </If>
                </View>
                <If when={removing() === row().url}>
                  <View class="flex-row flex-wrap items-center gap-2 px-1 pb-2">
                    <Text class="flex-1 text-xs text-muted-foreground">Remove this instance and its saved token from this device?</Text>
                    <Button class={secondary} onPress={press(() => removing.set(""))}>
                      <Text class="text-xs text-foreground">Cancel</Text>
                    </Button>
                    <Button class={secondary} disabled={busy()} onPress={press(() => {
                      Panda.removeInstance(row().url);
                      removing.set("");
                      if (editing()?.url === row().url) closeForm();
                    })}>
                      <Text class="text-xs text-destructive">Remove instance</Text>
                    </Button>
                  </View>
                </If>
              </View>
            );
          }}
        </Each>
      </View>
      <If when={status()}>
        <Text class="text-sm text-muted-foreground" testID="instance-status">{status()}</Text>
      </If>
      <If when={form()}>
        <View class="gap-3 rounded-(--radius) border border-border bg-background p-4" testID="instance-form">
          <Text class="text-base font-semibold text-foreground">{editing() ? "Edit instance" : "New instance"}</Text>
          <Text class="text-xs text-muted-foreground">Name</Text>
          <Input class={field} accessibilityLabel="Instance name" value={name()} onChange={({ value }) => name.set(value)} disabled={busy()} />
          <Text class="text-xs text-muted-foreground">API URL</Text>
          <Input class={field} accessibilityLabel="Instance server URL" value={url()} onChange={({ value }) => {
            url.set(value);
            clearCredentials();
          }} disabled={busy()} placeholder="https://notes.example.com/api/v1" />
          <View class="flex-row gap-2">
            <Button class={secondary} selected={!login()} onPress={press(() => login.set(false))}><Text class="text-sm text-foreground">API token</Text></Button>
            <Button class={secondary} selected={login()} onPress={press(() => login.set(true))}><Text class="text-sm text-foreground">Account login</Text></Button>
          </View>
          <If when={login()} else={
            <Input class={field} accessibilityLabel="Instance API token" value={token()} onChange={({ value }) => token.set(value)}
              masked disabled={busy()} placeholder={savedToken() ? "Saved token on this device" : "Paste an API token"} onSubmit={press(save)} />
          }>
            <Input class={field} accessibilityLabel="Username" placeholder="Username" value={username()} onChange={({ value }) => username.set(value)} disabled={busy()} />
            <Input class={field} accessibilityLabel="Password" placeholder="Password" value={password()} onChange={({ value }) => password.set(value)} masked disabled={busy()} onSubmit={press(save)} />
          </If>
          <View class="flex-row gap-2">
            <Button class={primary} disabled={!canSave()} onPress={press(save)} testID="instance-connect">
              <Text class="text-sm font-medium text-primary-foreground">{canRename() ? "Save name" : editing() ? "Save and connect" : "Connect"}</Text>
            </Button>
            <Button class={secondary} disabled={busy()} onPress={press(closeForm)}><Text class="text-sm text-foreground">Cancel</Text></Button>
          </View>
        </View>
      </If>
    </View>
  );
}

export function GeneralSettings() {
  const journal = signal("Journal");
  const saved = signal("Journal");
  const confirmDelete = signal(true);
  const autoFormat = signal(true);

  effect(() => Panda.onChange((next) => {
    if (next.journalFolder !== saved()) journal.set(next.journalFolder);
    saved.set(next.journalFolder);
    confirmDelete.set(next.confirmPermanentDelete);
    autoFormat.set(next.autoFormat);
  }));

  const save = press(() => Panda.setJournalFolder(journal()));
  return (
    <View class="gap-4" testID="settings-general">
      <Text class="text-xl font-semibold text-foreground">General</Text>
      <View class="gap-2 rounded-(--radius) border border-border bg-background p-4">
        <Text class="text-sm font-medium text-foreground">Journal folder</Text>
        <View class="flex-row items-center gap-2">
          <Input class={field + " flex-1 min-w-0"} value={journal()} onChange={({ value }) => journal.set(value)} onSubmit={save}
            accessibilityLabel="Journal folder" testID="journal-folder" placeholder="Journal" />
          <Button class={secondary} onPress={save} disabled={!journal().trim() || journal() === saved()}>
            <Text class="text-sm text-foreground">Save</Text>
          </Button>
        </View>
        <Text class="text-xs text-muted-foreground">Today’s journal opens or creates a YYYYMMDD note inside YYYY/MM.</Text>
      </View>
      <View class="gap-3 rounded-(--radius) border border-border bg-background p-4">
        <Check label="Confirm permanent deletion" on={confirmDelete()} onPress={() => Panda.setConfirmPermanentDelete(!confirmDelete())}>
          <Text class="text-sm text-foreground">Confirm permanent deletion</Text>
        </Check>
        <Check label="Auto-format Markdown" on={autoFormat()} onPress={() => Panda.setAutoFormat(!autoFormat())}>
          <View class="flex-col gap-0.5">
            <Text class="text-sm text-foreground">Auto-format Markdown</Text>
            <Text class="text-xs text-muted-foreground">Format notes with CommonMark when you save them (SPC w or SPC f): block spacing, list markers and a trailing newline, with prose wrapped at 100 columns. Typing never reformats.</Text>
          </View>
        </Check>
      </View>
    </View>
  );
}

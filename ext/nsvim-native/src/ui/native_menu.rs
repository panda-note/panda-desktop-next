//! The native view for context menus and the platform's application menu.

use std::cell::RefCell;
use std::rc::Rc;

use nsh_core::desktop::MenuRole;
use nsh_core::element::desktop::{MenuItem, popup_menu_at};
use nsh_core::prelude::*;

use crate::app::app_menu::Entry;
use crate::app::fx::{PopupItem, PopupMenu, Then};
use crate::store::Session;

const PANEL: &str = "min-w-[236px] max-w-[360px] p-[4px] rounded-[10px] bg-popover border border-border/55 shadow-lg";
const ROW: &str = "flex-row h-[29px] px-[8px] gap-[12px] rounded-[5px] items-center hover:bg-surface-raised focus:bg-surface-raised";
const MENU_FONT: &str = "IBM Plex Sans";

pub fn register_menu_font() {
    if !crate::terminal() {
        let font = include_bytes!("../../../../assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf");
        spawn(async move {
            if let Err(error) = register_font(font.to_vec()).await {
                eprintln!("Could not register {MENU_FONT}: {error}");
            }
        });
    }
}

#[derive(Clone, PartialEq)]
struct Shown {
    generation: u64,
    menu: PopupMenu,
    x: f32,
    y: f32,
    floating_editor: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct ContextMenus {
    shown: Signal<Option<Shown>>,
    generation: Stored<u64>,
    then: Stored<Option<Then<Option<String>>>>,
    picked: Stored<Option<String>>,
}

impl ContextMenus {
    pub fn new() -> Self {
        Self { shown: signal(None), generation: stored(0), then: stored(None), picked: stored(None) }
    }

    pub fn is_open(self) -> bool {
        self.shown.with(|menu| menu.is_some())
    }

    pub fn dismiss_floating(self, s: Session) {
        if let Some(generation) = self.shown.with(|menu| menu.as_ref().filter(|menu| menu.floating_editor).map(|menu| menu.generation)) {
            self.close(s, generation);
        }
    }

    pub fn show(self, s: Session, menu: PopupMenu, x: f32, y: f32, then: Then<Option<String>>) {
        if crate::terminal() {
            return native_menu(s, menu, x, y, then);
        }
        let previous = self.then.replace(Some(then));
        if let Some(previous) = previous {
            s.update(|a, tx| previous(a, None, tx));
        }
        self.picked.replace(None);
        let generation = self.generation.with(|n| { *n += 1; *n });
        self.shown.set(Some(Shown { generation, menu, x, y, floating_editor: crate::exports::floating_editor_focused() }));
    }

    fn close(self, s: Session, generation: u64) {
        if self.generation.with(|n| *n) != generation {
            return;
        }
        self.shown.set(None);
        let pick = self.picked.replace(None);
        if let Some(then) = self.then.replace(None) {
            s.in_workspace(move || {
                spawn(async move {
                    timer(std::time::Duration::from_millis(1)).await;
                    crate::exports::refocus_keys();
                    s.update(|a, tx| then(a, pick, tx));
                });
            });
        }
    }
}

pub(crate) fn context_menus(s: Session, root_at: Signal<(f32, f32)>, floating_editor: bool) -> impl IntoElement {
    use nsh_base::{ContextMenuEvents, context_menu};

    dynamic(move || {
        let Some(shown) = s.menus.shown.get().filter(|menu| menu.floating_editor == floating_editor) else {
            return view().absolute().into_element();
        };
        let (x, y) = root_at.get_untracked();
        let base = context_menu()
            .open(Some(true))
            .margin(px(6.0))
            .popup_class(PANEL)
            .trigger(view().size(px(1.0)))
            .on_open_change(move |event: &ContextMenuEvents| {
                if let ContextMenuEvents::OpenChange(false, _) = event {
                    s.menus.close(s, shown.generation);
                }
            });
        let menu = shown.menu.items.into_iter().fold(base, |menu, item| menu.child(context_row(s.menus, item)));
        view().absolute().left(px((shown.x - x).max(0.0))).top(px((shown.y - y).max(0.0))).child(menu).into_element()
    })
}

fn context_row(menus: ContextMenus, item: Option<PopupItem>) -> AnyElement {
    use nsh_base::{menu_item, menu_separator, submenu};

    let Some(item) = item else {
        return menu_separator().app_class("h-px my-[4px] bg-border/70").into_element();
    };
    let label = text(item.title.clone())
        .font_family(MENU_FONT)
        .text_size(px(16.0))
        .number_of_lines(1)
        .app_class(if item.enabled { "flex-1 text-popover-foreground" } else { "flex-1 text-muted-foreground/60" });
    if let Some(children) = item.children.filter(|children| !children.items.is_empty()) {
        use crate::ui::icons::{Lucide, icon, src};
        let arrow = icon(src(Lucide::ChevronRight)).size(px(12.0)).app_class("text-muted-foreground");
        let trigger = view().app_class(ROW).child(label).child(arrow);
        return children
            .items
            .into_iter()
            .fold(submenu().disabled(!item.enabled).trigger(trigger), |menu, item| menu.child(context_row(menus, item)))
            .into_element();
    }
    menu_item()
        .app_class(ROW)
        .accessibility_label(item.title)
        .disabled(!item.enabled)
        .on_select(move || { menus.picked.replace(Some(item.id.clone())); })
        .child(label)
        .into_element()
}

/// Shows `menu` as the platform's own context menu at (`x`, `y`) in the window, then runs
/// `then` with the id of the picked item, or `None`.
pub fn native_menu(s: Session, menu: PopupMenu, x: f32, y: f32, then: Then<Option<String>>) {
    let picked: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let items = menu.items.into_iter().map(|item| context_menu_item(item, &picked)).collect();
    let answer = popup_menu_at(items, point(px(x), px(y)));
    // The answer comes when the menu closes, after the picked item's `on_select`.
    spawn(async move {
        answer.await;
        let id = picked.borrow_mut().take();
        s.update(|a, tx| then(a, id, tx));
        crate::exports::refocus_keys();
    });
}

fn context_menu_item(item: Option<PopupItem>, picked: &Rc<RefCell<Option<String>>>) -> MenuItem {
    let Some(item) = item else { return MenuItem::separator() };
    if let Some(children) = item.children {
        return MenuItem::submenu(item.title, children.items.into_iter().map(|child| context_menu_item(child, picked)))
            .disabled(!item.enabled);
    }
    let picked = picked.clone();
    let id = item.id;
    MenuItem::new(item.title).disabled(!item.enabled).on_select(move || *picked.borrow_mut() = Some(id.clone()))
}

/// The application menu's `entries` (`App::app_menu`) as the platform's menu items, each item
/// carried out on `s` (`App::app_menu_pick`).
pub fn app_menu_items(s: Session, entries: Vec<Entry>) -> Vec<MenuItem> {
    entries
        .into_iter()
        .map(|e| match e {
            Entry::Menu(label, items) => MenuItem::submenu(label, app_menu_items(s, items)),
            Entry::Item { id, label, key, enabled } => {
                let item = MenuItem::new(label).disabled(!enabled).on_select(move || s.update(|a, tx| a.app_menu_pick(&id, tx)));
                with_key(item, key)
            }
            Entry::Check { id, label, key, on } => {
                with_key(MenuItem::new(label).checked(on).on_select(move || s.update(|a, tx| a.app_menu_pick(&id, tx))), key)
            }
            Entry::About => MenuItem::role(MenuRole::About),
            Entry::Window(role) => MenuItem::role(role),
            Entry::Quit => MenuItem::role(MenuRole::Quit),
            Entry::Hide(label, key) => {
                let item = MenuItem::role(MenuRole::Hide).label(label);
                match key {
                    Some(key) => item.shortcut(&key),
                    None => item,
                }
            }
            Entry::HideOthers => MenuItem::role(MenuRole::HideOthers),
            Entry::ShowAll => MenuItem::role(MenuRole::ShowAll),
            Entry::Separator => MenuItem::separator(),
        })
        .collect()
}

/// `item` with the shortcut `key`, if it has one.
fn with_key(item: MenuItem, key: Option<&'static str>) -> MenuItem {
    match key {
        Some(key) => item.shortcut(key),
        None => item,
    }
}

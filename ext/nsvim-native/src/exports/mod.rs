//! What `App.tsx` imports from `nsvim-native`.
//!
//! - `Workspace`: the window's content. It makes the session, sets the theme tokens, starts
//!   the workers, and takes every key. The screens go inside it.
//! - `TextArea` and the other Rust components: the parts of the screen that Rust draws.
//! - Modules (`Shell`, `MainMenu`, ...): listeners of parts of the app, and the changes TSX asks for.

mod areas;
mod buffer_line;
mod command;
mod find;
mod icon;
mod main_menu;
mod overlays;
mod panda;
mod settings;
mod setup;
mod status;
mod tree;
mod welcome;
mod workspace;

use std::cell::RefCell;

use nsh_core::prelude::*;

use crate::store::Session;

pub use areas::*;
pub use buffer_line::*;
pub use command::*;
pub use find::*;
pub use icon::*;
pub use main_menu::*;
pub use overlays::*;
pub use panda::*;
pub use settings::*;
pub use setup::*;
pub use status::*;
pub use tree::*;
pub use welcome::*;
pub use workspace::*;

/// Registers every export in `registry`.
pub fn register(registry: &mut Registry) {
    registry
        .register::<Workspace>()
        .register::<FloatingEditor>()
        .register::<CaptureEditor>()
        .register::<TextArea>()
        .register::<Icon>()
        .module::<Shell>()
        .module::<Overlays>()
        .module::<FileTree>()
        .module::<Tabs>()
        .module::<MainMenu>()
        .module::<Status>()
        .module::<Cmdline>()
        .module::<Find>()
        .module::<SettingsPage>()
        .module::<SetupFlow>()
        .module::<Panda>()
        .module::<Welcome>();
}

thread_local! {
    /// The session of this engine thread and the view that takes every key. `Workspace` sets
    /// them. The components inside it read them.
    static CURRENT: RefCell<Option<(Session, ElementRef)>> = const { RefCell::new(None) };
    /// The editor surfaces of the other windows, by window id: the view that takes that
    /// window's keys, and whether the window has the focus. `Workspace` is the main window's;
    /// `FloatingEditor` and `CaptureEditor` add theirs.
    static SURFACES: RefCell<Vec<(String, ElementRef, bool)>> = const { RefCell::new(Vec::new()) };
}

/// The session and the key view of the `Workspace` around the caller: in a second window, the
/// keys of that window's own editor surface.
///
/// # Panics
///
/// When no `Workspace` was made on this thread.
pub fn current() -> (Session, ElementRef) {
    let (s, main) = CURRENT.with(|c| *c.borrow()).expect("a component of nsvim-native inside <Workspace>");
    let window = nsh_core::element::desktop::current_window().id().to_string();
    let keys = SURFACES.with(|surfaces| {
        surfaces.borrow().iter().find(|(id, _, _)| *id == window).map(|(_, keys, _)| *keys)
    });
    (s, keys.unwrap_or(main))
}

/// Adds the editor surface of the window `id`: its view takes that window's keys.
pub(crate) fn add_surface(id: String, keys: ElementRef) {
    SURFACES.with(|surfaces| {
        let mut surfaces = surfaces.borrow_mut();
        match surfaces.iter_mut().find(|(window, _, _)| *window == id) {
            Some(entry) => entry.1 = keys,
            None => surfaces.push((id, keys, false)),
        }
    });
}

/// Takes the surface of the window `id` away: that window closed.
pub(crate) fn remove_surface(id: &str) {
    SURFACES.with(|surfaces| surfaces.borrow_mut().retain(|(window, _, _)| window != id));
}

/// Says whether the window `id` has the focus. True when that changed, so the caller runs only
/// on a change.
pub(crate) fn set_surface_focused(id: &str, focused: bool) -> bool {
    SURFACES.with(|surfaces| {
        let mut surfaces = surfaces.borrow_mut();
        match surfaces.iter_mut().find(|(window, _, _)| window == id) {
            Some(entry) if entry.2 != focused => {
                entry.2 = focused;
                true
            }
            _ => false,
        }
    })
}

/// Gives the keyboard back to the editor's key view, when a `Workspace` is on this thread.
/// A native dialog or a close press can leave the window with no focused view: then no key,
/// `:` included, reaches the editor until the user clicks the text.
pub(crate) fn refocus_keys() {
    let focused = SURFACES.with(|surfaces| {
        surfaces.borrow().iter().find(|(_, _, focused)| *focused).map(|(_, keys, _)| *keys)
    });
    if let Some(keys) = focused {
        keys.focus();
        return;
    }
    if let Some((_, keys)) = CURRENT.with(|c| *c.borrow()) {
        keys.focus();
    }
}

/// Whether the floating note window has the keys: its menus are placed for that window alone.
pub(crate) fn floating_editor_focused() -> bool {
    SURFACES.with(|surfaces| {
        surfaces.borrow().iter().any(|(id, _, focused)| *focused && id == workspace::FLOATING_EDITOR_ID)
    })
}

pub(crate) fn set_current(s: Session, keys: ElementRef) {
    CURRENT.with(|c| *c.borrow_mut() = Some((s, keys)));
}

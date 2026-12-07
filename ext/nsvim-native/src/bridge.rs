//! The join between the Rust app and its TSX screens (`App.tsx`).
//!
//! Rust owns all app state. TSX holds only copies of parts of it, and asks Rust for changes:
//!
//! - **Listeners.** `subscribe` gives a TSX listener a part of the app (a `#[derive(JsObject)]`
//!   struct) now, and again after each update that changes it. TSX keeps the part in a signal.
//! - **Commands.** `send` queues a change for the session. The session's task runs it on the
//!   engine thread, through `Session::update`, then the listeners hear what changed.
//!
//! A TSX call into a module runs outside the reactive runtime, so it cannot read the session.
//! Listeners and same-thread commands live in a thread-local cell. Worker threads (Panda HTTP,
//! etc.) must use [`update_from_worker`] / [`send_from_worker`], which queue onto a shared
//! channel the engine drains on the next wake. Each engine thread has one session.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

use nsh_core::element::CallbackArgs;
use nsh_core::prelude::*;

use crate::app::App;
use crate::store::Session;

/// A listener of one part of the app.
trait Listener {
    /// Posts the part when it changed since the last post, or when `force` is set.
    fn deliver(&mut self, app: &App, force: bool);
}

struct Part<T, F> {
    part: F,
    last: Option<T>,
    listener: Callback<T>,
}

impl<T, F> Listener for Part<T, F>
where
    T: CallbackArgs + Clone + PartialEq + 'static,
    F: Fn(&App) -> T,
{
    fn deliver(&mut self, app: &App, force: bool) {
        let now = (self.part)(app);
        if force || self.last.as_ref() != Some(&now) {
            self.last = Some(now.clone());
            self.listener.post(now);
        }
    }
}

/// A change that TSX asks for. It runs on the engine thread with the session.
pub type Command = Box<dyn FnOnce(Session)>;

/// A change posted from a worker thread. Must be `Send` so it can cross to the engine.
type RemoteCommand = Box<dyn FnOnce(Session) + Send>;

#[derive(Default)]
struct Bridge {
    next: u64,
    /// The listeners, by id. A listener without a last value has heard nothing yet.
    listeners: Vec<(u64, Rc<RefCell<dyn Listener>>)>,
    /// Listeners added since the last delivery. They hear their part on the next one.
    fresh: Vec<u64>,
    commands: VecDeque<Command>,
    /// Wakes the session's task. Set when the session starts.
    wake: Option<Rc<dyn Fn()>>,
}

struct RemoteBridge {
    commands: VecDeque<RemoteCommand>,
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for RemoteBridge {
    fn default() -> Self {
        Self { commands: VecDeque::new(), wake: None }
    }
}

thread_local! {
    static BRIDGE: RefCell<Bridge> = RefCell::new(Bridge::default());
}

fn remote() -> &'static Mutex<RemoteBridge> {
    static REMOTE: OnceLock<Mutex<RemoteBridge>> = OnceLock::new();
    REMOTE.get_or_init(|| Mutex::new(RemoteBridge::default()))
}

fn wake() {
    if let Some(w) = BRIDGE.with(|b| b.borrow().wake.clone()) {
        w();
        return;
    }
    // Worker threads have no TLS wake; use the shared one registered in `set_wake`.
    if let Some(w) = remote().lock().expect("bridge remote").wake.clone() {
        w();
    }
}

fn wake_remote() {
    if let Some(w) = remote().lock().expect("bridge remote").wake.clone() {
        w();
    }
}

/// Gives `listener` the part `part` of the app on the next poll, then after each update that
/// changes it. Returns the `Stop` that TSX calls (or its owner's end) to stop listening.
pub fn subscribe<T>(part: impl Fn(&App) -> T + 'static, listener: Callback<T>) -> Stop
where
    T: CallbackArgs + Clone + PartialEq + 'static,
{
    let id = BRIDGE.with(|b| {
        let mut b = b.borrow_mut();
        let id = b.next;
        b.next += 1;
        b.listeners.push((id, Rc::new(RefCell::new(Part { part, last: None, listener }))));
        b.fresh.push(id);
        id
    });
    wake();
    Stop::new(move || {
        BRIDGE.with(|b| {
            let mut b = b.borrow_mut();
            b.listeners.retain(|(i, _)| *i != id);
            b.fresh.retain(|i| *i != id);
        });
    })
}

/// Queues `command` for the session and wakes it. Engine / TSX thread only.
pub fn send(command: impl FnOnce(Session) + 'static) {
    BRIDGE.with(|b| b.borrow_mut().commands.push_back(Box::new(command)));
    wake();
}

/// `send` for a change of the app through `Session::update`. Engine / TSX thread only.
pub fn update(f: impl FnOnce(&mut App, &mut crate::app::fx::Tx) + 'static) {
    send(move |s| s.update(f));
}

/// Queues a session command from a worker thread onto the engine.
pub fn send_from_worker(command: impl FnOnce(Session) + Send + 'static) {
    remote().lock().expect("bridge remote").commands.push_back(Box::new(command));
    wake_remote();
}

/// Like [`update`], but safe to call from `thread::spawn` / HTTP workers.
pub fn update_from_worker(f: impl FnOnce(&mut App, &mut crate::app::fx::Tx) + Send + 'static) {
    send_from_worker(move |s| s.update(f));
}

/// Sets what wakes the session's task. `Session::start` calls it on the engine thread.
pub(crate) fn set_wake(w: impl Fn() + Send + Sync + 'static) {
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(w);
    remote().lock().expect("bridge remote").wake = Some(Arc::clone(&wake));
    BRIDGE.with(|b| {
        b.borrow_mut().wake = Some(Rc::new(move || wake()));
    });
}

/// Runs the queued commands, in order. The session's task calls it before each poll.
pub(crate) fn run_commands(s: Session) {
    while let Some(c) = BRIDGE.with(|b| b.borrow_mut().commands.pop_front()) {
        c(s);
    }
    loop {
        let next = remote().lock().expect("bridge remote").commands.pop_front();
        let Some(c) = next else { break };
        c(s);
    }
}

/// Tells the listeners what changed in `app`. `Session::update` calls it after each update.
pub(crate) fn deliver(app: &App) {
    // The list is copied out first: a listener's TSX runs later (`post`), but a listener may
    // still be added while this runs.
    let (all, fresh) = BRIDGE.with(|b| {
        let mut b = b.borrow_mut();
        let fresh = std::mem::take(&mut b.fresh);
        (b.listeners.clone(), fresh)
    });
    for (id, l) in all {
        l.borrow_mut().deliver(app, fresh.contains(&id));
    }
}

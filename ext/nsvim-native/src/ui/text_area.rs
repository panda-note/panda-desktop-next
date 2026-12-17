//! The text area: a fixed set of row slots, one per visible row. Each slot reads its own row
//! of the frame, so a key that changes one line rebuilds one row. The cursor, the ruler and the
//! popups are views drawn over the rows.
//!
//! The mouse: a press places the cursor (two clicks select a word, three a line), a drag
//! selects, the wheel scrolls and the secondary button opens the context menu.

use editor::syntax::highlight::Kind;
use nsh_core::prelude::*;

use crate::app::fx::{Mods, Phase, PointerEvent};
use crate::model::{self, After, Caret, Frame, Level, Row, RowKey, SIGN_COLS, Seg, Shape, Sign};
use crate::store::{Grid, Session};
use crate::ui::style::{CodeFont, code_token, color};
use crate::ui::{popups, review_view};

/// Lines one notch of a mouse wheel scrolls.
const WHEEL_LINES: f32 = 3.0;
/// How long the cursor stays on, and then off, as it blinks. It also stays on this long after
/// each move or edit before it starts to blink.
const BLINK: std::time::Duration = std::time::Duration::from_millis(500);
/// The space between the end of the code and the line blame, eight cells.
const BLAME_GAP: &str = "        ";

/// The advance of one char of `font`. 100 chars average out rounding.
pub fn cell_width(font: &CodeFont) -> f32 {
    (measure_text(&format!("{}px {}", font.size, font.family), &"0".repeat(100)).0 / 100.0).max(1.0)
}

fn mods(m: nsh_core::keymap::Modifiers) -> Mods {
    Mods { shift: m.shift, ctrl: m.ctrl, alt: m.alt, cmd: m.cmd }
}

/// `keys` is the view that takes the keys. A click gives it the focus back.
///
/// With `doc`, the area is a pane that shows that document (a tab group's panel in the
/// workspace's dock). It is live while its document is the active one: only then does it take the
/// mouse, draw the cursor and fit the editor's grid. A pane that is not live draws its document
/// at its own size, and a press on it makes its document the active one.
pub fn text_area(s: Session, keys: ElementRef, doc: Option<u64>, shown: Memo<bool>) -> impl IntoElement {
    let live = s.view(move |a| doc.is_none_or(|id| a.ed.has_doc() && a.ed.doc().id == id));
    let cell_w = computed(move || s.font.with(cell_width));
    let reviewing = s.view(move |a| a.proposal_here().is_some());
    // The I-beam over the text while a press places the cursor, else the arrow (`App::text_takes_presses`).
    let pointer = s.view(|a| if a.text_takes_presses() { Cursor::Text } else { Cursor::Default });
    let size = signal((0.0_f32, 0.0_f32));
    // The grid and the frame of a pane that is not live: its own size, its own document.
    let pane_gutter = s.view(move |a| {
        let Some(id) = doc else { return crate::geometry::gutter_cols(a) };
        let lines = a.ed.docs.iter().find(|d| d.id == id).map_or(1, |d| d.buf.line_count());
        model::gutter_width(lines, &a.cfg.editor.numbers)
    });
    let own_grid = computed(move || {
        let (width, height) = size.get();
        let cw = cell_w.get();
        let cell_h = s.font.with(|f| f.row_h);
        let gutter = pane_gutter.get();
        let rows = ((height / cell_h).floor() as usize).max(1);
        let cols = ((width / cw).floor() as usize).saturating_sub(gutter).max(10);
        Grid { cell_w: cw, cell_h, rows, cols }
    });
    // The live area reads the session's frame. Only a pane that shows and is not live makes its
    // own. A hidden tab of a group draws nothing, so a key does not redraw every open file. The
    // memos are read before the app, which a read holds.
    let own_frame = computed(move || {
        if live.get() || !shown.get() {
            return None;
        }
        let g = own_grid.get();
        let id = doc?;
        Some(s.tracked(|a| crate::model::pane_frame(a, id, g.rows, g.cols)))
    });
    let frame = computed(move || if live.get() { s.frame.get() } else { own_frame.get().unwrap_or_else(|| s.frame.get()) });
    let grid = computed(move || if live.get() { s.grid() } else { own_grid.get() });
    let slots = computed(move || frame.with(|f| f.keys.clone()));
    let gutter = computed(move || frame.with(|f| f.gutter));
    // Where the area's top left is in the window, from the press that starts a drag. A drag
    // reports the pointer in the window.
    let origin = stored((0.0_f32, 0.0_f32));
    let dragging = stored(false);
    let area = element_ref();
    let measure = move || {
        spawn(async move {
            if let Some(m) = area.measure().await {
                s.area_at.set(Some((m.page.x.0, m.page.y.0)));
            }
        });
    };
    // Fit the grid when the pane, font or gutter changes.
    effect(move || {
        let w = cell_w.get();
        let (width, height) = size.get();
        pane_gutter.get();
        if width > 0.0 && live.get() {
            untracked(|| {
                s.resize(width, height, w);
                measure();
            });
        }
    });
    let release = move |e: &ResponderEvent| {
        if dragging.with(|d| std::mem::replace(d, false)) {
            let (ox, oy) = origin.with(|o| *o);
            s.drag(e.page.x.0 - ox, e.page.y.0 - oy, Phase::Up, 1, mods(e.modifiers));
        }
    };
    // A pane that is not live: its document becomes the active one.
    let activate = move || {
        if let Some(id) = doc {
            s.update(move |a, _| {
                if let Some(i) = a.ed.docs.iter().position(|d| d.id == id) {
                    a.show_tab(i);
                }
            });
        }
    };
    let test_id = match doc {
        Some(id) => format!("pane-{id}"),
        None => "pane".to_string(),
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .overflow_hidden()
        // The panes' tab bars drag the window (`src/panes.tsx`). The text under them does not.
        .window_drag(false)
        .bg(move || color("background"))
        .style_with(move |st| st.cursor(pointer.get()))
        .test_id(&test_id)
        .element_ref(&area)
        .on_layout(move |b: &Bounds<Points>| {
            size.set((b.size.width.0, b.size.height.0));
            if live.get_untracked() {
                measure();
            }
        })
        // The area takes presses, but it is no Tab stop: the keys go to `keys`.
        .focusable(false)
        .on_press(|| {})
        .on_press_down(move |e: &PressEvent| {
            keys.focus();
            if !live.get_untracked() {
                activate();
                return;
            }
            if reviewing.get_untracked() {
                return;
            }
            let (x, y) = (e.position.x.0, e.position.y.0);
            origin.with(|o| *o = (e.page_position.x.0 - x, e.page_position.y.0 - y));
            dragging.with(|d| *d = true);
            s.drag(x, y, Phase::Down, e.clicks.max(1), mods(e.modifiers));
        })
        // The mouse selects as it drags: the area takes the pointer's moves.
        .claim_touches(TouchClaim::on_start().ask(|r: &ClaimRequest| r.claim()))
        .keep_touches(true)
        .on_responder_move(move |e: &ResponderEvent| {
            if dragging.with(|d| *d) {
                let (ox, oy) = origin.with(|o| *o);
                s.drag(e.page.x.0 - ox, e.page.y.0 - oy, Phase::Move, 1, mods(e.modifiers));
            }
        })
        .on_responder_release(release)
        .on_responder_terminate(release)
        .on_wheel(move |e: &WheelEvent| {
            if !live.get_untracked() {
                activate();
            }
            let g = s.grid();
            let (dx, dy) = match e.delta {
                WheelDelta::Lines(d) => (d.x * WHEEL_LINES * g.cell_w, d.y * WHEEL_LINES * g.cell_h),
                WheelDelta::Points(d) => (d.x.0, d.y.0),
            };
            s.wheel(dx, dy, mods(e.modifiers));
        })
        // The mouse's back and forward buttons go back and forward on the jump list.
        .on_mouse_up(move |e: &MouseEvent| {
            let id = match e.button {
                Some(MouseButton::Back) => "back",
                Some(MouseButton::Forward) => "forward",
                _ => return,
            };
            s.update(move |a, tx| a.run_command(id, tx));
        })
        .on_context_menu(move |e: &ContextMenuEvent| {
            keys.focus();
            if !live.get_untracked() {
                activate();
            }
            if reviewing.get_untracked() {
                return;
            }
            let p = PointerEvent { x: e.position.x.0, y: e.position.y.0, window_x: e.page_position.x.0, window_y: e.page_position.y.0 };
            s.update(|a, tx| a.context_menu(p, tx));
        })
        // The live area's content is `text-area`, wherever it shows.
        .child(
            when(
                move || live.get() && shown.get(),
                move || {
                    view().flex_1().test_id("text-area").child(
                        when(reviewing, move || review_view::diff_view(s)).otherwise(move || rows(s, slots, gutter, frame, grid, live)),
                    )
                },
            )
            .otherwise(move || view().flex_1().child(when(shown, move || rows(s, slots, gutter, frame, grid, live)))),
        )
        .child(when(move || frame.with(|f| f.empty), move || empty_state(s)))
}

/// The rows, the ruler, the cursor and the popups by it. The cursor and the popups show only in
/// the live area.
fn rows(
    s: Session,
    slots: Memo<Vec<RowKey>>,
    gutter: Memo<usize>,
    frame: Memo<Frame>,
    grid: Memo<Grid>,
    live: Memo<bool>,
) -> impl IntoElement {
    let ruler = computed(move || frame.with(|f| f.ruler));
    view()
        .flex_1()
        .child(each(slots, |k: &RowKey| *k, move |k, _| slot(s, k.get_untracked(), gutter, frame, grid)))
        .child(when(move || ruler.get().is_some(), move || ruler_line(ruler, gutter, grid)))
        .child(when(move || frame.with(|f| f.caret.is_some()), move || caret(s, gutter)))
        .child(when(move || live.get(), move || popups::popups(s, gutter)))
}

/// The row of `key`. A scroll moves the row and keeps its views. It is rebuilt only when what it
/// shows changes. Its line number is a binding of its own: with relative numbers, a cursor move
/// changes the number of every row and nothing else.
fn slot(s: Session, key: RowKey, gutter: Memo<usize>, frame: Memo<Frame>, grid: Memo<Grid>) -> impl IntoElement {
    let row = computed(move || frame.with(|f| f.keys.iter().position(|k| *k == key).and_then(|i| f.rows.get(i).cloned())));
    let number = computed(move || match row.with(|r| r.as_ref().map(row_number)) {
        Some(n) => SharedString::from(n),
        None => SharedString::default(),
    });
    let look = computed(move || {
        row.get().map(|mut r| {
            if let Row::Line { number, .. } = &mut r {
                number.clear();
            }
            r
        })
    });
    let id = match key {
        RowKey::Line(l, 0) => format!("line-{l}"),
        RowKey::Line(l, p) => format!("line-{l}-{p}"),
        RowKey::Past(n) => format!("past-{n}"),
    };
    dynamic(move || {
        let g = grid.get();
        let font = s.font.get();
        let el = match look.get() {
            Some(r @ Row::Line { .. }) => line(g, &font, gutter.get(), r, number),
            Some(Row::Past) => past(g, &font, gutter.get()),
            None => view().into_element(),
        };
        view().test_id(&id).child(el).into_element()
    })
}

fn row_number(r: &Row) -> String {
    match r {
        Row::Line { number, .. } => number.clone(),
        Row::Past => String::new(),
    }
}

/// The token of a gutter sign.
fn sign_token(sign: Sign) -> &'static str {
    match sign {
        Sign::Added => "mode-insert",
        Sign::Modified => "mode-command",
        Sign::Deleted | Sign::Diag(Level::Error) => "destructive",
        Sign::Outside => "mode-visual",
        Sign::Diag(Level::Warning) => "warning",
        Sign::Diag(Level::Info) => "muted-foreground",
    }
}

fn level_token(level: Level) -> &'static str {
    match level {
        Level::Error => "destructive",
        Level::Warning => "warning",
        Level::Info => "muted-foreground",
    }
}

fn line(g: Grid, font: &CodeFont, gutter: usize, row: Row, number: Memo<SharedString>) -> AnyElement {
    let Row::Line { current, segs, cursorline, sign, full, tint, after, carets, .. } = row else {
        return view().into_element();
    };
    let digits = model::gutter_digits(gutter);
    let number_token = if current { "foreground" } else { "text-faint" };
    let mut code = code_text(font, "");
    for seg in segs {
        code = code.child(span(g, font, seg));
    }
    let mut number_text = code_text(font, move || number.get()).text_color(move || color(number_token));
    if current {
        number_text = number_text.font_weight(FontWeight::BOLD);
    }
    // A press on the line numbers selects lines, not a place in the text: the arrow, as in Zed.
    let mut gut = view().flex_row().w(px(gutter as f32 * g.cell_w)).flex_shrink_0().cursor(Cursor::Default).child(
        view()
            .flex_row()
            .w(px(SIGN_COLS as f32 * g.cell_w))
            .justify_center()
            .child(code_text(font, sign.map_or("", Sign::glyph)).text_color(move || color(sign.map_or("text-faint", sign_token)))),
    );
    if digits > 0 {
        gut = gut.child(view().flex_row().w(px(digits as f32 * g.cell_w)).justify_end().child(number_text));
    }
    let mut code_box = view()
        .flex_row()
        .flex_1()
        .min_w(px(0.0))
        .h(px(g.cell_h))
        .items_center()
        .relative()
        .bg(move || if full { color("selection") } else { color("selection").opacity(0.0) })
        .child(code);
    if let Some(a) = after {
        let (label, token) = match a {
            After::Diag(l, m) => (format!("    ■ {m}"), level_token(l)),
            After::Note(m) => (format!("    ◆ {m}"), "mode-visual"),
            // Blame stands well clear of the code, so it does not read as part of it.
            After::Blame(m) => (format!("{BLAME_GAP}{m}"), "text-faint"),
        };
        code_box = code_box.child(code_text(font, label).flex_shrink(1.0).text_color(move || color(token)));
    }
    for c in carets {
        code_box = code_box.child(
            view()
                .absolute()
                .left(px(c as f32 * g.cell_w - 1.0))
                .top(px(2.0))
                .w(px(2.0))
                .h(px(g.cell_h - 4.0))
                .pointer_events(PointerEvents::None)
                .bg(move || color("primary").opacity(0.85))
                .test_id("extra-caret"),
        );
    }
    let fill = move || {
        if cursorline {
            color("surface-raised")
        } else if tint {
            color("mode-visual").opacity(0.12)
        } else {
            color("background")
        }
    };
    view().flex_row().h(px(g.cell_h)).items_center().bg(fill).child(gut).child(code_box).into_element()
}

fn span(g: Grid, font: &CodeFont, seg: Seg) -> Text {
    let token = if seg.ws { "border" } else { code_token(seg.kind) };
    // A wide char takes two cells of the grid that the caret, the mouse and the selection use.
    // The font that draws it (often a fallback) has its own advance: space it out to two cells.
    let spacing = seg.wide.then(|| {
        let n = seg.text.chars().count().max(1) as f32;
        let drawn = measure_text(&format!("{}px {}", font.size, font.family), &seg.text).0;
        (2.0 * g.cell_w * n - drawn) / n
    });
    let mut t = code_text(font, seg.text).text_color(move || color(token));
    if let Some(s) = spacing {
        t = t.letter_spacing(px(s));
    }
    if seg.kind == Some(Kind::Comment) {
        t = t.italic();
    }
    if seg.selected {
        t = t.bg(move || color("selection"));
    } else if seg.matched {
        t = t.bg(move || color("warning").opacity(0.28));
    }
    if let Some(level) = seg.diag {
        t = t.underline().text_decoration_wavy().text_decoration_color(move || color(level_token(level)));
    }
    t
}

fn past(g: Grid, font: &CodeFont, gutter: usize) -> AnyElement {
    view()
        .flex_row()
        .h(px(g.cell_h))
        .items_center()
        .child(view().w(px(gutter as f32 * g.cell_w)).cursor(Cursor::Default))
        .child(code_text(font, "~").text_color(move || color("border")))
        .into_element()
}

/// Text in the code font, on one line, with its spaces kept.
pub fn code_text(font: &CodeFont, content: impl IntoReactive<SharedString>) -> Text {
    text(content).font_family(font.family).text_size(px(font.size)).number_of_lines(1).allow_font_scaling(false)
}

fn ruler_line(ruler: Memo<Option<usize>>, gutter: Memo<usize>, grid: Memo<Grid>) -> impl IntoElement {
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(move || px((gutter.get() + ruler.get().unwrap_or(0)) as f32 * grid.get().cell_w))
        .w(px(1.0))
        .pointer_events(PointerEvents::None)
        .bg(move || color("border").opacity(0.7))
        .test_id("ruler")
}

fn caret(s: Session, gutter: Memo<usize>) -> impl IntoElement {
    let grid = computed(move || s.grid());
    let none = Caret { row: 0, col: 0, width: 1, shape: Shape::Block, ch: ' ', vim: true, visual: false };
    let at = computed(move || s.frame.with(|f| f.caret).unwrap_or(none));
    let x = move || {
        let (c, g) = (at.get(), grid.get());
        let bar = if c.shape == Shape::Bar { 1.0 } else { 0.0 };
        px((gutter.get() + c.col) as f32 * g.cell_w - bar)
    };
    let y = move || {
        let (c, g) = (at.get(), grid.get());
        let below = match c.shape {
            Shape::Underline => g.cell_h - 2.0,
            Shape::Bar => 2.0,
            Shape::Block => 0.0,
        };
        px(c.row as f32 * g.cell_h + below)
    };
    let w = move || {
        let (c, g) = (at.get(), grid.get());
        px(if c.shape == Shape::Bar { 2.0 } else { c.width as f32 * g.cell_w })
    };
    let h = move || {
        let (c, g) = (at.get(), grid.get());
        px(match c.shape {
            Shape::Underline => 2.0,
            Shape::Bar => g.cell_h - 4.0,
            Shape::Block => g.cell_h,
        })
    };
    let fill = move || {
        let c = at.get();
        color(match c.shape {
            Shape::Bar if c.vim => "mode-insert",
            Shape::Bar => "primary",
            Shape::Underline => "foreground",
            Shape::Block if c.visual => "mode-visual",
            Shape::Block => "foreground",
        })
    };
    // A block draws the char under it in the background's colour, centred in the cell like
    // the row's text: a column would pin it to the top where the font's line box is shorter
    // than the cell (Windows).
    let ink = move || color(if at.get().visual { "primary-foreground" } else { "background" });
    let under = move || {
        let c = at.get();
        if c.shape == Shape::Block { c.ch.to_string() } else { String::new() }
    };
    let lit = blink(s, at);
    let font = s.font;
    view()
        .absolute()
        .left(x)
        .top(y)
        .w(w)
        .h(h)
        .flex_row()
        .items_center()
        .pointer_events(PointerEvents::None)
        .bg(fill)
        .opacity(move || if lit.get() { 1.0_f32 } else { 0.0 })
        .test_id("caret")
        .child(dynamic(move || {
            let f = font.get();
            code_text(&f, move || SharedString::from(under())).text_color(ink).into_element()
        }))
}

/// Whether the cursor at `at` shows now. It blinks while the editor has the keys in the focused
/// window (`editor.cursor_blink`). Each move or edit shows it at once and starts the wait again,
/// so it stays on while the user types. Elsewhere it stays on. A terminal blinks its own cursor.
fn blink(s: Session, at: Memo<Caret>) -> Signal<bool> {
    let lit = signal(true);
    let wanted = s.view(|a| a.cfg.editor.cursor_blink && a.key_focus);
    let win = nsh_core::element::desktop::current_window();
    effect(move || {
        at.get();
        lit.set(true);
        let focused = win.state().is_none_or(|w| w.focused);
        if wanted.get() && focused && !crate::terminal() {
            // The effect's next run or its end cancels this task.
            spawn(async move {
                loop {
                    timer(BLINK).await;
                    lit.update(|on| *on = !*on);
                }
            });
        }
    });
    lit
}

/// What the area shows with no file open: the keys to open one.
fn empty_state(s: Session) -> impl IntoElement {
    let hints = s.view(|a| {
        if a.is_vim() {
            let l = if a.ed.vim.leader == ' ' { "SPC" } else { "\\" };
            vec![
                ("find a file", format!("{l} f")),
                ("open a project", format!("{l} p")),
                ("search the project", format!("{l} /")),
                ("every key", l.to_string()),
                ("commands", format!("{l} p")),
                ("settings", ":Settings".into()),
            ]
        } else {
            let m = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
            vec![
                ("find a file", format!("{m} P")),
                ("open a project", format!("{m} O")),
                ("search the project", format!("{m} ⇧ F")),
                ("commands", format!("{m} ⇧ P")),
                ("settings", format!("{m} ,")),
            ]
        }
    });
    view().absolute().inset(px(0.0)).items_center().justify_center().bg(move || color("background")).child(dynamic(move || {
        let mut c = view()
            .gap(px(10.0))
            .child(text("no file open").font_weight(FontWeight::BOLD).text_size(px(15.0)).text_color(move || color("foreground")));
        for (what, keys) in hints.get() {
            c = c.child(
                view()
                    .flex_row()
                    .gap(px(16.0))
                    .child(text(what).w(px(180.0)).text_color(move || color("muted-foreground")))
                    .child(text(keys).text_color(move || color("primary"))),
            );
        }
        c.into_element()
    }))
}

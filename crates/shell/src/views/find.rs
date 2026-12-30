//! Quick search: a drop that comes out of the pill with one line to type in. What is found stacks up on the far side of that
//! line, the best answer next to it. The same line stands on its own over Start, which then shows what is found. There is nothing
//! here until its key is pressed: no window, no timer, no list of its own.
use super::results;
use crate::state::*;
use crate::ui::*;
use smooth_core::config::{Edge, Window};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub const FIELD: f32 = 54.0;
pub(super) const PAD: f32 = 8.0;
/// From the edge of the glass to the first letter of everything.
const EDGE: f32 = 20.0;

/// The ends of the line are round, and stay so when the list opens.
pub const ROUND: f32 = FIELD / 2.0;

pub fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}
/// The line stands on the pill, and the list on the line.
fn up(st: &State) -> bool {
    st.cfg.bar.edge == Edge::Bottom
}
/// The line of keys, with more space towards the edge than towards the list.
pub(super) const KEYS: f32 = PAD * 1.5 + results::KEYS + PAD;
/// All that is not the list.
const REST: f32 = FIELD + KEYS;

/// How many lines one screen has room for.
fn most(ctx: Ctx) -> u32 {
    (((ctx.h - crate::layout::STRIP * 1.5 - REST) / results::ROW) as u32).clamp(2, Window::MOST.lines)
}
/// So many results show at once; the others are a turn of the wheel away.
fn seen(st: &State, ctx: Ctx) -> u32 {
    st.cfg.search.window.lines.min(most(ctx))
}
/// It is as high for one answer as for many: with every letter there are others, and it would go up and down all the time.
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let w = st.cfg.search.window.width.min(ctx.w - 24.0);
    (w, if searching(st) { REST + seen(st, ctx) as f32 * results::ROW } else { FIELD })
}

/// An edge that can be pulled: on the left, on the right or on neither side, and whether it is the free end of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pull {
    pub side: i8,
    pub far: bool,
}
/// The edge at that point of the glass, which is at `r`.
pub fn pull(st: &State, r: Rect, x: f32, y: f32) -> Option<Pull> {
    const GRIP: f32 = 7.0;
    if !r.contains(x, y) {
        return None;
    }
    let (left, right, top, bottom) = (x - r.x, r.right() - x, y - r.y, r.bottom() - y);
    let (across, side) = if left < right { (left, -1) } else { (right, 1) };
    let (far, near) = if up(st) { (top, bottom) } else { (bottom, top) };
    let (round, open) = (ROUND.min(r.h / 2.0), searching(st));
    if across < round && far.min(near) < round {
        // A corner: along its curve.
        let out = (round - across).hypot(round - far.min(near));
        return (round - GRIP..round + 1.0).contains(&out).then_some(Pull { side, far: open && far < near });
    }
    let p = Pull { side: if across < GRIP { side } else { 0 }, far: open && far < GRIP };
    (p.side != 0 || p.far).then_some(p)
}
/// What the size becomes when that edge has gone so far. It stays over the middle of the pill, so both sides move.
pub fn pulled(st: &State, ctx: Ctx, from: Window, p: Pull, dx: f32, dy: f32) -> Window {
    let dy = if up(st) { -dy } else { dy };
    let width = from.width + if p.side == 0 { 0.0 } else { dx * 2.0 * p.side as f32 };
    let lines = from.lines as f32 + if p.far { (dy / results::ROW).round() } else { 0.0 };
    Window { width: width.min(ctx.w - 24.0), lines: (lines.max(0.0) as u32).min(most(ctx)) }.within()
}
/// The size it has now, for pulling it: a small screen may show less than what was chosen.
pub fn window(st: &State, ctx: Ctx) -> Window {
    Window { width: size(st, ctx).0, lines: seen(st, ctx) }
}

pub fn draw(ui: &mut Ui) {
    let (st, c, up) = (ui.st, ui.c, up(ui.st));
    let mut a = ui.p.area();
    let mut take = |h: f32, near: bool| if near == up { a.cut_bottom(h) } else { a.cut_top(h) };
    let field = take(FIELD, true);
    let keys = if searching(st) { take(KEYS, false) } else { Default::default() };
    // Alone, the glass itself is the field. Under a list it is a part of it like the others: round, and as far from the edge.
    if searching(st) {
        let q = field.inset(PAD, PAD);
        ui.p.fill(q, q.h / 2.0, c.well);
    }
    line(ui, field);
    if searching(st) {
        found(ui, a, keys, seen(st, ui.ctx), up);
    }
}
/// The line alone, on glass that is as large as it.
pub fn seek(ui: &mut Ui) {
    line(ui, ui.p.area());
}
fn line(ui: &mut Ui, field: Rect) {
    let c = ui.c;
    let s = ui.spot(field, tr("Quick search"), ROUND, Act::Field(Field::Search));
    s.role = Role::Field;
    s.glow = None;
    let mut line = field.inset(EDGE, 0.0);
    ui.p.icon_mid(g::SEARCH, line.cut_left(28.0).center(28.0, 28.0), 18.0, c.dim);
    line.cut_left(13.0);
    // The letters are smaller where there is less room for them.
    let size = if field.w < 520.0 { 15.0 } else { 17.0 };
    ui.edit(rect(line.x, line.y - 1.0, line.w, line.h), Field::Search, tr("Search apps, files and the web"), size);
}
/// What was found, in `a`: so many lines of it, from the end next to the line that was typed in. The keys are at the other end.
pub(super) fn found(ui: &mut Ui, a: Rect, keys: Rect, lines: u32, up: bool) {
    let (st, c) = (ui.st, ui.c);
    if st.results.is_empty() {
        return ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
    }
    let high = (lines as f32 * results::ROW).min(a.h);
    let list = rect(a.x + PAD, if up { a.bottom() - high } else { a.y }, a.w - PAD * 2.0, high);
    ui.out.body = Some((list, results::total(st).max(high)));
    // Known before the list is painted: one that starts at the other end would be seen scrolling to the best answer.
    ui.out.from_end = up;
    let mut keys = rect(keys.x, if up { keys.y + PAD * 1.5 } else { keys.y + PAD }, keys.w, results::KEYS).inset(EDGE, 0.0);
    match results::heading(st) {
        Some(t) => {
            let w = (ui.p.measure(&t, 12.0, 600).ceil() + 1.0).min(keys.w * 0.5);
            ui.text(&t, keys.cut_left(w), 12.0, 600, c.dim);
            keys.cut_left(20.0);
            results::hints(ui, keys, true);
        }
        None => results::hints(ui, keys, false),
    }
}
pub fn body(ui: &mut Ui) {
    let up = up(ui.st);
    results::list(ui, up);
}

/// Whether the arrow that points up goes on to the next answer.
pub fn upwards(st: &State) -> bool {
    up(st)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CTX: Ctx = Ctx { apps: 0, monitor: 0, w: 1536.0, h: 864.0 };
    fn state(typed: &str) -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new(typed));
        st
    }
    #[test]
    fn it_is_one_line_until_something_is_typed_and_then_keeps_its_height() {
        assert_eq!(size(&state(""), CTX), (720.0, FIELD));
        let mut st = state("a");
        let all = REST + 9.0 * results::ROW;
        assert_eq!(size(&st, CTX).1, all, "also with nothing found");
        let hit = crate::search::hit("a", "", IconRef::Glyph(g::FILE), "App", Act::None, 0);
        for n in [1, 3, 40] {
            st.results = vec![hit.clone(); n];
            assert_eq!(size(&st, CTX).1, all, "{n}");
        }
        for lines in [4, 9, 16] {
            st.cfg.search.window = Window { width: 1100.0, lines };
            for (w, h) in [(1024.0, 480.0), (500.0, 900.0), (1536.0, 864.0)] {
                let s = size(&st, Ctx { w, h, ..CTX });
                assert!(s.0 <= w - 24.0 && s.1 <= h - crate::layout::STRIP - 14.0, "{s:?} on {w}x{h}");
            }
        }
    }
    #[test]
    fn its_edges_can_be_pulled() {
        let at = |st: &State, x: f32, y: f32| {
            let (w, h) = size(st, CTX);
            pull(st, rect(100.0, 200.0, w, h), 100.0 + if x < 0.0 { w + x } else { x }, 200.0 + if y < 0.0 { h + y } else { y }).map(|p| (p.side, p.far))
        };
        let mut st = state("a");
        assert_eq!((at(&st, 300.0, 3.0), at(&st, 3.0, 200.0), at(&st, -3.0, 200.0)), (Some((0, true)), Some((-1, false)), Some((1, false))));
        // Both at once in the corners of the free end, on the glass and not where there is none any more.
        assert_eq!((at(&st, 9.0, 9.0), at(&st, -9.0, 9.0), at(&st, 1.0, 1.0)), (Some((-1, true)), Some((1, true)), None));
        // The end on the pill stays where it is, and the middle is for other things.
        assert_eq!((at(&st, 300.0, -3.0), at(&st, 300.0, 100.0), at(&st, 9.0, -9.0)), (None, None, Some((-1, false))));
        st.cfg.bar.edge = Edge::Top;
        assert_eq!((at(&st, 300.0, -3.0), at(&st, 300.0, 3.0)), (Some((0, true)), None));
        // With nothing typed there is no list to make longer.
        let line = state("");
        assert_eq!((at(&line, 300.0, 3.0), at(&line, 2.0, 27.0)), (None, Some((-1, false))));
    }
    #[test]
    fn pulling_follows_the_finger_and_ends_at_the_screen() {
        let mut st = state("a");
        let from = window(&st, CTX);
        let by = |st: &State, side, far, dx, dy| {
            let w = pulled(st, CTX, from, Pull { side, far }, dx, dy);
            (w.width, w.lines)
        };
        assert_eq!(by(&st, 1, false, 50.0, -500.0), (820.0, 9));
        assert_eq!(by(&st, -1, true, 50.0, -92.0), (620.0, 11));
        assert_eq!(by(&st, 0, true, 50.0, 60.0), (720.0, 8));
        assert_eq!(by(&st, 1, true, 9000.0, -9000.0), (1100.0, most(CTX)));
        assert_eq!(by(&st, 1, true, -9000.0, 9000.0), (Window::LEAST.width, Window::LEAST.lines));
        st.cfg.bar.edge = Edge::Top;
        assert_eq!(by(&st, 0, true, 0.0, 92.0), (720.0, 11));
    }
}

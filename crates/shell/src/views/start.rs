//! Start: what is pinned next to the bar, where the pointer is, and everything else beyond it. The line of the quick search floats
//! over it, on a glass of its own, and what that finds takes the place of all this without changing its size.
use super::{find, results};
use crate::state::*;
use crate::ui::*;
use smooth_core::config::Edge;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub const W: f32 = 432.0;
const PAD: f32 = 16.0;
const COLS: usize = 4;
const TILE: f32 = 92.0;
/// A file that was used lately.
const FILE: f32 = 46.0;
/// The line with the name and the buttons.
const HEAD: f32 = 40.0;
/// Over a part of it, what that is.
const TITLE: f32 = 32.0;
/// So much of the list shows at once: with it, the panel holds a whole number of results.
const LIST: f32 = 334.0;
/// Without a list there is still room for so many results.
const LEAST: f32 = 8.0;
/// More rows of pinned apps than this go to the list.
const ROWS: usize = 3;

/// What is pinned in Start: the user's choice, or else the taskbar's pins.
pub fn pinned(st: &State) -> Vec<String> {
    match &st.cfg.bar.start_pins {
        Some(p) => p.clone(),
        None => st.pins().to_vec(),
    }
}
/// The apps in the list.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(6)
    } else {
        0
    }
}
/// Whether there is anything besides the pinned apps. If not, these are the list.
fn more(st: &State) -> bool {
    st.cfg.search.recent || st.cfg.search.all_apps
}
/// The pinned apps in their place next to the bar, and those that are in the list.
fn split(mut pins: Vec<String>, more: bool) -> (Vec<String>, Vec<String>) {
    let rest = pins.split_off(if more { pins.len().min(ROWS * COLS) } else { 0 });
    (pins, rest)
}
fn block(pins: usize) -> f32 {
    TITLE + pins.div_ceil(COLS).max(1) as f32 * TILE + 8.0
}

/// It does not depend on what was used lately or on what is found: nothing moves while either comes in.
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let pins = pinned(st).len();
    let h = if more(st) { LIST + 10.0 + block(pins.min(ROWS * COLS)) } else { block(pins) };
    let found = find::PAD + LEAST * results::ROW + find::KEYS;
    (W.min(ctx.w - 24.0), (PAD + HEAD + 8.0 + h + PAD).max(found).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    if find::searching(st) {
        // Right below the line that was typed in.
        let keys = a.cut_bottom(find::KEYS);
        a.cut_top(find::PAD);
        return find::found(ui, a, keys, (a.h / results::ROW + 0.01) as u32, false);
    }
    a = a.inset(PAD, PAD);
    // What is used most lies next to the bar, on whichever edge that is.
    let up = st.cfg.bar.edge == Edge::Bottom;
    let mut take = |h: f32, near: bool| if near == up { a.cut_bottom(h) } else { a.cut_top(h) };
    let head = take(HEAD, false);
    take(8.0, false);
    let (pins, rest) = split(pinned(st), more(st));
    if more(st) {
        let mut b = take(block(pins.len()), true);
        take(10.0, true);
        ui.card(b);
        title(ui, tr("Pinned"), b.cut_top(TITLE).inset(8.0, 0.0));
        apps(ui, &mut b, pins.iter().map(String::as_str));
        if pins.is_empty() {
            ui.text(tr("Right-click an app to pin it here"), b.cut_top(TILE).inset(14.0, 0.0), 13.0, 400, ui.c.faint);
        }
    }
    let of = |n: usize, h: f32| if n > 0 { TITLE + n as f32 * h } else { 0.0 };
    let list = of(rest.len().div_ceil(COLS), TILE) + of(recent(st).div_ceil(2), FILE) + of(listed(st).len().div_ceil(COLS), TILE);
    ui.out.body = Some((a, list));
    self::head(ui, head);
}
fn head(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let me = a.cut_left(a.w - 3.0 * 40.0 - 8.0);
    let pic = rect(me.x + 4.0, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = st.name();
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 44.0, me.h), 13.0, 600, c.text);
    let named = (34.0 + 10.0 + ui.p.measure(name, 13.0, 600) + 14.0).min(me.w);
    ui.spot(rect(me.x, me.y + 1.0, named, me.h - 2.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = a.cut_right(40.0).center(36.0, 36.0);
        ui.sign(gl, b, 16.0, c.dim);
        ui.spot(b, l, 18.0, act).tip = Some(l.into());
    }
}

fn title(ui: &mut Ui, s: &str, a: Rect) {
    ui.text(s, a.inset(6.0, 0.0), 13.0, 600, ui.c.dim);
}
fn tile(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 16.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 20.0, q.y + 12.0, 40.0, 40.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 28.0, q.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}
fn apps<'a>(ui: &mut Ui, a: &mut Rect, ids: impl Iterator<Item = &'a str>) {
    let mut row = vec![];
    for (i, id) in ids.enumerate() {
        if i % COLS == 0 {
            row = a.cut_top(TILE).columns(COLS, 0.0).into_iter().collect();
        }
        tile(ui, row[i % COLS], id);
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    if find::searching(st) {
        return results::list(ui, false);
    }
    let mut a = ui.p.area();
    let rest = split(pinned(st), more(st)).1;
    if !rest.is_empty() {
        title(ui, tr("Pinned"), a.cut_top(TITLE));
        apps(ui, &mut a, rest.iter().map(String::as_str));
    }
    if recent(st) > 0 {
        title(ui, tr("Recent"), a.cut_top(TITLE));
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), r) in row.iter().zip(a.cut_top(FILE).columns(2, 4.0)) {
                let mut r = r.inset(0.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone(), false)));
                r.cut_left(6.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(26.0).center(26.0, 26.0));
                r.cut_left(10.0);
                r.cut_right(8.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if !listed(st).is_empty() {
        title(ui, tr("All apps"), a.cut_top(TITLE));
        apps(ui, &mut a, listed(st).iter().map(|a| a.id.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CTX: Ctx = Ctx { apps: 0, monitor: 0, w: 1536.0, h: 864.0 };
    #[test]
    fn it_never_changes_its_size() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for pins in [0, 3, 8, 12, 40] {
            st.cfg.bar.start_pins = Some((0..pins).map(|i| i.to_string()).collect());
            let s = size(&st, CTX);
            assert!(s.0 == W && s.1 <= 760.0, "{pins}: {s:?}");
            // Whole lines only.
            let lines = (s.1 - find::PAD - find::KEYS) / results::ROW;
            assert!((lines - lines.round()).abs() < 0.01 && lines >= LEAST, "{pins}: {lines}");
            st.recent = vec![("a".into(), "a".into()); 6];
            assert_eq!(size(&st, CTX), s);
            st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("a"));
            assert_eq!(size(&st, CTX), s);
            st.results = vec![crate::search::hit("a", "", IconRef::Glyph(g::FILE), "App", Act::None, 0); 30];
            assert_eq!(size(&st, CTX), s);
            (st.recent, st.results) = (vec![], vec![]);
            st.drafts.clear();
        }
    }
    #[test]
    fn no_pinned_app_is_lost() {
        let ids = |n: usize| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
        for n in [0, 5, 12, 13, 30] {
            let (near, rest) = split(ids(n), true);
            assert!(near.len() == n.min(12) && [near, rest].concat() == ids(n));
            // With nothing else to show, all of them are in the list.
            assert_eq!(split(ids(n), false), (vec![], ids(n)));
        }
    }
}

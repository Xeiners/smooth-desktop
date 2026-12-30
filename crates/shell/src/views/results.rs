//! What a search found, line by line: the same in Start and in the quick search.
use crate::state::*;
use crate::ui::*;
use smooth_compose::Align;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

pub const ROW: f32 = 46.0;
/// How high the line with the keys is.
pub const KEYS: f32 = 22.0;

/// Whether the next Enter does what this one asks for.
fn armed(st: &State, h: &Hit) -> bool {
    h.asks && st.armed.as_deref() == Some(h.key.as_str())
}
/// Everything that can be done with a result, on a right click.
pub fn menu(h: &Hit) -> Act {
    let m = match &h.act {
        Act::Launch(id) => Menu::StartApp(id.clone()),
        Act::Code(_) => Menu::Project(h.key.clone()),
        _ if h.is_file() => Menu::File(h.path.clone().unwrap_or_default(), h.folder),
        Act::Window(_) => return Act::None,
        _ => Menu::Result(h.title.clone(), h.kind),
    };
    Act::Open(What::Menu(m))
}

/// The height of all of them.
pub fn total(st: &State) -> f32 {
    st.results.len() as f32 * ROW
}
/// All of them, the best one at the top, or at the bottom when the list stands on the line it answers. Only what can be
/// seen is painted, and nothing is loaded for the rest.
pub fn list(ui: &mut Ui, up: bool) {
    let (st, a) = (ui.st, ui.p.area());
    ui.out.from_end = up;
    for (i, h) in st.results.iter().enumerate() {
        let y = if up { a.h - (i + 1) as f32 * ROW } else { i as f32 * ROW };
        line(ui, rect(0.0, y, a.w, ROW), i, h);
    }
}
fn line(ui: &mut Ui, r: Rect, i: usize, h: &Hit) {
    let (st, c) = (ui.st, ui.c);
    let (on, armed) = (i == st.selected, armed(st, h));
    let q = r.inset(0.0, 2.0);
    if on {
        ui.out.mark = Some((q, 12.0));
    }
    let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 12.0, Act::Result(i));
    s.role = Role::Radio(on);
    s.alt = menu(h);
    if !ui.p.sees(r) {
        return;
    }
    let mut a = q.inset(12.0, 0.0);
    let pic = a.cut_left(28.0).center(28.0, 28.0);
    match &h.icon {
        IconRef::Glyph(gl) => ui.p.icon_mid(*gl, pic, 17.0, c.dim),
        i => ui.picture(i, pic),
    }
    a.cut_left(13.0);
    // What it is may take a third of the line.
    let w = (ui.p.measure(h.kind, 11.5, 400).ceil() + 1.0).min(a.w / 3.0);
    ui.right(h.kind, a.cut_right(w), 11.5, 400, c.faint);
    a.cut_right(12.0);
    let style = Ui::style(13.5, 600, c.text, Align::Left);
    let (sub, col) = if armed { (tr("Press Enter again to confirm"), c.warn) } else { (h.sub.as_str(), c.dim) };
    if sub.is_empty() {
        ui.p.text_lit(&h.title, a, style, &h.lit, c.accent);
    } else {
        ui.p.text_lit(&h.title, rect(a.x, a.cy() - 19.0, a.w, 20.0), style, &h.lit, c.accent);
        ui.text(sub, rect(a.x, a.cy() + 1.0, a.w, 17.0), 11.5, 400, col);
    }
}

/// What the keys do with the one that is chosen.
pub fn keys(st: &State) -> Vec<(&'static str, &'static str)> {
    let Some(h) = st.results.get(st.selected) else { return vec![("Esc", tr("Close"))] };
    let first = match &h.act {
        _ if armed(st, h) => tr("Confirm"),
        Act::Copy(_) => tr("Copy"),
        Act::Session(_) | Act::EmptyBin | Act::Focus | Act::Timer(_) => tr("Run it"),
        _ => tr("Open"),
    };
    let mut v = vec![("↵", first)];
    let admin = h.admin().is_some();
    if h.place(st).is_some() {
        v.push(("Ctrl ↵", tr("Show in folder")));
    }
    if admin {
        v.push(("Shift ↵", tr("As administrator")));
    }
    if h.path.is_some() {
        v.push(("Ctrl C", tr("Copy the path")));
    } else if h.copy().is_some() && !matches!(h.act, Act::Copy(_)) {
        v.push(("Ctrl C", tr("Copy")));
    }
    v
}
/// As many of them as there is room for, from the left or from the right.
pub fn hints(ui: &mut Ui, mut r: Rect, right: bool) {
    let c = ui.c;
    let mut list = vec![];
    let mut room = r.w;
    for (key, what) in keys(ui.st) {
        let (k, w) = (ui.key_width(key, 11.0) + 12.0, ui.p.measure(what, 11.5, 400).ceil() + 1.0);
        let all = k + 7.0 + w + if list.is_empty() { 0.0 } else { 16.0 };
        if all > room {
            break;
        }
        room -= all;
        list.push((key, what, k, w));
    }
    if right {
        r.cut_left(room);
    }
    for (key, what, k, w) in list {
        let q = r.cut_left(k).center(k, 19.0);
        ui.p.fill(q, 6.0, c.track);
        ui.key(key, q, 11.0);
        r.cut_left(7.0);
        ui.text(what, r.cut_left(w), 11.5, 400, c.dim);
        r.cut_left(16.0);
    }
}
/// What is listed, when it is not simply everything.
pub fn heading(st: &State) -> Option<String> {
    let n = st.results.iter().filter(|h| matches!(h.act, Act::Code(_))).count();
    (n > 0 && st.lists_projects()).then(|| format!("{} · {n}", tr("VS Code projects")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::hit;
    #[test]
    fn the_keys_are_those_of_what_is_chosen() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let names = |st: &State| keys(st).iter().map(|k| format!("{} {}", k.0, k.1)).collect::<Vec<_>>();
        assert_eq!(names(&st), ["Esc Close"]);
        st.results = vec![hit("8", "2*4", IconRef::Glyph(g::CALC), "Result", Act::Copy("8".into()), 0)];
        assert_eq!(names(&st), ["↵ Copy"]);
        let mut file = hit("a.exe", "", IconRef::Glyph(g::FILE), "File", Act::Url(r"C:\a.exe".into()), 0);
        (file.path, file.key) = (Some(r"C:\a.exe".into()), r"file:c:\a.exe".into());
        st.results = vec![file];
        assert_eq!(names(&st), ["↵ Open", "Ctrl ↵ Show in folder", "Shift ↵ As administrator", "Ctrl C Copy the path"]);
        // The first Enter only asks.
        let mut end = hit("Shut down", "", IconRef::Glyph(g::POWER), "Command", Act::Session(Session::ShutDown), 0);
        (end.key, end.asks) = ("do:Shut down".into(), true);
        st.results = vec![end];
        assert_eq!(names(&st), ["↵ Run it"]);
        st.armed = Some("do:Shut down".into());
        assert_eq!(names(&st), ["↵ Confirm"]);
    }
}

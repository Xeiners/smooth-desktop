//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use crate::zone::{Way, Zoned};
use smooth_compose::painter::Shared;
use smooth_core::config::Lyrics;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;

struct Item {
    glyph: char,
    label: String,
    act: Act,
    bad: bool,
}
const ROW: f32 = 34.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: false });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), act, bad: true });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), act: Act::None, bad: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path, folder) => {
            let on = |what| Act::OnFile(what, path.clone());
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone()))];
            if !folder {
                v.push(i(g::APPS, tr("Open with…"), on(OnFile::OpenWith)));
                if path.rsplit_once('.').is_some_and(|(_, e)| PROGRAMS.iter().any(|p| e.eq_ignore_ascii_case(p))) {
                    v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(path.clone())));
                }
            }
            v.extend([
                i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())),
                None,
                i(g::COPY, tr("Copy"), Act::CopyFile(path.clone())),
                i(g::LINK, tr("Copy the path"), Act::Copy(path.clone())),
                bad(g::DELETE, tr("Delete"), on(OnFile::Delete)),
                None,
            ]);
            v.extend(send(st, vec![path.clone()]).map(|(glyph, label, act)| i(glyph, label, act)));
            v.extend([
                i(g::INFO, tr("Properties"), on(OnFile::Properties)),
                i(g::MORE, tr("Show more options"), on(OnFile::Menu)),
            ]);
            v
        }
        Menu::Project(key) => {
            let Some(p) = st.projects.iter().flatten().find(|p| p.key() == *key) else { return vec![] };
            let mut v = vec![i(g::CODE, tr("Open in VS Code"), Act::Code(p.clone()))];
            // One on another computer has no folder here.
            if let Some(path) = p.path() {
                let path = path.to_string();
                v.extend([
                    i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())),
                    None,
                    i(g::LINK, tr("Copy the path"), Act::Copy(path.clone())),
                    i(g::INFO, tr("Properties"), Act::OnFile(OnFile::Properties, path.clone())),
                    i(g::MORE, tr("Show more options"), Act::OnFile(OnFile::Menu, path)),
                ]);
            }
            v
        }
        Menu::Result(title, kind) => {
            let Some((n, h)) = st.results.iter().enumerate().find(|(_, h)| h.title == *title && h.kind == *kind) else { return vec![] };
            let mut v = vec![];
            if !matches!(h.act, Act::Copy(_)) {
                let run = matches!(h.act, Act::Session(_) | Act::EmptyBin | Act::Focus | Act::Timer(_));
                v.push(i(g::WINDOW, if run { tr("Run it") } else { tr("Open") }, Act::Result(n)));
            }
            v.extend(h.admin().map(|a| i(g::SHIELD, tr("Run as administrator"), a)));
            if let Some(t) = h.copy() {
                v.push(i(g::COPY, if matches!(h.act, Act::Copy(_)) { tr("Copy the result") } else { tr("Copy the link") }, Act::Copy(t)));
            }
            v
        }
        Menu::Bar => {
            let mut v = vec![];
            v.extend([i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))), i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Items))), None]);
            v.extend(crate::tools::TOOLS[..crate::tools::IN_MENU].iter().map(|t| i(t.glyph, tr(t.name), Act::Run(t.line.into(), false))));
            v.extend([
                None,
                i(g::FOLDER, tr("Files"), Act::Files),
                i(g::SPEED, tr("Task Manager"), Act::Tasks),
                i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer),
                None,
                i(g::CLOSE, tr("Quit"), Act::Quit),
            ]);
            v
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Lyrics => {
            use smooth_core::config::Config;
            let set = |f: fn(&mut Config)| Act::Set(std::rc::Rc::new(f));
            vec![i(g::WINDOW, tr("Show in the pill"), set(|c| c.place_lyrics(Lyrics::Pill))), i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::Media))), None, i(g::HIDE, tr("Hide the lyrics"), set(|c| c.bar.lyrics_off = true))]
        }
        Menu::Tile(t, choosing) => {
            use smooth_core::config::{Config, Shelf, Tiles};
            let t = *t;
            let put = |to: Option<Shelf>| Act::Set(std::rc::Rc::new(move |c: &mut Config| c.quick.put(t, to.map(|s| (s, usize::MAX)))));
            let is = st.cfg.quick.find(t).map(|f| f.0);
            let mut v = vec![];
            if is != Some(Shelf::Large) && st.cfg.quick.large.len() < Tiles::LARGE_MOST {
                v.push(i(g::GROW, tr("As a large tile"), put(Some(Shelf::Large))));
            }
            if is != Some(Shelf::Small) {
                v.push(i(g::SHRINK, tr("As a small tile"), put(Some(Shelf::Small))));
            }
            if is.is_some() {
                v.push(i(g::HIDE, tr("Remove from the panel"), put(None)));
            }
            let deeper = super::tiles::deeper(t);
            if deeper.is_some() || !choosing {
                v.push(None);
            }
            v.extend(deeper.map(|(name, act)| i(g::SETTINGS, name, act)));
            if !choosing {
                v.push(i(g::EDIT, tr("Customise"), Act::Open(What::Quick(Quick::Tiles))));
            }
            v
        }
        Menu::Block(b) => {
            let (b, at) = (*b, st.cfg.quick.place(*b));
            let to = |at: usize| Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.quick.move_to(b, at)));
            let mut v = vec![];
            if at > 0 {
                v.push(i(g::UP, tr("Move up"), to(at - 1)));
            }
            if at + 1 < st.cfg.quick.order.len() {
                v.push(i(g::DOWN, tr("Move down"), to(at + 1)));
            }
            v
        }
        Menu::Power => vec![
            i(g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
            i(g::MOON, tr("Sleep"), Act::Session(Session::Sleep)),
            i(g::SIGN_OUT, tr("Sign out"), Act::Session(Session::SignOut)),
            None,
            i(g::RESTART, tr("Restart"), Act::Session(Session::Restart)),
            i(g::POWER, tr("Shut down"), Act::Session(Session::ShutDown)),
        ],
        Menu::Sign(sign) => {
            // The same lines in the same order as on the taskbar of Windows, and they open the same.
            let set = |label, page: &str| i(g::SETTINGS, label, Act::Url(format!("ms-settings:{page}")));
            let help = |label, with: &str| i(NONE, label, Act::Url(format!("ms-contact-support://{with}")));
            match sign {
                Sign::Sound => vec![help(tr("Troubleshoot sound problems"), "windows-speaker-icon"), None, set(tr("Open volume mixer"), "apps-volume"), set(tr("Sound settings"), "sound")],
                Sign::Network => vec![help(tr("Diagnose network problems"), "?ActivationType=NetworkDiagnostics&invoker=SystemTrayIcon"), None, set(tr("Network and internet settings"), "network")],
                Sign::Battery => vec![set(tr("Power and sleep settings"), "powersleep")],
                Sign::Clock => vec![set(tr("Adjust date and time"), "dateandtime"), set(tr("Notification settings"), "notifications")],
                Sign::Microphone => vec![set(tr("Microphone privacy settings"), "privacy-microphone"), set(tr("Sound settings"), "sound")],
                Sign::Camera => vec![set(tr("Camera privacy settings"), "privacy-webcam")],
            }
        }
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![];
            // Its own menu is out of reach, so at least offer to bring it up.
            if let Some(n) = st.tray.iter().position(|t| t.pin_key == *key && t.stand_in.is_some()) {
                rows.push(i(g::WINDOW, tr("Open"), Act::Tray(n)));
            }
            rows.push(i(glyph, label, super::quick::toggle_pin(key.clone())));
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            if x.rich.is_some() {
                v.insert(1, i(g::TEXT, tr("Paste without formatting"), Act::PastePlain(*id)));
            }
            if let Some(c) = x.color() {
                v.extend([c.hex(), c.numbers()].map(|t| i(g::COPY, &t, Act::Copy(t.clone()))));
            }
            if matches!(x.kind, StashKind::Text(_)) && super::retouch::able(x) {
                v.push(i(g::EDIT, tr("Edit"), Act::Touch(*id)));
            }
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Touch(*id)), i(g::BRUSH, tr("Open in Paint"), Act::Edit(p.clone())), i(g::SAVE, tr("Save in Pictures"), Act::StashSave(*id)), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            match (crate::zone::files_of(&x.kind), &x.kind) {
                (Some(files), _) => v.extend(send(st, files).map(|(glyph, label, act)| i(glyph, label, act))),
                (None, StashKind::Text(t)) if st.cfg.drop.on => v.push(i(g::PHONE, tr("Send to the phone"), Act::Zone(Zoned::Say(t.clone())))),
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            if x.pinned {
                v.pop();
            } else {
                v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            }
            v
        }
    }
}

/// The ways out of here for a file.
fn send(st: &State, files: Vec<String>) -> impl Iterator<Item = (char, &'static str, Act)> {
    let all = [(g::SHARE, tr("Send by link"), Act::Zone(Zoned::Give(Way::Link, files.clone()))), (g::PHONE, tr("Send to the phone"), Act::Zone(Zoned::Give(Way::Phone, files)))];
    let on = st.cfg.drop.on;
    all.into_iter().filter(move |_| on)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let w = v.iter().flatten().map(|i| sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 });
    let w = w.fold(120.0, f32::max).min(320.0);
    (w.ceil() + 68.0, v.iter().map(|i| if i.is_some() { ROW } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    for i in items(ui.st, ui.ctx.monitor, m) {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(ROW);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        ui.spot(r, &i.label, 11.0, i.act);
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        ui.text(&i.label, q, 13.0, 400, col);
    }
}

//! Settings. Each page is about one thing, with everything that belongs to it: whether it is on, its keys, and how it looks. Rows that
//! belong together lie on one card, and every change applies at once.
use super::welcome::mark;
use crate::state::*;
use crate::ui::*;
use smooth_core::chord::{Mods, Refusal};
use smooth_core::color::Color;
use smooth_core::config::*;
use smooth_core::i18n::tr;
use smooth_core::stash::Stash;
use smooth_core::{rect, Rect};
use smooth_platform::keys::shown;
use std::rc::Rc;

pub const W: f32 = 900.0;
pub const H: f32 = 660.0;
const NAV: f32 = 216.0;
const ROW_PAD: f32 = 16.0;
const CARD_RADIUS: f32 = 16.0;
/// Light under the pointer stays this far inside the card, and off the rows next to it.
const EDGE: (f32, f32) = (4.0, 3.0);
/// Between two cards.
const SPACE: f32 = 10.0;

/// The pages as they stand on the left, those that go together side by side.
const GROUPS: [&[Page]; 4] = [
    &[Page::General, Page::Look],
    &[Page::Bar, Page::Items, Page::Home],
    &[Page::Media, Page::Alerts, Page::Search, Page::Clips, Page::Files, Page::Desks, Page::Feeds],
    &[Page::Keys, Page::Privacy, Page::About],
];

fn page(p: Page) -> (char, &'static str) {
    match p {
        Page::General => (g::SETTINGS, tr("General")),
        Page::Look => (g::BRUSH, tr("Appearance")),
        Page::Bar => (g::DOCK, tr("Bar")),
        Page::Items => (g::APPS, tr("What is on the bar")),
        Page::Home => (g::HOME, tr("Home panel")),
        Page::Media => (g::NOTE, tr("Music and sound")),
        Page::Alerts => (g::BELL, tr("Notifications")),
        Page::Search => (g::SEARCH, tr("Start and search")),
        Page::Clips => (g::PASTE, tr("Clipboard")),
        Page::Files => (g::FOLDER, tr("Files")),
        Page::Desks => (g::TASKS, tr("Windows and desktops")),
        Page::Feeds => (g::GLOBE, tr("Weather and accounts")),
        Page::Keys => (g::KEYBOARD, tr("Shortcuts")),
        Page::Privacy => (g::SHIELD, tr("Privacy")),
        Page::About => (g::INFO, tr("About")),
    }
}

pub fn draw(ui: &mut Ui, p: Page) {
    let c = ui.c;
    let mut a = ui.p.area();
    let mut nav = a.cut_left(NAV).inset(12.0, 14.0);
    let mut top = nav.cut_top(46.0);
    top.cut_left(8.0);
    mark(ui, top.cut_left(22.0).center(20.0, 20.0));
    top.cut_left(10.0);
    ui.text(smooth_core::APP, top, 15.0, 600, c.text);
    nav.cut_top(6.0);
    // On a low screen they stand closer together, but all of them are in sight.
    let gap = (nav.h * 0.022).min(13.0);
    let high = ((nav.h - gap * (GROUPS.len() - 1) as f32) / Page::ALL.len() as f32).min(38.0);
    for (i, group) in GROUPS.iter().enumerate() {
        if i > 0 {
            nav.cut_top(gap);
        }
        for x in group.iter().copied() {
            let r = nav.cut_top(high).inset(0.0, 2.0);
            let on = x == p;
            let (gl, name) = page(x);
            if on {
                ui.out.ring = Some((r, 12.0));
            }
            ui.spot(r, name, 12.0, Act::Open(What::Settings(x))).role = Role::Radio(on);
            let mut q = r.inset(11.0, 0.0);
            ui.p.icon(gl, q.cut_left(18.0), 15.0, if on { c.accent } else { c.dim });
            q.cut_left(11.0);
            ui.text(name, q, 13.0, if on { 600 } else { 400 }, c.text);
        }
    }
    ui.p.fill(rect(a.x, a.y + 16.0, 1.0, a.h - 32.0), 0.0, c.line);
    let mut a = a.inset(26.0, 16.0);
    let mut head = a.cut_top(42.0);
    ui.icon_button(head.cut_right(34.0).center(32.0, 32.0), g::CLOSE, tr("Close"), Act::Close);
    ui.text(page(p).1, head, 20.0, 600, c.text);
    a.cut_top(8.0);
    let h = measure(ui, a.w, p).0;
    ui.out.body = Some((a, h + 12.0));
}

pub fn body(ui: &mut Ui, p: Page) {
    let a = ui.p.area();
    let cards = measure(ui, a.w, p).1;
    rows(&mut List { ui, a, dry: false, cards, at: 0, open: false, begun: false }, p);
}

/// Lay the page out without painting it: how high it is, and each of its cards.
fn measure(ui: &mut Ui, w: f32, p: Page) -> (f32, Vec<f32>) {
    let mut l = List { ui, a: rect(0.0, 0.0, w, 1e5), dry: true, cards: vec![], at: 0, open: false, begun: false };
    rows(&mut l, p);
    l.end();
    (1e5 - l.a.h, l.cards)
}

struct List<'u, 'a, 'p> {
    ui: &'u mut Ui<'a, 'p>,
    a: Rect,
    dry: bool,
    /// How high the cards are, which one is next or being filled, and whether it has begun.
    cards: Vec<f32>,
    at: usize,
    open: bool,
    /// Something stands on the page already.
    begun: bool,
}

type Pick<'x> = (&'x str, bool, Change);

impl List<'_, '_, '_> {
    /// Whatever comes next lies on another card.
    fn end(&mut self) {
        if std::mem::take(&mut self.open) {
            self.at += 1;
            self.a.cut_top(SPACE);
        }
    }
    /// Room for one more row on the card. `None` while the page is only measured.
    fn line(&mut self, h: f32) -> Option<Rect> {
        let first = !std::mem::replace(&mut self.open, true);
        self.begun = true;
        let r = self.a.cut_top(h);
        if self.dry {
            if first {
                self.cards.push(0.0);
            }
            *self.cards.last_mut()? += h;
            return None;
        }
        let c = self.ui.c;
        if first {
            self.ui.p.fill(rect(r.x, r.y, r.w, self.cards.get(self.at).copied().unwrap_or(h)), CARD_RADIUS, c.card);
        } else {
            self.ui.p.fill(rect(r.x + ROW_PAD, r.y - 0.5, r.w - 2.0 * ROW_PAD, 1.0), 0.0, c.line);
        }
        Some(r)
    }
    fn section(&mut self, s: &str) {
        self.end();
        // A page that begins with one begins where the others do.
        if std::mem::replace(&mut self.begun, true) {
            self.a.cut_top(6.0);
        }
        let r = self.a.cut_top(28.0);
        if !self.dry {
            self.ui.text(s, r.inset(4.0, 0.0), 12.5, 600, self.ui.c.dim);
        }
    }
    /// `ctl`: how much of it the control on the right takes.
    fn row(&mut self, title: &str, sub: &str, ctl: f32) -> Option<Rect> {
        self.row_with(title, sub, self.ui.c.faint, ctl)
    }
    fn row_with(&mut self, title: &str, sub: &str, col: Color, ctl: f32) -> Option<Rect> {
        let q = self.line(if sub.is_empty() { 48.0 } else { 60.0 })?.inset(ROW_PAD, 0.0);
        let c = self.ui.c;
        let w = q.w - ctl - 14.0;
        if sub.is_empty() {
            self.ui.text(title, rect(q.x, q.y, w, q.h), 13.5, 400, c.text);
        } else {
            self.ui.text(title, rect(q.x, q.y + 10.0, w, 20.0), 13.5, 400, c.text);
            self.ui.text(sub, rect(q.x, q.y + 30.0, w, 18.0), 12.0, 400, col);
        }
        Some(q)
    }
    fn toggle(&mut self, title: &str, sub: &str, on: bool, f: fn(&mut Config)) {
        self.switch(title, sub, on, Act::Set(Rc::new(f)));
    }
    fn switch(&mut self, title: &str, sub: &str, on: bool, act: Act) {
        if let Some(q) = self.row(title, sub, SWITCH) {
            self.flip(q, title, on, act);
        }
    }
    /// The switch of a row. All of the row works it.
    fn flip(&mut self, q: Rect, title: &str, on: bool, act: Act) {
        self.ui.toggle(q.inset(EDGE.0 - ROW_PAD, EDGE.1), ROW_PAD - EDGE.0, CARD_RADIUS - EDGE.0, on, title, act);
    }
    /// Something with keys that Windows gave their names: they stand beside the switch.
    fn known(&mut self, title: &str, sub: &str, keys: &str, on: bool, f: fn(&mut Config)) {
        let w = self.ui.key_width(keys, 12.5) + 20.0;
        let Some(q) = self.row(title, sub, SWITCH + 14.0 + w) else { return };
        self.flip(q, title, on, Act::Set(Rc::new(f)));
        self.cap(rect(q.right() - SWITCH - 14.0 - w, q.cy() - 13.0, w, 26.0), keys);
    }
    fn cap(&mut self, r: Rect, keys: &str) {
        self.ui.p.fill(r, 8.0, self.ui.c.track);
        self.ui.key(keys, r, 12.5);
    }
    /// Something with keys that the user chooses: a click on them waits for others, and the switch beside them stops them.
    fn shortcut(&mut self, of: Shortcut, title: &str, sub: &str) {
        let (st, c) = (self.ui.st, self.ui.c);
        let (now, on) = st.cfg.general.keys(of);
        let wait = st.recording.as_ref().filter(|r| on && r.of == of);
        let label = match wait.map(|r| r.held) {
            None => shown(now),
            Some(Mods::NONE) => tr("Press the keys…").to_string(),
            Some(held) => held.names().chain(["…"]).collect::<Vec<_>>().join(" + "),
        };
        let (sub, col) = match wait.map(|r| r.refused) {
            None => (sub, c.faint),
            Some(None) => (tr("Esc cancels"), c.faint),
            Some(Some(Refusal::Alone)) => (tr("Add Ctrl, Alt or Win"), c.warn),
            Some(Some(Refusal::Taken)) => (tr("These keys already do something else"), c.warn),
        };
        let first = of.first();
        // Not while another shortcut has them.
        let back = on && wait.is_none() && now != first && st.cfg.general.check_keys(of, first).is_ok();
        let w = (self.ui.p.measure(&label, 13.0, 600).ceil() + 33.0).max(96.0);
        let Some(q) = self.row_with(title, sub, col, SWITCH + 14.0 + w + if back { 40.0 } else { 0.0 }) else { return };
        self.flip(q, title, on, Act::Set(Rc::new(move |c| c.general.switch_keys(of))));
        let b = rect(q.right() - SWITCH - 14.0 - w, q.cy() - 16.0, w, 32.0);
        if !on {
            return self.ui.right(&label, b, 13.0, 400, c.faint);
        }
        let s = self.ui.button(b, None, &label, Kind::Normal, Act::Record(wait.is_none().then_some(of)));
        (s.detail, s.tip) = (title.into(), wait.is_none().then(|| tr("Click, then press the keys you want").into()));
        if wait.is_some() {
            self.ui.p.stroke(b, 14.0, 1.5, c.accent);
        }
        if back {
            let label = tr("Back to {}").replace("{}", &shown(first));
            let s = self.ui.icon_button(rect(b.x - 38.0, b.y, 32.0, 32.0), g::UNDO, &label, Act::Set(Rc::new(move |c| c.general.set_keys(of, first))));
            s.tip = Some(label);
        }
    }
    /// Things that are there or not, side by side: a sign, a name and a tick are all there is to say about them.
    fn tiles(&mut self, items: &[(char, &str, bool, Act)]) {
        self.end();
        self.begun = true;
        let c = self.ui.c;
        for line in items.chunks(3) {
            let cells = self.a.cut_top(48.0).columns(3, 8.0);
            self.a.cut_top(8.0);
            if self.dry {
                continue;
            }
            for ((glyph, name, on, act), r) in line.iter().zip(cells) {
                self.ui.p.fill(r, 14.0, c.card);
                let mut q = r.inset(12.0, 0.0);
                let tick = q.cut_right(18.0).center(18.0, 18.0);
                if *on {
                    self.ui.p.circle(tick.cx(), tick.cy(), 9.0, c.accent);
                    self.ui.p.icon(g::CHECK, tick, 10.0, c.on_accent);
                } else {
                    self.ui.p.ring(tick.cx(), tick.cy(), 8.2, 1.5, 1.0, c.track, c.track);
                }
                self.ui.p.icon(*glyph, q.cut_left(18.0), 15.0, if *on { c.text } else { c.dim });
                q.cut_left(10.0);
                q.cut_right(4.0);
                // A long name is written a little smaller rather than cut off.
                let size = (13.0 * q.w / self.ui.p.measure(name, 13.0, 400).max(1.0)).clamp(10.2, 13.0);
                self.ui.text(name, q, size, 400, if *on { c.text } else { c.dim });
                self.ui.spot(r, name, 14.0, act.clone()).role = Role::Toggle(*on);
            }
        }
        self.a.cut_top(2.0);
    }
    fn pick(&mut self, title: &str, sub: &str, items: &[Pick]) {
        self.choose(title, sub, &items.iter().map(|(l, on, f)| (l.to_string(), *on, Act::Set(f.clone()))).collect::<Vec<_>>());
    }
    fn choose(&mut self, title: &str, sub: &str, items: &[(String, bool, Act)]) {
        let w = items.iter().map(|i| self.ui.p.measure(&i.0, 12.5, 600)).fold(0.0, f32::max) + 26.0;
        let w = (w * items.len() as f32).min((self.a.w - 2.0 * ROW_PAD) * 0.62);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 17.0, w, 34.0);
        let from = self.ui.out.spots.len();
        self.ui.segments(r, items);
        // Whoever cannot see the row hears which one it is.
        self.ui.out.spots[from..].iter_mut().for_each(|s| s.detail = title.into());
    }
    /// A choice among many, which opens as a menu under the pointer. As wide as what is chosen.
    fn select(&mut self, title: &str, sub: &str, label: &str, menu: Menu) {
        let text = self.ui.p.measure(label, 13.0, 600).ceil() + 1.0;
        let w = (text + 46.0).min((self.a.w - 2.0 * ROW_PAD) * 0.5);
        let Some(q) = self.row(title, sub, w) else { return };
        let r = rect(q.right() - w, q.cy() - 16.0, w, 32.0);
        self.ui.p.fill(r, 14.0, self.ui.c.track);
        self.ui.text(label, rect(r.x + 14.0, r.y, w - 46.0, r.h), 13.0, 600, self.ui.c.text);
        self.ui.p.icon(g::DOWN, rect(r.right() - 26.0, r.y, 12.0, r.h), 12.0, self.ui.c.dim);
        self.ui.spot(r, label, 14.0, Act::Open(What::Menu(menu))).detail = title.into();
    }
    fn button(&mut self, title: &str, sub: &str, label: &str, act: Act) {
        let w = self.ui.p.measure(label, 13.0, 600) + 32.0;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.button(rect(q.right() - w, q.cy() - 16.0, w, 32.0), None, label, Kind::Normal, act).detail =
                [title, sub].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect::<Vec<_>>().join(", ");
        }
    }
    /// A length between two others, on a slider with the number beside it.
    fn pixels(&mut self, title: &str, now: f32, limits: (f32, f32), slide: Slide) {
        self.amount(title, now, limits, slide, " px");
    }
    fn amount(&mut self, title: &str, now: f32, (least, most): (f32, f32), slide: Slide, unit: &str) {
        if let Some(q) = self.row(title, "", 250.0) {
            let slider = rect(q.right() - 198.0, q.cy() - 14.0, 132.0, 28.0);
            self.ui.slider(slider, (now - least) / (most - least), None, title, slide);
            let color = self.ui.c.text;
            self.ui.right(&format!("{}{unit}", now as u32), rect(q.right() - 58.0, q.y, 58.0, q.h), 12.5, 400, color);
        }
    }
    fn field(&mut self, title: &str, sub: &str, f: Field, hint: &str) {
        let w = (self.a.w - 2.0 * ROW_PAD) * 0.36;
        if let Some(q) = self.row(title, sub, w) {
            self.ui.field(rect(q.right() - w, q.cy() - 17.0, w, 34.0), f, hint, None, 13.0);
            if let Some(s) = self.ui.out.spots.last_mut() {
                s.detail = title.into();
            }
        }
    }
    fn note(&mut self, s: &str) {
        self.end();
        let w = self.a.w - 8.0;
        let h = self.ui.p.shared().measure(s, 12.5, 400, Some(w)).1;
        let r = self.a.cut_top(h + 12.0);
        if !self.dry {
            self.ui.para(s, rect(r.x + 4.0, r.y + 4.0, w, h), 12.5, self.ui.c.dim);
        }
    }
}
/// How wide a switch is.
const SWITCH: f32 = 42.0;

macro_rules! picks {
    ($cur:expr, $a:ident . $b:ident; $($label:expr => $val:expr),+ $(,)?) => {
        &[$(($label, $cur == $val, Rc::new(|c: &mut Config| c.$a.$b = $val) as Change)),+]
    };
}

pub fn island_name(i: Island) -> &'static str {
    match i {
        Island::Status => tr("Clock and status"),
        Island::Pill => tr("Pill"),
        Island::Apps => tr("Apps"),
        Island::Memory => tr("Memory"),
        Island::Cpu => tr("Processor"),
        Island::Disk => tr("Disks"),
        Island::Network => tr("Network"),
        Island::Github => "GitHub",
        Island::ScreenTime => tr("Screen time"),
        Island::Wallpaper => tr("Wallpaper"),
        Island::ShowDesktop => tr("Show desktop"),
        Island::Shot => tr("Screenshot"),
        Island::Zone => tr("Drop Zone"),
        Island::Told => tr("Copied"),
    }
}
/// The sign of something on the bar.
fn island_glyph(i: Island) -> char {
    match i {
        Island::Memory => g::MEMORY,
        Island::Cpu => g::CPU,
        Island::Disk => g::DISK,
        Island::Network => g::NETWORK,
        Island::Github => g::CODE,
        Island::ScreenTime => g::CLOCK,
        Island::Wallpaper => g::PICTURE,
        Island::ShowDesktop => g::SCREEN,
        _ => g::APPS,
    }
}

fn set(f: fn(&mut Config)) -> Act {
    Act::Set(Rc::new(f))
}

fn rows(l: &mut List, p: Page) {
    let st = l.ui.st;
    let cfg = &st.cfg;
    match p {
        Page::General => {
            l.field(tr("What to call you"), "", Field::Name, st.user.split(' ').next().unwrap_or(""));
            let label = smooth_core::i18n::find(&cfg.general.language).map_or(tr("Auto"), |l| l.name());
            l.select(tr("Language"), "", label, Menu::Language);
            l.pick(tr("Clock"), "", picks!(cfg.general.clock, general.clock; tr("Automatic") => Clock::Auto, tr("24 h") => Clock::H24, tr("12 h") => Clock::H12));
            l.toggle(tr("Week starts on Monday"), "", cfg.general.week_starts_monday, |c| c.general.week_starts_monday ^= true);
            l.section("Windows");
            l.switch(tr("Start with Windows"), "", st.autostart, Act::Autostart(!st.autostart));
            l.toggle(tr("Replace the taskbar"), tr("The Windows taskbar hides while this runs"), cfg.general.replace_taskbar, |c| c.general.replace_taskbar ^= true);
            l.toggle(tr("Replace Task Manager"), tr("Ctrl+Shift+Esc and Ctrl+Alt+Del open the built-in one"), cfg.general.own_tasks, |c| c.general.own_tasks ^= true);
            if !cfg.general.replace_taskbar {
                l.note(tr("The bar is off. To get back here, start Smooth Desktop once more."));
            }
        }
        Page::Look => {
            l.pick(tr("Theme"), "", picks!(cfg.look.theme, look.theme; tr("Dark") => Theme::Dark, tr("Light") => Theme::Light, tr("Like Windows") => Theme::Auto));
            accent(l);
            l.pick(
                tr("Background"),
                tr("Live blurs what is behind; wallpaper costs less"),
                picks!(cfg.look.glass, look.glass; tr("Live") => Glass::Live, tr("Wallpaper") => Glass::Wallpaper, tr("Solid") => Glass::Solid),
            );
            if let Some(q) = l.row(tr("Tint"), tr("How strongly the glass is coloured"), 230.0) {
                let r = rect(q.right() - 220.0, q.cy() - 15.0, 220.0, 30.0);
                l.ui.slider(r, (cfg.look.tint - 0.3) / 0.65, None, tr("Tint"), Slide::Tint);
            }
            l.pick(tr("Size"), "", picks!(cfg.general.size, general.size; tr("Small") => Size::Small, tr("Normal") => Size::Normal, tr("Large") => Size::Large, tr("Larger") => Size::Larger));
            l.field(tr("Typeface"), tr("Name of an installed font; empty for the system one"), Field::Font, "Segoe UI");
            l.section(tr("Motion"));
            l.pick(tr("Character"), "", picks!(cfg.look.style, look.style; tr("Springy") => MotionStyle::Springy, tr("Calm") => MotionStyle::Calm));
            l.pick(tr("Speed"), "", picks!(cfg.look.speed, look.speed; tr("Relaxed") => MotionSpeed::Relaxed, tr("Normal") => MotionSpeed::Normal, tr("Snappy") => MotionSpeed::Snappy));
            if !st.look.animations {
                l.note(tr("Animation effects are switched off in Windows, so everything appears at once here too."));
            }
        }
        Page::Bar => {
            l.pick(tr("Place on the screen"), "", picks!(cfg.bar.edge, bar.edge; tr("Bottom") => Edge::Bottom, tr("Top") => Edge::Top));
            l.toggle(tr("On every screen"), "", cfg.bar.all_screens, |c| c.bar.all_screens ^= true);
            if cfg.bar.all_screens {
                l.pick(
                    tr("Open apps"),
                    tr("On the bar of each screen"),
                    picks!(cfg.bar.apps_on, bar.apps_on; tr("All") => AppsOn::Everywhere, tr("All on main") => AppsOn::MainAndOwn, tr("Only its own") => AppsOn::Own),
                );
            }
            l.pick(
                tr("Hide by itself"),
                tr("Touch the screen edge to bring it back"),
                picks!(cfg.bar.hide, bar.hide; tr("Never") => Hide::Never, tr("When in the way") => Hide::Covered, tr("Always") => Hide::Always),
            );
            match cfg.bar.hide {
                Hide::Never => l.toggle(tr("Keep space for the bar"), tr("Maximised windows end above it"), cfg.bar.reserve_space, |c| c.bar.reserve_space ^= true),
                _ => l.note(tr("The pill still comes out for notifications, codes and the volume.")),
            }
            l.section(tr("Quick settings"));
            l.button(tr("Tiles and their order"), "", tr("Customise"), Act::Open(What::Quick(Quick::Tiles)));
            l.toggle(tr("Floating quick settings"), tr("They open next to the bar and leave its icons in sight"), cfg.bar.floating_panels, |c| c.bar.floating_panels ^= true);
        }
        Page::Items => {
            let islands = Island::ALL.iter().copied().filter(|i| !i.fixed()).map(|i| {
                let on = cfg.bar.order.contains(&i);
                (island_glyph(i), island_name(i), on, Act::Set(Rc::new(move |c: &mut Config| if on { c.bar.order.retain(|x| *x != i) } else { c.bar.order.push(i) })))
            });
            l.tiles(&islands.collect::<Vec<_>>());
            if cfg.bar.order.contains(&Island::Disk) {
                l.pick(tr("On the disk island"), "", picks!(cfg.bar.disk, bar.disk; tr("Free space") => DiskShows::Free, tr("Activity") => DiskShows::Activity));
            }
            l.button(tr("Tray icons"), "", tr("Choose"), Act::Open(What::Quick(Quick::Tray)));
            l.note(tr("Drag islands along the bar to arrange them."));
            l.section(tr("Apps"));
            l.pixels(tr("App icon size"), cfg.bar.icon_size, (Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX), Slide::IconSize);
            l.toggle(tr("Magnify icons"), "", cfg.bar.magnify, |c| c.bar.magnify ^= true);
            l.toggle(tr("Show names while pointing"), "", cfg.bar.labels, |c| c.bar.labels ^= true);
            l.toggle(tr("Middle-click to close an app"), tr("Closes all its windows instead of opening a new one"), cfg.bar.middle_click_closes, |c| c.bar.middle_click_closes ^= true);
            for id in &cfg.bar.hidden_apps {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Hidden from the bar"), tr("Show again"), Act::Set(Rc::new(move |c| c.bar.hidden_apps.retain(|x| *x != k))));
            }
        }
        Page::Home => {
            l.section(tr("What the pill opens"));
            l.tiles(&[
                (g::NOTE, tr("Music"), cfg.home.media, set(|c| c.home.media ^= true)),
                (g::TIMER, tr("Timer"), cfg.home.timer, set(|c| c.home.timer ^= true)),
                (g::STASH, tr("Stash"), cfg.home.stash, set(|c| c.home.stash ^= true)),
                (g::TODO, tr("To do"), cfg.home.todo, set(|c| c.home.todo ^= true)),
                (g::BELL, tr("Notifications"), cfg.home.notifications, set(|c| c.home.notifications ^= true)),
                (g::CALENDAR, tr("Calendar"), cfg.home.calendar, set(|c| c.home.calendar ^= true)),
            ]);
            l.pick(tr("Focus"), tr("How many minutes it lasts"), picks!(cfg.home.focus_minutes, home.focus_minutes; "15" => 15, "25" => 25, "45" => 45, "60" => 60, "90" => 90));
        }
        Page::Media => {
            let sung = cfg.bar.lyrics_now();
            let at = |label, place| (label, sung == place, Rc::new(move |c: &mut Config| c.place_lyrics(place)) as Change);
            l.section(tr("Lyrics"));
            l.pick(
                tr("The line being sung"),
                if sung == Lyrics::Floating { tr("Drag them to where you want them") } else { "" },
                &[at(tr("Off"), Lyrics::Off), at(tr("In the pill"), Lyrics::Pill), at(tr("Floating"), Lyrics::Floating)],
            );
            if sung != Lyrics::Off {
                let ([least, most], now) = (Fit::limits(sung), cfg.bar.lyrics_fit());
                l.pixels(tr("Size of the lyrics"), now.size, (least.size, most.size), Slide::LyricsSize);
                l.pixels(tr("Width of the lyrics"), now.width, (least.width, most.width), Slide::LyricsWidth);
            }
            l.toggle(tr("All the words of a song"), tr("Beside the home panel, while music plays"), cfg.lyrics_at_home(), Config::switch_words);
            l.section(tr("Music"));
            l.toggle(tr("Colour from the album cover"), "", cfg.look.album_colour, |c| c.look.album_colour ^= true);
            l.toggle(tr("Scroll long titles"), "", cfg.look.marquee, |c| c.look.marquee ^= true);
            l.section(tr("Sound"));
            if smooth_platform::boost::possible() {
                l.toggle(tr("Apps louder than 100%"), tr("Their sliders in the volume mixer go up to 300%"), cfg.sound.beyond, |c| c.sound.beyond ^= true);
            }
            l.toggle(tr("Volume keys"), tr("The pill shows the volume instead of the Windows bubble"), cfg.general.media_keys, |c| c.general.media_keys ^= true);
            l.toggle(tr("Headphones"), tr("A card shows when they connect, with their battery"), cfg.alerts.headphones, |c| c.alerts.headphones ^= true);
        }
        Page::Alerts => {
            l.toggle(tr("Do not disturb"), tr("New ones wait quietly in the home panel"), cfg.alerts.do_not_disturb, |c| c.alerts.do_not_disturb ^= true);
            // Whether and for how long are one question.
            let now = cfg.alerts.in_pill.then_some(cfg.alerts.seconds);
            let long = |label, s: u32| (label, now == Some(s), Rc::new(move |c: &mut Config| (c.alerts.in_pill, c.alerts.seconds) = (true, s)) as Change);
            let off = (tr("Off"), now.is_none(), Rc::new(|c: &mut Config| c.alerts.in_pill = false) as Change);
            l.pick(tr("Show in the pill"), "", &[off, long(tr("4 s"), 4), long(tr("6 s"), 6), long(tr("10 s"), 10), long(tr("20 s"), 20)]);
            l.toggle(tr("Offer login codes"), tr("A code from a message is one click from the clipboard"), cfg.alerts.codes, |c| c.alerts.codes ^= true);
            if st.t3().is_some() {
                l.pick(
                    "T3 Code",
                    tr("The pill tells, a click opens the thread"),
                    picks!(cfg.alerts.agents, alerts.agents; tr("Off") => Agents::Off, tr("When needed") => Agents::Needed, tr("Also when done") => Agents::All),
                );
            }
            l.section(tr("From other programs"));
            for id in &cfg.alerts.muted {
                let k = id.clone();
                l.button(&st.app_name(id), tr("Muted"), tr("Unmute"), Act::Set(Rc::new(move |c| c.alerts.muted.retain(|x| *x != k))));
            }
            if st.notes_denied {
                l.button(tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"), tr("Open settings"), Act::Url("ms-settings:privacy-notifications".into()));
            }
            l.button(tr("Windows shows its own banners too"), tr("You can switch them off there"), tr("Open settings"), Act::Url("ms-settings:notifications".into()));
        }
        Page::Search => {
            l.toggle(tr("Windows key"), tr("Start, Win+1–9, Win+A, Win+N, Win+B, Win+S"), cfg.general.win_key, |c| c.general.win_key ^= true);
            l.toggle(tr("Show recent files"), "", cfg.search.recent, |c| c.search.recent ^= true);
            l.toggle(tr("Show all apps"), tr("Without them only the pinned ones; search still finds everything"), cfg.search.all_apps, |c| c.search.all_apps ^= true);
            l.section(tr("Search"));
            quick_search(l);
            if cfg.general.find_key {
                let (now, least, most) = (cfg.search.window, Window::LEAST, Window::MOST);
                l.pixels(tr("Width of the quick search"), now.width, (least.width, most.width), Slide::FindWidth);
                l.amount(tr("Results shown at once"), now.lines as f32, (least.lines as f32, most.lines as f32), Slide::FindLines, "");
            }
            l.toggle(tr("Find files"), tr("Uses the index Windows already keeps"), cfg.search.files, |c| c.search.files ^= true);
            l.pick(
                tr("Search the web with"),
                "",
                picks!(cfg.search.engine, search.engine; "Google" => Engine::Google, "DuckDuckGo" => Engine::DuckDuckGo, "Bing" => Engine::Bing, "Brave" => Engine::Brave),
            );
            l.note(tr("“code” lists the latest projects of VS Code; a few words after it narrow them down."));
            l.note(tr("Type a sum to calculate it, “timer 10” to start a timer, “yt”, “gh”, “wiki” or “maps” and a few words to search there."));
        }
        Page::Clips => {
            l.toggle(tr("Remember what I copy"), tr("Passwords from password managers are always skipped"), cfg.feeds.clipboard, |c| c.feeds.clipboard ^= true);
            if cfg.feeds.clipboard {
                clipboard(l, tr("Open the list"));
                let many = tr("and {} pictures. What you pin always stays.").replace("{}", &Stash::pictures(cfg.feeds.clips_most).to_string());
                l.pick(tr("How much of it"), &many, picks!(cfg.feeds.clips_most, feeds.clips_most; "25" => 25, "50" => 50, "150" => 150, "500" => 500));
                l.toggle(tr("Confirm every copy"), tr("At the end of the bar, for a moment"), cfg.alerts.copies, |c| c.alerts.copies ^= true);
            }
            l.section(tr("From the screen"));
            l.toggle(tr("Screenshots"), tr("They wait at the right end of the bar, without the banner of Windows"), cfg.alerts.shots, |c| c.alerts.shots ^= true);
            picker(l);
        }
        Page::Files => {
            l.toggle(tr("Replace File Explorer"), tr("Folders and Win+E open the built-in file manager"), cfg.general.own_files, |c| c.general.own_files ^= true);
            l.switch(tr("Open archives here"), tr("ZIP files open like folders. Off: in the app Windows has for them, such as WinRAR"), st.own_zip, Act::OwnZip(!st.own_zip));
            l.toggle(tr("Our menu on the desktop"), tr("A right click and Ctrl+V on the desktop work as in the built-in file manager"), cfg.general.own_desktop, |c| c.general.own_desktop ^= true);
            l.toggle(tr("Drop Zone"), tr("Drag files onto the pill: into a link, or to your phone"), cfg.drop.on, |c| c.drop.on ^= true);
        }
        Page::Desks => {
            l.known(tr("Switch windows"), tr("Live window switcher; type to filter, Del closes"), "Alt + Tab", cfg.general.alt_tab, |c| c.general.alt_tab ^= true);
            if st.desks {
                l.known(tr("Another desktop"), tr("The bar stays in its place"), "Win + Ctrl + ← →", cfg.general.desk_keys, |c| c.general.desk_keys ^= true);
                if st.pad && cfg.general.desk_keys {
                    l.toggle(tr("Touchpad"), tr("A swipe to another desktop does the same"), cfg.general.desk_swipe, |c| c.general.desk_swipe ^= true);
                }
            }
            l.toggle(tr("Step aside for games"), tr("Hides the bar in full-screen games. Win and Alt+Tab follow your shortcut settings"), cfg.games.step_aside, |c| c.games.step_aside ^= true);
        }
        Page::Feeds => {
            l.section(tr("Weather"));
            match &cfg.weather.town {
                Some(t) => {
                    l.button(&t.name, &t.region, tr("Remove"), Act::Set(Rc::new(|c| c.weather.town = None)));
                    l.pick(tr("Units"), "", picks!(cfg.weather.units, weather.units; "°C" => Units::Celsius, "°F" => Units::Fahrenheit));
                }
                None => {
                    l.field(tr("Town"), tr("Weather comes from Open-Meteo once you choose one"), Field::Town, tr("Search for a town"));
                    for t in st.towns.iter().take(6) {
                        l.button(&t.name, &t.region, tr("Choose"), Act::Town(t.clone()));
                    }
                }
            }
            l.section(tr("Calendars"));
            for (i, u) in cfg.feeds.calendars.iter().enumerate() {
                let gone = move |c: &mut Config| {
                    if i < c.feeds.calendars.len() {
                        c.feeds.calendars.remove(i);
                    }
                };
                l.button(&short_url(u), tr("Refreshes every half hour"), tr("Remove"), Act::Set(Rc::new(gone)));
            }
            l.field(tr("Add a calendar"), tr("Private .ics address from Google, Outlook or Apple"), Field::Calendar, "https://…");
            l.section(tr("Accounts"));
            l.field("GitHub", tr("Shows public contributions of this user"), Field::Github, tr("User name"));
        }
        Page::Keys => {
            l.section(tr("Yours to choose"));
            quick_search(l);
            clipboard(l, tr("What you copied"));
            picker(l);
            l.section(tr("All shortcuts"));
            let g = &cfg.general;
            for (on, k, t) in [
                (g.win_key, "Win", tr("Start and search")),
                (g.win_key, "Win + 1…9", tr("Open or switch to an app on the bar")),
                (g.win_key, "Win + Shift + 1…9", tr("New window of that app")),
                (g.win_key, "Win + A", tr("Quick settings")),
                (g.win_key, "Win + N", tr("Notifications")),
                (g.win_key, "Win + B", tr("Apps in the background")),
                (g.win_key, "Win + Ctrl + V", tr("Sound")),
                (g.alt_tab, "Alt + Tab", tr("Switch windows")),
                (st.desks && g.desk_keys, "Win + Ctrl + ← →", tr("Another desktop")),
                (true, "Ctrl + ↵", tr("Show a result in its folder")),
                (true, "Shift + ↵", tr("Open a result as administrator")),
                (true, "Ctrl + C", tr("Copy the path of a result")),
                (true, "Esc", tr("Close")),
            ] {
                // Those that are switched off do what Windows does with them.
                if !on {
                    continue;
                }
                let Some(r) = l.line(38.0) else { continue };
                let q = r.inset(ROW_PAD, 0.0);
                let w = l.ui.key_width(k, 12.5) + 20.0;
                l.ui.text(t, rect(q.x, q.y, q.w - w - 14.0, q.h), 13.5, 400, l.ui.c.text);
                l.cap(rect(q.right() - w, q.cy() - 12.0, w, 24.0), k);
            }
            l.note(tr("While a window that runs as administrator is in front, Windows keeps these keys to itself."));
        }
        Page::Privacy => {
            l.section(tr("What stays here"));
            l.note(tr("There is no account and no tracking. Notes, clipboard and screen time live in one folder on this PC and are never sent anywhere."));
            l.note(tr("Login codes are forgotten when Smooth Desktop closes, unless you pin one. Notifications are only read while the home panel, the pill or login codes need them."));
            l.button(tr("Your data"), "", tr("Open folder"), Act::Url(smooth_platform::util::data_dir().to_string_lossy().into_owned()));
            l.section(tr("What goes online"));
            l.note(tr("Only what you switch on: weather (Open-Meteo), calendars at the addresses you add, public contributions from GitHub. Web searches open in your browser."));
            l.note(tr("Lyrics come from LRCLIB, which is sent the title, the artist, the album and the length of what plays."));
            l.note(tr("Auto-update asks GitHub for new versions. Nothing about you is sent. It can be switched off under About."));
        }
        Page::About => {
            let ready = matches!(st.update, crate::update::Stage::Ready(_));
            let version = format!("{} {}", tr("Version"), env!("CARGO_PKG_VERSION"));
            l.button(&version, &st.update.text(cfg.general.updates), if ready { tr("Install now") } else { tr("Check now") }, Act::Update);
            l.toggle(tr("Auto-update"), tr("New versions install themselves while you are away"), cfg.general.updates, |c| c.general.updates ^= true);
            l.button(tr("Quit"), tr("The Windows taskbar comes back at once"), tr("Quit"), Act::Quit);
            l.note(tr("Free software under the GPL 3.0 licence. An independent project, not connected with Microsoft."));
        }
    }
}

// The same three stand with what they belong to, and together among the shortcuts.

fn quick_search(l: &mut List) {
    l.shortcut(Shortcut::Find, tr("Quick search"), tr("Out of the pill, in any program"));
}
fn clipboard(l: &mut List, title: &str) {
    let sub = if l.ui.st.cfg.feeds.clipboard { tr("With pictures and a search") } else { tr("Needs “Remember what I copy”, under Clipboard") };
    l.shortcut(Shortcut::Clips, title, sub);
}
fn picker(l: &mut List) {
    l.shortcut(Shortcut::Pick, tr("Colour picker"), tr("Picks a colour from the screen and copies it"));
}

fn accent(l: &mut List) {
    let st = l.ui.st;
    let cur = st.cfg.look.accent.clone();
    let Some(q) = l.row(tr("Accent"), tr("Automatic follows the wallpaper"), 321.0) else { return };
    let c = l.ui.c;
    let choices = ["", "windows", "#7aa2f7", "#a78bfa", "#f472b6", "#fb7185", "#fb923c", "#facc15", "#4ade80", "#2dd4bf"];
    let mut x = q.right();
    for hex in choices.iter().rev() {
        let r = rect(x - 28.0, q.cy() - 13.0, 26.0, 26.0);
        x -= 31.0;
        let letter = match *hex {
            "" => "A",
            "windows" => "W",
            _ => "",
        };
        let own = st.look.accent.filter(|_| *hex == "windows").map(|c| smooth_core::color::readable(smooth_core::color::rgb(c)));
        let col = own.or(smooth_core::color::Color::parse(hex)).unwrap_or(st.accent);
        l.ui.p.circle(r.cx(), r.cy(), 10.0, col);
        if !letter.is_empty() {
            l.ui.center(letter, r, 11.0, 600, smooth_core::color::rgb(0x101014));
        }
        if *hex == cur {
            l.ui.p.ring(r.cx(), r.cy(), 12.6, 1.8, 1.0, c.text, c.text);
        }
        let v = hex.to_string();
        let name = match *hex {
            "" => tr("Automatic"),
            "windows" => tr("As in Windows"),
            _ => hex,
        };
        l.ui.spot(r, name, 13.0, Act::Set(Rc::new(move |c| c.look.accent = v.clone()))).role = Role::Radio(*hex == cur);
    }
}

fn short_url(u: &str) -> String {
    let host = u.split("//").nth(1).unwrap_or(u).split('/').next().unwrap_or(u);
    format!("{host}/…")
}

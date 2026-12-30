//! Quick settings: what the status island grows into.
use super::bar::{battery_glyph, volume_glyph};
use super::tiles;
use crate::state::*;
use crate::ui::*;
use smooth_core::boost as scale;
use smooth_core::config::{Block, Shelf};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::boost;
use smooth_platform::power::Mode;
use smooth_platform::switches::Project;
use std::rc::Rc;

const W: f32 = 384.0;
pub(super) const PAD: f32 = 16.0;
const TRAY_COLS: usize = 8;
/// The mixer takes the place of the small tiles, and needs at least so much.
const MIXER: f32 = 140.0;
const FOOT: f32 = 36.0;

fn tray(st: &State) -> Vec<usize> {
    st.tray.iter().enumerate().filter(|(_, i)| i.available()).map(|(i, _)| i).collect()
}

/// Those that are not on the bar already.
fn background(st: &State, ctx: Ctx) -> Vec<usize> {
    let on_bar = super::bar::tray_on_bar(st, ctx);
    tray(st).into_iter().filter(|i| !on_bar.contains(i)).collect()
}

fn tray_label(st: &State, i: usize) -> String {
    let tip = &st.tray[i].tip;
    if tip.is_empty() {
        tr("App in the background").to_string()
    } else {
        tip.replace(['\r', '\n'], " ")
    }
}

pub(super) fn toggle_pin(key: String) -> Act {
    Act::Set(Rc::new(move |cfg| cfg.bar.toggle_tray_pin(&key)))
}

pub(super) fn tray_icon(ui: &mut Ui, i: usize, q: Rect) {
    let tip = tray_label(ui.st, i);
    let s = ui.spot(q, &tip, 11.0, Act::Tray(i));
    s.alt = Act::TrayMenu(i);
    s.tip = Some(tip);
    ui.picture(&IconRef::File(format!("tray:{i}")), q.center(16.0, 16.0));
}

/// What stands below one another in the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Shelf(Shelf),
    Mixer,
    Sliders,
    Tray,
}
/// From the top, in the order that was chosen: how high each is, and the gap below it.
fn parts(st: &State, ctx: Ctx) -> Vec<(Part, f32, f32)> {
    let mut v = stack(st, ctx, st.mixer);
    let high = |v: &[(Part, f32, f32)]| v.iter().map(|p| p.1 + p.2).sum::<f32>();
    // All the room the small tiles leave, so that the panel keeps its size.
    let left = high(&stack(st, ctx, false)) - high(&v);
    if let Some(m) = v.iter_mut().find(|p| p.0 == Part::Mixer) {
        m.1 += left.max(0.0);
    }
    v
}
fn stack(st: &State, ctx: Ctx, mixer: bool) -> Vec<(Part, f32, f32)> {
    let part = |b: &Block| match b {
        Block::Large => Part::Shelf(Shelf::Large),
        Block::Small => Part::Shelf(Shelf::Small),
        Block::Sliders => Part::Sliders,
        Block::Background => Part::Tray,
    };
    let mut v: Vec<Part> = st.cfg.quick.order.iter().map(part).collect();
    if mixer {
        v.retain(|p| *p != Part::Shelf(Shelf::Small));
        let at = v.iter().position(|p| *p == Part::Sliders).unwrap_or(0);
        // Always below the volume, wherever the small tiles were.
        v.insert(at + 1, Part::Mixer);
    }
    v.retain(|p| match p {
        Part::Shelf(s) => !st.cfg.quick.on(*s).is_empty(),
        // The heading stays when all are pinned: its button is how to unpin them.
        Part::Tray => !tray(st).is_empty(),
        Part::Mixer | Part::Sliders => true,
    });
    let high = |p: Part| match p {
        Part::Shelf(s) => tiles::height(st, s),
        Part::Mixer => MIXER,
        Part::Sliders => {
            if brightness(st, ctx).is_some() {
                86.0
            } else {
                38.0
            }
        }
        Part::Tray => 28.0 + background(st, ctx).len().div_ceil(TRAY_COLS) as f32 * 42.0,
    };
    let gap = |p: Part, next: Option<&Part>| match (p, next) {
        // Two shelves are one field of tiles.
        (Part::Shelf(_), Some(Part::Shelf(_) | Part::Mixer)) => tiles::GAP,
        (Part::Shelf(_), _) => 12.0,
        (Part::Sliders, _) => 10.0,
        (Part::Tray | Part::Mixer, _) => 8.0,
    };
    v.iter().enumerate().map(|(i, p)| (*p, high(*p), gap(*p, v.get(i + 1)))).collect()
}
fn brightness(st: &State, ctx: Ctx) -> Option<&smooth_platform::power::Screen> {
    st.screens.iter().find(|s| s.monitor == ctx.monitor)
}

#[test]
fn brightness_never_controls_a_different_screen() {
    let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
    let mut st = State::new(Default::default(), look);
    let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    st.screens.push(smooth_platform::power::Screen { monitor: 2, level: 0.5 });
    assert!(brightness(&st, ctx).is_none());
    st.screens.push(smooth_platform::power::Screen { monitor: 1, level: 0.3 });
    assert_eq!(brightness(&st, ctx).unwrap().level, 0.3);
}

pub fn size(st: &State, ctx: Ctx, q: Quick) -> (f32, f32) {
    let h = match q {
        Quick::Main => PAD * 2.0 + parts(st, ctx).iter().map(|p| p.1 + p.2).sum::<f32>() + FOOT,
        Quick::Wifi | Quick::Bluetooth => 440.0,
        Quick::Tiles => tiles::board_height(st),
        Quick::Hotspot => (PAD * 2.0 + 48.0 + guests(st) + 46.0).min(620.0),
        Quick::Project => PAD * 2.0 + 48.0 + 4.0 * 42.0 + 8.0 + 36.0,
        Quick::Tray => (PAD * 2.0 + 48.0 + tray(st).len().max(1) as f32 * 46.0).min(500.0),
        Quick::Sound => (PAD * 2.0 + 48.0 + 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)).min(620.0),
        Quick::Power => PAD * 2.0 + 48.0 + if st.battery.is_some() { 76.0 } else { 0.0 } + if st.mode.is_some() { 28.0 + 40.0 + 12.0 } else { 0.0 } + 28.0 + st.plans.len() as f32 * 42.0 + 44.0,
    };
    (W, h.min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui, q: Quick) {
    let a = ui.p.area().inset(PAD, PAD);
    match q {
        Quick::Main => main(ui, a),
        Quick::Tray => {
            let mut a = a;
            head(ui, &mut a, tr("Show on the bar"), None);
            let n = tray(ui.st).len();
            if n == 0 {
                ui.center(tr("No tray icons"), a, 13.0, 400, ui.c.dim);
            } else {
                ui.out.body = Some((a, n as f32 * 46.0));
            }
        }
        Quick::Wifi => wifi(ui, a),
        Quick::Bluetooth => bluetooth(ui, a),
        Quick::Sound => {
            let mut a = a;
            head(ui, &mut a, tr("Sound"), None);
            let st = ui.st;
            ui.out.body = Some((a, 28.0 + st.sound.devices.len() as f32 * 44.0 + 44.0 + session_height(st)));
        }
        Quick::Power => power(ui, a),
        Quick::Hotspot => hotspot(ui, a),
        Quick::Project => project(ui, a),
        Quick::Tiles => tiles::choose(ui, ui.p.area()),
    }
}

pub(super) fn head(ui: &mut Ui, a: &mut Rect, title: &str, switch: Option<(bool, Act)>) {
    let mut h = a.cut_top(36.0);
    a.cut_top(12.0);
    ui.icon_button(h.cut_left(34.0).center(32.0, 32.0), g::BACK, tr("Back"), Act::Open(What::Quick(Quick::Main)));
    h.cut_left(8.0);
    if let Some((on, act)) = switch {
        ui.toggle(h.cut_right(46.0), 0.0, 12.0, on, title, act);
    }
    ui.text(title, h, 15.0, 600, ui.c.text);
}

pub fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Efficiency => tr("Efficiency"),
        Mode::Balanced => tr("Balanced"),
        Mode::Performance => tr("Performance"),
    }
}

fn main(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let list = parts(st, ui.ctx);
    // How much too high all of it is for this screen. The small tiles, or the mixer, scroll in what is left for them.
    let over = (list.iter().map(|p| p.1 + p.2).sum::<f32>() + FOOT - a.h).max(0.0);
    for (part, need, gap) in list {
        let gives = matches!(part, Part::Shelf(Shelf::Small) | Part::Mixer);
        let mut r = a.cut_top(if gives { (need - over).max(0.0) } else { need });
        a.cut_top(gap);
        match part {
            Part::Mixer => {
                mixer_head(ui, r.cut_top(28.0).inset(4.0, 0.0), tr("Volume mixer"));
                ui.out.body = Some((r, session_height(st)));
            }
            Part::Shelf(_) if gives && over > 0.0 => ui.out.body = Some((r, need)),
            Part::Shelf(s) => tiles::shelf(ui, r, s),
            Part::Sliders => sliders(ui, r),
            Part::Tray => {
                let mut heading = r.cut_top(28.0).inset(4.0, 0.0);
                let label = tr("Pin icons");
                let width = ui.p.measure(label, 13.0, 600) + 40.0;
                ui.button(heading.cut_right(width), Some(g::PIN), label, Kind::Normal, Act::Open(What::Quick(Quick::Tray)));
                ui.text(tr("In the background"), heading, 12.5, 600, c.dim);
                for row in background(st, ui.ctx).chunks(TRAY_COLS) {
                    for (i, r) in row.iter().zip(r.cut_top(42.0).columns(TRAY_COLS, 0.0)) {
                        tray_icon(ui, *i, r.center(32.0, 32.0));
                    }
                }
            }
        }
    }
    let mut foot = a.cut_top(FOOT);
    ui.icon_button(foot.cut_right(36.0).center(32.0, 32.0), g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power)));
    ui.icon_button(foot.cut_right(36.0).center(32.0, 32.0), g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General)));
    ui.icon_button(foot.cut_right(36.0).center(32.0, 32.0), g::LOCK, tr("Lock"), Act::Session(Session::Lock));
    ui.icon_button(foot.cut_right(36.0).center(32.0, 32.0), g::EDIT, tr("Customise"), Act::Open(What::Quick(Quick::Tiles))).tip = Some(tr("Customise").into());
    if let Some(b) = &st.battery {
        ui.p.icon(battery_glyph(b), foot.cut_left(24.0), 18.0, c.text);
        foot.cut_left(6.0);
        let left = b.minutes.map(|m| format!(" · {}", smooth_core::i18n::span(m as i64 * 60))).unwrap_or_default();
        ui.text(&(smooth_core::i18n::percent(b.percent) + &left), foot, 12.5, 400, c.dim);
    } else if let Some(m) = st.in_use.microphone.first() {
        ui.p.icon(g::MIC, foot.cut_left(20.0), 14.0, c.warn);
        foot.cut_left(6.0);
        ui.text(&tr("{} is listening").replace("{}", &st.app_name(m)), foot, 12.5, 400, c.dim);
    }
}

/// Brightness and volume, one below the other.
fn sliders(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    if let Some(s) = brightness(st, ui.ctx) {
        ui.slider(a.cut_top(38.0), s.level, Some(g::SUN), tr("Brightness"), Slide::Brightness(s.monitor));
        a.cut_top(10.0);
    }
    let mut volume = a.cut_top(38.0);
    let button = volume.cut_right(38.0);
    volume.cut_right(6.0);
    ui.slider(volume, if st.sound.muted { 0.0 } else { st.sound.volume }, Some(volume_glyph(st)), tr("Volume"), Slide::Volume);
    let label = tr("Volume mixer");
    let toggle = ui.icon_button(button, if st.mixer { g::UP } else { g::DOWN }, label, Act::Mixer);
    toggle.role = Role::Toggle(st.mixer);
    toggle.tip = Some(label.into());
}

fn wifi(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.wifi.unwrap_or(false);
    head(ui, &mut a, "Wi-Fi", st.net.wifi.map(|on| (on, Act::Wifi(!on))));
    let mut foot = a.cut_bottom(36.0);
    if on {
        let refresh = foot.cut_left(132.0);
        foot.cut_left(8.0);
        if st.net.scanning {
            ui.button(refresh, None, tr("Refreshing…"), Kind::Quiet, Act::None).glow = None;
        } else {
            ui.button(refresh, Some(g::REFRESH), tr("Refresh"), Kind::Normal, Act::RefreshWifi);
        }
    }
    ui.button(foot, None, tr("Network settings"), Kind::Normal, Act::Url("ms-settings:network-wifi".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::WIFI[0], tr("Wi-Fi is off"), "");
    } else if st.net.blocked {
        ui.empty(rect(a.x, a.y, a.w, a.h - 40.0), g::PLACE, tr("Windows hides the network list"), tr("Allow location access for desktop apps"));
        ui.button(rect(a.cx() - 90.0, a.bottom() - 110.0, 180.0, 34.0), None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-location".into()));
    } else if st.net.networks.is_empty() {
        ui.empty(a, g::WIFI[4], tr("Looking for networks…"), "");
    } else {
        let ask = st.wifi_ask.is_some() as u8 as f32 * 46.0;
        ui.out.body = Some((a, st.net.networks.len() as f32 * 48.0 + ask));
    }
}

fn bluetooth(ui: &mut Ui, mut a: Rect) {
    let st = ui.st;
    let on = st.net.bluetooth.unwrap_or(false);
    head(ui, &mut a, "Bluetooth", st.net.bluetooth.map(|on| (on, Act::Bluetooth(!on))));
    let foot = a.cut_bottom(36.0);
    ui.button(foot, Some(g::ADD), tr("Devices"), Kind::Normal, Act::Url("ms-settings:bluetooth".into()));
    a.cut_bottom(10.0);
    if !on {
        ui.empty(a, g::BLUETOOTH, tr("Bluetooth is off"), "");
    } else if st.net.devices.is_empty() {
        ui.empty(a, g::BLUETOOTH, tr("No paired devices"), "");
    } else {
        ui.out.body = Some((a, st.net.devices.len() as f32 * 48.0));
    }
}

const GUEST: f32 = 44.0;
/// The lower part of the page for the hotspot: who is connected.
fn guests(st: &State) -> f32 {
    match &st.switches.hotspot {
        Some(h) if h.on && !h.busy && !h.devices.is_empty() => 58.0 + h.devices.len() as f32 * GUEST,
        _ => 120.0,
    }
}
fn hotspot(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let h = st.switches.hotspot.as_ref();
    head(ui, &mut a, tr("Hotspot"), h.map(|h| (h.on, if h.busy { Act::None } else { Act::Hotspot(!h.on) })));
    let button = a.cut_bottom(36.0);
    ui.button(button, None, tr("Windows settings"), Kind::Normal, Act::Url("ms-settings:network-mobilehotspot".into()));
    a.cut_bottom(10.0);
    let Some(h) = h else { return ui.empty(a, g::HOTSPOT, if st.switches.asked { tr("Not available") } else { tr("One moment…") }, "") };
    let says = match h {
        h if h.busy => tr("One moment…"),
        h if !h.on => tr("The hotspot is off"),
        _ => tr("No device connected"),
    };
    if h.busy || !h.on || h.devices.is_empty() {
        return ui.empty(a, g::HOTSPOT, says, &h.name);
    }
    let mut r = a.cut_top(50.0);
    a.cut_top(8.0);
    ui.card(r);
    r = r.inset(14.0, 0.0);
    ui.p.icon(g::HOTSPOT, r.cut_left(20.0), 16.0, c.accent);
    r.cut_left(12.0);
    ui.right(&format!("{}/{}", h.guests, h.most), r.cut_right(48.0), 13.0, 600, c.dim);
    ui.text(&h.name, r, 13.0, 600, c.text);
    ui.out.body = Some((a, h.devices.len() as f32 * GUEST));
}

fn project(ui: &mut Ui, mut a: Rect) {
    head(ui, &mut a, tr("Project"), None);
    for p in [Project::First, Project::Same, Project::Extend, Project::Second] {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, tiles::project_name(p), ui.st.switches.project == Some(p), Act::Project(p));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Windows settings"), Kind::Normal, Act::Url("ms-settings:display".into()));
}

fn power(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    head(ui, &mut a, tr("Power"), None);
    if let Some(b) = &st.battery {
        let mut r = a.cut_top(64.0);
        a.cut_top(12.0);
        ui.card(r);
        r = r.inset(16.0, 0.0);
        let ring = r.cut_left(44.0);
        let col = if b.percent <= 15 && !b.plugged { c.bad } else { c.good };
        ui.p.ring(ring.cx(), ring.cy(), 18.0, 4.5, b.percent as f32 / 100.0, col, c.track);
        r.cut_left(12.0);
        ui.text(&smooth_core::i18n::percent(b.percent), rect(r.x, r.cy() - 21.0, r.w, 22.0), 17.0, 600, c.text);
        let sub = if b.charging {
            tr("Charging").to_string()
        } else if b.plugged {
            tr("Plugged in").to_string()
        } else {
            b.minutes.map_or(tr("On battery").to_string(), |m| tr("{} left").replace("{}", &smooth_core::i18n::span(m as i64 * 60)))
        };
        ui.text(&sub, rect(r.x, r.cy() + 2.0, r.w, 18.0), 12.5, 400, c.dim);
    }
    if let Some(m) = st.mode {
        ui.text(tr("Mode"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
        let items: Vec<_> = [Mode::Efficiency, Mode::Balanced, Mode::Performance].into_iter().map(|x| (mode_name(x).to_string(), x == m, Act::Mode(x))).collect();
        ui.segments(a.cut_top(40.0), &items);
        a.cut_top(12.0);
    }
    ui.text(tr("Plan"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
    for p in &st.plans {
        let r = a.cut_top(42.0).inset(0.0, 2.0);
        choice(ui, r, &p.name, p.active, Act::Plan(p.id));
    }
    a.cut_top(8.0);
    ui.button(a.cut_top(36.0), None, tr("Power settings"), Kind::Normal, Act::Url("ms-settings:powersleep".into()));
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, act: Act) {
    let c = ui.c;
    ui.p.fill(r, 12.0, if on { c.accent.alpha(0.22) } else { c.card });
    let mut a = r.inset(14.0, 0.0);
    if on {
        ui.p.icon(g::CHECK, a.cut_right(20.0), 13.0, c.accent);
    }
    ui.text(label, a, 13.0, if on { 600 } else { 400 }, c.text);
    ui.spot(r, label, 12.0, act).role = Role::Radio(on);
}

pub fn body(ui: &mut Ui, q: Quick) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    match q {
        Quick::Tray => {
            for i in tray(st) {
                let r = a.cut_top(46.0).inset(0.0, 2.0);
                let key = st.tray[i].pin_key.clone();
                let label = tray_label(st, i);
                let on = st.cfg.bar.tray_pins.contains(&key);
                ui.p.fill(r, 13.0, c.card);
                ui.toggle(r, 12.0, 13.0, on, &label, toggle_pin(key));
                let mut row = r.inset(12.0, 0.0);
                ui.picture(&IconRef::File(format!("tray:{i}")), row.cut_left(22.0).center(16.0, 16.0));
                row.cut_left(10.0);
                row.cut_right(54.0);
                ui.text(&label, row, 13.0, 500, c.text);
            }
        }
        Quick::Wifi => {
            for w in &st.net.networks {
                let r = a.cut_top(48.0).inset(0.0, 2.0);
                let ask = w.secure && !w.known;
                ui.spot(r, &w.ssid, 12.0, if w.connected { Act::Disconnect } else { Act::Connect(w.ssid.clone(), ask) }).role = Role::Radio(w.connected);
                let mut r = r.inset(12.0, 0.0);
                ui.p.icon(g::WIFI[(w.signal as usize / 25).clamp(1, 4)], r.cut_left(20.0), 16.0, if w.connected { c.accent } else { c.text });
                r.cut_left(12.0);
                if w.secure {
                    ui.p.icon(g::LOCK, r.cut_right(18.0), 11.0, c.faint);
                }
                if w.connected {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                    ui.text(tr("Connected"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
                } else if st.net.failed.as_deref() == Some(&w.ssid) {
                    ui.text(&w.ssid, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 400, c.text);
                    ui.text(tr("Could not connect"), rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.warn);
                } else {
                    ui.text(&w.ssid, r, 13.0, 400, c.text);
                }
                if st.wifi_ask.as_deref() == Some(&w.ssid) {
                    let mut f = a.cut_top(46.0).inset(0.0, 4.0);
                    ui.button(f.cut_right(90.0), None, tr("Connect"), Kind::Primary, Act::Submit(Field::WifiPassword));
                    f.cut_right(8.0);
                    ui.field(f, Field::WifiPassword, tr("Password"), Some(g::KEY), 13.0);
                }
            }
        }
        Quick::Bluetooth => {
            for d in &st.net.devices {
                let mut r = a.cut_top(48.0).inset(12.0, 2.0);
                ui.p.icon(g::BLUETOOTH, r.cut_left(20.0), 15.0, if d.connected { c.accent } else { c.dim });
                r.cut_left(12.0);
                if let Some(b) = d.battery {
                    ui.right(&smooth_core::i18n::percent(b), r.cut_right(44.0), 12.5, 600, c.dim);
                }
                ui.text(&d.name, rect(r.x, r.y + 4.0, r.w, 20.0), 13.0, 600, c.text);
                ui.text(if d.connected { tr("Connected") } else { tr("Paired") }, rect(r.x, r.y + 22.0, r.w, 16.0), 11.5, 400, c.dim);
            }
        }
        Quick::Sound => {
            ui.text(tr("Play through"), a.cut_top(28.0).inset(4.0, 0.0), 12.5, 600, c.dim);
            for d in &st.sound.devices {
                let r = a.cut_top(44.0).inset(0.0, 2.0);
                choice(ui, r, &d.name, d.id == st.sound.device, Act::Output(d.id.clone()));
            }
            a.cut_top(12.0);
            mixer_head(ui, a.cut_top(28.0).inset(4.0, 0.0), tr("Apps"));
            a.cut_top(4.0);
            sessions(ui, a);
        }
        Quick::Hotspot => {
            for d in st.switches.hotspot.iter().flat_map(|h| &h.devices) {
                let mut r = a.cut_top(GUEST).inset(14.0, 0.0);
                ui.p.icon(g::DEVICES, r.cut_left(20.0), 15.0, c.dim);
                r.cut_left(12.0);
                ui.text(d, r, 13.0, 400, c.text);
            }
        }
        Quick::Main if st.mixer => sessions(ui, a),
        Quick::Main => tiles::shelf(ui, a, Shelf::Small),
        _ => {}
    }
}

fn session_height(st: &State) -> f32 {
    st.sound.sessions.len().max(1) as f32 * 56.0
}

/// The name of the list of apps, and the switch that lets them be louder than by themselves.
fn mixer_head(ui: &mut Ui, mut r: Rect, title: &str) {
    let (on, c) = (ui.st.cfg.sound.beyond, ui.c);
    if boost::possible() {
        let label = tr("Up to 300%");
        let w = ui.p.measure(label, 12.0, 400).ceil() + 2.0;
        let mut t = r.cut_right(w + 10.0 + 42.0);
        ui.toggle(t, 0.0, 8.0, on, label, Act::Set(Rc::new(|c| c.sound.beyond ^= true)));
        ui.text(label, t.cut_left(w), 12.0, 400, if on { c.text } else { c.dim });
    }
    ui.text(title, r, 12.5, 600, c.dim);
}
/// Whether this program can be louder than by itself. The sounds of Windows have none of their own.
pub fn goes_beyond(st: &State, exe: &str) -> bool {
    st.cfg.sound.beyond && !exe.is_empty() && boost::possible()
}
/// How loud an app is at that place of its slider.
pub fn app_volume(st: &State, exe: &str, place: f32) -> f32 {
    if goes_beyond(st, exe) {
        scale::volume(place)
    } else {
        place
    }
}
fn sessions(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    if st.sound.sessions.is_empty() {
        ui.text(tr("Nothing is playing"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.faint);
    }
    for s in &st.sound.sessions {
        let mut r = a.cut_top(56.0).inset(4.0, 2.0);
        let name = if s.exe.is_empty() { tr("System sounds").to_string() } else { st.app_name(&s.exe) };
        let i = r.cut_left(32.0).center(30.0, 30.0);
        if s.exe.is_empty() {
            ui.p.icon(g::SPEAKER, i, 18.0, c.dim);
        } else {
            ui.picture(&IconRef::App(s.exe.clone()), i);
        }
        ui.spot(i, &format!("{} {name}", if s.muted { tr("Unmute") } else { tr("Mute") }), 9.0, Act::MuteApp(s.exe.clone(), !s.muted)).role = Role::Toggle(s.muted);
        r.cut_left(12.0);
        let mut top = r.cut_top(24.0);
        let more = goes_beyond(st, &s.exe);
        // Just switched off: the sound follows in a moment.
        let volume = if more { s.volume } else { s.volume.min(1.0) };
        let beyond = !s.muted && volume > 1.0;
        let loud = if s.muted { tr("Muted").to_string() } else { smooth_core::i18n::percent((volume * 100.0).round() as u32) };
        ui.right(&loud, top.cut_right(64.0), 11.5, if beyond { 600 } else { 400 }, if beyond { c.text } else { c.dim });
        ui.text(&name, top, 12.5, 600, c.text);
        let line = r.cut_top(18.0);
        let v = if s.muted { 0.0 } else { volume };
        let v = if more { scale::place(v) } else { v };
        let b = rect(line.x, line.cy() - 3.0, line.w, 6.0);
        ui.p.fill(b, 3.0, c.track);
        if more {
            // As loud as the app itself.
            let x = b.x + 6.0 + (b.w - 12.0) * scale::WHOLE;
            ui.p.fill(rect(x - 1.0, b.y - 3.0, 2.0, 12.0), 1.0, c.faint);
        }
        ui.p.fill(rect(b.x, b.y, (b.w * v).max(6.0), 6.0), 3.0, c.accent);
        ui.p.circle(b.x + 6.0 + (b.w - 12.0) * v, b.cy(), 7.0, c.accent.mix(c.text, 0.35));
        let s = ui.spot(line, &name, 0.0, Act::Slide(Slide::App(s.exe.clone())));
        s.role = Role::Slider;
        s.glow = None;
        s.value = v;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_keeps_its_size_with_the_mixer() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let closed = size(&st, ctx, Quick::Main);
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 56.0);
        st.sound.sessions = vec![smooth_platform::audio::Session { exe: String::new(), volume: 0.5, muted: false, playing: true }; 10];
        assert_eq!(size(&st, ctx, Quick::Main), closed);
        assert_eq!(session_height(&st), 560.0);
    }
    #[test]
    fn an_app_goes_beyond_what_windows_allows_and_the_sounds_of_windows_do_not() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        assert_eq!((app_volume(&st, r"C:\a.exe", 1.0), app_volume(&st, r"C:\a.exe", 0.5)), (1.0, 0.5), "nor if nobody wants it");
        st.cfg.sound.beyond = true;
        assert_eq!((app_volume(&st, "", 1.0), app_volume(&st, "", 0.5)), (1.0, 0.5));
        if boost::possible() {
            assert_eq!((app_volume(&st, r"C:\a.exe", 1.0), app_volume(&st, r"C:\a.exe", scale::WHOLE)), (scale::MOST, 1.0));
        } else {
            assert_eq!(app_volume(&st, r"C:\a.exe", 1.0), 1.0);
        }
    }
    #[test]
    fn the_panel_is_as_high_as_its_tiles_and_never_higher_than_the_screen() {
        use smooth_core::config::{Tile, Tiles};
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let usual = size(&st, ctx, Quick::Main).1;
        st.cfg.quick.put(Tile::Hotspot, Some((Shelf::Small, 0)));
        assert_eq!(size(&st, ctx, Quick::Main).1, usual + 74.0);
        st.cfg.quick = Tiles { large: vec![], small: vec![], ..Tiles::default() };
        let bare = size(&st, ctx, Quick::Main).1;
        assert_eq!(bare, usual - 140.0 - 152.0);
        // The mixer has its room also where there are no tiles.
        st.mixer = true;
        assert_eq!(size(&st, ctx, Quick::Main).1, bare + MIXER + 8.0);
        st.mixer = false;
        st.cfg.quick = Tiles { large: Tile::ALL[..6].to_vec(), small: Tile::ALL[6..].to_vec(), ..Tiles::default() };
        let low = Ctx { h: 500.0, ..ctx };
        assert_eq!(size(&st, low, Quick::Main).1, 476.0);
        assert!(size(&st, low, Quick::Tiles).1 <= 476.0);
    }
    #[test]
    fn the_parts_stand_in_the_chosen_order_and_the_mixer_below_the_volume() {
        use Block::*;
        const LARGE: Part = Part::Shelf(Shelf::Large);
        const SMALL: Part = Part::Shelf(Shelf::Small);
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let shown = |st: &State| parts(st, ctx).iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(shown(&st), [LARGE, SMALL, Part::Sliders], "without icons there is nothing in the background");
        for (order, with) in [
            ([Large, Small, Sliders, Background], [LARGE, Part::Sliders, Part::Mixer]),
            ([Sliders, Small, Background, Large], [Part::Sliders, Part::Mixer, LARGE]),
            ([Small, Large, Background, Sliders], [LARGE, Part::Sliders, Part::Mixer]),
        ] {
            st.cfg.quick.order = order.to_vec();
            let high = size(&st, ctx, Quick::Main).1;
            st.mixer = true;
            assert_eq!(shown(&st), with);
            assert_eq!(size(&st, ctx, Quick::Main).1, high, "it takes the room of the small tiles");
            st.mixer = false;
        }
    }
}

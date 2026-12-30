//! The tiles of the quick settings: what each one shows and does, and the page where they are chosen and put in order.
use super::bar::net_glyph;
use super::quick::{mode_name, PAD};
use crate::state::*;
use crate::ui::*;
use smooth_compose::Painter;
use smooth_core::color::Palette;
use smooth_core::config::{Block, Config, Shelf, Theme, Tile, Tiles};
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};
use smooth_platform::power::Mode;
use smooth_platform::switches::{Project, Switch};
use std::rc::Rc;

pub const GAP: f32 = 8.0;

/// How many tiles stand side by side, and how high they are.
fn grid(s: Shelf) -> (usize, f32) {
    match s {
        Shelf::Large => (2, 62.0),
        Shelf::Small => (4, 66.0),
    }
}
/// How much room a shelf takes in the panel.
pub fn height(st: &State, s: Shelf) -> f32 {
    let (across, h) = grid(s);
    let n = st.cfg.quick.on(s).len().div_ceil(across) as f32;
    (n * (h + GAP) - GAP).max(0.0)
}
/// Paints a shelf from the top of `a`.
pub fn shelf(ui: &mut Ui, mut a: Rect, s: Shelf) {
    let (across, h) = grid(s);
    let st = ui.st;
    for row in st.cfg.quick.on(s).chunks(across) {
        for (t, r) in row.iter().zip(a.cut_top(h).columns(across, GAP)) {
            tile(ui, r, *t, s == Shelf::Large);
        }
        a.cut_top(GAP);
    }
}

/// What a tile shows and does.
struct Face {
    glyph: char,
    name: &'static str,
    /// How it stands, in words.
    state: String,
    /// `None`: it leads somewhere or does something, but is neither on nor off.
    on: Option<bool>,
    act: Act,
    /// Where the arrow leads.
    more: Option<Act>,
}
/// The page of Windows' settings for a switch.
pub fn page(s: Switch) -> &'static str {
    match s {
        Switch::Airplane => "ms-settings:network-airplanemode",
        Switch::Night => "ms-settings:nightlight",
        Switch::Nearby => "ms-settings:crossdevice",
        Switch::Captions => "ms-settings:easeofaccess-closedcaptioning",
    }
}
pub fn project_name(p: Project) -> &'static str {
    match p {
        Project::First => tr("This screen only"),
        Project::Same => tr("Duplicate"),
        Project::Extend => tr("Extend"),
        Project::Second => tr("Second screen only"),
    }
}
fn url(s: &str) -> Act {
    Act::Url(s.into())
}
fn open(q: Quick) -> Act {
    Act::Open(What::Quick(q))
}
fn face(st: &State, t: Tile) -> Face {
    let word = |on: bool| if on { tr("On") } else { tr("Off") }.to_string();
    let link = |glyph, name, act| Face { glyph, name, state: String::new(), on: None, act, more: None };
    // Where Windows does not say how a switch stands, its page has to do.
    let switch = |glyph, name, s: Switch| match st.switches.get(s) {
        Some(on) => Face { glyph, name, state: word(on), on: Some(on), act: Act::Switch(s, !on), more: None },
        None => link(glyph, name, url(page(s))),
    };
    let n = &st.net;
    match t {
        Tile::Network => {
            let name = if n.name.is_empty() { tr("Not connected") } else { &n.name };
            let more = n.wifi.map(|_| open(Quick::Wifi));
            match n.wifi {
                Some(on) if n.wireless || n.name.is_empty() => {
                    Face { glyph: if on { net_glyph(st) } else { g::WIFI[0] }, name: "Wi-Fi", state: if on { name } else { tr("Off") }.into(), on: Some(on), act: Act::Wifi(!on), more }
                }
                _ => Face { glyph: net_glyph(st), name: tr("Network"), state: name.into(), on: Some(n.online), act: more.clone().unwrap_or_else(|| url("ms-settings:network")), more },
            }
        }
        Tile::Bluetooth => {
            let on = n.bluetooth.unwrap_or(false);
            let state = match n.devices.iter().find(|d| d.connected) {
                _ if n.bluetooth.is_none() => tr("Not available"),
                _ if !on => tr("Off"),
                Some(d) => &d.name,
                None => tr("On"),
            };
            Face { glyph: g::BLUETOOTH, name: "Bluetooth", state: state.into(), on: Some(on), act: Act::Bluetooth(!on), more: n.bluetooth.map(|_| open(Quick::Bluetooth)) }
        }
        Tile::Sound => {
            let out = st.sound.devices.iter().find(|d| d.id == st.sound.device);
            Face {
                glyph: if out.is_some_and(|d| d.headphones) { g::HEADPHONES } else { g::SPEAKER },
                name: tr("Sound"),
                state: out.map_or(tr("No output"), |d| &d.name).into(),
                on: Some(!st.sound.muted && out.is_some()),
                act: Act::Mute,
                more: Some(open(Quick::Sound)),
            }
        }
        Tile::Power => {
            let plan = st.mode.map(mode_name).or(st.plans.iter().find(|p| p.active).map(|p| p.name.as_str())).unwrap_or("");
            let saver = st.battery.is_some_and(|b| b.saver) || st.mode == Some(Mode::Efficiency);
            Face { glyph: if saver { g::LEAF } else { g::SPEED }, name: tr("Power"), state: plan.into(), on: Some(saver), act: open(Quick::Power), more: Some(open(Quick::Power)) }
        }
        Tile::Hotspot => {
            let Some(h) = &st.switches.hotspot else {
                let state = if st.switches.asked { tr("Not available") } else { "" };
                return Face { state: state.into(), ..link(g::HOTSPOT, tr("Hotspot"), url("ms-settings:network-mobilehotspot")) };
            };
            let state = match h {
                h if h.busy => tr("One moment…").into(),
                h if h.on => format!("{}/{} – {}", h.guests, h.most, h.name),
                _ => word(false),
            };
            Face { glyph: g::HOTSPOT, name: tr("Hotspot"), state, on: Some(h.on), act: if h.busy { Act::None } else { Act::Hotspot(!h.on) }, more: Some(open(Quick::Hotspot)) }
        }
        Tile::Airplane => switch(g::AIRPLANE, tr("Airplane mode"), Switch::Airplane),
        Tile::NightLight => switch(g::NIGHT, tr("Night light"), Switch::Night),
        Tile::Captions => switch(g::CAPTIONS, tr("Live captions"), Switch::Captions),
        Tile::Nearby => switch(g::NEARBY, tr("Nearby sharing"), Switch::Nearby),
        Tile::Quiet => {
            let on = st.cfg.alerts.do_not_disturb;
            Face { glyph: g::BELL, name: tr("Quiet"), state: word(on), on: Some(on), act: Act::Set(Rc::new(|c| c.alerts.do_not_disturb ^= true)), more: None }
        }
        Tile::Focus => {
            let on = st.timer.as_ref().is_some_and(|t| t.focus);
            Face { glyph: g::FOCUS, name: tr("Focus"), state: word(on), on: Some(on), act: if on { Act::TimerStop } else { Act::Focus }, more: None }
        }
        Tile::Theme => {
            let dark = st.pal.dark;
            let act = Act::Set(Rc::new(move |c: &mut Config| c.look.theme = if dark { Theme::Light } else { Theme::Dark }));
            Face { glyph: g::BRUSH, name: tr("Theme"), state: if dark { tr("Dark") } else { tr("Light") }.into(), on: Some(dark), act, more: None }
        }
        Tile::Project => {
            let state = st.switches.project.map_or("", project_name).to_string();
            Face { state, more: Some(open(Quick::Project)), ..link(g::PROJECT, tr("Project"), open(Quick::Project)) }
        }
        Tile::Screenshot => link(g::PICTURE, tr("Screenshot"), url("ms-screenclip:")),
        Tile::Picker => link(g::PICKER, tr("Colour picker"), Act::ColorPicker),
        Tile::Cast => link(g::CAST, tr("Cast"), url("ms-settings-connectabledevices:devicediscovery")),
        Tile::Vpn => link(g::VPN, "VPN", url("ms-settings:network-vpn")),
        Tile::Accessibility => link(g::ACCESS, tr("Accessibility"), url("ms-settings:easeofaccess")),
    }
}
impl Face {
    /// A small tile has room for one line: what it is, unless how it stands says more.
    fn line(&self, t: Tile) -> &str {
        match t {
            Tile::Theme => &self.state,
            Tile::Hotspot if self.on == Some(true) => &self.state,
            _ => self.name,
        }
    }
    fn chip(self, t: Tile, large: bool, end: Option<char>) -> Chip {
        let lit = self.on == Some(true);
        if large {
            Chip { glyph: self.glyph, title: self.name.into(), sub: Some(self.state), lit, end, held: false }
        } else {
            Chip { glyph: self.glyph, title: self.line(t).into(), sub: None, lit, end, held: false }
        }
    }
}

/// A tile as it is painted, the same way in the panel and where they are put in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    glyph: char,
    title: String,
    /// The second line of a large one.
    sub: Option<String>,
    lit: bool,
    /// An arrow that leads further, or whether a click takes it or leaves it.
    end: Option<char>,
    /// In the hand: it lies on others and must not let them through.
    held: bool,
}
pub fn paint(p: &Painter, c: &Palette, x: &Chip, r: Rect) {
    let left = |s: &str, r: Rect, size, weight, col| p.text(s, r, Ui::style(size, weight, col, smooth_compose::painter::Align::Left));
    let end = x.end.map(|e| (e, if e == g::RIGHT { 11.0 } else { 12.0 }));
    if let Some(sub) = &x.sub {
        if x.held {
            p.fill(r, 17.0, c.solid);
        }
        p.fill(r, 17.0, if x.lit { c.accent.alpha(0.24) } else { c.card });
        let mut a = r.inset(11.0, 0.0);
        let i = a.cut_left(36.0).center(36.0, 36.0);
        p.circle(i.cx(), i.cy(), 18.0, if x.lit { c.accent } else { c.track });
        p.icon(x.glyph, i, 16.0, if x.lit { c.on_accent } else { c.text });
        a.cut_left(10.0);
        if let Some((e, size)) = end {
            p.icon(e, a.cut_right(22.0), size, c.dim);
        }
        let high = if sub.is_empty() { 9.0 } else { 18.0 };
        left(&x.title, rect(a.x, a.cy() - high, a.w, 18.0), 13.0, 600, c.text);
        left(sub, rect(a.x, a.cy() + 1.0, a.w, 16.0), 11.5, 400, c.dim);
    } else {
        if x.held {
            p.fill(r, 15.0, c.solid);
        }
        p.fill(r, 15.0, if x.lit { c.accent } else { c.card });
        let (col, dim) = if x.lit { (c.on_accent, c.on_accent) } else { (c.text, c.dim) };
        // On a low screen they have less room.
        let edge = ((r.h - 40.0) / 2.0).min(9.0);
        p.icon(x.glyph, rect(r.x, r.y + edge, r.w, 24.0), 17.0, col);
        p.text(&x.title, rect(r.x + 3.0, r.bottom() - 16.0 - edge, r.w - 6.0, 16.0), Ui::style(10.8, 400, dim, smooth_compose::painter::Align::Center));
        if let Some((e, size)) = end {
            p.icon(e, corner(r).center(14.0, 14.0), size - 3.0, dim);
        }
    }
}
/// Where the arrow of a small tile is.
fn corner(r: Rect) -> Rect {
    rect(r.right() - 24.0, r.y + 1.0, 23.0, 23.0)
}

/// The left part of a tile switches, the arrow leads further.
fn tile(ui: &mut Ui, r: Rect, t: Tile, large: bool) {
    let f = face(ui.st, t);
    let label = if f.state.is_empty() { f.name.to_string() } else { format!("{}: {}", f.name, f.state) };
    let (act, more, name, on) = (f.act.clone(), f.more.clone(), f.name, f.on);
    let x = f.chip(t, large, more.is_some().then_some(g::RIGHT));
    paint(ui.p, &ui.c, &x, r);
    let radius = if large { 17.0 } else { 15.0 };
    let menu = Act::Open(What::Menu(Menu::Tile(t, false)));
    let s = ui.spot(r, &label, radius, act);
    s.alt = menu.clone();
    if let Some(v) = on {
        s.role = Role::Toggle(v);
    }
    if let Some(m) = more {
        let b = if large { rect(r.right() - 39.0, r.y + 6.0, 33.0, r.h - 12.0) } else { corner(r) };
        ui.spot(b, &format!("{name}: {}", tr("more")), 11.0, m).alt = menu;
    }
}

/// Settings that belong to a tile: those in here, or a page of Windows.
pub fn deeper(t: Tile) -> Option<(&'static str, Act)> {
    let ours = |p| Some((tr("Settings"), Act::Open(What::Settings(p))));
    let theirs = |s: &str| Some((tr("Windows settings"), url(s)));
    match t {
        Tile::Network => theirs("ms-settings:network"),
        Tile::Bluetooth => theirs("ms-settings:bluetooth"),
        Tile::Sound => theirs("ms-settings:sound"),
        Tile::Power => theirs("ms-settings:powersleep"),
        Tile::Hotspot => theirs("ms-settings:network-mobilehotspot"),
        Tile::Airplane => theirs(page(Switch::Airplane)),
        Tile::NightLight => theirs(page(Switch::Night)),
        Tile::Nearby => theirs(page(Switch::Nearby)),
        Tile::Captions => theirs(page(Switch::Captions)),
        Tile::Project => theirs("ms-settings:display"),
        Tile::Quiet => ours(Page::Alerts),
        Tile::Screenshot | Tile::Picker => ours(Page::Clips),
        Tile::Focus => ours(Page::Home),
        Tile::Theme => ours(Page::Look),
        // A click leads there already.
        Tile::Cast | Tile::Vpn | Tile::Accessibility => None,
    }
}

// The page where they are chosen.

/// What can be taken in the hand there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Tile(Tile),
    /// By its name, a whole part of the panel.
    Block(Block),
}
impl Piece {
    fn all() -> impl Iterator<Item = Piece> {
        Tile::ALL.iter().map(|t| Piece::Tile(*t)).chain(Block::ALL.iter().map(|b| Piece::Block(*b)))
    }
    pub fn key(self) -> String {
        format!("{self:?}")
    }
    pub fn of_key(k: &str) -> Option<Piece> {
        Piece::all().find(|p| p.key() == k)
    }
}

/// The name of a part of the panel, which is what moves it.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    name: &'static str,
    /// Of a part that has nothing but its name here.
    glyphs: &'static [char],
    held: bool,
}
pub fn paint_strip(p: &Painter, c: &Palette, x: &Strip, mut r: Rect) {
    let whole = !x.glyphs.is_empty();
    if x.held {
        p.fill(r, 13.0, c.solid);
        p.fill(r, 13.0, c.raised);
    } else if whole {
        p.fill(r, 13.0, c.card);
    }
    // Two fingers fit on it.
    let grip = r.cut_right(if whole { 34.0 } else { 26.0 });
    for y in [-3.5, 0.0, 3.5] {
        p.fill(rect(grip.cx() - 6.0, grip.cy() + y - 0.6, 12.0, 1.2), 0.6, c.faint);
    }
    r.cut_left(if whole { 12.0 } else { 4.0 });
    for g in x.glyphs {
        p.icon(*g, r.cut_left(18.0), 14.0, c.dim);
        r.cut_left(8.0);
    }
    p.text(x.name, r, Ui::style(12.5, 600, if whole || x.held { c.text } else { c.dim }, smooth_compose::painter::Align::Left));
}

const HEAD: f32 = 48.0;
const HINT: f32 = 40.0;
const LABEL: f32 = 32.0;
/// A part that has nothing but its name, with the gap below it.
const SLAB: f32 = 44.0;
const ROW: f32 = 72.0;
const PLACES: [Option<Shelf>; 3] = [Some(Shelf::Large), Some(Shelf::Small), None];
/// All that does not depend on the number of tiles.
const NAMES: f32 = PLACES.len() as f32 * LABEL + (Block::ALL.len() + 1 - PLACES.len()) as f32 * SLAB;

fn shelf_of(b: Block) -> Option<Shelf> {
    match b {
        Block::Large => Some(Shelf::Large),
        Block::Small => Some(Shelf::Small),
        Block::Sliders | Block::Background => None,
    }
}
fn block_name(b: Block) -> &'static str {
    match b {
        Block::Large => tr("Large tiles"),
        Block::Small => tr("Small tiles"),
        Block::Sliders => tr("Brightness and volume"),
        Block::Background => tr("In the background"),
    }
}

/// Those that are in the panel nowhere, in an order of their own. What this computer cannot do is not offered.
fn rest(st: &State, q: &Tiles) -> Vec<Tile> {
    let radios = st.net.wifi.is_some() || st.net.bluetooth.is_some();
    let can = |t: Tile| match t {
        Tile::Bluetooth => st.net.bluetooth.is_some(),
        Tile::Hotspot => st.switches.hotspot.is_some() || !st.switches.asked,
        Tile::Airplane => radios && st.switches.airplane.is_some(),
        Tile::Captions => st.switches.captions.is_some(),
        _ => true,
    };
    // One in the hand does not vanish.
    Tile::ALL.iter().copied().filter(|t| q.find(*t).is_none() && (can(*t) || st.tile_held == Some(Piece::Tile(*t)))).collect()
}
fn across(s: Option<Shelf>) -> usize {
    s.map_or(4, |s| grid(s).0)
}
/// An empty place keeps one row, to drop something into.
fn rows(s: Option<Shelf>, n: usize) -> usize {
    n.div_ceil(across(s)).max(1)
}
fn on(st: &State, q: &Tiles, s: Option<Shelf>) -> Vec<Tile> {
    s.map_or_else(|| rest(st, q), |s| q.on(s).to_vec())
}
/// How many rows the page needs.
pub fn rows_now(st: &State) -> usize {
    PLACES.iter().map(|s| rows(*s, on(st, &st.cfg.quick, *s).len())).sum()
}
/// How many it needs at most while this one is moved about. They are there from the start, so nothing slides away
/// under the pointer.
pub fn rows_with(st: &State, t: Tile) -> usize {
    let is = st.cfg.quick.find(t).map(|f| f.0);
    let count = |s: Option<Shelf>| on(st, &st.cfg.quick, s).len();
    let after = |to: Option<Shelf>| PLACES.iter().map(|s| rows(*s, count(*s) + (*s == to && to != is) as usize - (*s == is && to != is) as usize)).sum();
    PLACES.iter().map(|to| after(*to)).max().unwrap_or(0)
}
pub fn board_height(st: &State) -> f32 {
    PAD * 2.0 + HEAD + HINT + NAMES + st.tile_rows.max(rows_now(st)) as f32 * ROW - GAP
}

/// Where everything is on that page.
struct Board {
    tiles: Vec<(Tile, Option<Shelf>, Rect)>,
    /// Each with its name above it, from the top.
    places: Vec<(Option<Shelf>, Rect)>,
    /// What moves the parts of the panel.
    names: Vec<(Block, Rect)>,
    row: f32,
}
fn board(st: &State, q: &Tiles, mut a: Rect) -> Board {
    let most = st.tile_rows.max(rows_now(st)) as f32;
    // On a low screen everything moves closer together.
    let row = ((a.h - NAMES + GAP) / most).min(ROW);
    let mut b = Board { tiles: vec![], places: vec![], names: vec![], row };
    // Those that are not in the panel come last.
    for part in q.order.iter().map(|b| Some(*b)).chain([None]) {
        let s = part.and_then(shelf_of);
        if let (Some(p), None) = (part, s) {
            let r = a.cut_top(SLAB);
            b.names.push((p, rect(r.x, r.y, r.w, SLAB - GAP)));
            continue;
        }
        if let Some(p) = part {
            b.names.push((p, rect(a.x, a.y + 3.0, a.w, LABEL - 6.0)));
        }
        let list = on(st, q, s);
        let whole = a.cut_top(LABEL + rows(s, list.len()) as f32 * row);
        b.places.push((s, whole));
        for (i, t) in list.into_iter().enumerate() {
            b.tiles.push((t, s, b.cell(s, whole, i)));
        }
    }
    b
}
impl Board {
    fn cell(&self, s: Option<Shelf>, whole: Rect, i: usize) -> Rect {
        let n = across(s);
        let line = rect(whole.x, whole.y + LABEL + (i / n) as f32 * self.row, whole.w, self.row - GAP);
        line.columns(n, GAP).into_iter().nth(i % n).unwrap_or(line)
    }
    /// The place at a point, and how far along it.
    fn at(&self, x: f32, y: f32) -> Option<(Option<Shelf>, usize)> {
        let (s, r) = self.places.iter().rfind(|p| y >= p.1.y - GAP / 2.0).or(self.places.first())?;
        let n = across(*s);
        let line = ((y - r.y - LABEL) / self.row).floor().max(0.0) as usize;
        let along = ((x - r.x) / (r.w + GAP) * n as f32).floor().clamp(0.0, n as f32 - 1.0) as usize;
        Some((*s, line * n + along))
    }
}
/// How high the line is that says how it works. On a very low screen the tiles need its room.
fn hint(st: &State, whole: Rect) -> f32 {
    let rows = st.tile_rows.max(rows_now(st)) as f32;
    if whole.h < PAD * 2.0 + HEAD + HINT + NAMES + rows * 52.0 - GAP {
        0.0
    } else {
        HINT
    }
}
fn below_head(st: &State, whole: Rect) -> Rect {
    let mut a = whole.inset(PAD, PAD);
    a.cut_top(HEAD + hint(st, whole));
    a
}
/// The tiles as they are once this one is let go at a point of the page.
pub fn dropped(st: &State, whole: Rect, x: f32, y: f32, t: Tile) -> Tiles {
    let mut q = st.cfg.quick.clone();
    // Where it leaves a gap the rows below move up, and then another place is under the pointer. A few rounds settle that.
    for _ in 0..if whole.contains(x, y) { 4 } else { 0 } {
        let was = q.clone();
        if let Some((s, i)) = board(st, &q, below_head(st, whole)).at(x, y) {
            q.put(t, s.map(|s| (s, i)));
        }
        if q == was {
            break;
        }
    }
    q
}
/// The order once this part is let go with the middle of its name at that height: where its name comes closest to it.
/// That does not depend on where it is now, so held still it never jumps to and fro.
pub fn moved(st: &State, whole: Rect, y: f32, b: Block) -> Tiles {
    let place = |at: usize| {
        let mut q = st.cfg.quick.clone();
        q.move_to(b, at);
        let away = board(st, &q, below_head(st, whole)).names.iter().find(|n| n.0 == b).map_or(f32::MAX, |n| (n.1.cy() - y).abs());
        (q, away)
    };
    (0..Block::ALL.len()).map(place).min_by(|a, b| a.1.total_cmp(&b.1)).map_or_else(|| st.cfg.quick.clone(), |p| p.0)
}

pub fn choose(ui: &mut Ui, whole: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut top = whole.inset(PAD, PAD);
    if st.cfg.quick != Tiles::default() {
        let label = tr("As at the beginning");
        ui.icon_button(rect(top.right() - 33.0, top.y + 2.0, 32.0, 32.0), g::RESTART, label, Act::Set(Rc::new(|c| c.quick = Tiles::default()))).tip = Some(label.into());
    }
    super::quick::head(ui, &mut top, tr("Customise"), None);
    if hint(st, whole) > 0.0 {
        ui.para(tr("Drag tiles and whole groups to where you want them. A click adds a tile or takes it out."), rect(top.x + 4.0, top.y - 6.0, top.w - 8.0, HINT - 4.0), 12.0, c.dim);
    }
    let b = board(st, &st.cfg.quick, below_head(st, whole));
    for (s, r) in &b.places {
        if s.is_none() {
            ui.text(tr("Not in the panel"), rect(r.x + 4.0, r.y + 6.0, r.w - 8.0, LABEL - 12.0), 12.5, 600, c.dim);
        }
        if !b.tiles.iter().any(|t| t.1 == *s) {
            let r = rect(r.x, r.y + LABEL, r.w, b.row - GAP);
            ui.p.fill(r, 15.0, c.well);
            ui.center(tr("Nothing here yet"), r.inset(12.0, 0.0), 12.0, 400, c.faint);
        }
    }
    for (b, r) in b.names {
        let glyphs: &[char] = match b {
            Block::Sliders => &[g::SUN, g::VOLUME[2]],
            Block::Background => &[g::APPS],
            Block::Large | Block::Small => &[],
        };
        let piece = Piece::Block(b);
        ui.out.sprites.push(Sprite { key: piece.key(), r, draw: Drawn::Strip(Strip { name: block_name(b), glyphs, held: st.tile_held == Some(piece) }), magnify: false });
        // For those who do not drag: up and down in a menu.
        let menu = Act::Open(What::Menu(Menu::Block(b)));
        let p = ui.spot(r, block_name(b), 13.0, menu.clone());
        p.alt = menu;
        (p.drag, p.pic) = (Some(piece.key()), Some(piece.key()));
    }
    for (t, s, r) in b.tiles {
        let f = face(st, t);
        let (name, piece) = (f.name, Piece::Tile(t));
        let mut x = f.chip(t, s == Some(Shelf::Large), Some(if s.is_some() { g::REMOVE } else { g::ADD }));
        x.held = st.tile_held == Some(piece);
        ui.out.sprites.push(Sprite { key: piece.key(), r, draw: Drawn::Tile(x), magnify: false });
        let act = Act::Set(Rc::new(move |c: &mut Config| {
            let to = c.quick.find(t).is_none().then_some((Shelf::Small, c.quick.small.len()));
            c.quick.put(t, to)
        }));
        // A little larger than the tile: the light and the frame of the keyboard are behind it.
        let p = ui.spot(r.inset(-3.0, -3.0), name, 18.0, act);
        p.role = Role::Toggle(s.is_some());
        p.alt = Act::Open(What::Menu(Menu::Tile(t, true)));
        (p.drag, p.pic) = (Some(piece.key()), Some(piece.key()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        (st.net.wifi, st.net.bluetooth) = (Some(true), Some(true));
        st.switches = smooth_platform::switches::Switches {
            airplane: Some(false),
            night: Some(false),
            nearby: Some(false),
            captions: Some(false),
            project: Some(Project::First),
            hotspot: Some(Default::default()),
            asked: true,
        };
        st
    }
    /// Every order the parts can have.
    fn orders() -> impl Iterator<Item = Vec<Block>> {
        (0..24).map(|n| {
            let (mut n, mut left, mut out) = (n, Block::ALL.to_vec(), vec![]);
            while !left.is_empty() {
                out.push(left.remove(n % left.len()));
                n /= left.len() + 1;
            }
            out
        })
    }
    fn whole(st: &State) -> Rect {
        rect(0.0, 0.0, 384.0, board_height(st))
    }

    #[test]
    fn every_tile_is_in_one_place_and_no_two_touch() {
        let mut st = state();
        for (large, small) in [(4, 8), (0, 0), (6, 12), (1, 17), (5, 0), (0, 18)] {
            st.cfg.quick = Tiles { order: orders().nth(large + small).unwrap(), large: Tile::ALL[..large].to_vec(), small: Tile::ALL[large..large + small].to_vec() };
            for h in [whole(&st).h, 590.0] {
                let r = Rect { h, ..whole(&st) };
                let b = board(&st, &st.cfg.quick, below_head(&st, r));
                assert!(b.row - GAP >= 33.0, "{} on {h}", b.row);
                for (_, n) in &b.names {
                    assert!(b.tiles.iter().map(|t| &t.2).chain(b.names.iter().map(|n| &n.1)).filter(|o| *o != n).all(|o| o.bottom() <= n.y || n.bottom() <= o.y), "{n:?} on {h}");
                }
                assert_eq!(b.tiles.len(), Tile::ALL.len());
                for (i, (_, _, a)) in b.tiles.iter().enumerate() {
                    assert!(a.x >= PAD && a.right() <= r.right() - PAD + 0.1 && a.bottom() <= r.bottom() - PAD + 0.1, "{a:?} in {r:?}");
                    assert!(b.tiles[..i].iter().all(|(_, _, o)| o.right() < a.x || a.right() < o.x || o.bottom() < a.y || a.bottom() < o.y));
                }
                // In the middle of a tile is that tile.
                for (t, s, a) in &b.tiles {
                    let (place, i) = b.at(a.cx(), a.cy()).unwrap();
                    assert_eq!(place, *s);
                    assert_eq!(b.tiles.iter().filter(|o| o.1 == *s).nth(i).unwrap().0, *t);
                }
            }
        }
    }
    /// Were it otherwise, a tile held still would jump to and fro.
    #[test]
    fn a_tile_that_was_let_go_somewhere_stays_there() {
        let mut st = state();
        for t in [Tile::Network, Tile::Quiet, Tile::Hotspot, Tile::Vpn] {
            for (large, small) in [(4, 8), (6, 8), (0, 1), (5, 4)] {
                st.cfg.quick = Tiles { order: orders().nth(large * 3 + 1).unwrap(), large: Tile::ALL[..large].to_vec(), small: Tile::ALL[large..large + small].to_vec() };
                (st.tile_held, st.tile_rows) = (Some(Piece::Tile(t)), 0);
                st.tile_rows = rows_with(&st, t);
                let r = whole(&st);
                let start = st.cfg.quick.clone();
                for y in (0..r.h as i32).step_by(9) {
                    for x in (0..r.w as i32).step_by(23) {
                        st.cfg.quick = start.clone();
                        st.cfg.quick = dropped(&st, r, x as f32, y as f32, t);
                        assert_eq!(whole(&st), r, "the page keeps its size");
                        assert_eq!(dropped(&st, r, x as f32, y as f32, t), st.cfg.quick, "{t:?} at {x}, {y} from {start:?}");
                    }
                }
                st.cfg.quick = start.clone();
                assert_eq!(dropped(&st, r, -20.0, 30.0, t), start, "outside the page nothing happens");
            }
        }
    }
    #[test]
    fn what_a_computer_cannot_do_is_not_offered() {
        let mut st = state();
        assert!([Tile::Hotspot, Tile::Airplane, Tile::Captions, Tile::Nearby].iter().all(|t| rest(&st, &st.cfg.quick).contains(t)));
        st.net = Default::default();
        st.switches = smooth_platform::switches::Switches { asked: true, ..Default::default() };
        assert_eq!(rest(&st, &st.cfg.quick), [Tile::Nearby, Tile::Project, Tile::Vpn]);
        // One that was chosen earlier stays, and says so.
        st.cfg.quick.put(Tile::Hotspot, Some((Shelf::Large, 0)));
        assert_eq!(face(&st, Tile::Hotspot).state, "Not available");
    }
    #[test]
    fn a_switch_nobody_knows_about_leads_to_windows() {
        let mut st = state();
        assert!(matches!(face(&st, Tile::NightLight).act, Act::Switch(Switch::Night, true)));
        st.switches.night = None;
        assert!(matches!(face(&st, Tile::NightLight), Face { act: Act::Url(u), on: None, .. } if u == "ms-settings:nightlight"));
        st.switches.hotspot = Some(smooth_platform::switches::Hotspot { on: true, name: "Boat".into(), guests: 3, most: 8, ..Default::default() });
        let f = face(&st, Tile::Hotspot);
        assert_eq!((f.line(Tile::Hotspot), f.on), ("3/8 – Boat", Some(true)));
    }
    #[test]
    fn a_part_goes_where_its_name_is_held_and_stays_there() {
        let mut st = state();
        for start in orders() {
            st.cfg.quick.order = start.clone();
            let r = whole(&st);
            for b in Block::ALL.iter().copied() {
                let mut seen = vec![];
                for y in 0..r.h as i32 {
                    st.cfg.quick.order = start.clone();
                    let q = moved(&st, r, y as f32, b);
                    let others = |o: &[Block]| o.iter().copied().filter(|x| *x != b).collect::<Vec<_>>();
                    assert_eq!(others(&q.order), others(&start), "the others keep their order");
                    seen.push(q.place(b));
                    // Once there, the same height means the same place.
                    st.cfg.quick = q.clone();
                    assert_eq!(moved(&st, r, y as f32, b), q, "{b:?} at {y} from {start:?}");
                }
                assert!(seen.is_sorted(), "further down is never further up");
                seen.dedup();
                assert_eq!(seen, [0, 1, 2, 3], "every place can be reached");
            }
        }
    }
    #[test]
    fn what_is_dragged_is_known_by_its_key() {
        let all: Vec<String> = Piece::all().map(Piece::key).collect();
        assert!(Piece::all().zip(&all).all(|(p, k)| Piece::of_key(k) == Some(p)));
        assert_eq!(all.iter().collect::<std::collections::HashSet<_>>().len(), Tile::ALL.len() + Block::ALL.len());
        assert!(Piece::of_key("Notes").is_none());
    }
}

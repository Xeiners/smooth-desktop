//! The pill's main panel: music, timer, things kept, the day.
use super::bar::greeting;
use crate::cover::Cover;
use crate::state::*;
use crate::ui::*;
use smooth_compose::deck::{Cards, Face, OUT};
use smooth_compose::Align;
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::Config;
use smooth_core::date::{clock, countdown, minutes};
use smooth_core::i18n::{capital, long_date, tr, weekday_short};
use smooth_core::stash::StashKind;
use smooth_core::{rect, Rect};
use smooth_platform::media::{Cmd, Track};
use std::time::Instant;

pub const W: f32 = 456.0;
const PAD: f32 = 18.0;
const LIST: f32 = 186.0;
/// The lowest list: a field and a word about there being nothing.
const LEAST: f32 = 120.0;
const WEEK: f32 = 40.0;
const EVENTS: usize = 4;
const TABS: f32 = 36.0;
/// How wide the sign of another panel is, beside them.
const WAY: f32 = 42.0;
const PLAYER: f32 = 132.0;
/// How much of the players behind it can be seen.
fn below(st: &State) -> f32 {
    OUT[st.behind.len().min(OUT.len() - 1)]
}

fn tabs(st: &State) -> Vec<Tab> {
    let h = &st.cfg.home;
    [(h.stash, Tab::Stash), (h.todo, Tab::Todo), (h.notifications, Tab::Notes)].into_iter().filter(|t| t.0).map(|t| t.1).collect()
}
/// The tab on show; the chosen one may have been switched off.
fn tab(st: &State) -> Option<Tab> {
    let t = tabs(st);
    t.iter().copied().find(|x| *x == st.tab).or(t.first().copied())
}
fn weeks(st: &State) -> usize {
    if !st.month {
        return 1;
    }
    let first = smooth_core::date::Date::new(st.day.y, st.day.m, 1);
    let start = first.week_start(st.cfg.general.week_starts_monday);
    ((first.days() - start.days()) as usize + first.month_len() as usize).div_ceil(7)
}
fn agenda_height(st: &State) -> f32 {
    st.agenda(st.day).len().clamp(1, EVENTS) as f32 * 40.0
}
/// What the parts that can do with less get in a panel this high.
struct Room {
    list: f32,
    week: f32,
    events: usize,
}
/// On a low screen the list gives first, then the weeks, then the agenda.
fn room(st: &State, high: f32) -> Room {
    let mut room = Room { list: LIST, week: WEEK, events: EVENTS };
    let mut over = (tall(st) - high).max(0.0);
    if tab(st).is_some() {
        room.list -= over.min(LIST - LEAST);
        over -= LIST - room.list;
    }
    if st.cfg.home.calendar && over > 0.0 {
        let n = weeks(st) as f32;
        room.week -= (over / n).ceil().min(6.0);
        over -= (WEEK - room.week) * n;
        let events = st.agenda(st.day).len().clamp(1, EVENTS);
        room.events = events - ((over.max(0.0) / 40.0).ceil() as usize).min(events - 1);
    }
    room
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    (W, tall(st).min(ctx.h - 24.0))
}
/// How tall it is on a screen with room for it.
pub fn tall(st: &State) -> f32 {
    let h = &st.cfg.home;
    let mut y = PAD + 50.0 + 12.0;
    if h.media && st.track.is_some() {
        y += PLAYER + below(st) + 10.0;
    }
    if h.timer {
        y += timer_height(st) + 10.0;
    }
    if tab(st).is_some() {
        y += TABS + 10.0 + LIST + 10.0;
    } else if ways(st).next().is_some() {
        y += TABS + 10.0;
    }
    if h.calendar {
        y += 34.0 + 22.0 + weeks(st) as f32 * WEEK + 8.0 + agenda_height(st) + 8.0 + 40.0 + PAD - 4.0;
    }
    y
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let h = &st.cfg.home;
    let room = room(st, ui.p.area().h);
    let mut a = ui.p.area().inset(PAD, PAD);
    let mut head = a.cut_top(50.0);
    a.cut_top(12.0);
    let set = head.cut_right(20.0);
    head.cut_right(10.0);
    let gear = rect(set.right() - 21.0, set.cy() - 13.0, 28.0, 28.0);
    ui.sign(g::SETTINGS, gear, 15.0, c.dim);
    ui.spot(gear, tr("Settings"), 14.0, Act::Open(What::Settings(Page::General)));
    let time = st.clock(minutes(st.now));
    let w = ui.p.measure(&time, 30.0, 600) + 6.0;
    ui.right(&time, head.cut_right(w), 30.0, 600, c.text);
    head.cut_right(10.0);
    ui.text(&greeting(st), rect(head.x, head.y + 2.0, head.w, 26.0), 19.0, 600, c.text);
    ui.text(&capital(&long_date(st.today())), rect(head.x, head.y + 28.0, head.w, 18.0), 12.5, 400, c.dim);

    if h.media && st.track.is_some() {
        media(ui, a.cut_top(PLAYER));
        a.cut_top(below(st) + 10.0);
    }
    if h.timer {
        timer(ui, a.cut_top(timer_height(st)));
        a.cut_top(10.0);
    }
    if let Some(on) = tab(st) {
        let items: Vec<_> = tabs(st)
            .into_iter()
            .map(|t| {
                let (name, n) = match t {
                    Tab::Stash => (tr("Stash"), 0),
                    Tab::Todo => (tr("To do"), st.todos.iter().filter(|t| !t.done).count()),
                    Tab::Notes => (tr("Notifications"), st.unread()),
                };
                (if n > 0 { format!("{name}  {n}") } else { name.to_string() }, t == on, Act::Tab(t))
            })
            .collect();
        let mut row = a.cut_top(TABS);
        // Only their signs: with names there would be no room left for the tabs. The last one stands at the edge.
        for (glyph, name, what) in ways(st).collect::<Vec<_>>().into_iter().rev() {
            let b = ui.button(row.cut_right(WAY), Some(glyph), "", Kind::Normal, Act::Open(what));
            (b.label, b.tip) = (name.into(), Some(name.into()));
            row.cut_right(6.0);
        }
        ui.segments(row, &items);
        a.cut_top(10.0);
        let mut list = a.cut_top(room.list);
        a.cut_top(10.0);
        if on == Tab::Todo {
            ui.field(list.cut_bottom(36.0), Field::Todo, tr("Add a to-do"), Some(g::ADD), 13.0);
            list.cut_bottom(6.0);
        }
        let (rows, first) = (rows(st, on), list.y);
        // Stays above the list, however far that is scrolled.
        if on != Tab::Todo && rows > 0 {
            let mut top = list.cut_top(28.0);
            list.cut_top(4.0);
            // As wide as their words, so that they stand at the edges of the list.
            let wide = |ui: &Ui, s: &str| ui.p.measure(s, 13.0, 600) + 28.0;
            if on == Tab::Stash {
                let w = wide(ui, tr("Show everything"));
                ui.button(top.cut_left(w), None, tr("Show everything"), Kind::Quiet, Act::Open(What::Clips));
            } else {
                let w = wide(ui, tr("Clear everything"));
                ui.button(top.cut_right(w), None, tr("Clear everything"), Kind::Quiet, Act::NotesClear);
            }
        }
        if on == Tab::Stash && st.stash.regret(Instant::now()).is_some() {
            let w = super::clips::undo_width(ui);
            super::clips::undo(ui, rect(list.right() - w, first, w, 28.0), Kind::Quiet);
        }
        if rows == 0 {
            match on {
                Tab::Stash => ui.empty(list, g::STASH, tr("Nothing here yet"), tr("What you copy waits here for you")),
                Tab::Todo => ui.empty(list, g::TODO, tr("All done"), tr("Write down what you must not forget")),
                Tab::Notes if st.notes_denied => {
                    ui.empty(rect(list.x, list.y, list.w, list.h - 40.0), g::BELL, tr("Windows is not sharing notifications"), tr("Allow access in Windows settings"));
                    let b = rect(list.cx() - 80.0, list.bottom() - 44.0, 160.0, 32.0);
                    ui.button(b, None, tr("Open settings"), Kind::Normal, Act::Url("ms-settings:privacy-notifications".into()));
                }
                Tab::Notes => ui.empty(list, g::BELL, tr("No notifications"), tr("Enjoy the quiet")),
            }
        } else {
            ui.out.body = Some((list, rows as f32 * row_height(on)));
        }
    } else {
        let ways: Vec<_> = ways(st).collect();
        if !ways.is_empty() {
            let cells = a.cut_top(TABS).columns(ways.len(), 6.0);
            a.cut_top(10.0);
            for ((glyph, name, what), r) in ways.into_iter().zip(cells) {
                ui.button(r, Some(glyph), name, Kind::Normal, Act::Open(what));
            }
        }
    }
    if h.calendar {
        calendar(ui, a, &room);
    }
}

/// The panels that open from here, at the end of the row with the tabs: those that are in use.
fn ways(st: &State) -> impl Iterator<Item = (char, &'static str, What)> {
    [(st.cfg.feeds.clipboard, g::STASH, tr("Clipboard"), What::Clips), (st.cfg.drop.on, g::SHARE, tr("Drop Zone"), What::Zone)]
        .into_iter()
        .filter(|w| w.0)
        .map(|(_, glyph, name, what)| (glyph, name, what))
}

/// What plays, on a ground made of its own cover: the same picture out of focus. Without a cover, or if its colours are not
/// wanted, this is a card like the others. Each player has one, and the next ones look out below the one in front.
fn media(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.track else { return };
    let several = !st.behind.is_empty();
    let face = |t: &Track, cover: &Option<Cover>| {
        let scene = cover.as_ref().filter(|_| st.cfg.look.album_colour).map(|k| (k.art.clone(), k.haze.clone()));
        // Nothing may show through a card that lies on another one. It is as bright as if the glass were below it.
        let ground = if several { c.tint.0.alpha(1.0).mix(Color::WHITE, if c.dark { 0.15 } else { c.card.a }) } else { c.card };
        let rim = if scene.is_some() { Some(Color::WHITE.alpha(0.12)) } else { several.then_some(c.line) };
        let dim = if scene.is_some() || c.dark { 0.1 } else { 0.05 };
        Face { id: t.id, scene, plays: t.playing, ground, rim, dim }
    };
    let faces = std::iter::once(face(t, &st.cover)).chain(st.behind.iter().map(|b| face(&b.track, &b.cover))).collect();
    ui.out.deck = Some(Cards { at: r, round: 18.0, art: cover(r.h), corner: 10.0, faces, dark: c.dark });
    // The card is painted elsewhere; here it only says what can be clicked.
    ui.p.clip(Rect::default());
    player(ui, r);
    ui.p.unclip();
    ui.out.marquee = None;
    if let Some(next) = st.behind.first() {
        let label = format!("{}: {}", tr("Another player"), next.track.title);
        let s = ui.spot(rect(r.x + 14.0, r.bottom() - 2.0, r.w - 28.0, below(st) + 8.0), &label, 0.0, Act::Another);
        (s.glow, s.tip) = (None, Some(next.track.title.clone()));
    }
}
/// Where the cover goes on a card that is so high.
fn cover(high: f32) -> Rect {
    rect(0.0, 0.0, high, high).inset(12.0, 12.0)
}
/// All that is written on the card in front. On the colours of a cover words and signs are white, in both themes.
pub fn player(ui: &mut Ui, r: Rect) {
    let st = ui.st;
    let Some(t) = &st.track else { return };
    let glass = ui.c;
    let cover = cover(r.h).offset(r.x, r.y);
    match &st.cover {
        Some(_) if st.cfg.look.album_colour => {
            let white = |a| Color::WHITE.alpha(a);
            ui.c = Palette { text: Color::WHITE, dim: white(0.76), faint: white(0.48), track: white(0.24), dark: true, ..glass };
        }
        Some(k) => ui.p.image(&k.art, cover, 10.0, 1.0),
        None => {
            ui.p.fill(cover, 10.0, glass.track);
            ui.picture(&IconRef::App(t.app.clone()), cover.center(48.0, 48.0));
        }
    }
    ui.spot(cover, tr("Open the player"), 10.0, Act::OpenPlayer);
    let c = ui.c;
    let x = cover.right() + 18.0;
    let a = rect(x, r.y, r.right() - 18.0 - x, r.h);
    // From the edge inwards: the signs end where the line of the song ends, their highlights a little further.
    let mut top = rect(a.x, a.y + 14.0, a.w + 7.0, 44.0);
    let mut place = || {
        let b = top.cut_right(32.0);
        rect(b.x + 4.0, b.y - 1.0, 28.0, 28.0)
    };
    // All the words stand on the side of their sign.
    let mut switch = |glyph, label: &str, on, turn: fn(&mut Config)| {
        let b = place();
        lamp(ui, glyph, b, on);
        let s = ui.spot(b, label, 14.0, Act::Set(std::rc::Rc::new(turn)));
        (s.role, s.tip) = (Role::Toggle(on), Some(label.into()));
    };
    switch(g::BESIDE, tr("All the words"), st.cfg.lyrics_at_home(), Config::switch_words);
    switch(g::VERSE, tr("Lyrics"), st.cfg.wants_lyrics(), Config::switch_lyrics);
    if !st.behind.is_empty() {
        ui.icon_button(place(), g::CAST, tr("Another player"), Act::Another).tip = Some(tr("Another player").into());
    }
    ui.spot(rect(top.x - 8.0, top.y - 3.0, top.w + 8.0, top.h + 2.0), tr("Open the player"), 10.0, Act::OpenPlayer);
    let (title, style) = (rect(top.x, top.y, top.w - 4.0, 24.0), Ui::style(16.5, 600, c.text, Align::Left));
    if st.cfg.look.marquee && st.look.animations && ui.p.measure(&t.title, style.size, style.weight) > title.w {
        ui.out.marquee = Some((title, t.title.clone(), style));
    } else {
        ui.p.text(&t.title, title, style);
    }
    let artist = if t.artist.is_empty() { tr("Unknown artist") } else { &t.artist };
    ui.text(artist, rect(top.x, top.y + 23.0, title.w, 18.0), 13.0, 400, c.dim);

    let now = t.now();
    if t.duration > 0.0 {
        let line = rect(a.x, a.y + 63.0, a.w, 14.0);
        let bar = line.center(line.w, 4.0);
        let v = (now / t.duration).clamp(0.0, 1.0) as f32;
        ui.p.fill(bar, 2.0, c.track);
        ui.p.fill(rect(bar.x, bar.y, (bar.w * v).max(4.0), 4.0), 2.0, c.text);
        if t.can_seek {
            let s = ui.spot(line, tr("Position"), 0.0, Act::Slide(Slide::Seek));
            s.role = Role::Slider;
            s.glow = None;
            s.value = v;
        }
        let mut times = rect(a.x, a.y + 77.0, a.w, 16.0);
        ui.text(&countdown(now as i64), times.cut_left(56.0), 11.0, 400, c.dim);
        ui.right(&countdown(t.duration as i64), times.cut_right(56.0), 11.0, 400, c.dim);
    }
    let keys = rect(a.x, a.y + 82.0, a.w, 38.0);
    transport_keys(ui, keys, t.playing, t.can_prev.then_some(Cmd::Prev), Some(Cmd::Toggle), t.can_next.then_some(Cmd::Next));
    ui.c = glass;
}
/// The sign of a switch: full and bright while it is on, else only its outline.
fn lamp(ui: &Ui, glyph: char, r: Rect, on: bool) {
    let c = ui.c;
    if on {
        if glyph == g::VERSE {
            let q = r.center(14.4, 13.8);
            ui.p.fill(rect(q.x, q.y, q.w, 11.4), 2.6, c.text);
            ui.p.polygon(&[(q.x + 3.0, q.y + 10.6), (q.x + 6.4, q.y + 10.6), (q.x + 3.3, q.y + 13.2)], 0.6, c.text);
        } else {
            let q = r.center(14.4, 10.6);
            ui.p.fill(rect(q.right() - 5.6, q.y, 5.6, q.h), 2.0, c.text);
        }
    }
    ui.sign(glyph, r, 15.0, if on { c.text } else { c.faint });
}

/// Back, play and forth, as high as `keys`.
pub(super) fn transport_keys(ui: &mut Ui, keys: Rect, playing: bool, prev: Option<Cmd>, toggle: Option<Cmd>, next: Option<Cmd>) {
    let c = ui.c;
    let h = keys.h;
    let m = keys.center(h + 100.0, h);
    if let Some(cmd) = toggle {
        let k = m.center(h, h);
        let (glyph, label) = if playing { (g::PAUSE, tr("Pause")) } else { (g::PLAY, tr("Play")) };
        ui.p.circle(k.cx(), k.cy(), h / 2.0, c.text);
        ui.sign(glyph, k, (h * 0.44).round(), if c.dark { rgb(0x111114) } else { Color::WHITE });
        ui.spot(k, label, h / 2.0, Act::Media(cmd));
    }
    for (cmd, glyph, label, x) in [(prev, g::PREV, tr("Previous"), m.x), (next, g::NEXT, tr("Next"), m.right() - 32.0)] {
        let Some(cmd) = cmd else { continue };
        let k = rect(x, m.cy() - 16.0, 32.0, 32.0);
        ui.sign(glyph, k, 17.0, c.text);
        ui.spot(k, label, 16.0, Act::Media(cmd));
    }
}

/// The two buttons under the exact setting.
const KEYS: f32 = 34.0;
fn timer_height(st: &State) -> f32 {
    if st.timer.is_none() && st.timer_exact && !st.focus_set {
        128.0 + 8.0 + KEYS
    } else {
        52.0
    }
}
/// A plus or a minus without a box of its own, drawn so that it sits exactly in the middle.
fn sign(ui: &mut Ui, r: Rect, plus: bool, label: &str, by: i64) {
    let ink = ui.c.dim;
    ui.p.fill(rect(r.cx() - 5.0, r.cy() - 0.75, 10.0, 1.5), 0.75, ink);
    if plus {
        ui.p.fill(rect(r.cx() - 0.75, r.cy() - 5.0, 1.5, 10.0), 0.75, ink);
    }
    ui.spot(r, label, r.h / 2.0, Act::TimerPick(by));
}
/// Hours, minutes and seconds side by side; above and below each is what turns it.
fn exact(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let pick = st.timer_pick;
    let keys = a.cut_bottom(KEYS).columns(2, 8.0);
    a.cut_bottom(8.0);
    ui.button(keys[0], Some(g::PLAY), tr("Start"), Kind::Primary, Act::Timer(pick)).label = format!("{} {}", tr("Timer"), countdown(pick));
    ui.button(keys[1], None, tr("Done"), Kind::Normal, Act::TimerExact);
    ui.p.fill(a, 14.0, c.well);
    let units = [(3600, pick / 3600, "h"), (60, pick / 60 % 60, "min"), (1, pick % 60, "s")];
    let columns = a.columns(3, 0.0);
    for (i, (mut col, (step, value, name))) in columns.into_iter().zip(units).enumerate() {
        if i > 0 {
            ui.center(":", rect(col.x - 8.0, col.y + 24.0, 16.0, 40.0), 22.0, 400, c.faint);
        }
        ui.spot(col, name, 12.0, Act::TimerUnit(step)).glow = None;
        // The highlight of an arrow stays clear of the edge of the field.
        col = col.inset(0.0, 4.0);
        let up = col.cut_top(24.0).center(48.0, 22.0);
        ui.sign(g::UP, up, 10.0, c.dim);
        ui.spot(up, &format!("{} {name}", tr("Longer")), 11.0, Act::TimerPick(step));
        let down = col.cut_bottom(24.0).center(48.0, 22.0);
        ui.sign(g::DOWN, down, 10.0, c.dim);
        ui.spot(down, &format!("{} {name}", tr("Shorter")), 11.0, Act::TimerPick(-step));
        ui.center(&format!("{value:02}"), col.cut_top(40.0), 28.0, 600, c.text);
        ui.center(name, col, 10.5, 400, c.faint);
    }
}

fn timer(ui: &mut Ui, r: Rect) {
    let (st, c) = (ui.st, ui.c);
    ui.card(r);
    let mut a = r.inset(8.0, 8.0);
    if let Some(t) = &st.timer {
        let left = t.left().as_secs_f32();
        let ring = a.cut_left(34.0);
        ui.p.ring(ring.cx(), ring.cy(), 13.0, 3.2, left / t.total.max(1) as f32, c.accent, c.track);
        a.cut_left(10.0);
        ui.text(&countdown(left.ceil() as i64), a.cut_left(86.0), 20.0, 600, c.text);
        ui.icon_button(a.cut_right(34.0), g::CLOSE, tr("End"), Act::TimerStop);
        a.cut_right(4.0);
        let (gl, l) = if t.paused.is_some() { (g::PLAY, tr("Resume")) } else { (g::PAUSE, tr("Pause")) };
        ui.icon_button(a.cut_right(34.0), gl, l, Act::TimerPause);
        ui.text(if t.focus { tr("Focus: alerts are quiet") } else { tr("Timer") }, a, 12.5, 400, c.dim);
        return;
    }
    let m = st.cfg.home.focus_minutes;
    if st.focus_set {
        ui.button(a.cut_right(104.0), None, tr("Done"), Kind::Primary, Act::FocusLength);
        a.cut_right(8.0);
        let mut set = a.cut_right(152.0);
        ui.p.fill(set, 18.0, c.well);
        sign(ui, set.cut_left(36.0), false, tr("Shorter"), -60);
        sign(ui, set.cut_right(36.0), true, tr("Longer"), 60);
        ui.center(&format!("{m} min"), set, 15.0, 600, c.text);
        a.cut_left(8.0);
        ui.p.icon(g::FOCUS, a.cut_left(18.0), 15.0, c.accent);
        a.cut_left(8.0);
        ui.text(tr("Focus"), a, 13.0, 600, c.text);
        return;
    }
    if st.timer_exact {
        return exact(ui, a);
    }
    // One button with the setting of its length at its end.
    let name = format!("{} {m}", tr("Focus"));
    let mut focus = a.cut_right((ui.p.measure(&name, 13.0, 600) + 22.0 + 6.0 + 34.0 + 12.0).clamp(136.0, 164.0));
    ui.p.fill(focus, 14.0, c.accent);
    let gear = focus.cut_right(34.0);
    let mut row = rect(focus.x + 6.0, focus.y, focus.w - 6.0, focus.h);
    row = row.center((ui.p.measure(&name, 13.0, 600) + 22.0).min(row.w), row.h);
    ui.p.icon(g::FOCUS, row.cut_left(16.0), 14.0, c.on_accent);
    row.cut_left(6.0);
    ui.text(&name, row, 13.0, 600, c.on_accent);
    ui.spot(focus, &name, 14.0, Act::Focus);
    let gear = gear.center(26.0, 26.0);
    ui.sign(g::SETTINGS, gear, 14.0, c.on_accent);
    ui.spot(gear, tr("Length"), 14.0, Act::FocusLength).tip = Some(tr("Length").into());
    a.cut_right(8.0);
    // One quiet piece says how long, and opens the exact setting; the rest starts it.
    let pick = st.timer_pick;
    let mut set = a.cut_left(152.0);
    ui.p.fill(set, 18.0, c.well);
    sign(ui, set.cut_left(36.0), false, tr("Shorter"), -60);
    sign(ui, set.cut_right(36.0), true, tr("Longer"), 60);
    let shown = if pick < 3600 && pick % 60 == 0 { format!("{} min", pick / 60) } else { countdown(pick) };
    ui.center(&shown, set, 15.0, 600, c.text);
    ui.spot(set.inset(4.0, 3.0), tr("Set the exact time"), 12.0, Act::TimerExact);
    a.cut_left(8.0);
    ui.button(a, Some(g::PLAY), tr("Start"), Kind::Normal, Act::Timer(pick)).label = format!("{} {}", tr("Timer"), countdown(pick));
}

fn rows(st: &State, t: Tab) -> usize {
    match t {
        Tab::Stash => st.stash.items.len(),
        Tab::Todo => st.todos.len(),
        Tab::Notes => st.notes.len(),
    }
}
fn row_height(t: Tab) -> f32 {
    match t {
        Tab::Stash => 46.0,
        Tab::Todo => 36.0,
        Tab::Notes => 62.0,
    }
}
pub fn ago(st: &State, utc: i64) -> String {
    let s = (super::bar::utc(st) - utc).max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => smooth_core::i18n::plural((s / 86400) as u64, "day", "days"),
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = tab(st) else { return };
    let mut a = ui.p.area();
    let h = row_height(t);
    match t {
        Tab::Stash => {
            for i in &st.stash.items {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 2.0, r.w, h - 4.0);
                let title = super::clips::title(i);
                let sub = if matches!(i.kind, StashKind::Code { .. }) { super::clips::about(i) } else { String::new() };
                let s = ui.spot(hit, &format!("{}: {title}", tr("Copy")), 12.0, Act::StashCopy(i.id));
                s.alt = Act::Open(What::Menu(Menu::Stash(i.id)));
                s.take = Some(i.id);
                r.cut_left(6.0);
                super::clips::tile(ui, i, r.cut_left(34.0).center(34.0, 34.0), 9.0);
                r.cut_left(10.0);
                if super::clips::asks_here(st, i) {
                    super::clips::sure(ui, i, r.cut_right(94.0).center(90.0, 30.0));
                } else {
                    super::clips::delete(ui, i, r.cut_right(30.0).center(28.0, 28.0), g::CLOSE);
                    if i.pinned {
                        ui.p.icon(g::PIN, r.cut_right(20.0), 12.0, c.accent);
                    }
                    r.cut_right(6.0);
                    ui.right(&ago(st, i.at), r.cut_right(58.0), 11.5, 400, c.faint);
                }
                r.cut_right(8.0);
                if sub.is_empty() {
                    ui.text(&title, r, 13.0, 400, c.text);
                } else {
                    ui.text(&title, rect(r.x, r.y + 5.0, r.w, 20.0), 14.0, 600, c.text);
                    ui.text(&sub, rect(r.x, r.y + 24.0, r.w, 16.0), 11.5, 400, c.dim);
                }
            }
        }
        Tab::Todo => {
            for (i, t) in st.todos.iter().enumerate() {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 2.0, r.w, h - 4.0);
                let s = ui.spot(hit, &t.text, 10.0, Act::TodoDone(i));
                s.role = Role::Toggle(t.done);
                r.cut_left(8.0);
                let b = r.cut_left(20.0).center(18.0, 18.0);
                if t.done {
                    ui.p.fill(b, 6.0, c.accent);
                    ui.p.icon(g::CHECK, b, 11.0, c.on_accent);
                } else {
                    ui.p.stroke(b, 6.0, 1.6, c.faint);
                }
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::TodoDelete(i));
                ui.text(&t.text, r, 13.0, 400, if t.done { c.faint } else { c.text });
            }
        }
        Tab::Notes => {
            for n in &st.notes {
                let mut r = a.cut_top(h);
                let hit = rect(r.x, r.y + 2.0, r.w, h - 4.0);
                ui.spot(hit, &format!("{}: {}. {}", n.app, n.title, n.body), 12.0, Act::NoteOpen(n.id));
                r.cut_left(8.0);
                ui.sender(n, r.cut_left(34.0).center(32.0, 32.0));
                r.cut_left(10.0);
                ui.icon_button(r.cut_right(30.0).center(28.0, 28.0), g::CLOSE, tr("Dismiss"), Act::NoteDismiss(n.id));
                ui.right(&ago(st, n.at), rect(r.right() - 66.0, r.y + 8.0, 56.0, 16.0), 11.5, 400, c.faint);
                ui.text(&n.title, rect(r.x, r.y + 6.0, r.w - 70.0, 20.0), 13.0, 600, c.text);
                let body = if n.body.is_empty() { n.app.clone() } else { n.body.replace('\n', " ") };
                ui.p.text(&body, rect(r.x, r.y + 25.0, r.w, 32.0), smooth_compose::TextStyle { size: 12.0, weight: 400, align: Align::Left, color: c.dim, wrap: true });
            }
        }
    }
}

fn calendar(ui: &mut Ui, mut a: Rect, room: &Room) {
    let (st, c) = (ui.st, ui.c);
    let monday = st.cfg.general.week_starts_monday;
    let today = st.today();
    let mut head = a.cut_top(34.0);
    let step = |n: i64| Act::Day(if st.month { st.day.add_months(n as i32) } else { st.day.add(n * 7) });
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::RIGHT, tr("Later"), step(1));
    ui.icon_button(head.cut_right(32.0).center(28.0, 28.0), g::LEFT, tr("Earlier"), step(-1));
    if st.day != today {
        ui.button(head.cut_right(68.0).inset(2.0, 3.0), None, tr("Today"), Kind::Normal, Act::Day(today));
    }
    let title = smooth_core::i18n::month_year(st.day);
    let w = ui.p.measure(&title, 14.0, 600) + 36.0;
    let t = head.cut_left(w);
    ui.spot(t.inset(0.0, 3.0), tr("Whole month"), 9.0, Act::Month).role = Role::Toggle(st.month);
    // As much room before the name as after the arrow.
    let mut t = t.inset(10.0, 0.0);
    ui.p.icon(g::DOWN, t.cut_right(10.0), 10.0, c.dim);
    ui.text(&title, t, 14.0, 600, c.text);

    let first = if st.month { smooth_core::date::Date::new(st.day.y, st.day.m, 1) } else { st.day }.week_start(monday);
    let names = a.cut_top(22.0).columns(7, 4.0);
    for (i, r) in names.into_iter().enumerate() {
        ui.center(weekday_short(first.add(i as i64).weekday()).trim_end_matches('.'), r, 11.5, 400, c.faint);
    }
    for week in 0..weeks(st) {
        for (i, r) in a.cut_top(room.week).inset(0.0, 1.0).columns(7, 4.0).into_iter().enumerate() {
            let d = first.add((week * 7 + i) as i64);
            let on = d == st.day;
            let q = r.center(room.week - 4.0, room.week - 4.0);
            if on {
                ui.p.fill(q, 12.0, c.accent);
            } else if d == today {
                ui.p.stroke(q, 12.0, 1.5, c.accent);
            }
            let col = if on {
                c.on_accent
            } else if st.month && d.m != st.day.m {
                c.faint
            } else {
                c.text
            };
            // Room for the dots only on days that have them.
            let number = if st.agenda(d).is_empty() { rect(q.x, q.y - 1.0, q.w, q.h - 1.0) } else { rect(q.x, q.y - 1.0, q.w, q.h - 4.0) };
            ui.center(&d.d.to_string(), number, 13.5, 600, col);
            for k in 0..st.agenda(d).len().min(3) {
                let n = st.agenda(d).len().min(3) as f32;
                ui.p.circle(q.cx() + (k as f32 - (n - 1.0) / 2.0) * 5.0, q.bottom() - 6.5, 1.7, if on { c.on_accent } else { c.accent });
            }
            ui.spot(q, &long_date(d), 12.0, Act::Day(d)).role = Role::Radio(on);
        }
    }
    a.cut_top(8.0);
    let list = st.agenda(st.day);
    if list.is_empty() {
        ui.text(tr("Nothing planned"), a.cut_top(40.0).inset(4.0, 0.0), 13.0, 400, c.dim);
    }
    for (i, (start, end, title, place, own)) in list.iter().take(room.events).enumerate() {
        let mut r = a.cut_top(40.0).inset(0.0, 2.0);
        ui.p.fill(r, 11.0, c.card);
        let all_day = end - start >= 86400 || minutes(*start) == 0 && (own.is_some() || end > start && minutes(*end) == 0);
        let past = if all_day { st.day < today } else { *end.max(start) < st.now };
        ui.p.fill(rect(r.x + 7.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, if past { c.faint } else { c.accent });
        r.cut_left(18.0);
        let when = if all_day { tr("All day").to_string() } else { clock(minutes(*start), st.h24()) };
        ui.text(&when, r.cut_left(62.0), 12.5, 600, c.dim);
        if let Some(k) = own {
            ui.icon_button(r.cut_right(32.0).center(26.0, 26.0), g::CLOSE, tr("Delete"), Act::EventDelete(*k));
        }
        if i + 1 == room.events && list.len() > room.events {
            ui.right(&format!("+{}", list.len() - room.events), r.cut_right(34.0).inset(6.0, 0.0), 12.0, 600, c.dim);
        }
        let w = ui.p.measure(title, 13.0, 400).min(r.w);
        ui.text(title, r, 13.0, 400, if past { c.dim } else { c.text });
        if !place.is_empty() && r.w - w > 60.0 {
            ui.text(place, rect(r.x + w + 10.0, r.y, r.w - w - 18.0, r.h), 12.0, 400, c.faint);
        }
    }
    a.cut_top(8.0);
    let hint = if st.day == today { tr("Add to today: lunch 13:00") } else { tr("Add to this day: lunch 13:00") };
    ui.field(a.cut_top(40.0), Field::Agenda, hint, Some(g::ADD), 13.0);
}

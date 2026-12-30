//! The drop zone: where to let go of what is dragged, the links that were made, and the talk with a phone.
use super::bar::{percent, speed, utc};
use super::home;
use crate::state::*;
use crate::ui::*;
use crate::zone::{ways, Ended, Stage, Talk, Trouble, Upload, Way, Zoned};
use smooth_compose::light::Lights;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::{plural, tr};
use smooth_core::send::Sent;
use smooth_core::share::{self, Message, Stage as At};
use smooth_core::{rect, Rect};

/// The least that every page fits into, where there is not much on the home panel.
const LEAST: f32 = 520.0;
const PAD: f32 = 18.0;
const HEAD: f32 = 36.0;
const GAP: f32 = 12.0;
const TABS: f32 = 36.0;
/// The block that says what a page is for.
const ABOUT: f32 = 92.0;
const LIVES: f32 = 36.0;
const ROW: f32 = 58.0;
const NOTE: f32 = 32.0;
const STATUS: f32 = 34.0;
const WRITE: f32 = 40.0;

// The talk.
const WORDS: f32 = 288.0;
const SIDE: f32 = 13.0;
const FILE: (f32, f32) = (284.0, 58.0);
const CHOICE: f32 = 42.0;
const PICTURE: (f32, f32) = (228.0, 150.0);
const TIME: f32 = 24.0;
const BETWEEN: f32 = 8.0;
/// Of a long talk only its end is on show, and of long words only their beginning.
const MOST: usize = 100;
const LONG: usize = 700;

/// The same for every page, for the places to let go, and for the home panel they belong to.
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let tall = if st.zone.tall > 0.0 { st.zone.tall } else { home::tall(st) };
    (home::W, tall.max(LEAST).min(ctx.h - 24.0))
}
/// The line at the top. `true`: there is a way back.
fn head(ui: &mut Ui, a: &mut Rect, back: bool) {
    let mut head = a.cut_top(HEAD);
    a.cut_top(8.0);
    let b = head.cut_left(34.0).center(32.0, 32.0);
    if back {
        ui.icon_button(b, g::BACK, tr("Back"), Act::Open(What::Home));
    } else {
        ui.sign(g::SHARE, b, 15.0, ui.c.dim);
    }
    head.cut_left(8.0);
    ui.text(tr("Drop Zone"), head, 15.0, 600, ui.c.text);
}

/// Where to let go of what is dragged.
pub fn draw_drop(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut ways = ways(st);
    // The last one is next to the bar, wherever that is.
    if st.cfg.bar.edge == smooth_core::config::Edge::Top {
        ways.reverse();
    }
    let over = st.zone.drag.and_then(|d| d.over);
    let on = ways.iter().position(|w| Some(*w) == over);
    let mut a = ui.p.area().inset(PAD, PAD);
    head(ui, &mut a, false);
    let h = (a.h + 10.0) / ways.len() as f32 - 10.0;
    let mut places = vec![];
    for way in ways {
        let r = a.cut_top(h);
        a.cut_top(10.0);
        places.push((r, 18.0));
        let (glyph, title, sub) = match way {
            Way::Link => (g::LINK, tr("Encrypted link"), tr("To send to anyone")),
            Way::Keep => (g::STASH, tr("Keep here"), tr("In the stash")),
            Way::Phone => (g::PHONE, tr("Phone"), tr("Over the same Wi-Fi")),
        };
        // On the left, where neither the pointer nor what hangs on it is on its way from the pill.
        let mut q = r.inset(24.0, 0.0);
        ui.p.icon_mid(glyph, q.cut_left(32.0).center(32.0, 32.0), 28.0, c.text);
        q.cut_left(18.0);
        ui.text(title, rect(q.x, q.cy() - 21.0, q.w, 22.0), 15.0, 600, c.text);
        ui.text(sub, rect(q.x, q.cy() + 2.0, q.w, 19.0), 12.5, 400, c.dim);
        ui.spot(r, &format!("{title}. {sub}"), 18.0, Act::Zone(Zoned::Target(way))).glow = None;
    }
    ui.out.light = Some(Lights { places, ground: c.card, on, accent: c.accent, dark: c.dark });
}

/// What the page is, for the change from one to another.
pub fn page(st: &State) -> &'static str {
    let z = &st.zone;
    match (z.way, &z.talk) {
        (Way::Phone, Some(_)) if z.talks() => "talk",
        (Way::Phone, Some(_)) => "code",
        (Way::Phone, None) => "phone",
        _ => "link",
    }
}
fn rows(st: &State) -> usize {
    st.zone.uploads.len() + st.zone.links.len()
}
/// No phone has been here yet: Windows may be asking whether one may.
fn first(st: &State) -> bool {
    st.zone.talk.as_ref().is_some_and(|t| !t.met)
}

pub fn draw(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area().inset(PAD, PAD);
    head(ui, &mut a, true);
    if let Some(d) = st.zone.drag {
        // Whoever lets go here means this page, so all of it is the place.
        let r = ui.p.area();
        ui.out.light = Some(Lights { places: vec![(r, super::radius(&What::Zone, r))], ground: Color::WHITE.alpha(0.0), on: d.over.map(|_| 0), accent: ui.c.accent, dark: ui.c.dark });
    }
    let phone = st.zone.way == Way::Phone;
    let tab = |way, name: &str, on| (name.to_string(), on, Act::Zone(Zoned::Show(way)));
    ui.segments(a.cut_top(TABS), &[tab(Way::Link, tr("Encrypted link"), !phone), tab(Way::Phone, tr("Phone"), phone)]);
    a.cut_top(GAP);
    match (page(st), &st.zone.talk) {
        ("talk", Some(t)) => talk(ui, a, t),
        ("code", Some(t)) => code(ui, a, t),
        ("phone", _) => closed(ui, a),
        _ => links(ui, a),
    }
}
/// A block with a title, a few words, and the button that begins it.
fn about(ui: &mut Ui, r: Rect, title: &str, sub: (&str, Color), button: &str, act: Act) {
    ui.card(r);
    let mut a = r.inset(16.0, 0.0);
    let w = (ui.p.measure(button, 13.0, 600) + 32.0).ceil();
    ui.button(a.cut_right(w).center(w, 34.0), None, button, Kind::Primary, act);
    a.cut_right(14.0);
    // Both together stand in the middle, whether the words take one line or three.
    let h = ui.p.height(sub.0, 12.0, 400, a.w).min(48.0);
    let y = a.cy() - (20.0 + 3.0 + h) / 2.0;
    ui.text(title, rect(a.x, y, a.w, 20.0), 13.5, 600, ui.c.text);
    ui.para(sub.0, rect(a.x, y + 23.0, a.w, h + 1.0), 12.0, sub.1);
}

fn life(hours: u32) -> String {
    match hours {
        1..24 => format!("{hours} {}", tr("h")),
        _ => plural(hours as u64 / 24, "day", "days"),
    }
}
fn links(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    about(ui, a.cut_top(ABOUT), tr("Files behind a link"), (tr("Encrypted here before they leave. Only the link opens them."), c.dim), tr("Choose files"), Act::Zone(Zoned::Pick(Way::Link)));
    a.cut_top(10.0);
    let mut row = a.cut_top(LIVES);
    let lives: Vec<_> = smooth_core::send::LIVES.into_iter().map(|h| (life(h), st.cfg.drop.hours == h, Act::Set(std::rc::Rc::new(move |c| c.drop.hours = h)))).collect();
    let w = lives.iter().map(|l| ui.p.measure(&l.0, 12.5, 600) + 22.0).fold(0.0, f32::max) * lives.len() as f32;
    ui.segments(row.cut_right(w.min(row.w * 0.7).ceil()), &lives);
    row.cut_left(4.0);
    ui.text(tr("Link lasts"), row, 13.0, 400, c.dim);
    a.cut_top(10.0);
    if rows(st) > 0 {
        ui.out.body = Some((a, rows(st) as f32 * ROW));
    } else {
        ui.empty(a, g::LINK, tr("Nothing here yet"), tr("Drag files onto the pill, or choose them"));
    }
}

/// The block that a page about the phone consists of.
fn block(ui: &mut Ui, a: Rect) -> Rect {
    ui.card(a);
    a.inset(20.0, 20.0)
}
fn closed(ui: &mut Ui, a: Rect) {
    let (z, c) = (&ui.st.zone, ui.c);
    let sub = match z.trouble {
        Some(Trouble::NoNetwork) => (tr("This computer is not on any network."), c.warn),
        Some(Trouble::Failed) => (tr("That did not work"), c.warn),
        None => (tr("Files, pictures and messages, both ways. Nothing goes over the internet."), c.dim),
    };
    let (button, act) = if z.opening { (tr("Cancel"), Zoned::Close) } else { (tr("Start"), Zoned::Open) };
    let a = block(ui, a);
    let words = |size, weight, color| TextStyle { size, weight, align: Align::Center, color, wrap: true };
    let h = ui.p.height(sub.0, 12.5, 400, 290.0).min(68.0);
    let mut q = a.center(290.0, 44.0 + 16.0 + 22.0 + 4.0 + h + 20.0 + 36.0);
    ui.p.icon_mid(g::PHONE, q.cut_top(44.0), 36.0, c.dim);
    q.cut_top(16.0);
    ui.p.text(tr("A phone on the same Wi-Fi"), rect(a.x, q.y, a.w, 22.0), TextStyle { wrap: false, ..words(15.0, 600, c.text) });
    q.cut_top(26.0);
    ui.p.text(sub.0, rect(q.x, q.y, q.w, h + 1.0), words(12.5, 400, sub.1));
    q.cut_top(h + 20.0);
    let w = (ui.p.measure(button, 13.0, 600) + 56.0).ceil();
    ui.button(q.center(w, 36.0), None, button, if z.opening { Kind::Normal } else { Kind::Primary }, Act::Zone(act));
}

/// The code on white, whatever the colours of everything else: a camera looks for dark on light.
fn draw_code(ui: &Ui, r: Rect, t: &Talk) {
    ui.p.fill(r, 14.0, Color::WHITE);
    let (n, k) = (t.qr.size, ui.p.scale);
    // Whole pixels, or some of its squares would be wider than others.
    let one = (r.w * k / (n as f32 + 6.0)).floor().max(1.0) / k;
    let snap = |v: f32| (v * k).round() / k;
    let (x, y) = (snap(r.cx() - one * n as f32 / 2.0), snap(r.cy() - one * n as f32 / 2.0));
    let ink = rgb(0x111114);
    for row in 0..n {
        let top = y + row as f32 * one;
        for (start, len) in t.qr.runs(row) {
            ui.p.fill(rect(x + start as f32 * one, top, len as f32 * one, one), 0.0, ink);
        }
        // Between two pixels, for as long as the panel is moving, two rows would show a grey line where they meet.
        for (start, len) in t.qr.joins(row) {
            ui.p.fill(rect(x + start as f32 * one, top + one / 2.0, len as f32 * one, one), 0.0, ink);
        }
    }
}
fn code(ui: &mut Ui, mut a: Rect, t: &Talk) {
    let (st, c) = (ui.st, ui.c);
    if first(st) {
        let small = TextStyle { size: 11.5, weight: 400, align: Align::Center, color: c.faint, wrap: true };
        ui.p.text(tr("If Windows asks whether to let it through the firewall, allow it: the phone cannot get here otherwise."), a.cut_bottom(NOTE), small);
        a.cut_bottom(10.0);
    }
    let mut b = block(ui, a);
    let foot = b.cut_bottom(34.0);
    let wide = |ui: &Ui, s: &str| (ui.p.measure(s, 13.0, 600) + 44.0).ceil();
    let mut row = foot.center(wide(ui, tr("Stop")) + if t.met { 8.0 + wide(ui, tr("Back")) } else { 0.0 }, foot.h);
    if t.met {
        let w = wide(ui, tr("Back"));
        ui.button(row.cut_left(w), None, tr("Back"), Kind::Normal, Act::Zone(Zoned::Code(false)));
        row.cut_left(8.0);
    }
    ui.button(row, None, tr("Stop"), Kind::Normal, Act::Zone(Zoned::Close));
    b.cut_bottom(12.0);

    // The code takes what the words leave, and both together stand in the middle.
    const WORDS: f32 = 12.0 + 22.0 + 19.0 + 10.0 + 18.0 + 26.0;
    let side = (b.h - WORDS).min(300.0).min(b.w);
    let mut b = b.center(b.w, side + WORDS);
    let square = b.cut_top(side).center(side, side);
    draw_code(ui, square, t);
    ui.spot(square, tr("QR code"), 14.0, Act::None).glow = None;
    b.cut_top(12.0);
    ui.center(tr("Scan it with the phone's camera"), b.cut_top(22.0), 14.0, 600, c.text);
    let net = if st.net.wireless && !st.net.name.is_empty() { tr("Same Wi-Fi: {}").replace("{}", &st.net.name) } else { tr("Over the same Wi-Fi").to_string() };
    ui.center(&net, b.cut_top(19.0), 12.0, 400, c.dim);
    b.cut_top(10.0);
    ui.center(tr("Or type in its browser:"), b.cut_top(18.0), 11.5, 400, c.faint);
    let done = st.zone.copied.as_deref() == Some("address");
    let w = ui.p.measure(&t.typed, 14.0, 600).ceil() + 2.0;
    let mut typed = b.center(w + 24.0 + 20.0, 26.0);
    ui.spot(typed, &format!("{}: {}", tr("Copy"), t.typed), 9.0, Act::Zone(Zoned::Copy("address".into(), t.typed.clone())));
    typed.cut_left(12.0);
    ui.text(&t.typed, typed.cut_left(w), 14.0, 600, c.text);
    ui.p.icon(if done { g::CHECK } else { g::COPY }, typed.cut_left(20.0), 12.0, if done { c.good } else { c.dim });
}

fn talk(ui: &mut Ui, mut a: Rect, t: &Talk) {
    let (st, c) = (ui.st, ui.c);
    let mut top = a.cut_top(STATUS);
    a.cut_top(8.0);
    let mut write = a.cut_bottom(WRITE);
    a.cut_bottom(GAP);
    top.cut_left(4.0);
    let (says, dot) = match t.over {
        Some(Ended::Here) => (tr("Sharing is closed").to_string(), c.faint),
        Some(Ended::Idle) => (tr("Closed: nobody was there any more").into(), c.faint),
        Some(Ended::Moved) => (tr("Closed: the network has changed").into(), c.faint),
        None if t.look.phones.is_empty() => (tr("The phone is away").into(), c.faint),
        None => (t.look.phones.join(", "), c.good),
    };
    if t.over.is_none() {
        let w = (ui.p.measure(tr("Stop"), 13.0, 600) + 28.0).ceil();
        ui.button(top.cut_right(w).center(w, 30.0), None, tr("Stop"), Kind::Normal, Act::Zone(Zoned::Close));
        top.cut_right(6.0);
        ui.icon_button(top.cut_right(32.0).center(30.0, 30.0), g::QR, tr("QR code"), Act::Zone(Zoned::Code(true))).tip = Some(tr("QR code").into());
        top.cut_right(8.0);
    }
    ui.p.circle(top.x + 4.0, top.cy(), 4.0, dot);
    top.cut_left(18.0);
    ui.text(&says, top, 13.5, 600, c.text);

    let (_, total) = plan(st, ui.p.shared());
    if t.look.messages.is_empty() {
        ui.empty(a, g::PHONE, tr("You are connected"), tr("Write, drop files here or paste a picture"));
    } else {
        ui.out.body = Some((a, total));
        ui.out.from_end = true;
    }

    if t.over.is_some() {
        let [again, clear] = write.columns(2, 8.0)[..] else { return };
        ui.button(again.center(again.w, 36.0), None, tr("Start again"), Kind::Primary, Act::Zone(Zoned::Open));
        ui.button(clear.center(clear.w, 36.0), None, tr("Clear everything"), Kind::Normal, Act::Zone(Zoned::Clear));
        return;
    }
    ui.icon_button(write.cut_left(38.0).center(36.0, 36.0), g::ATTACH, tr("Choose files"), Act::Zone(Zoned::Pick(Way::Phone))).tip = Some(tr("Choose files").into());
    write.cut_left(6.0);
    let send = write.cut_right(40.0).center(36.0, 36.0);
    write.cut_right(4.0);
    let any = !st.draft(Field::Talk).trim().is_empty();
    ui.p.circle(send.cx(), send.cy(), 18.0, if any { c.accent } else { c.track });
    ui.p.icon_mid(g::SEND, send, 14.0, if any { c.on_accent } else { c.faint });
    ui.spot(send, tr("Send"), 18.0, Act::Submit(Field::Talk));
    ui.field(write, Field::Talk, tr("Message or link"), None, 13.0);
}

/// Where a message goes in the talk.
struct Line<'a> {
    m: &'a Message,
    y: f32,
    size: (f32, f32),
    /// The time above it, after a while without a word.
    time: bool,
}
fn cut(text: &str) -> String {
    match text.char_indices().nth(LONG) {
        Some((i, _)) => format!("{}…", text[..i].trim_end()),
        None => text.into(),
    }
}
/// Whether there is a picture to show, not only a name.
fn shown(m: &Message) -> bool {
    m.kind == share::Kind::Picture && !m.path.is_empty() && !matches!(m.stage, At::Coming | At::Lost | At::Refused)
}
/// Whether somebody still has to say that it may stay.
fn asks(m: &Message) -> bool {
    !m.ours && (m.stage == At::Waiting || shown(m) && m.stage == At::Here)
}
fn plan<'a>(st: &'a State, sh: &Shared) -> (Vec<Line<'a>>, f32) {
    let Some(t) = &st.zone.talk else { return (vec![], 0.0) };
    let mut sizes = t.sizes.borrow_mut();
    let (mut y, mut last, mut v) = (0.0, None, vec![]);
    for m in &t.look.messages[t.look.messages.len().saturating_sub(MOST)..] {
        let mut size = match m.kind {
            share::Kind::Text | share::Kind::Link => *sizes.entry(m.id.clone()).or_insert_with(|| {
                let (w, h) = sh.measure(&cut(&m.text), 13.0, 400, Some(WORDS - SIDE * 2.0));
                (w.ceil().min(WORDS - SIDE * 2.0) + SIDE * 2.0 + 1.0, h.ceil() + 16.0)
            }),
            _ if shown(m) => PICTURE,
            _ => FILE,
        };
        if asks(m) {
            size.1 += CHOICE;
        }
        let time = last.is_none_or(|l: i64| (m.at - l).rem_euclid(24 * 60) >= 5);
        last = Some(m.at);
        y += if time { TIME } else { 0.0 };
        v.push(Line { m, y, size, time });
        y += size.1 + BETWEEN;
    }
    (v, y)
}

pub fn body(ui: &mut Ui) {
    match page(ui.st) {
        "talk" => messages(ui),
        "link" => list(ui),
        _ => {}
    }
}
fn list(ui: &mut Ui) {
    let st = ui.st;
    let mut a = ui.p.area();
    for u in &st.zone.uploads {
        going(ui, a.cut_top(ROW), u);
    }
    for s in &st.zone.links {
        made(ui, a.cut_top(ROW), s);
    }
}
fn bar(p: &Painter, r: Rect, v: f32, col: Color, track: Color) {
    p.fill(r, r.h / 2.0, track);
    if v > 0.0 {
        p.fill(rect(r.x, r.y, (r.w * v).max(r.h), r.h), r.h / 2.0, col);
    }
}
/// How far something is, in words: how much, how fast, how long.
fn progress(u: &Upload) -> String {
    let mut v = vec![percent(u.part())];
    if u.pace > 1.0 {
        v.push(speed(u.pace));
    }
    v.extend(u.left().filter(|s| *s >= 60).map(rough));
    v.join(" · ")
}
/// A length of time as one number.
fn rough(secs: i64) -> String {
    match secs {
        ..3600 => format!("{} {}", (secs + 30) / 60, tr("min")),
        3600..172_800 => format!("{} {}", secs / 3600, tr("h")),
        _ => plural(secs as u64 / 86_400, "day", "days"),
    }
}
fn going(ui: &mut Ui, mut r: Rect, u: &Upload) {
    let c = ui.c;
    r.cut_left(6.0);
    let mark = r.cut_left(26.0);
    ui.p.icon_mid(g::UPLOAD, rect(mark.x, r.y + 8.0, mark.w, 26.0), 16.0, c.dim);
    r.cut_left(12.0);
    let (says, col) = match u.stage {
        Stage::Queued => (tr("Waiting its turn").to_string(), c.dim),
        Stage::Packing => (format!("{} · {}", tr("Preparing"), percent(u.part())), c.dim),
        Stage::Going => (progress(u), c.dim),
        Stage::Waiting => (tr("Waiting for the network").into(), c.warn),
        Stage::Failed(why) => (why.into(), c.bad),
    };
    ui.icon_button(r.cut_right(34.0).center(30.0, 30.0), g::CLOSE, tr("Cancel"), Act::Zone(Zoned::Cancel(u.id)));
    if matches!(u.stage, Stage::Failed(_)) {
        ui.icon_button(r.cut_right(34.0).center(30.0, 30.0), g::REFRESH, tr("Try again"), Act::Zone(Zoned::Again(u.id))).tip = Some(tr("Try again").into());
    }
    r.cut_right(8.0);
    ui.text(&u.name, rect(r.x, r.y + 7.0, r.w, 19.0), 13.0, 600, c.text);
    ui.text(&says, rect(r.x, r.y + 25.0, r.w, 17.0), 11.5, 400, col);
    if !matches!(u.stage, Stage::Failed(_)) {
        let part = if matches!(u.stage, Stage::Going | Stage::Packing) { u.part() } else { 0.0 };
        bar(ui.p, rect(r.x, r.y + 46.0, r.w, 4.0), part, if u.stage == Stage::Packing { c.dim } else { c.accent }, c.track);
    }
}
fn made(ui: &mut Ui, r: Rect, s: &Sent) {
    let (st, c) = (ui.st, ui.c);
    let done = st.zone.copied.as_deref() == Some(&s.link);
    let copy = Act::Zone(Zoned::Copy(s.link.clone(), s.link.clone()));
    ui.spot(rect(r.x, r.y + 2.0, r.w, r.h - 4.0), &format!("{}: {}", tr("Copy the link"), s.name), 12.0, copy.clone());
    let mut r = r;
    r.cut_left(6.0);
    let mark = r.cut_left(26.0);
    ui.p.icon_mid(g::LINK, mark, 16.0, c.dim);
    r.cut_left(12.0);
    ui.icon_button(r.cut_right(34.0).center(30.0, 30.0), g::CLOSE, tr("Remove from the list"), Act::Zone(Zoned::Forget(s.link.clone()))).tip = Some(tr("Remove from the list").into());
    let b = r.cut_right(34.0).center(30.0, 30.0);
    ui.sign(if done { g::CHECK } else { g::COPY }, b, 15.0, if done { c.good } else { c.dim });
    ui.spot(b, tr("Copy the link"), 15.0, copy).tip = Some(tr("Copy the link").into());
    r.cut_right(8.0);
    let left = rough((s.ends - utc(st)).max(60));
    ui.text(&s.name, rect(r.x, r.cy() - 19.0, r.w, 19.0), 13.0, 600, c.text);
    ui.text(&format!("{} · {}", bytes(s.size), tr("{} left").replace("{}", &left)), rect(r.x, r.cy() + 1.0, r.w, 17.0), 11.5, 400, c.dim);
}

fn messages(ui: &mut Ui) {
    ui.out.from_end = true;
    let (st, c) = (ui.st, ui.c);
    let area = ui.p.area();
    let sh = ui.p.shared();
    let (lines, _) = plan(st, sh);
    for l in lines {
        if l.time {
            ui.center(&st.clock(l.m.at), rect(area.x, area.y + l.y - TIME, area.w, TIME - 6.0), 11.0, 400, c.faint);
        }
        let (w, h) = l.size;
        // Room at the right for the mark of how far the list is.
        let x = if l.m.ours { area.right() - 6.0 - w } else { area.x };
        message(ui, rect(x, area.y + l.y, w, h), l.m);
    }
}
fn message(ui: &mut Ui, mut r: Rect, m: &Message) {
    let (st, c) = (ui.st, ui.c);
    // Neutral on both sides: which one it is on says whose it is.
    let ground = if m.ours { c.track } else { c.card };
    let done = st.zone.copied.as_deref() == Some(&m.id);
    let copy = |what: &str| Act::Zone(Zoned::Copy(m.id.clone(), what.into()));
    let decide = |keep| Act::Zone(Zoned::Decide(m.id.clone(), keep));
    let beside = |r: Rect| rect(if m.ours { r.x - 34.0 } else { r.right() + 4.0 }, r.cy() - 15.0, 30.0, 30.0);
    match m.kind {
        share::Kind::Text | share::Kind::Link => {
            ui.p.fill(r, 17.0, ground);
            let link = share::link(&m.text).filter(|_| m.kind == share::Kind::Link);
            let style = TextStyle { size: 13.0, weight: 400, align: Align::Left, color: if link.is_some() { c.accent } else { c.text }, wrap: true };
            if ui.p.sees(r) {
                ui.p.text(&cut(&m.text), rect(r.x + SIDE, r.y + 8.0, r.w - SIDE * 2.0 + 1.0, r.h - 15.0), style);
            }
            match link {
                Some(l) => {
                    ui.spot(r, &format!("{}: {}", tr("Open link"), m.text), 17.0, Act::Url(l.into()));
                    let b = beside(r);
                    ui.sign(if done { g::CHECK } else { g::COPY }, b, 14.0, if done { c.good } else { c.dim });
                    ui.spot(b, tr("Copy the link"), 15.0, copy(&m.text));
                }
                None => {
                    ui.spot(r, &format!("{}: {}", tr("Copy"), m.text), 17.0, copy(&m.text));
                    if done {
                        ui.sign(g::CHECK, beside(r), 14.0, c.good);
                    }
                }
            }
        }
        share::Kind::Picture if shown(m) => {
            ui.p.fill(r, 17.0, ground);
            let pic = r.cut_top(PICTURE.1);
            if ui.p.sees(pic) {
                if let Some(b) = st.icon(&format!("{}{}", crate::icons::SENT, m.path)) {
                    ui.p.image(&b, pic, 17.0, 1.0);
                }
            }
            ui.spot(pic, &format!("{}: {}", tr("Open"), m.text), 17.0, Act::Url(m.path.clone()));
            if asks(m) {
                ui.button(r.inset(5.0, 5.0), None, tr("Keep"), Kind::Quiet, decide(true));
            } else if m.stage == At::Kept {
                ui.icon_button(beside(pic), g::FOLDER, tr("Show in folder"), Act::Reveal(m.path.clone())).tip = Some(tr("Show in folder").into());
            }
        }
        _ => {
            ui.p.fill(r, 17.0, ground);
            let mut a = r.cut_top(FILE.1).inset(12.0, 0.0);
            let there = !m.path.is_empty() && (m.ours || m.stage == At::Kept);
            if there {
                ui.spot(rect(a.x - 12.0, a.y, a.w + 24.0, a.h), &format!("{}: {}", tr("Show in folder"), m.text), 17.0, Act::Reveal(m.path.clone()));
            }
            let mark = a.cut_left(30.0).center(30.0, 30.0);
            if there {
                ui.picture(&IconRef::File(m.path.clone()), mark);
            } else {
                ui.p.icon_mid(if m.kind == share::Kind::Picture { g::PICTURE } else { g::FILE }, mark, 20.0, c.dim);
            }
            a.cut_left(12.0);
            if m.stage == At::Coming {
                ui.icon_button(a.cut_right(26.0).center(28.0, 28.0), g::CLOSE, tr("Refuse"), decide(false));
                a.cut_right(6.0);
            }
            let size = if m.folder { tr("Folder").to_string() } else { bytes(m.size) };
            let (says, col) = match m.stage {
                At::Refused => (tr("Refused").to_string(), c.dim),
                At::Lost => (tr("Interrupted").into(), c.bad),
                At::Kept => (format!("{} · {size}", tr("In Downloads")), c.dim),
                _ if m.part().is_some() => (format!("{} · {size}", percent(m.part().unwrap_or(0.0))), c.dim),
                _ if m.ours && m.done > 0 => (format!("{size} · {}", tr("Received")), c.dim),
                _ => (size, c.dim),
            };
            let part = m.part().filter(|_| !matches!(m.stage, At::Refused | At::Lost));
            let y = a.cy() - if part.is_some() { 22.0 } else { 18.0 };
            ui.text(&m.text, rect(a.x, y, a.w, 19.0), 13.0, 600, c.text);
            ui.text(&says, rect(a.x, y + 18.0, a.w, 17.0), 11.5, 400, col);
            if let Some(v) = part {
                bar(ui.p, rect(a.x, y + 39.0, a.w, 4.0), v, c.accent, c.track);
            }
            if asks(m) {
                let b = rect(r.x + 10.0, r.y, r.w - 20.0, r.h - 10.0).columns(2, 8.0);
                ui.button(b[0], None, tr("Keep"), Kind::Primary, decide(true));
                ui.button(b[1], None, tr("Refuse"), Kind::Normal, decide(false));
            }
        }
    }
}

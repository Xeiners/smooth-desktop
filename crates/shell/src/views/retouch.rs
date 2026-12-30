//! Something that was copied, to be changed before it is pasted: a picture under a pencil, or a text to write in. It takes the
//! place of the list and is as large.
use crate::icons::{BIG, FULL};
use crate::state::*;
use crate::ui::*;
use smooth_compose::easel::Canvas;
use smooth_core::color::rgb;
use smooth_core::edit::LONGEST_PAGE;
use smooth_core::i18n::{plural, tr};
use smooth_core::stash::{StashItem, StashKind};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const BAR: f32 = 40.0;
const FOOT: f32 = 20.0;
/// The letters of a text, and how far it stays off the edges of its card.
const LETTERS: f32 = 14.0;
const EDGE: f32 = 16.0;
/// How far Page Up and Page Down go.
pub const PAGE: f32 = 360.0;
/// The colours of the pencil: seen on light and on dark pictures.
pub const INKS: [u32; 5] = [0xff453a, 0xffd60a, 0x32d74b, 0x0a84ff, 0xffffff];

/// Can this be changed here? A text that is as long as a book is left to other programs.
pub fn able(i: &StashItem) -> bool {
    match &i.kind {
        StashKind::Text(t) => t.len() <= LONGEST_PAGE || t.chars().count() <= LONGEST_PAGE,
        StashKind::Image(_) => true,
        _ => false,
    }
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(t) = &st.touch else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let foot = a.cut_bottom(FOOT);
    a.cut_bottom(12.0);
    let mut bar = a.cut_bottom(BAR);
    a.cut_bottom(12.0);

    let back = tr("Cancel");
    ui.icon_button(bar.cut_left(BAR).center(36.0, 36.0), g::BACK, back, Act::Retouch(Touching::Back)).tip = Some(back.into());
    bar.cut_left(8.0);
    let done = |then| Act::Retouch(Touching::Done(then));
    let w = (ui.p.measure(tr("Paste"), 13.0, 600).ceil() + 56.0).max(150.0);
    ui.button(bar.cut_right(w), None, tr("Paste"), Kind::Primary, done(Then::Paste));
    bar.cut_right(8.0);
    let mut last = vec![(g::COPY, tr("Only copy"), Then::Copy)];
    if t.sketch().is_some() {
        last.push((g::SAVE, tr("Save in Pictures"), Then::Save));
    }
    for (glyph, label, then) in last {
        ui.icon_button(bar.cut_right(BAR).center(36.0, 36.0), glyph, label, done(then)).tip = Some(label.into());
    }

    match &t.of {
        Touched::Text { written, steps, .. } => {
            step(ui, bar.cut_left(BAR), g::UNDO, tr("Undo"), Touching::Undo, steps.can_undo());
            step(ui, bar.cut_left(BAR), g::REDO, tr("Redo"), Touching::Redo, steps.can_redo());
            let empty = Default::default();
            let text = st.drafts.get(&Field::Touch).unwrap_or(&empty);
            let mut w = written.borrow_mut();
            w.set(ui.p.shared(), &text.display_text(), LETTERS, a.w - 2.0 * EDGE);
            ui.card(a);
            ui.out.body = Some((a, (w.height() + 2.0 * EDGE).max(a.h)));
            let n = plural(super::clips::letters(&text.text) as u64, "character", "characters");
            keys(ui, foot, &[("Ctrl + Enter", tr("Paste")), ("Ctrl + C", tr("Only copy")), ("Ctrl + Z", tr("Undo")), ("Esc", back)], &n);
        }
        Touched::Picture { path, size, sketch, tool, ink } => {
            for (x, glyph, label) in [(Tool::Pencil, g::EDIT, tr("Pencil")), (Tool::Crop, g::CROP, tr("Crop"))] {
                let on = x == *tool;
                let r = bar.cut_left(BAR).center(36.0, 36.0);
                if on {
                    ui.p.fill(r, 12.0, c.track);
                }
                ui.sign(glyph, r, 15.0, if on { c.text } else { c.dim });
                let s = ui.spot(r, label, 12.0, Act::Retouch(Touching::Tool(x)));
                (s.role, s.tip) = (Role::Radio(on), Some(label.into()));
            }
            bar.cut_left(6.0);
            for (i, hex) in INKS.iter().enumerate() {
                let r = bar.cut_left(28.0).center(28.0, 28.0);
                let on = i == *ink && *tool == Tool::Pencil;
                let col = rgb(*hex);
                ui.p.circle(r.cx(), r.cy(), if on { 7.0 } else { 8.0 }, col);
                ui.p.stroke(r.center(16.0, 16.0), 8.0, 1.0, c.line);
                if on {
                    ui.p.stroke(r.center(22.0, 22.0), 11.0, 2.0, c.text);
                }
                let s = ui.spot(r, &format!("{} {}", tr("Colour"), i + 1), 14.0, Act::Retouch(Touching::Ink(i)));
                (s.role, s.glow) = (Role::Radio(on), None);
            }
            bar.cut_left(6.0);
            step(ui, bar.cut_left(BAR), g::TURN, tr("Rotate"), Touching::Turn, true);
            step(ui, bar.cut_left(BAR), g::MIRROR, tr("Mirror"), Touching::Mirror, true);
            step(ui, bar.cut_left(BAR), g::UNDO, tr("Undo"), Touching::Undo, sketch.can_undo());

            ui.p.fill(a, 16.0, c.well);
            let room = a.inset(12.0, 12.0);
            // A smaller one stands in until all of it is there.
            match [FULL, BIG, "preview:"].iter().find_map(|k| st.icon(&format!("{k}{path}"))) {
                Some(picture) => ui.out.easel = Some(Canvas { at: room, picture, size: *size, sketch: sketch.clone(), rim: c.line }),
                None => ui.p.icon(g::PICTURE, room, 34.0, c.faint),
            }
            let s = ui.spot(a, tr("Picture"), 16.0, Act::Sketch);
            (s.role, s.glow) = (Role::Text, None);
            let (w, h) = sketch.view.size();
            keys(ui, foot, &[("Enter", tr("Paste")), ("Ctrl + Enter", tr("Only copy")), ("Ctrl + S", tr("Save")), ("Ctrl + Z", tr("Undo")), ("Esc", back)], &format!("{w} × {h}"));
        }
    }
}
/// A button for one step. Where there is nothing to do it cannot be pressed.
fn step(ui: &mut Ui, r: Rect, glyph: char, label: &str, to: Touching, able: bool) {
    let r = r.center(36.0, 36.0);
    if able {
        ui.icon_button(r, glyph, label, Act::Retouch(to)).tip = Some(label.into());
    } else {
        ui.sign(glyph, r, 15.0, ui.c.faint.alpha(ui.c.faint.a * 0.6));
    }
}
fn keys(ui: &mut Ui, mut foot: Rect, list: &[(&str, &str)], says: &str) {
    let c = ui.c;
    let w = ui.p.measure(says, 11.5, 400) + 4.0;
    ui.right(says, foot.cut_right(w), 11.5, 400, c.faint);
    for (key, what) in list {
        let k = foot.cut_left(ui.key_width(key, 11.0) + 12.0);
        ui.p.fill(k, 6.0, c.track);
        ui.key(key, k, 11.0);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
}

/// The text itself.
pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let Some(Touch { of: Touched::Text { written, .. }, .. }) = &st.touch else { return };
    let Some(t) = st.drafts.get(&Field::Touch) else { return };
    let all = ui.p.area();
    let on = st.field == Some(Field::Touch);
    let s = ui.spot(all, tr("Text"), 0.0, Act::Field(Field::Touch));
    (s.role, s.glow) = (Role::Field, None);
    let (x, y) = (all.x + EDGE, all.y + EDGE);
    ui.out.edits.push((Field::Touch, rect(x, y, all.w - 2.0 * EDGE, all.h - 2.0 * EDGE), LETTERS));
    let w = written.borrow();
    let preedit = t.preedit_range().filter(|_| on);
    let (from, to) = t.selection();
    if preedit.is_none() && from != to {
        for m in w.marks(from, to) {
            ui.p.fill(m.offset(x, y), 3.0, c.accent.alpha(0.35));
        }
    }
    if t.display_text().is_empty() {
        ui.text(tr("Text"), rect(x, y, 200.0, LETTERS * 1.4), LETTERS, 400, c.faint);
    }
    ui.p.written(&w, (x, y), c.text);
    if let Some((from, to)) = preedit {
        for m in w.marks(from, to) {
            ui.p.fill(rect(m.x + x, m.bottom() + y - 1.5, m.w, 1.5), 0.75, c.accent.alpha(0.85));
        }
    }
    if on {
        ui.out.caret = Some(w.caret(t.display_caret()).offset(x, y));
    }
}

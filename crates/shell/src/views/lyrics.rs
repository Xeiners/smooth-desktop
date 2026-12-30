//! The two lines of lyrics, in the pill or in a small island of their own, and all of them beside the home panel.
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::Color;
use smooth_core::config::Fit;
use smooth_core::lyrics::Lyrics;
use smooth_core::{rect, Rect};
use std::rc::Rc;
use std::sync::Arc;

/// The least height of the island: that of the pill.
const LEAST: f32 = super::bar::PILL_H;
/// Around the cover, and between it and the words.
const PAD: f32 = 8.0;
const GAP: f32 = 10.0;

/// How much of the pill the lines take. It does not depend on what they say: the icons next to the pill stay where they are.
pub fn room(st: &State, ctx: Ctx) -> f32 {
    st.cfg.bar.lyrics_pill.width.min(ctx.w * 0.32).round()
}

/// The size of the letters of the second line, and the height of both.
fn rows(size: f32) -> (f32, [f32; 2]) {
    let next = (size * 0.885 * 2.0).round() / 2.0;
    (next, [size, next].map(|s| (s * 1.4).round()))
}

/// Two lines in the middle of `r`, with letters of that size.
pub fn verse(ui: &mut Ui, r: Rect, size: f32) {
    let style = |size, weight, color| Ui::style(size, weight, color, Align::Left);
    let (next, [a, b]) = rows(size);
    let y = r.y + ((r.h - (a + b - 1.0)) / 2.0).floor();
    let at = [rect(r.x, y, r.w, a), rect(r.x, y + a - 1.0, r.w, b)];
    ui.out.verse = Some((at, [style(size, 600, ui.c.text), style(next, 400, ui.c.dim)], ui.st.said()));
}

/// The island grows with its letters, but not with what the lines say.
pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let Fit { size, width } = st.cfg.bar.lyrics_floating;
    let (_, [a, b]) = rows(size);
    (width.min(ctx.w - 24.0), (a + b + 12.0).max(LEAST))
}

pub fn draw(ui: &mut Ui) {
    let a = ui.p.area();
    let Some(t) = &ui.st.track else { return };
    let cover = a.h - 2.0 * PAD;
    ui.cover(rect(PAD, PAD, cover, cover));
    let x = PAD + cover + GAP;
    verse(ui, rect(x, 0.0, a.w - x - 20.0, a.h), ui.st.cfg.bar.lyrics_floating.size);
    let s = ui.spot(a, &[t.title.as_str(), t.artist.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", "), a.h / 2.0, Act::OpenPlayer);
    s.alt = Act::Open(What::Menu(Menu::Lyrics));
    // Like a pill of the bar, it does not turn grey under the pointer.
    s.glow = None;
}

// All the words, beside the home panel.

/// How large the glass for them is, if the screen and the panel allow it.
pub const WORDS: (f32, f32) = (320.0, 340.0);
const LETTERS: f32 = 17.0;
/// From the edge of the glass to the highlight of a line, and from there to its words.
const SIDE: f32 = 10.0;
const WITHIN: (f32, f32) = (12.0, 5.0);
const APART: f32 = 4.0;
/// Where nobody sings for a while there are three dots, so high.
const DOTS: f32 = 14.0;
/// Above the first line and below the last.
const ENDS: f32 = 14.0;

/// Where the lines are, one below the other. Measured once for a song, as it is asked for again and again.
pub struct Sheet {
    of: Arc<Lyrics>,
    wide: f32,
    rows: Vec<Rect>,
    high: f32,
}
fn sheet(st: &State, sh: &Shared, wide: f32) -> Option<Rc<Sheet>> {
    let of = st.lyrics.as_ref()?;
    let mut kept = st.sheet.borrow_mut();
    if let Some(s) = kept.as_ref().filter(|s| Arc::ptr_eq(&s.of, of) && s.wide == wide) {
        return Some(s.clone());
    }
    let mut y = ENDS;
    let row = |text: &str| {
        let words = wide - 2.0 * (SIDE + WITHIN.0);
        let h = if text.is_empty() { DOTS } else { sh.measure(text, LETTERS, 600, Some(words)).1.ceil() } + 2.0 * WITHIN.1;
        y += h + APART;
        rect(SIDE, y - h - APART, wide - 2.0 * SIDE, h)
    };
    let rows = of.lines().iter().map(|l| l.text.as_str()).map(row).collect();
    let s = Rc::new(Sheet { of: of.clone(), wide, rows, high: y - APART + ENDS });
    *kept = Some(s.clone());
    Some(s)
}
/// All lines are equally bold, so that the bright one covers the one it belongs to exactly.
fn line(p: &Painter, text: &str, r: Rect, color: Color) {
    let r = r.inset(WITHIN.0, WITHIN.1);
    if text.is_empty() {
        for i in 0..3 {
            p.circle(r.x + 3.0 + i as f32 * 11.0, r.cy(), 2.5, color);
        }
    } else {
        p.text(text, rect(r.x, r.y, r.w, r.h + 1.0), TextStyle { size: LETTERS, weight: 600, align: Align::Left, color, wrap: true });
    }
}
pub fn words(ui: &mut Ui) {
    let a = ui.p.area();
    ui.out.body = sheet(ui.st, ui.p.shared(), a.w).map(|s| (a, s.high));
}
pub fn words_body(ui: &mut Ui) {
    let (st, wide) = (ui.st, ui.p.area().w);
    let Some(s) = sheet(st, ui.p.shared(), wide) else { return };
    let seek = st.track.as_ref().is_some_and(|t| t.can_seek);
    for (i, (l, r)) in s.of.lines().iter().zip(&s.rows).enumerate() {
        if ui.p.sees(*r) {
            line(ui.p, &l.text, *r, ui.c.faint);
        }
        if !l.text.is_empty() {
            let p = ui.spot(*r, &l.text, 12.0, if seek { Act::Line(i) } else { Act::None });
            if !seek {
                (p.role, p.glow) = (Role::Text, None);
            }
        }
    }
}
/// The line that is sung, and where it is among the others.
pub fn sung(st: &State, sh: &Shared, wide: f32) -> Option<(usize, Rect)> {
    let i = st.line?;
    Some((i, *sheet(st, sh, wide)?.rows.get(i)?))
}
/// The same line once more, bright.
pub fn bright(p: &Painter, st: &State, i: usize) {
    if let Some(l) = st.lyrics.as_ref().and_then(|w| w.lines().get(i)) {
        line(p, &l.text, p.area(), st.pal.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Lyrics;
    #[test]
    fn every_size_fits_into_its_glass() {
        let [least, most] = Fit::limits(Lyrics::Pill);
        for size in least.size as i32..=most.size as i32 {
            let (_, [a, b]) = rows(size as f32);
            assert!(a + b <= super::super::bar::PILL_H - 3.0, "{size}: {a} and {b}");
        }
        // What it looked like before there was a choice.
        assert_eq!(rows(13.0), (11.5, [18.0, 16.0]));
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        let ctx = |w| Ctx { apps: 0, monitor: 0, w, h: 1080.0 };
        assert_eq!(super::size(&st, ctx(1920.0)), (396.0, 46.0));
        st.cfg.bar.lyrics_floating = Fit::limits(Lyrics::Floating)[1];
        assert_eq!(super::size(&st, ctx(1920.0)), (900.0, 80.0));
        assert_eq!(super::size(&st, ctx(800.0)).0, 776.0, "never wider than the screen");
        st.cfg.bar.lyrics_pill.width = 480.0;
        assert_eq!((room(&st, ctx(1920.0)), room(&st, ctx(1280.0))), (480.0, 410.0));
    }
}

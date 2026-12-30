//! A text of many lines that somebody writes in: where each letter is, which one is at a point, and how high all of it gets.
//! Every paragraph is laid out by itself, and only again when it has changed. Positions count characters.
use crate::painter::Shared;
use smooth_shapes::{rect, Rect};
use std::collections::HashMap;
use windows::core::BOOL;
use windows::Win32::Graphics::DirectWrite::*;

pub(crate) struct Part {
    text: String,
    /// The number of its first character, and how many it has.
    from: usize,
    len: usize,
    pub(crate) y: f32,
    pub(crate) h: f32,
    pub(crate) layout: IDWriteTextLayout,
}
impl Part {
    fn units(&self, n: usize) -> u32 {
        self.text.chars().take(n).map(char::len_utf16).sum::<usize>() as u32
    }
    fn chars(&self, units: u32) -> usize {
        let mut n = 0;
        self.text.chars().take_while(|c| (n += c.len_utf16() as u32, n <= units).1).count()
    }
    /// The left end of a character and its line: across, down, how high.
    fn point(&self, n: usize) -> (f32, f32, f32) {
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        match unsafe { self.layout.HitTestTextPosition(self.units(n), false, &mut x, &mut y, &mut m) } {
            Ok(()) => (x, y, m.height),
            Err(_) => (0.0, 0.0, self.h),
        }
    }
    fn at(&self, x: f32, y: f32) -> usize {
        let (mut trail, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        if unsafe { self.layout.HitTestPoint(x, y, &mut trail, &mut inside, &mut m) }.is_err() {
            return 0;
        }
        self.chars(m.textPosition + if trail.as_bool() { m.length } else { 0 }).min(self.len)
    }
}

#[derive(Default)]
pub struct Written {
    size: f32,
    width: f32,
    pub(crate) parts: Vec<Part>,
    height: f32,
}
impl Written {
    /// Bring it up to date. Costs next to nothing when little has changed.
    pub fn set(&mut self, sh: &Shared, text: &str, size: f32, width: f32) {
        let same = (self.size, self.width) == (size, width);
        if same && self.parts.iter().map(|p| p.text.as_str()).eq(text.split('\n')) {
            return;
        }
        let mut known: HashMap<String, Vec<IDWriteTextLayout>> = HashMap::new();
        for p in std::mem::take(&mut self.parts).into_iter().filter(|_| same) {
            known.entry(p.text).or_default().push(p.layout);
        }
        (self.size, self.width) = (size, width);
        let (mut y, mut from) = (0.0, 0);
        for line in text.split('\n') {
            let made = known.get_mut(line).and_then(Vec::pop).or_else(|| sh.layout(line, size, 400, Some(width)).ok());
            let Some(layout) = made else { continue };
            let mut m = DWRITE_TEXT_METRICS::default();
            let h = unsafe { layout.GetMetrics(&mut m) }.map_or(size * 1.4, |_| m.height);
            let len = line.chars().count();
            self.parts.push(Part { text: line.into(), from, len, y, h, layout });
            y += h;
            from += len + 1;
        }
        self.height = y;
    }
    pub fn height(&self) -> f32 {
        self.height
    }
    fn part(&self, at: usize) -> Option<&Part> {
        self.parts.iter().rev().find(|p| p.from <= at)
    }
    /// Where the caret stands before a character.
    pub fn caret(&self, at: usize) -> Rect {
        let Some(p) = self.part(at) else { return rect(0.0, 0.0, 1.6, self.size * 1.4) };
        let (x, y, h) = p.point((at - p.from).min(p.len));
        rect(x, p.y + y, 1.6, h)
    }
    /// The character that is nearest to a point.
    pub fn at(&self, x: f32, y: f32) -> usize {
        let Some(p) = self.parts.iter().find(|p| y < p.y + p.h).or(self.parts.last()) else { return 0 };
        let y = (y - p.y).clamp(0.0, (p.h - 0.5).max(0.0));
        let n = p.at(x, y);
        // Where a line is broken, the place after its end is the beginning of the next one. Nobody pointed there.
        p.from + if n > 0 && p.point(n).1 > y { n - 1 } else { n }
    }
    /// The line a character is on, as one sees it: its first character, and the last place on it.
    pub fn line(&self, at: usize) -> (usize, usize) {
        let c = self.caret(at);
        let end = self.at(1e6, c.cy());
        (self.at(-1.0, c.cy()), end.max(at))
    }
    /// What lies behind the characters from `a` to `b`.
    pub fn marks(&self, a: usize, b: usize) -> Vec<Rect> {
        let mut out = vec![];
        for p in self.parts.iter().filter(|p| a < b && p.from <= b && p.from + p.len >= a) {
            let (from, to) = (a.saturating_sub(p.from).min(p.len), (b - p.from).min(p.len));
            let (start, n) = (p.units(from), p.units(to) - p.units(from));
            let mut found = 0;
            let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); 16];
            for _ in 0..2 {
                let ok = unsafe { p.layout.HitTestTextRange(start, n, 0.0, p.y, Some(&mut m), &mut found) }.is_ok();
                if ok || found as usize <= m.len() {
                    break;
                }
                m.resize(found as usize, Default::default());
            }
            out.extend(m.iter().take(if n > 0 { found as usize } else { 0 }).map(|m| rect(m.left, m.top, m.width, m.height)));
            // The end of the line is chosen too, and has to show that.
            if b > p.from + p.len {
                let (x, y, h) = p.point(p.len);
                out.push(rect(x, p.y + y, self.size * 0.4, h));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Gfx;
    fn written(text: &str, width: f32) -> Written {
        let mut w = Written::default();
        w.set(&Gfx::fonts().unwrap(), text, 13.0, width);
        w
    }
    #[test]
    fn every_letter_is_found_where_it_is() {
        let text = "One\n\nZażółć 😀 gęślą jaźń and much more than fits into a line of this width\nlast\n";
        let w = written(text, 160.0);
        assert_eq!(w.parts.len(), 5);
        for i in 0..=text.chars().count() {
            let c = w.caret(i);
            let back = w.at(c.x + 0.1, c.cy());
            // Where a line is broken, one place is at the end of a line and at the beginning of the next.
            assert!(back == i || (w.caret(back).y, w.caret(back).x) == (c.y, c.x), "{i} {back}");
            assert!(c.bottom() <= w.height() + 0.5 && c.x <= 160.5, "{i} {c:?}");
        }
        assert_eq!((w.at(-5.0, -5.0), w.at(9e3, 9e3)), (0, text.chars().count()));
        assert_eq!((w.line(1), w.line(4)), ((0, 3), (4, 4)));
        let (from, to) = w.line(30);
        assert!(from > 5 && to < 60 && from <= 30 && 30 <= to, "{from} {to}");
    }
    #[test]
    fn what_is_chosen_is_marked() {
        let w = written("One\n\nTwo", 160.0);
        assert!(w.marks(2, 2).is_empty());
        let m = w.marks(1, 3);
        assert_eq!((m.len(), m[0].x), (1, w.caret(1).x));
        // Over an empty line: something shows there as well.
        let m = w.marks(0, 6);
        assert!(m.len() == 4 && m.iter().all(|m| m.w > 3.0), "{m:?}");
        assert_eq!(w.marks(5, 8).len(), 1);
    }
    #[test]
    fn only_what_changed_is_made_again() {
        let sh = Gfx::fonts().unwrap();
        let mut w = Written::default();
        w.set(&sh, "a\nb\nc", 13.0, 100.0);
        let old: Vec<_> = w.parts.iter().map(|p| p.layout.clone()).collect();
        w.set(&sh, "a\nnew\nb\nc", 13.0, 100.0);
        assert_eq!([&w.parts[0].layout, &w.parts[2].layout, &w.parts[3].layout], [&old[0], &old[1], &old[2]]);
        assert!(w.parts[3].y > w.parts[2].y && w.parts[3].from == 8);
        w.set(&sh, "a", 13.0, 50.0);
        assert!(w.parts.len() == 1 && w.parts[0].layout != old[0], "another width breaks other lines");
    }
}

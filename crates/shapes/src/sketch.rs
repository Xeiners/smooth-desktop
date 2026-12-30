//! A picture that is being retouched: what is drawn on it, which part of it is left, and which way round it is. The picture itself
//! never changes, so every step can be taken back; its pixels are touched once, when it is finished.
use crate::color::Color;
use crate::geom::{rect, Rect};

/// How one looks at the picture: a part of it, mirrored or not, then turned by so many quarters to the right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// In whole pixels: left, top, width, height.
    pub cut: [u32; 4],
    pub mirror: bool,
    pub turns: u8,
}
impl View {
    pub fn of(w: u32, h: u32) -> View {
        View { cut: [0, 0, w, h], mirror: false, turns: 0 }
    }
    /// How large it is as it is seen.
    pub fn size(&self) -> (u32, u32) {
        let [_, _, w, h] = self.cut;
        if self.turns.is_multiple_of(2) {
            (w, h)
        } else {
            (h, w)
        }
    }
    /// Where a point of the picture is seen.
    pub fn to(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let [l, t, w, h] = self.cut.map(|v| v as f32);
        let (x, y) = (x - l, y - t);
        let x = if self.mirror { w - x } else { x };
        match self.turns % 4 {
            0 => (x, y),
            1 => (h - y, x),
            2 => (w - x, h - y),
            _ => (y, w - x),
        }
    }
    /// Which point of the picture is seen there.
    pub fn from(&self, (u, v): (f32, f32)) -> (f32, f32) {
        let [l, t, w, h] = self.cut.map(|v| v as f32);
        let (x, y) = match self.turns % 4 {
            0 => (u, v),
            1 => (v, h - u),
            2 => (w - u, h - v),
            _ => (w - v, u),
        };
        (if self.mirror { w - x } else { x } + l, y + t)
    }
    /// The same as six numbers, for a picture that is seen in `at`: where the steps to the right and down lead, and the start.
    pub fn matrix(&self, at: Rect) -> [f32; 6] {
        let k = at.w / self.size().0.max(1) as f32;
        let place = |p| {
            let (x, y) = self.to(p);
            (at.x + x * k, at.y + y * k)
        };
        let (o, a, b) = (place((0.0, 0.0)), place((1.0, 0.0)), place((0.0, 1.0)));
        [a.0 - o.0, a.1 - o.1, b.0 - o.0, b.1 - o.1, o.0, o.1]
    }
    fn turned(self) -> View {
        View { turns: (self.turns + 1) % 4, ..self }
    }
    fn mirrored(self) -> View {
        View { mirror: !self.mirror, turns: (4 - self.turns) % 4, ..self }
    }
    /// Only what is seen in `r` of it. `None` when that is everything, or next to nothing.
    fn cut(self, r: Rect) -> Option<View> {
        let (w, h) = self.size();
        let (x, y) = (r.x.max(0.0).floor(), r.y.max(0.0).floor());
        let (right, bottom) = (r.right().min(w as f32).ceil(), r.bottom().min(h as f32).ceil());
        if right - x < 1.0 || bottom - y < 1.0 {
            return None;
        }
        let (a, b) = (self.from((x, y)), self.from((right, bottom)));
        let cut = [a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()].map(|v| v.round() as u32);
        (cut != self.cut).then_some(View { cut, ..self })
    }
}

/// One line of the pencil, in pixels of the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
    pub points: Vec<(f32, f32)>,
}
impl Stroke {
    /// The line without the corners that a hand did not mean: from the middle of one step to the middle of the next.
    pub fn line(&self) -> Vec<(f32, f32)> {
        const PARTS: usize = 6;
        let p = &self.points;
        if p.len() < 3 {
            return p.clone();
        }
        let mid = |a: (f32, f32), b: (f32, f32)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let mut out = vec![p[0]];
        let mut from = p[0];
        for i in 1..p.len() - 1 {
            let to = if i + 2 == p.len() { p[i + 1] } else { mid(p[i], p[i + 1]) };
            for n in 1..=PARTS {
                let t = n as f32 / PARTS as f32;
                let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
                out.push((a * from.0 + b * p[i].0 + c * to.0, a * from.1 + b * p[i].1 + c * to.1));
            }
            from = to;
        }
        out
    }
}

/// What was done last, for whoever shows the way from one to the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Opened,
    Drawn,
    Turned,
    Mirrored,
    /// This part of what was seen before is all there is now.
    Cut(Rect),
    Back,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sketch {
    pub view: View,
    pub strokes: Vec<Stroke>,
    pub step: Step,
    /// Another one after every step.
    pub version: u32,
    first: View,
    past: Vec<(View, usize)>,
}
impl Sketch {
    pub fn new(w: u32, h: u32) -> Sketch {
        let view = View::of(w, h);
        Sketch { view, strokes: vec![], step: Step::Opened, version: 0, first: view, past: vec![] }
    }
    pub fn changed(&self) -> bool {
        self.view != self.first || !self.strokes.is_empty()
    }
    /// How it looked before the last step.
    pub fn before(&self) -> Option<View> {
        self.past.last().map(|p| p.0)
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    fn go(&mut self, step: Step, view: View) {
        self.past.push((self.view, self.strokes.len()));
        (self.view, self.step) = (view, step);
        self.version += 1;
    }
    pub fn draw(&mut self, s: Stroke) {
        if !s.points.is_empty() {
            self.go(Step::Drawn, self.view);
            self.strokes.push(s);
        }
    }
    pub fn turn(&mut self) {
        self.go(Step::Turned, self.view.turned());
    }
    pub fn mirror(&mut self) {
        self.go(Step::Mirrored, self.view.mirrored());
    }
    /// Keep only what is seen in `r`. Says whether anything went.
    pub fn cut(&mut self, r: Rect) -> bool {
        let Some(v) = self.view.cut(r) else { return false };
        // The whole pixels that are left, as they were seen.
        let [x, y, w, h] = v.cut.map(|v| v as f32);
        let (a, b) = (self.view.to((x, y)), self.view.to((x + w, y + h)));
        self.go(Step::Cut(rect(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())), v);
        true
    }
    pub fn undo(&mut self) -> bool {
        let Some((view, n)) = self.past.pop() else { return false };
        self.strokes.truncate(n);
        (self.view, self.step) = (view, Step::Back);
        self.version += 1;
        true
    }
    /// The finished picture, made of the pixels of the first one, four bytes each. Its width, its height, its pixels.
    pub fn finish(&self, w: u32, h: u32, pixels: &[u8]) -> (u32, u32, Vec<u8>) {
        let [l, t, cw, ch] = self.view.cut;
        let (cw, ch) = (cw.min(w.saturating_sub(l)) as usize, ch.min(h.saturating_sub(t)) as usize);
        let mut part = Vec::with_capacity(cw * ch * 4);
        for y in 0..ch {
            let from = ((y + t as usize) * w as usize + l as usize) * 4;
            part.extend_from_slice(&pixels[from..from + cw * 4]);
        }
        for s in &self.strokes {
            ink(&mut part, (cw, ch), (l as f32, t as f32), s);
        }
        if !self.view.mirror && self.view.turns == 0 {
            return (cw as u32, ch as u32, part);
        }
        let (ow, oh) = self.view.size();
        let mut out = vec![0; part.len()];
        for (i, to) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = self.view.from(((i % ow as usize) as f32 + 0.5, (i / ow as usize) as f32 + 0.5));
            let (x, y) = (x as usize - l as usize, y as usize - t as usize);
            to.copy_from_slice(&part[(y * cw + x) * 4..][..4]);
        }
        (ow, oh, out)
    }
}

/// Lay a line into pixels. Where it crosses itself it is no thicker than elsewhere.
fn ink(pixels: &mut [u8], (w, h): (usize, usize), from: (f32, f32), s: &Stroke) {
    let line: Vec<_> = s.line().iter().map(|p| (p.0 - from.0, p.1 - from.1)).collect();
    let Some(first) = line.first() else { return };
    let r = s.width / 2.0;
    let reach = r + 1.0;
    let ends = line.iter().fold([first.0, first.1, first.0, first.1], |e, p| [e[0].min(p.0), e[1].min(p.1), e[2].max(p.0), e[3].max(p.1)]);
    let whole = |v: f32, most: usize| v.clamp(0.0, most as f32) as usize;
    let (x0, y0) = (whole((ends[0] - reach).floor(), w), whole((ends[1] - reach).floor(), h));
    let (x1, y1) = (whole((ends[2] + reach).ceil(), w), whole((ends[3] + reach).ceil(), h));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let wide = x1 - x0;
    let mut mask = vec![0f32; wide * (y1 - y0)];
    let last = [*line.last().unwrap_or(first); 2];
    for p in line.windows(2).chain([&last[..]]) {
        let (a, b) = (p[0], p[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = dx * dx + dy * dy;
        for y in whole((a.1.min(b.1) - reach).floor(), h).max(y0)..whole((a.1.max(b.1) + reach).ceil(), h).min(y1) {
            for x in whole((a.0.min(b.0) - reach).floor(), w).max(x0)..whole((a.0.max(b.0) + reach).ceil(), w).min(x1) {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let t = if long > 0.0 { ((px * dx + py * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
                let far = (px - t * dx).hypot(py - t * dy);
                let m = &mut mask[(y - y0) * wide + x - x0];
                *m = m.max((r + 0.5 - far).clamp(0.0, 1.0));
            }
        }
    }
    let col = [s.color.b, s.color.g, s.color.r, 1.0].map(|c| c * 255.0);
    for (i, m) in mask.iter().enumerate().filter(|m| *m.1 > 0.0) {
        let at = ((y0 + i / wide) * w + x0 + i % wide) * 4;
        for (p, c) in pixels[at..at + 4].iter_mut().zip(col) {
            *p = (*p as f32 + (c - *p as f32) * m).round() as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every pixel is another one: its place, and nothing transparent.
    fn picture(w: u32, h: u32) -> Vec<u8> {
        (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 7, 255]).collect()
    }
    fn at((w, _, p): &(u32, u32, Vec<u8>), x: u32, y: u32) -> (u8, u8) {
        let i = ((y * w + x) * 4) as usize;
        (p[i], p[i + 1])
    }
    #[test]
    fn turning_and_mirroring_do_what_one_sees() {
        let (w, h) = (5, 3);
        let p = picture(w, h);
        let mut s = Sketch::new(w, h);
        s.turn();
        let out = s.finish(w, h, &p);
        // What was at the lower left is at the upper left now.
        assert_eq!((out.0, out.1, at(&out, 0, 0), at(&out, 2, 0), at(&out, 0, 4)), (3, 5, (0, 2), (0, 0), (4, 2)));
        // Left and right change places as they are seen, however the picture lies.
        s.mirror();
        let two = s.finish(w, h, &p);
        for (x, y) in [(0, 0), (1, 2), (2, 4)] {
            assert_eq!(at(&two, x, y), at(&out, 2 - x, y));
        }
        s.mirror();
        s.turn();
        s.turn();
        s.turn();
        assert_eq!(s.finish(w, h, &p), (w, h, p.clone()));
        assert!(!s.changed() && s.can_undo(), "it lies as it did at first");
    }
    #[test]
    fn a_part_is_cut_out_of_what_one_sees() {
        let (w, h) = (20, 10);
        let p = picture(w, h);
        for steps in 0..8 {
            let mut s = Sketch::new(w, h);
            (0..steps % 4).for_each(|_| s.turn());
            if steps > 3 {
                s.mirror();
            }
            let all = s.finish(w, h, &p);
            assert!(s.cut(rect(2.2, 3.0, 4.5, 5.0)));
            assert_eq!(s.step, Step::Cut(rect(2.0, 3.0, 5.0, 5.0)));
            let part = s.finish(w, h, &p);
            assert_eq!((part.0, part.1), (5, 5), "whole pixels, and all that were touched");
            for (x, y) in [(0, 0), (4, 0), (2, 3), (4, 4)] {
                assert_eq!(at(&part, x, y), at(&all, x + 2, y + 3), "{steps}");
            }
            // And once more, out of what is left.
            assert!(s.cut(rect(1.0, 1.0, 2.0, 3.0)));
            assert_eq!(at(&s.finish(w, h, &p), 0, 0), at(&all, 3, 4));
            assert!(!s.cut(rect(-9.0, -9.0, 99.0, 99.0)), "nothing goes");
            assert!(!s.cut(rect(50.0, 0.0, 9.0, 9.0)), "nothing would be left");
            assert!(s.undo() && s.undo());
            assert_eq!(s.finish(w, h, &p), all);
        }
    }
    #[test]
    fn a_point_is_found_again() {
        let place = rect(30.0, 40.0, 100.0, 200.0);
        for turns in 0..4 {
            for mirror in [false, true] {
                let v = View { cut: if turns % 2 == 0 { [3, 4, 10, 20] } else { [3, 4, 20, 10] }, mirror, turns };
                let p = (5.25, 9.5);
                let (x, y) = v.from(v.to(p));
                assert!((x - p.0).abs() < 1e-3 && (y - p.1).abs() < 1e-3, "{v:?}");
                let ([a, b, c, d, e, f], (u, w)) = (v.matrix(place), v.to(p));
                let seen = (p.0 * a + p.1 * c + e, p.0 * b + p.1 * d + f);
                assert!((seen.0 - (30.0 + u * 10.0)).abs() < 1e-2 && (seen.1 - (40.0 + w * 10.0)).abs() < 1e-2, "{v:?}");
            }
        }
    }
    #[test]
    fn the_pencil_leaves_an_even_line() {
        let (w, h) = (40, 40);
        let white = vec![255; (w * h * 4) as usize];
        let red = Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
        let mut s = Sketch::new(w, h);
        // There and back again.
        s.draw(Stroke { color: red, width: 6.0, points: vec![(5.0, 20.0), (20.0, 20.0), (35.0, 20.0), (20.0, 20.0), (5.0, 20.0)] });
        let (_, _, out) = s.finish(w, h, &white);
        let px = |x: u32, y: u32| out[((y * w + x) * 4) as usize..][..4].to_vec();
        assert_eq!(px(15, 20), [0, 0, 255, 255]);
        assert_eq!((px(15, 17), px(15, 16)), (vec![0, 0, 255, 255], vec![255; 4]), "three pixels to each side");
        // A tap is a dot, also at the very edge, and also when that part is cut away later.
        s.draw(Stroke { color: red, width: 8.0, points: vec![(0.0, 0.0)] });
        assert_eq!(s.finish(w, h, &white).2[..4], [0, 0, 255, 255]);
        assert!(s.cut(rect(10.0, 10.0, 20.0, 20.0)));
        let cut = s.finish(w, h, &white);
        assert_eq!((cut.0, cut.1, &cut.2[((10 * 20 + 5) * 4) as usize..][..4]), (20, 20, &[0, 0, 255, 255][..]));
        assert!(s.undo() && s.undo() && s.undo() && !s.undo());
        assert_eq!(s.finish(w, h, &white).2, white);
    }
    #[test]
    fn a_line_begins_and_ends_where_the_hand_did() {
        let s = |points: &[(f32, f32)]| Stroke { color: Color::BLACK, width: 2.0, points: points.to_vec() }.line();
        assert_eq!(s(&[(1.0, 1.0)]), [(1.0, 1.0)]);
        let l = s(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (20.0, 10.0)]);
        assert_eq!((l[0], *l.last().unwrap()), ((0.0, 0.0), (20.0, 10.0)));
        assert!(l.windows(2).all(|p| (p[0].0 - p[1].0).hypot(p[0].1 - p[1].1) < 4.0), "{l:?}");
    }
}

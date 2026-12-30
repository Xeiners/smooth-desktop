//! What plays in several programs at once: a card for each of them, the next one looking out below the one in front. When
//! that one is asked for, the card in front goes up and the other one down until they are clear of each other, and they come
//! back together the other way round. The compositor moves them; only the words of the card in front are painted again.
//! On the screen sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, put, scale, span};
use crate::painter::{Bitmap, Painter, TextStyle};
use crate::parts::{Frame, Marquee};
use crate::stage::{self, Place, Scene, Stage};
use smooth_motion::{Motion, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// One player.
#[derive(Clone)]
pub struct Face {
    pub id: u64,
    /// The cover and the ground made of it. Without it the card is of one colour.
    pub scene: Option<(Rc<Bitmap>, Rc<Bitmap>)>,
    pub plays: bool,
    pub ground: Color,
    pub rim: Option<Color>,
    /// How dark it is when it lies behind another one.
    pub dim: f32,
}
/// All of them, the one in front first. `art`: where the cover goes on a card.
#[derive(Clone)]
pub struct Cards {
    pub at: Rect,
    pub round: f32,
    pub art: Rect,
    pub corner: f32,
    pub faces: Vec<Face>,
    pub dark: bool,
}
impl Cards {
    pub fn scene(&self, f: &Face) -> Option<Scene> {
        let at = Place { card: rect(0.0, 0.0, self.at.w, self.at.h), round: self.round, art: self.art, corner: self.corner };
        f.scene.as_ref().map(|(art, haze)| Scene { at, art: art.clone(), haze: haze.clone(), plays: f.plays })
    }
    /// A layer below each card, where there are several.
    fn shade(&self, p: &Painter, r: Rect) {
        for i in 1..=8 {
            let by = i as f32 * 1.25;
            p.fill(rect(r.x + 8.0 - by, r.y + 8.0 - by, r.w - 16.0 + 2.0 * by, r.h - 4.0 + 2.0 * by), self.round + by, Color::BLACK.alpha(if self.dark { 0.017 } else { 0.012 }));
        }
    }
}
/// A line that is too long for its place, on the card.
pub type Long = (Rect, String, TextStyle);

/// How far each card looks out below the one in front, and how large it is.
pub const OUT: [f32; 3] = [0.0, 12.0, 21.0];
const SIZE: [f32; 3] = [1.0, 0.93, 0.87];
/// And how much more of them shows under the pointer.
const MORE: f32 = 3.0;
/// Room for the shade.
const ROOM: f32 = 16.0;
/// When both are clear of each other on their way, as a part of it; how far up and down that is, as parts of the height of a
/// card, and how large they are there.
const CLEAR: f32 = 0.42;
const UP: (f32, f32) = (-0.545, 0.94);
const DOWN: (f32, f32) = (0.425, 0.97);
/// When the one that goes is hidden by the one that comes, so that it can go behind the others without anybody seeing it.
const HIDDEN: f32 = CLEAR + (1.0 - CLEAR) * 0.54;
/// Both are at rest for an instant where they turn round, and land softly.
const LEAVES: [(f32, f32); 2] = [(0.3, 0.4), (0.3, 1.0)];
const LANDS: [(f32, f32); 2] = [(0.5, 0.0), (0.18, 1.0)];

/// How far below its place a card lies, and its size.
fn pose(depth: usize, high: f32) -> (f32, f32) {
    let i = depth.min(OUT.len() - 1);
    (OUT[i] + high * (1.0 - SIZE[i]) / 2.0, SIZE[i])
}
fn dim(f: &Face, depth: usize) -> f32 {
    f.dim * [0.0, 1.0, 1.45][depth.min(2)]
}

/// The same without a compositor, except for the words.
pub fn still(p: &Painter, c: &Cards) {
    for (depth, f) in c.faces.iter().enumerate().take(OUT.len()).rev() {
        let (y, k) = pose(depth, c.at.h);
        let r = c.at.offset(0.0, y).center(c.at.w * k, c.at.h * k);
        if c.faces.len() > 1 {
            c.shade(p, r);
        }
        match c.scene(f) {
            Some(s) if depth == 0 => stage::still(p, &Scene { at: Place { card: r, art: s.at.art.offset(r.x, r.y), ..s.at }, ..s }),
            Some(s) => p.image(&s.haze, r, c.round * k, 1.0),
            None => p.fill(r, c.round * k, f.ground),
        }
        p.fill(r, c.round * k, Color::BLACK.alpha(dim(f, depth)));
        if let Some(col) = f.rim {
            p.stroke(r, c.round * k, k, col);
        }
    }
}

/// Where something fades out, what it is, and when it is to be taken away.
type Gone = (ContainerVisual, Visual, Instant);

struct Card {
    id: u64,
    root: ContainerVisual,
    shade: SpriteVisual,
    ground: Frame,
    stage: Option<Stage>,
    /// Painted only for the one in front.
    words: ContainerVisual,
    layer: Option<Layer>,
    long: Option<(Long, Marquee)>,
    dim: Frame,
    rim: Frame,
    of: Face,
    depth: usize,
}
impl Card {
    fn new(gfx: &Gfx, f: &Face, (w, h): (f32, f32), scale: f32) -> Result<Card> {
        let c = &gfx.compositor;
        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 { X: w, Y: h })?;
        root.SetCenterPoint(Vector3 { X: w / 2.0, Y: h / 2.0, Z: 0.0 })?;
        let shade = c.CreateSpriteVisual()?;
        shade.SetOpacity(0.0)?;
        let room = (ROOM * scale).round();
        shade.SetOffset(Vector3 { X: -room, Y: -room, Z: 0.0 })?;
        let words = c.CreateContainerVisual()?;
        let ground = Frame::new(gfx, (w, h), 0.0, f.ground)?;
        let dim = Frame::new(gfx, (w, h), 0.0, Color::BLACK)?;
        let rim = Frame::new(gfx, (w, h), scale, f.rim.unwrap_or(Color::WHITE.alpha(0.0)))?;
        let kids = root.Children()?;
        kids.InsertAtTop(&shade)?;
        kids.InsertAtTop(&ground.visual)?;
        kids.InsertAtTop(&words)?;
        kids.InsertAtTop(&dim.visual)?;
        kids.InsertAtTop(&rim.visual)?;
        Ok(Card { id: f.id, root, shade, ground, stage: None, words, layer: None, long: None, dim, rim, of: f.clone(), depth: 0 })
    }
    /// What it is made of, everything but its words. Says what fades out for it.
    fn dress(&mut self, gfx: &Rc<Gfx>, cards: &Cards, f: &Face, k: f32, front: bool, m: &Motion) -> Result<Option<Gone>> {
        // One that is new is there at once.
        let time = if self.rim.at().is_some() { m.scenery() } else { Duration::ZERO };
        let all = rect(0.0, 0.0, (cards.at.w * k).round(), (cards.at.h * k).round());
        let art = rect((cards.art.x * k).round(), (cards.art.y * k).round(), (cards.art.w * k).round(), (cards.art.h * k).round());
        let at = Place { card: all, round: cards.round * k, art, corner: cards.corner * k };
        if self.of.ground != f.ground {
            self.ground.color(gfx, f.ground)?;
        }
        if self.of.rim != f.rim {
            self.rim.color(gfx, f.rim.unwrap_or(Color::WHITE.alpha(0.0)))?;
        }
        self.rim.go(all, at.round, None, Duration::ZERO)?;
        if self.dim.at().is_none() {
            self.dim.go(all, at.round, None, Duration::ZERO)?;
            fade(&self.dim.visual, None, 0.0, Duration::ZERO, Duration::ZERO)?;
        }
        let mut gone = None;
        match cards.scene(f) {
            Some(scene) => {
                if self.stage.is_none() {
                    let s = Stage::new(gfx, at, k)?;
                    self.root.Children()?.InsertAbove(&s.visual, &self.ground.visual)?;
                    self.stage = Some(s);
                }
                if let Some(s) = &mut self.stage {
                    gone = s.show(gfx, &scene, time)?.map(|old| (s.visual.clone(), old, Instant::now() + time));
                    s.play(f.plays && front, m.drifts(), m.panel())?;
                    // Its picture goes and comes together with its words.
                    s.bare(!front && self.layer.is_none())?;
                }
                self.ground.hide(time / 2)?;
            }
            None => {
                self.ground.go(all, at.round, None, time / 2)?;
                if let Some(old) = self.stage.take() {
                    fade(&old.visual, None, 0.0, time / 2, Duration::ZERO)?;
                    gone = Some((self.root.clone(), old.visual.cast()?, Instant::now() + time / 2));
                }
            }
        }
        self.of = f.clone();
        Ok(gone)
    }
    fn write(&mut self, gfx: &Rc<Gfx>, at: Rect, k: f32, words: impl FnOnce(&mut Painter) -> Option<Long>) -> Result<()> {
        if self.layer.is_none() {
            let l = gfx.layer()?;
            self.words.Children()?.InsertAtBottom(&l.visual)?;
            self.layer = Some(l);
        }
        let mut long = None;
        self.layer.as_ref().map_or(Ok(()), |l| l.paint(at.w, at.h, k, |p| long = words(p)))?;
        if self.long.as_ref().map(|l| &l.0) != long.as_ref() {
            if let Some((_, old)) = self.long.take() {
                self.words.Children()?.Remove(&old.visual)?;
            }
            if let Some((r, text, style)) = long {
                let q = rect((r.x * k).round(), (r.y * k).round(), (r.w * k).round(), (r.h * k).round());
                let m = Marquee::new(gfx, q, k, &text, style)?;
                self.words.Children()?.InsertAtTop(&m.visual)?;
                self.long = Some(((r, text, style), m));
            }
        }
        Ok(())
    }
    /// Nobody can see its words any more.
    fn hush(&mut self) -> Result<()> {
        if self.layer.take().is_some() {
            self.long = None;
            self.words.Children()?.RemoveAll()?;
        }
        self.stage.as_mut().map_or(Ok(()), |s| s.bare(true))
    }
    fn lie(&self, (y, size): (f32, f32), dim: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        go(&self.root, h!("Offset.Y"), None, y, on, Duration::ZERO)?;
        scale(&self.root, None, size, on, Duration::ZERO)?;
        fade(&self.dim.visual, None, dim, time, Duration::ZERO)
    }
    /// From where it is to where it is clear of the other one, and on to its new place.
    fn fly(&self, way: (f32, f32), to: (f32, f32), dims: [(f32, f32); 2], time: Duration) -> Result<()> {
        let c = self.root.Compositor()?;
        let ease = |[a, b]: [(f32, f32); 2]| c.CreateCubicBezierEasingFunction(Vector2 { X: a.0, Y: a.1 }, Vector2 { X: b.0, Y: b.1 });
        let (out, back) = (ease(LEAVES)?, ease(LANDS)?);
        let through = |v: &Visual, name: &HSTRING, keys: [(f32, f32); 2]| -> Result<()> {
            let a = c.CreateScalarKeyFrameAnimation()?;
            for ((t, x), e) in keys.into_iter().zip([&out, &back]) {
                a.InsertKeyFrameWithEasingFunction(t, x, e)?;
            }
            a.SetDuration(span(time))?;
            v.StartAnimation(name, &a)
        };
        let v: Visual = self.root.cast()?;
        through(&v, h!("Offset.Y"), [(CLEAR, way.0), (1.0, to.0)])?;
        through(&v, h!("Scale.X"), [(CLEAR, way.1), (1.0, to.1)])?;
        through(&v, h!("Scale.Y"), [(CLEAR, way.1), (1.0, to.1)])?;
        through(&self.dim.visual.cast()?, h!("Opacity"), dims)
    }
}

pub struct Deck {
    pub visual: ContainerVisual,
    at: Rect,
    scale: f32,
    /// The one in front first.
    cards: Vec<Card>,
    order: Vec<u64>,
    /// When they get into another order: with this one right behind the one in front, or each in its place.
    turns: Vec<(Instant, Option<u64>)>,
    /// When all of them are where they belong.
    there: Option<Instant>,
    shade: Option<Layer>,
    /// The pointer is on the ones behind.
    more: bool,
    spring: Option<Spring>,
    gone: Vec<Gone>,
}
impl Deck {
    /// `at`: the place of the card in front, on the screen.
    pub fn new(gfx: &Gfx, at: Rect, scale: f32) -> Result<Deck> {
        let visual = gfx.compositor.CreateContainerVisual()?;
        visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
        visual.SetSize(Vector2 { X: at.w, Y: at.h })?;
        Ok(Deck { visual, at, scale, cards: vec![], order: vec![], turns: vec![], there: None, shade: None, more: false, spring: None, gone: vec![] })
    }
    pub fn fits(&self, at: Rect, scale: f32) -> bool {
        (self.at, self.scale) == (at, scale)
    }
    /// How they lie on each other at the moment, the uppermost first.
    pub fn order(&self) -> &[u64] {
        &self.order
    }
    /// Where a card at this depth lies.
    fn pose(&self, depth: usize) -> (f32, f32) {
        let (y, size) = pose(depth, self.at.h / self.scale);
        ((y + if self.more && depth > 0 { MORE } else { 0.0 }) * self.scale, size)
    }
    fn stack(&mut self, order: Vec<u64>) -> Result<()> {
        if self.order == order {
            return Ok(());
        }
        let kids = self.visual.Children()?;
        // Each of them goes below the one before it. What fades out stays above them.
        for c in order.iter().filter_map(|id| self.cards.iter().find(|c| c.id == *id)) {
            if self.order.contains(&c.id) {
                kids.Remove(&c.root)?;
            }
            kids.InsertAtBottom(&c.root)?;
        }
        self.order = order;
        Ok(())
    }
    /// Show these. `words` paints what is written on the card in front, and says which line of it is too long.
    pub fn deal(&mut self, gfx: &Rc<Gfx>, of: &Cards, m: &Motion, words: impl FnOnce(&mut Painter) -> Option<Long>) -> Result<()> {
        let Some(front) = of.faces.first().map(|f| f.id) else { return Ok(()) };
        let (k, now, first) = (self.scale, Instant::now(), self.cards.is_empty());
        let before = self.cards.first().map(|c| c.id);
        self.spring = m.panel();
        let mut old = std::mem::take(&mut self.cards);
        let mut fresh = vec![];
        for (depth, f) in of.faces.iter().enumerate() {
            let mut card = match old.iter().position(|c| c.id == f.id) {
                Some(i) => old.remove(i),
                None => {
                    let c = Card::new(gfx, f, (self.at.w, self.at.h), k)?;
                    // It comes out from below the others.
                    let from = if first { depth } else { depth + 1 };
                    c.lie(self.pose(from), dim(f, from), None, Duration::ZERO)?;
                    fresh.push(f.id);
                    Card { depth: from, ..c }
                }
            };
            self.gone.extend(card.dress(gfx, of, f, k, depth == 0, m)?);
            self.cards.push(card);
        }
        // Its program is gone.
        for c in old {
            fade(&c.root, None, 0.0, m.content_in(), Duration::ZERO)?;
            self.order.retain(|id| *id != c.id);
            self.gone.push((self.visual.clone(), c.root.cast()?, now + m.content_in()));
        }
        self.shade(gfx, of, m)?;
        self.cards[0].write(gfx, rect(0.0, 0.0, of.at.w, of.at.h), k, words)?;

        let ids: Vec<u64> = self.cards.iter().map(|c| c.id).collect();
        let top = self.order.first().copied();
        let time = m.shuffle();
        let turns = before.is_some_and(|b| b != front);
        let flies = turns && top != Some(front) && top.is_some() && !time.is_zero();
        if flies {
            // The one that comes has to be right below the one that goes.
            let order = top.into_iter().chain([front]).chain(ids.iter().copied().filter(|id| Some(*id) != top && *id != front)).collect();
            self.stack(order)?;
            self.turns = vec![(now + time.mul_f32(CLEAR), top), (now + time.mul_f32(HIDDEN), None)];
            self.there = Some(now + time);
        } else if turns || self.turns.is_empty() {
            self.turns.clear();
            self.stack(ids)?;
        } else {
            // They are on their way, and a new one is not to be seen before the others are there.
            let order = self.order.iter().copied().chain(ids.into_iter().filter(|id| !self.order.contains(id))).collect();
            self.stack(order)?;
        }
        for (depth, id) in of.faces.iter().map(|f| f.id).enumerate() {
            let to = self.pose(depth);
            let high = self.at.h;
            let c = &mut self.cards[depth];
            let (was, seen) = (std::mem::replace(&mut c.depth, depth), depth < OUT.len());
            let new = fresh.contains(&id);
            if new || (was < OUT.len()) != seen {
                let time = if first { Duration::ZERO } else { m.content_in() };
                fade(&c.root, new.then_some(0.0), if seen { 1.0 } else { 0.0 }, time, Duration::ZERO)?;
            }
            let dark = dim(&c.of, depth);
            if flies && Some(id) == top {
                c.fly((UP.0 * high, UP.1), to, [(CLEAR, 0.0), (1.0, dark)], time)?;
            } else if flies && id == front {
                c.fly((DOWN.0 * high, DOWN.1), to, [(CLEAR * 0.8, 0.0), (1.0, 0.0)], time)?;
            } else if was != depth {
                c.lie(to, dark, self.spring, m.scenery() / 3)?;
                let there = now + m.scenery();
                self.there = Some(self.there.map_or(there, |t| t.max(there)));
            }
        }
        Ok(())
    }
    /// They throw one on each other, but a single one lies on the glass as it always did.
    fn shade(&mut self, gfx: &Rc<Gfx>, of: &Cards, m: &Motion) -> Result<()> {
        let several = of.faces.len() > 1;
        if several && self.shade.as_ref().is_none_or(|l| l.stale()) {
            let l = gfx.layer()?;
            l.paint(of.at.w + 2.0 * ROOM, of.at.h + 2.0 * ROOM, self.scale, |p| of.shade(p, p.area().inset(ROOM, ROOM)))?;
            for c in &self.cards {
                c.shade.SetBrush(None)?;
            }
            self.shade = Some(l);
        }
        let Some(l) = &self.shade else { return Ok(()) };
        for c in &self.cards {
            if several && c.shade.Brush().is_err() {
                c.shade.SetBrush(l.brush())?;
                c.shade.SetSize(l.visual.Size()?)?;
                fade(&c.shade, None, 1.0, m.content_in(), Duration::ZERO)?;
            } else if !several && c.shade.Brush().is_ok() {
                c.shade.SetBrush(None)?;
                put(&c.shade, h!("Opacity"), 0.0)?;
            }
        }
        Ok(())
    }
    /// A little more of the ones behind shows while the pointer is on them.
    pub fn peek(&mut self, on: bool) -> Result<()> {
        // Whatever is on its way gets there first.
        if std::mem::replace(&mut self.more, on) == on || self.there.is_some() {
            return Ok(());
        }
        self.settle()
    }
    fn settle(&self) -> Result<()> {
        for c in self.cards.iter().skip(1) {
            go(&c.root, h!("Offset.Y"), None, self.pose(c.depth).0, self.spring, Duration::ZERO)?;
        }
        Ok(())
    }
    /// Say when it wants to be asked again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        while let Some((_, old)) = self.turns.first().copied().filter(|t| now >= t.0) {
            self.turns.remove(0);
            let mut order: Vec<u64> = self.cards.iter().map(|c| c.id).collect();
            if let Some(i) = order.iter().position(|id| Some(*id) == old).filter(|i| *i > 0) {
                order[1..=i].rotate_right(1);
            }
            let _ = self.stack(order);
        }
        if self.there.is_some_and(|t| now >= t) {
            self.there = None;
            let _ = self.settle();
            for c in self.cards.iter_mut().skip(1) {
                let _ = c.hush();
            }
        }
        self.gone.retain(|(host, v, t)| {
            if now >= *t {
                let _ = host.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.2).chain(self.turns.first().map(|t| t.0)).chain(self.there).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn they_are_clear_of_each_other_when_they_change_places() {
        let high = 132.0;
        let lowest = high * (0.5 + UP.0 + UP.1 / 2.0);
        let highest = high * (0.5 + DOWN.0 - DOWN.1 / 2.0);
        assert!((0.0..6.0).contains(&(highest - lowest)), "{lowest} {highest}");
    }
    /// How far a movement has got at a time.
    fn eased([a, b]: [(f32, f32); 2], time: f32) -> f32 {
        let at = |a: f32, b: f32, s: f32| 3.0 * (1.0 - s).powi(2) * s * a + 3.0 * (1.0 - s) * s * s * b + s.powi(3);
        let s = (0..=10_000).map(|i| i as f32 / 1e4).find(|s| at(a.0, b.0, *s) >= time).unwrap_or(1.0);
        at(a.1, b.1, s)
    }
    #[test]
    fn nobody_sees_the_first_one_go_behind_the_last() {
        let (high, part) = (132.0, eased(LANDS, (HIDDEN - CLEAR) / (1.0 - CLEAR)));
        let ends = |from: (f32, f32), to: (f32, f32)| {
            let (y, k) = (from.0 * high + (to.0 - from.0 * high) * part, from.1 + (to.1 - from.1) * part);
            (y + high * (1.0 - k) / 2.0, y + high * (1.0 + k) / 2.0)
        };
        for more in [0.0, MORE] {
            let (old, new) = (ends(UP, (pose(2, high).0 + more, pose(2, high).1)), ends(DOWN, pose(0, high)));
            assert!(new.0 <= old.0 && old.1 <= new.1, "{old:?} {new:?}");
        }
    }
    #[test]
    fn each_looks_out_below_the_one_before_it() {
        for high in [100.0, 132.0, 165.0] {
            let ends: Vec<f32> = (0..3).map(|d| (pose(d, high), d)).map(|((y, k), _)| y + high * (1.0 + k) / 2.0).collect();
            for (end, out) in ends.iter().zip(OUT) {
                assert!((end - high - out).abs() < 1e-3, "{ends:?}");
            }
            assert_eq!(pose(7, high), pose(2, high));
        }
        assert_eq!(pose(0, 132.0), (0.0, 1.0));
    }
}

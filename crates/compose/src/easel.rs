//! A picture that is being retouched, as large as it fits, with what is drawn on it. What was finished is painted once for every
//! step; the line under the pencil lies over it, and the frame for a part of the picture is moved without painting anything.
//! From one step to the next the compositor turns, mirrors or enlarges it. On the screen sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, scale, ui_color};
use crate::painter::{Bitmap, Painter};
use crate::parts::Frame;
use smooth_motion::Motion;
use smooth_shapes::color::Color;
use smooth_shapes::sketch::{Sketch, Step, Stroke, View};
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

#[derive(Clone)]
pub struct Canvas {
    /// The room for it on the page.
    pub at: Rect,
    /// The picture, or a smaller one of it.
    pub picture: Rc<Bitmap>,
    /// How large it really is: the sketch counts these pixels.
    pub size: (u32, u32),
    pub sketch: Rc<Sketch>,
    pub rim: Color,
}
/// Small pictures are enlarged a little, so that one can draw on them.
const LARGER: f32 = 3.0;
const ROUND: f32 = 4.0;
/// Where a picture that looks like this goes, in a room of that size.
pub fn place(room: (f32, f32), v: &View) -> Rect {
    let (w, h) = v.size();
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let k = (room.0 / w).min(room.1 / h).min(LARGER);
    rect(0.0, 0.0, room.0, room.1).center(w * k, h * k)
}
impl Canvas {
    /// Where the picture is in the room.
    pub fn seen(&self) -> Rect {
        place((self.at.w, self.at.h), &self.sketch.view)
    }
    fn draw(&self, p: &Painter, at: Rect) {
        let v = &self.sketch.view;
        p.image_by(&self.picture, (self.size.0 as f32, self.size.1 as f32), v.matrix(at), at, ROUND);
        self.sketch.strokes.iter().for_each(|s| lay(p, v, at, s));
        p.stroke(at, ROUND, 1.0, self.rim);
    }
    /// Which point of what is seen lies there on the page, in its pixels. It may be beyond the edges.
    pub fn pixel(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let (r, k) = (self.seen(), self.fine());
        ((x - self.at.x - r.x) * k, (y - self.at.y - r.y) * k)
    }
    /// How many pixels of the picture there are to one unit of the page.
    pub fn fine(&self) -> f32 {
        self.sketch.view.size().0.max(1) as f32 / self.seen().w.max(1e-3)
    }
    /// All of it at rest, for pictures.
    pub fn still(&self, p: &mut Painter) {
        let at = self.seen().offset(self.at.x, self.at.y);
        p.clip(at);
        self.draw(p, at);
        p.unclip();
    }
}
/// A line of the pencil on a picture that is seen in `at`.
fn lay(p: &Painter, v: &View, at: Rect, s: &Stroke) {
    let k = at.w / v.size().0.max(1) as f32;
    let points: Vec<_> = s.line().into_iter().map(|q| v.to(q)).map(|(x, y)| (at.x + x * k, at.y + y * k)).collect();
    p.line(&points, s.width * k, s.color);
}

/// Something that fades out, and when it is to be taken away.
type Gone = (Visual, Instant);

pub struct Easel {
    pub visual: ContainerVisual,
    at: Rect,
    scale: f32,
    base: Option<Layer>,
    live: Layer,
    /// What will not be left, and the frame around what will.
    dark: [SpriteVisual; 4],
    frame: Frame,
    /// Which step is shown, and of which picture.
    shown: Option<(u32, *const Bitmap)>,
    seen: Rect,
    gone: Vec<Gone>,
}
impl Easel {
    /// `at`: the room on the screen.
    pub fn new(gfx: &Rc<Gfx>, at: Rect, scale: f32) -> Result<Easel> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        visual.SetOffset(Vector3 { X: at.x, Y: at.y, Z: 0.0 })?;
        visual.SetSize(Vector2 { X: at.w, Y: at.h })?;
        visual.SetClip(&c.CreateInsetClip()?)?;
        let live = gfx.layer()?;
        let kids = visual.Children()?;
        kids.InsertAtTop(&live.visual)?;
        let shade = c.CreateColorBrushWithColor(ui_color(Color::BLACK.alpha(0.55)))?;
        let dark = [c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?];
        for d in &dark {
            d.SetBrush(&shade)?;
            d.SetIsVisible(false)?;
            kids.InsertAtTop(d)?;
        }
        let frame = Frame::new(gfx, (at.w, at.h), (1.5 * scale).round(), Color::WHITE)?;
        kids.InsertAtTop(&frame.visual)?;
        Ok(Easel { visual, at, scale, base: None, live, dark, frame, shown: None, seen: Rect::default(), gone: vec![] })
    }
    pub fn fits(&self, at: Rect, scale: f32) -> bool {
        (self.at, self.scale) == (at, scale)
    }
    /// On whole pixels, or the picture would be blurred.
    fn whole(&self, r: Rect) -> Rect {
        let k = self.scale;
        rect((r.x * k).round(), (r.y * k).round(), (r.w * k).round().max(1.0), (r.h * k).round().max(1.0))
    }
    pub fn show(&mut self, gfx: &Rc<Gfx>, c: &Canvas, m: &Motion) -> Result<()> {
        let now = (c.sketch.version, Rc::as_ptr(&c.picture));
        if self.shown == Some(now) && self.base.as_ref().is_some_and(|b| !b.stale()) {
            return Ok(());
        }
        let k = self.scale;
        let (from, to) = (self.seen, self.whole(c.seen()));
        let paint = |l: &Layer| l.paint(to.w / k, to.h / k, k, |p| c.draw(p, p.area()));
        let before = self.shown.replace(now);
        self.seen = to;
        // The pencil has left another line, or the picture itself has arrived: in place.
        let stays = before.is_none_or(|b| b.0 == now.0) || c.sketch.step == Step::Drawn;
        if let Some(b) = self.base.as_ref().filter(|_| stays && from == to) {
            paint(b)?;
            return self.ink(None);
        }
        let new = gfx.layer()?;
        paint(&new)?;
        new.visual.SetOffset(Vector3 { X: to.x, Y: to.y, Z: 0.0 })?;
        self.visual.Children()?.InsertBelow(&new.visual, &self.live.visual)?;
        self.ink(None)?;
        let old = self.base.replace(new);
        let (Some(old), Some(new)) = (old, &self.base) else { return Ok(()) };
        let (on, out) = (m.panel(), m.content_out());
        let v = &new.visual;
        match c.sketch.step {
            _ if on.is_none() || stays => {}
            Step::Turned | Step::Mirrored => {
                // It is the same picture on its way round, so there is only one to be seen.
                v.SetCenterPoint(Vector3 { X: to.w / 2.0, Y: to.h / 2.0, Z: 0.0 })?;
                if c.sketch.step == Step::Turned {
                    go(v, h!("RotationAngleInDegrees"), Some(-90.0), 0.0, on, Duration::ZERO)?;
                    scale(v, Some(from.h / to.w), 1.0, on, Duration::ZERO)?;
                } else {
                    go(v, h!("Scale.X"), Some(-1.0), 1.0, on, Duration::ZERO)?;
                }
                return self.visual.Children()?.Remove(&old.visual);
            }
            Step::Cut(part) => {
                // What is left grows out of its place among the rest.
                let was = from.w / c.sketch.before().map_or(1, |v| v.size().0).max(1) as f32;
                go(v, h!("Offset.X"), Some(from.x + part.x * was), to.x, on, Duration::ZERO)?;
                go(v, h!("Offset.Y"), Some(from.y + part.y * was), to.y, on, Duration::ZERO)?;
                scale(v, Some(part.w * was / to.w), 1.0, on, Duration::ZERO)?;
            }
            Step::Opened | Step::Drawn | Step::Back => fade(v, Some(0.0), 1.0, m.content_in(), Duration::ZERO)?,
        }
        let time = if on.is_some() { out.max(m.content_in()) } else { out };
        fade(&old.visual, None, 0.0, time, Duration::ZERO)?;
        self.gone.push((old.visual.cast()?, Instant::now() + time));
        Ok(())
    }
    /// The line that is being drawn, or none any more.
    pub fn ink(&self, line: Option<(&View, &Stroke)>) -> Result<()> {
        let Some((v, s)) = line else { return self.live.visual.SetIsVisible(false) };
        let k = self.scale;
        self.live.paint(self.seen.w / k, self.seen.h / k, k, |p| lay(p, v, p.area(), s))?;
        self.live.visual.SetOffset(Vector3 { X: self.seen.x, Y: self.seen.y, Z: 0.0 })?;
        self.live.visual.SetIsVisible(true)
    }
    /// The part that would be left, in the room and in units of the page; `None`: nothing is chosen.
    pub fn choose(&self, r: Option<Rect>, m: &Motion) -> Result<()> {
        let time = m.content_out();
        let Some(r) = r.map(|r| self.whole(r)) else {
            self.dark.iter().try_for_each(|d| d.SetIsVisible(false))?;
            return self.frame.hide(time);
        };
        let s = self.seen;
        let (above, below) = (rect(s.x, s.y, s.w, r.y - s.y), rect(s.x, r.bottom(), s.w, s.bottom() - r.bottom()));
        let (left, right) = (rect(s.x, r.y, r.x - s.x, r.h), rect(r.right(), r.y, s.right() - r.right(), r.h));
        for (d, q) in self.dark.iter().zip([above, below, left, right]) {
            d.SetOffset(Vector3 { X: q.x, Y: q.y, Z: 0.0 })?;
            d.SetSize(Vector2 { X: q.w.max(0.0), Y: q.h.max(0.0) })?;
            d.SetIsVisible(true)?;
        }
        self.frame.go(r, 2.0 * self.scale, None, Duration::ZERO)
    }
    /// Take away what is out of sight. Returns when to come again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let kids = self.visual.Children();
        self.gone.retain(|(v, t)| {
            if now >= *t {
                let _ = kids.as_ref().map(|k| k.Remove(v));
            }
            now < *t
        });
        self.gone.iter().map(|g| g.1).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_is_as_large_as_it_fits() {
        let at = |w, h, turns| place((700.0, 400.0), &View { turns, ..View::of(w, h) });
        assert_eq!(at(1920, 1080, 0), rect(0.0, 3.125, 700.0, 393.75));
        assert_eq!(at(1000, 2000, 0), rect(250.0, 0.0, 200.0, 400.0));
        assert_eq!(at(1000, 2000, 1), rect(0.0, 25.0, 700.0, 350.0), "on its side it is wide");
        assert_eq!(at(20, 10, 0), rect(320.0, 185.0, 60.0, 30.0), "a tiny one stays small");
    }
}

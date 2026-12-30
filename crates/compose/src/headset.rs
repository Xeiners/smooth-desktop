//! Headphones that come in: their parts fly together, and a ring shows how full they are. All of it is moved by the
//! compositor. Sizes are physical pixels, but the drawings are in units of their own.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, go, put, span, ui_color};
use crate::painter::Painter;
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// A pair of headphones to be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub at: Rect,
    /// Two small ones, or one for the whole head.
    pub in_ears: bool,
    /// They have come. Otherwise they have just gone.
    pub here: bool,
    pub body: Color,
    pub soft: Color,
}
/// How full they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
    pub at: Rect,
    pub line: f32,
    /// From 0 to 1.
    pub value: f32,
    pub col: Color,
    pub track: Color,
}

/// The side of a drawing.
const SIDE: f32 = 60.0;
/// The light left on those that have gone.
const LEFT: f32 = 0.42;
struct Piece {
    at: Rect,
    /// Leaning to the right, in degrees.
    lean: f32,
    /// Where it comes from: left, down, and leaning.
    from: [f32; 3],
    /// Milliseconds after the first one.
    after: u64,
    draw: fn(&Painter, Color, Color),
}
/// The ears of both sides look at each other.
fn bud(p: &Painter, right: bool, body: Color, soft: Color) {
    let w = p.area().w;
    let on = |r: Rect| if right { rect(w - r.x - r.w, r.y, r.w, r.h) } else { r };
    p.fill(on(rect(13.5, 6.0, 9.0, 39.0)), 4.5, body);
    p.fill(on(rect(1.0, 1.0, 21.5, 22.0)), 10.75, body);
    p.fill(on(rect(4.5, 7.0, 4.5, 10.0)), 2.25, soft);
}
fn cup(p: &Painter, right: bool, body: Color, soft: Color) {
    let w = p.area().w;
    let on = |r: Rect| if right { rect(w - r.x - r.w, r.y, r.w, r.h) } else { r };
    p.fill(on(rect(10.0, 3.5, 6.0, 20.0)), 3.0, soft);
    p.fill(on(rect(1.0, 1.0, 11.0, 25.0)), 5.5, body);
}
const BUDS: [Piece; 2] = [
    Piece { at: rect(4.0, 7.0, 24.0, 46.0), lean: 7.0, from: [-12.0, 16.0, -26.0], after: 0, draw: |p, b, s| bud(p, false, b, s) },
    Piece { at: rect(32.0, 7.0, 24.0, 46.0), lean: -7.0, from: [12.0, 16.0, 26.0], after: 70, draw: |p, b, s| bud(p, true, b, s) },
];
const HEAD: [Piece; 3] = [
    Piece { at: rect(4.0, 4.0, 52.0, 34.0), lean: 0.0, from: [0.0, -12.0, 0.0], after: 0, draw: |p, b, _| p.arc(26.0, 26.0, 21.0, 4.5, -0.25, 0.25, b) },
    Piece { at: rect(3.0, 27.0, 17.0, 27.0), lean: 0.0, from: [-14.0, 0.0, 0.0], after: 90, draw: |p, b, s| cup(p, false, b, s) },
    Piece { at: rect(40.0, 27.0, 17.0, 27.0), lean: 0.0, from: [14.0, 0.0, 0.0], after: 90, draw: |p, b, s| cup(p, true, b, s) },
];
fn pieces(in_ears: bool) -> &'static [Piece] {
    if in_ears {
        &BUDS
    } else {
        &HEAD
    }
}
/// The same without a compositor, once everything has come to rest.
pub fn still(p: &mut Painter, pair: &Pair, gauge: Option<&Gauge>) {
    let k = pair.at.w / SIDE;
    let light = if pair.here { 1.0 } else { LEFT };
    for x in pieces(pair.in_ears) {
        p.inner(x.at.scale(k).offset(pair.at.x, pair.at.y), |p| (x.draw)(p, pair.body.alpha(light), pair.soft.alpha(light)));
    }
    if let Some(g) = gauge {
        p.ring(g.at.cx(), g.at.cy(), (g.at.w - g.line) / 2.0, g.line, g.value, g.col, g.track);
    }
}

struct Ring {
    visual: ShapeVisual,
    arc: CompositionEllipseGeometry,
    is: Gauge,
}
pub struct Headset {
    pub visual: ContainerVisual,
    is: (Pair, f32),
    _pieces: Vec<Layer>,
    ring: RefCell<Option<Ring>>,
}
impl Headset {
    /// `on` brings the parts together, or lets them go; without it they are there at once. `time` is that of the light.
    pub fn new(gfx: &Rc<Gfx>, pair: Pair, scale: f32, on: Option<Spring>, time: Duration) -> Result<Headset> {
        // The glass has to grow a little first.
        const FIRST: u64 = 110;
        let visual = gfx.compositor.CreateContainerVisual()?;
        visual.SetOffset(Vector3 { X: pair.at.x, Y: pair.at.y, Z: 0.0 })?;
        let k = pair.at.w / SIDE;
        let mut all = vec![];
        for x in pieces(pair.in_ears) {
            let l = gfx.layer()?;
            l.paint(x.at.w, x.at.h, k, |p| (x.draw)(p, pair.body, pair.soft))?;
            let v = &l.visual;
            v.SetCenterPoint(Vector3 { X: x.at.w * k / 2.0, Y: x.at.h * k / 2.0, Z: 0.0 })?;
            let rest = [(x.at.x * k).round(), (x.at.y * k).round(), x.lean];
            // Those that go drift apart by a third of the way they came.
            let away = [rest[0] + x.from[0] * k / 3.0, rest[1] + x.from[1] * k / 3.0, x.lean + x.from[2] / 3.0];
            let far = [rest[0] + x.from[0] * k, rest[1] + x.from[1] * k, x.lean + x.from[2]];
            let after = Duration::from_millis(FIRST + x.after);
            let (from, to) = if pair.here { (far, rest) } else { (rest, away) };
            for (i, n) in [h!("Offset.X"), h!("Offset.Y"), h!("RotationAngleInDegrees")].into_iter().enumerate() {
                go(v, n, on.map(|_| from[i]), to[i], on, after)?;
            }
            let light = if pair.here { (0.0, 1.0) } else { (1.0, LEFT) };
            match on {
                Some(_) => fade(v, Some(light.0), light.1, time, after)?,
                None => v.SetOpacity(light.1)?,
            }
            visual.Children()?.InsertAtTop(v)?;
            all.push(l);
        }
        Ok(Headset { visual, is: (pair, scale), _pieces: all, ring: RefCell::new(None) })
    }
    pub fn fits(&self, pair: &Pair, scale: f32) -> bool {
        self.is == (*pair, scale)
    }
    /// Fills up in `time`, from nothing or from what it was.
    pub fn fill(&self, gfx: &Gfx, to: Option<Gauge>, time: Duration) -> Result<()> {
        let mut ring = self.ring.borrow_mut();
        let was = ring.as_ref().map(|r| r.is);
        if was == to {
            return Ok(());
        }
        let kids = self.visual.Children()?;
        let Some(to) = to else {
            return ring.take().map_or(Ok(()), |r| kids.Remove(&r.visual));
        };
        let same = was.is_some_and(|w| Gauge { value: to.value, ..w } == to);
        if !same {
            if let Some(r) = ring.take() {
                kids.Remove(&r.visual)?;
            }
            let r = Ring::new(gfx, to)?;
            let at = self.is.0.at;
            r.visual.SetOffset(Vector3 { X: to.at.x - at.x, Y: to.at.y - at.y, Z: 0.0 })?;
            kids.InsertAtTop(&r.visual)?;
            fade(&r.visual, Some(0.0), 1.0, time / 4, Duration::ZERO)?;
            *ring = Some(r);
        }
        let Some(r) = ring.as_mut() else { return Ok(()) };
        r.is = to;
        let name = h!("TrimEnd");
        if time.is_zero() {
            return put(&r.arc, name, to.value);
        }
        let a = gfx.compositor.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, was.filter(|_| same).map_or(0.0, |w| w.value))?;
        a.InsertKeyFrameWithEasingFunction(1.0, to.value, &crate::glass::ease(&gfx.compositor)?)?;
        a.SetDuration(span(time))?;
        r.arc.StartAnimation(name, &a)
    }
}
impl Ring {
    fn new(gfx: &Gfx, g: Gauge) -> Result<Ring> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(Vector2 { X: g.at.w, Y: g.at.h })?;
        let middle = Vector2 { X: g.at.w / 2.0, Y: g.at.h / 2.0 };
        let r = (g.at.w - g.line) / 2.0;
        let circle = |col: Color| -> Result<(CompositionEllipseGeometry, CompositionSpriteShape)> {
            let geo = c.CreateEllipseGeometry()?;
            geo.SetCenter(middle)?;
            geo.SetRadius(Vector2 { X: r, Y: r })?;
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            s.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(col))?)?;
            s.SetStrokeThickness(g.line)?;
            visual.Shapes()?.Append(&s)?;
            Ok((geo, s))
        };
        circle(g.track)?;
        let (arc, s) = circle(g.col)?;
        arc.SetTrimEnd(0.0)?;
        s.SetStrokeStartCap(CompositionStrokeCap::Round)?;
        s.SetStrokeEndCap(CompositionStrokeCap::Round)?;
        Ok(Ring { visual, arc, is: g })
    }
}

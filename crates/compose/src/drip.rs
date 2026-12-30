//! A piece of glass that comes out of another one like a drop. A bead pushes through the edge, hangs on by a neck that gets
//! thinner, lets go and spreads out. On its way back it shrinks to a bead, touches the edge and melts into it.
//!
//! The neck is drawn once for every width of the gap. Which of the drawings shows is a formula of the two shapes, so it can
//! neither lag behind them nor come at the wrong moment. Sizes are physical pixels.
use crate::gfx::Gfx;
use crate::glass::{fade, span, ui_color, Backdrop, Glass, GlassStyle, Shape};
use smooth_motion::Drip;
use smooth_shapes::color::Palette;
use smooth_shapes::{rect, Rect};
use std::time::Duration;
use windows::core::*;
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// The space between the two when the drop is at rest, in units of the interface.
pub const GAP: f32 = 14.0;
/// The neck lets go here, and here nothing is left of it. That is a little before the drop is at rest, as both shapes lie on
/// whole pixels.
const TEARS: f32 = 9.2;
const GONE: f32 = 13.0;
/// So deep in its owner is the lower edge of a drop that has just enough above it to hold on to.
const DEEP: f32 = 20.0;
/// Half the width and the corners of the drop the drawings are made for, in units. A wider one stretches them.
const HALF: f32 = 75.0;
const ROUND: f32 = 22.0;
const MOST: f32 = 1.7;
/// How high above the edge of the owner a drawing may reach.
const HIGH: f32 = 20.0;
/// So far from the end of its owner the middle of a drop has to be, or the neck would stand on the round corner.
pub const CORNER: f32 = 50.0;
/// The neck reaches this many pixels into both shapes, over the lines around them.
const OVER: f32 = 2.0;
const FRAMES: usize = 33;

type Point = (f32, f32);
/// A curve from a point to another, and the two points that pull it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Curve {
    from: Point,
    pull: [Point; 2],
    to: Point,
}

/// Along the lower right corner of the drop: the point `s` units after its upright side ends, and which way the outline goes
/// there. Heights are counted from its lower edge.
fn outline(s: f32) -> (Point, Point) {
    let quarter = ROUND * std::f32::consts::FRAC_PI_2;
    if s <= 0.0 {
        return ((HALF, ROUND - s), (0.0, -1.0));
    }
    if s < quarter {
        let (sin, cos) = (s / ROUND).sin_cos();
        return ((HALF - ROUND + ROUND * cos, ROUND - ROUND * sin), (-sin, -cos));
    }
    (((HALF - ROUND - (s - quarter)).max(0.0), 0.0), (-1.0, 0.0))
}

/// The right side of what joins the two when the lower edge of the drop is `gap` units above the edge of its owner, or below
/// it: from the owner's edge to the narrowest place, and from the drop to there. The first leaves the edge flat, the second
/// leaves the outline of the drop in its direction, and where they meet both are upright. So all of it is one soft line.
fn side(gap: f32) -> [Curve; 2] {
    let flat = ROUND * std::f32::consts::FRAC_PI_2 + HALF - ROUND;
    let soft = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // The narrowest place, how wide the foot stands, where on the outline of the drop it ends, how high the two tips are.
    let (waist, foot, s, tips) = if gap < 0.0 {
        let (spread, round) = (12.0 * soft((gap + DEEP) / (DEEP * 0.75)), (1.0 + gap / ROUND).max(0.0));
        let (waist, top) = (HALF - 17.0 * round * round.sqrt(), spread * 1.15);
        (waist, waist + spread, ROUND + gap - top, [top * (1.0 - 0.62 * round); 2])
    } else if gap < TEARS {
        let (q, top) = (gap / TEARS, ROUND - 13.8);
        let (waist, s) = (58.0 * (1.0 - q).powf(1.25), top + (flat - 12.0 - top) * q);
        (waist, waist + 12.0, s, [(outline(s).0 .1 + gap) * (0.38 + 0.12 * q); 2])
    } else {
        // It is torn. What is left on both sides draws back.
        let left = ((GONE - gap) / (GONE - TEARS)).max(0.0);
        let (foot, tip) = (12.0 * left.powf(0.8), TEARS / 2.0 * left * left);
        (0.0, foot, flat - foot, [tip, gap - tip])
    };
    let low = Curve { from: (foot, 0.0), pull: [(foot - (foot - waist) * 0.62, 0.0), (waist, tips[0] * 0.35)], to: (waist, tips[0]) };
    let ((x, y), (dx, dy)) = outline(s);
    let (y, far) = (y + gap, (x - waist).hypot(y + gap - tips[1]) * 0.55);
    let high = Curve { from: (x, y), pull: [(x + dx * far, (y + dy * far).max(tips[1] * 0.5)), (waist, tips[1] + (y - tips[1]) * 0.35)], to: (waist, tips[1]) };
    [low, high]
}

/// Hands a figure to the compositor.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Source(ID2D1Geometry);
impl IGeometrySource2D_Impl for Source_Impl {}
impl IGeometrySource2DInterop_Impl for Source_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

fn path(gfx: &Gfx, draw: impl Fn(&ID2D1GeometrySink)) -> Result<CompositionPath> {
    unsafe {
        let g = gfx.factory.CreatePathGeometry()?;
        let s = g.Open()?;
        draw(&s.cast()?);
        s.Close()?;
        let source: IGeometrySource2D = Source(g.cast()?).into();
        CompositionPath::Create(&source)
    }
}

/// The bridge between the drop and what it comes out of.
pub struct Neck {
    pub root: ContainerVisual,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    rim: CompositionSpriteShape,
    /// Where it is on the overlay, as a formula.
    place: String,
    drop: CompositionPropertySet,
    owner: CompositionPropertySet,
    overlay: Vector2,
    up: bool,
}

impl Neck {
    /// `up`: the drop goes up from its owner. `overlay`: the size of what both are on.
    pub fn new(gfx: &Gfx, drop: &Glass, owner: &Glass, up: bool, k: f32, overlay: (f32, f32)) -> Result<Neck> {
        let c = &gfx.compositor;
        let (w, h) = (((HALF + 12.0) * MOST * 2.0 * k).ceil(), (HIGH * k).ceil() + OVER * 2.0);
        // The edges that face each other.
        let (edge, gap) =
            if up { ("(p.py - p.h * p.ay)", "((p.py - p.h * p.ay) - (g.py + g.h * (1 - g.ay)))") } else { ("(p.py + p.h * (1 - p.ay))", "((g.py - g.h * g.ay) - (p.py + p.h * (1 - p.ay)))") };
        // Under the middle of the drop, as far as the edge of the owner is straight.
        let straight = format!("Min({}, p.w / 2)", CORNER * k);
        let x = format!("Max(p.px - p.w * p.ax + {straight}, Min(p.px + p.w * (1 - p.ax) - {straight}, g.px + g.w * (0.5 - g.ax)))");
        let place = format!("Vector3({x} - {}, {edge} - {}, 0)", w / 2.0, if up { h - OVER } else { OVER });
        let root = c.CreateContainerVisual()?;
        root.SetSize(Vector2 { X: w, Y: h })?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: w, Y: h })?;
        let (backdrop, tint) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        for v in [&backdrop, &tint] {
            v.SetSize(Vector2 { X: w, Y: h })?;
            body.Children()?.InsertAtTop(v)?;
        }
        // From units above the owner's edge to pixels of this box.
        let at = |(x, y): Point| Vector2 { X: w / 2.0 + x * k, Y: if up { h - OVER - y * k } else { OVER + y * k } };
        let mirrored = |(x, y): Point| at((-x, y));
        let line = c.CreatePathGeometry()?;
        let shape = c.CreatePathGeometry()?;
        let (bodies, lines) = (c.CreatePathKeyFrameAnimation()?, c.CreatePathKeyFrameAnimation()?);
        let even = c.CreateLinearEasingFunction()?;
        for i in 0..=FRAMES {
            let u = i as f32 / FRAMES as f32;
            let [low, high] = side(u * (DEEP + GONE) - DEEP);
            let over = OVER / k;
            let bezier = |c: &Curve, f: &dyn Fn(Point) -> Vector2| D2D1_BEZIER_SEGMENT { point1: f(c.pull[0]), point2: f(c.pull[1]), point3: f(c.to) };
            let back = |c: &Curve, f: &dyn Fn(Point) -> Vector2| D2D1_BEZIER_SEGMENT { point1: f(c.pull[1]), point2: f(c.pull[0]), point3: f(c.from) };
            let whole = path(gfx, |s| unsafe {
                // Up on the right, across, and down on the left. When it is torn, the middle is a line without width.
                s.BeginFigure(at((low.from.0, -over)), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(at(low.from));
                s.AddBezier(&bezier(&low, &at));
                s.AddLine(at(high.to));
                s.AddBezier(&back(&high, &at));
                s.AddLine(at((high.from.0, high.from.1 + over)));
                s.AddLine(mirrored((high.from.0, high.from.1 + over)));
                s.AddLine(mirrored(high.from));
                s.AddBezier(&bezier(&high, &mirrored));
                s.AddLine(mirrored(low.to));
                s.AddBezier(&back(&low, &mirrored));
                s.AddLine(mirrored((low.from.0, -over)));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            })?;
            let edges = path(gfx, |s| unsafe {
                for f in [&at as &dyn Fn(Point) -> Vector2, &mirrored] {
                    for c in [&low, &high] {
                        s.BeginFigure(f(c.from), D2D1_FIGURE_BEGIN_HOLLOW);
                        s.AddBezier(&bezier(c, f));
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                }
            })?;
            if i == 0 {
                shape.SetPath(&whole)?;
                line.SetPath(&edges)?;
            }
            bodies.InsertKeyFrameWithEasingFunction(u, &whole, &even)?;
            lines.InsertKeyFrameWithEasingFunction(u, &edges, &even)?;
        }
        let clip = c.CreateGeometricClipWithGeometry(&shape)?;
        body.SetClip(&clip)?;
        let rim = c.CreateSpriteShapeWithGeometry(&line)?;
        rim.SetStrokeThickness(1.0)?;
        rim.SetIsStrokeNonScaling(true)?;
        let around = c.CreateShapeVisual()?;
        around.SetSize(Vector2 { X: w, Y: h })?;
        around.Shapes()?.Append(&rim)?;
        root.Children()?.InsertAtTop(&body)?;
        root.Children()?.InsertAtTop(&around)?;

        let n = Neck { root, backdrop, tint, rim, place, drop: drop.numbers_set(), owner: owner.numbers_set(), overlay: Vector2 { X: overlay.0, Y: overlay.1 }, up };
        let (all, deep) = ((GONE + DEEP) * k, DEEP * k);
        for (geo, a) in [(&shape, &bodies), (&line, &lines)] {
            a.SetDuration(span(Duration::from_secs(1)))?;
            geo.StartAnimation(h!("Path"), a)?;
            let turn = geo.TryGetAnimationController(h!("Path"))?;
            turn.Pause()?;
            turn.StartAnimation(h!("Progress"), &n.expr(&format!("Clamp(({gap} + {deep}) / {all}, 0, 1)"))?)?;
        }
        n.root.StartAnimation(h!("Offset"), &n.expr(&n.place)?)?;
        // Nothing before the drop has come out, nothing once it is on its own.
        n.root.StartAnimation(h!("Opacity"), &n.expr(&format!("(({gap} > -{deep}) && ({gap} < {})) ? 1 : 0", GONE * k))?)?;
        // As wide as the drop is at the moment.
        let wide = n.expr(&format!("Vector2(Clamp(g.w / {}, 0.5, {MOST}), 1)", HALF * 2.0 * k))?;
        for v in [clip.cast::<CompositionObject>()?, n.rim.cast()?] {
            v.StartAnimation(h!("Scale"), &wide)?;
        }
        clip.SetCenterPoint(Vector2 { X: w / 2.0, Y: 0.0 })?;
        n.rim.SetCenterPoint(Vector2 { X: w / 2.0, Y: 0.0 })?;
        Ok(n)
    }
    /// `g` is the drop and `p` what it comes out of.
    fn expr(&self, e: &str) -> Result<ExpressionAnimation> {
        let x = self.root.Compositor()?.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        x.SetReferenceParameter(h!("g"), &self.drop)?;
        x.SetReferenceParameter(h!("p"), &self.owner)?;
        Ok(x)
    }
    /// The same glass as the two shapes it joins: at each end it has the colour of the one there.
    pub fn style(&self, gfx: &Gfx, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &gfx.compositor;
        self.backdrop.SetBrush(&s.behind(gfx, p)?)?;
        if let Backdrop::Wallpaper(_) = s.backdrop {
            // It is drawn as if it were on the whole screen.
            self.backdrop.SetSize(self.overlay)?;
            self.backdrop.StartAnimation(h!("Offset"), &self.expr(&format!("-1 * {}", self.place))?)?;
        }
        let fall = |a, b, over: (f32, f32)| -> Result<CompositionLinearGradientBrush> {
            let g = c.CreateLinearGradientBrush()?;
            g.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
            g.SetEndPoint(Vector2 { X: 0.0, Y: 1.0 })?;
            for (at, col) in [(over.0, a), (over.1, b)] {
                g.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?)?;
            }
            Ok(g)
        };
        // Whichever is above ends with its lower colour, and the other one begins with its upper. That is over a little way
        // from the edge of the owner, as higher up it lies on the drop.
        self.tint.SetBrush(&fall(p.tint.1, p.tint.0, if self.up { (0.6, 1.0) } else { (0.0, 0.4) })?)?;
        self.rim.SetStrokeBrush(&fall(p.rim.alpha(p.rim.a * 0.3), p.rim, (0.0, 1.0))?)
    }
    /// There is nothing for it to hang on while the owner is out of sight.
    pub fn joined(&self, on: bool) -> Result<()> {
        self.root.SetIsVisible(on)
    }
}

/// How high the bead is a drop begins as, and the one it ends as.
pub const COMES: f32 = 26.0;
pub const GOES: f32 = 37.0;
/// Such a bead. It lies behind its owner, out of sight, and as near to `at` as the corners of that allow. `out`: how far the
/// owner itself is out of place, for one that is beyond the edge of the screen.
pub fn bead(owner: Rect, at: f32, up: bool, high: f32, out: f32, k: f32) -> Shape {
    let end = (CORNER * k).min(owner.w / 2.0);
    let at = at.clamp(owner.x + end, owner.right() - end);
    // Beside the middle it is smaller, or it would look out behind a corner.
    let room = ((at - owner.x).min(owner.right() - at) - 16.0 * k) * 2.0;
    let (w, h) = ((owner.w * 0.3).clamp(64.0 * k, 116.0 * k).min(room.max(64.0 * k)).min(owner.w), (high * k).min(owner.h - 6.0 * k));
    let deep = 3.0 * k + out;
    let y = if up { owner.y + deep } else { owner.bottom() - deep - h };
    Shape { rect: rect(at - w / 2.0, y, w, h), radius: h / 2.0 }
}

impl Glass {
    /// Come out of the bead and head for `to`.
    pub fn drip(&self, bead: Shape, to: Shape, how: Drip) -> Result<()> {
        self.show()?;
        self.move_to(bead, None)?;
        self.flow(to, how)?;
        // What is written on it comes when there is room for it, and its shadow when it is free.
        for v in [&self.content, &self.above] {
            fade(v, Some(0.0), 1.0, how.show.1, how.show.0)?;
        }
        self.shade(Some(0.0), 1.0, how.show.1, how.show.0)
    }
    /// It was on its way back, and is wanted after all: from where it is now.
    pub fn drip_again(&self, to: Shape, how: Drip) -> Result<()> {
        self.show()?;
        self.flow(to, Drip { fall: (Duration::ZERO, how.fall.1), spread: (Duration::ZERO, how.spread.1), swell: (Duration::ZERO, how.swell.1), ..how })?;
        for v in [&self.content, &self.above] {
            fade(v, None, 1.0, how.show.1, Duration::ZERO)?;
        }
        self.shade(None, 1.0, how.show.1, Duration::ZERO)
    }
    /// Go back into the bead, and be gone when nothing more is to be seen.
    pub fn drain(&self, bead: Shape, how: Drip) -> Result<()> {
        for v in [&self.content, &self.above] {
            fade(v, None, 0.0, how.show.1, Duration::ZERO)?;
        }
        self.shade(None, 0.0, how.show.1, Duration::ZERO)?;
        self.flow(bead, how)?;
        self.go_after(how.show.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_neck_gets_thinner_tears_and_is_gone_at_the_end() {
        const STEP: f32 = 0.1;
        let at = |i: i32| side(i as f32 * STEP);
        for i in (-DEEP / STEP) as i32..(GONE / STEP) as i32 {
            let ([low, high], [low2, high2], gap) = (at(i), at(i + 1), i as f32 * STEP);
            assert!(low2.to.0 <= low.to.0, "it never gets thicker: {gap}");
            // From the edge of the one to the outline of the other, inside the picture.
            assert!(low.from.1 == 0.0 && low.from.0 >= low.to.0 && low.from.0 <= HALF + 12.0, "{gap}");
            assert!(high.from.1 >= gap - 1e-3 && high.from.1 >= high.to.1 - 1e-3 && high.from.1 <= HIGH, "{gap}: {high:?}");
            assert!(high.pull[0].1 >= 0.0 && high.pull[0].0 >= -1e-3, "{gap}: {high:?}");
            assert!(high.from.0 >= high.to.0 && high.from.0 <= HALF + 1e-3, "{gap}: {high:?}");
            // It leaves the edge flat and stands upright in the middle, where both halves meet as long as it holds.
            assert_eq!((low.pull[0].1, low.pull[1].0), (0.0, low.to.0));
            assert!(gap >= TEARS || low.to == high.to, "{gap}");
            // Nothing jumps from one drawing to the next.
            for (a, b) in [(low.from, low2.from), (low.to, low2.to), (high.from, high2.from), (high.to, high2.to)] {
                assert!((a.0 - b.0).hypot(a.1 - b.1) < 1.6, "{gap}: {a:?} {b:?}");
            }
        }
        assert!(side(TEARS - 1.0)[0].to.0 > 0.0 && side(TEARS)[0].to.0 == 0.0);
        let [low, high] = side(GONE);
        assert!(low.from.0 < 1e-3 && low.to.1 < 1e-3 && (high.to.1 - GONE).abs() < 1e-3);
        // At rest nothing shows, wherever the pixels lie.
        for k in [0.88, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
            assert!((GAP * k).floor() >= GONE * k, "{k}");
        }
    }
    #[test]
    fn the_outline_of_the_drop_is_one_line() {
        let mut last = outline(-20.0).0;
        for i in -199..900 {
            let ((x, y), (dx, dy)) = outline(i as f32 / 10.0);
            assert!((x - last.0).hypot(y - last.1) < 0.11 && (dx.hypot(dy) - 1.0).abs() < 1e-3, "{i}");
            last = (x, y);
        }
        assert_eq!(last, (0.0, 0.0));
    }
    #[test]
    fn the_bead_is_hidden_behind_its_owner() {
        for k in [1.0, 1.25, 2.0] {
            for owner in [rect(600.0, 1000.0, 382.0 * k, 46.0 * k), rect(600.0, 1000.0, 120.0 * k, 46.0 * k), rect(0.0, 8.0, 46.0 * k, 46.0 * k)] {
                for (up, high) in [(true, COMES), (false, COMES), (true, GOES), (false, GOES)] {
                    // Wherever it is wanted: over a button at the end of the apps, or in the middle.
                    for at in [owner.x - 50.0, owner.x + 26.0 * k, owner.cx(), owner.right() + 9.0] {
                        let b = bead(owner, at, up, high, 0.0, k).rect;
                        assert!(b.x >= owner.x && b.right() <= owner.right() + 0.01 && b.y > owner.y && b.bottom() < owner.bottom(), "{b:?} in {owner:?}");
                        // Not behind a round corner, where there is room for that.
                        assert!(owner.w < 100.0 * k || b.x >= owner.x + 15.9 * k && b.right() <= owner.right() - 15.9 * k, "{b:?} in {owner:?}");
                    }
                    let far = bead(owner, owner.cx(), up, high, 100.0 * k, k).rect;
                    assert!(if up { far.y > owner.bottom() } else { far.bottom() < owner.y }, "{far:?}");
                }
            }
        }
    }
}

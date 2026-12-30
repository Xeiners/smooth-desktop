//! Small things that move on top of painted content. The compositor runs all of them; once
//! started they cost the program nothing. Sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{drive, fade, go, put, span, ui_color};
use crate::painter::TextStyle;
use smooth_motion::{Animated, Spring};
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}
fn v3(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x, Y: y, Z: 0.0 }
}

/// Move a visual to a place, on a spring or at once.
pub fn glide(v: &impl Interface, x: f32, y: f32, on: Option<Spring>) -> Result<()> {
    let v: Visual = v.cast()?;
    match on {
        Some(s) => {
            go(&v, h!("Offset.X"), None, x, Some(s), Duration::ZERO)?;
            go(&v, h!("Offset.Y"), None, y, Some(s), Duration::ZERO)
        }
        None => {
            v.SetOffset(v3(x, y))?;
            put(&v, h!("Offset.X"), x)?;
            put(&v, h!("Offset.Y"), y)
        }
    }
}

/// A rounded outline or highlight that glides from place to place.
pub struct Frame {
    pub visual: ShapeVisual,
    geo: CompositionRoundedRectangleGeometry,
    shape: CompositionSpriteShape,
    line: f32,
    at: Cell<Option<Rect>>,
    /// The corner it was last given.
    round: Cell<f32>,
}

impl Frame {
    /// `line`: thickness of the outline; 0 for a filled highlight.
    pub fn new(gfx: &Gfx, area: (f32, f32), line: f32, col: Color) -> Result<Frame> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(area.0, area.1))?;
        visual.SetOpacity(0.0)?;
        let geo = c.CreateRoundedRectangleGeometry()?;
        let shape = c.CreateSpriteShapeWithGeometry(&geo)?;
        if line > 0.0 {
            shape.SetStrokeThickness(line)?;
        }
        visual.Shapes()?.Append(&shape)?;
        let f = Frame { visual, geo, shape, line, at: Cell::new(None), round: Cell::new(0.0) };
        f.color(gfx, col)?;
        Ok(f)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        if self.line > 0.0 {
            self.shape.SetStrokeBrush(&b)
        } else {
            self.shape.SetFillBrush(&b)
        }
    }
    pub fn at(&self) -> Option<Rect> {
        self.at.get()
    }
    /// Glides when it is already showing, otherwise appears in place.
    pub fn go(&self, r: Rect, radius: f32, on: Option<Spring>, time: Duration) -> Result<()> {
        let was = self.at.replace(Some(r));
        if was == Some(r) {
            return Ok(());
        }
        let i = self.line / 2.0;
        let a = r.inset(i, i);
        let q = (radius - i).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        self.geo.SetCornerRadius(v2(q, q))?;
        self.round.set(q);
        match on.filter(|_| was.is_some()) {
            Some(k) => self.shape_to(a, k)?,
            None => {
                self.geo.SetOffset(v2(a.x, a.y))?;
                self.geo.SetSize(v2(a.w, a.h))?;
                Self::parts(a).into_iter().try_for_each(|(n, v)| put(&self.geo, n, v))?;
            }
        }
        if was.is_none() {
            fade(&self.visual, None, 1.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
    fn shape_to(&self, a: Rect, on: Spring) -> Result<()> {
        Self::parts(a).into_iter().try_for_each(|(n, v)| go(&self.geo, n, None, v, Some(on), Duration::ZERO))
    }
    fn parts(a: Rect) -> [(&'static HSTRING, f32); 4] {
        [(h!("Offset.X"), a.x), (h!("Offset.Y"), a.y), (h!("Size.X"), a.w), (h!("Size.Y"), a.h)]
    }
    /// Draw in by `by` under a finger, and out again with 0.
    pub fn squeeze(&self, by: f32, on: Option<Spring>) -> Result<()> {
        let i = self.line / 2.0 + by;
        match (self.at.get(), on) {
            (Some(r), Some(s)) => {
                // Ends stay half circles: a corner larger than half the smaller height shows points.
                let a = r.inset(i, i);
                let q = self.round.get().min(a.w / 2.0).min(a.h / 2.0).max(0.0);
                self.geo.SetCornerRadius(v2(q, q))?;
                self.shape_to(a, s)
            }
            _ => Ok(()),
        }
    }
    pub fn hide(&self, time: Duration) -> Result<()> {
        if self.at.take().is_some() {
            fade(&self.visual, None, 0.0, time, Duration::ZERO)?;
        }
        Ok(())
    }
}

/// A switch. Its knob slides to the other side while the track takes its other colour.
pub struct Switch {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    /// Of the track and the knob.
    paint: [CompositionColorBrush; 2],
    /// The left and the right edge of the knob.
    edges: RefCell<[Animated; 2]>,
    size: (f32, f32),
    colours: Cell<[Color; 2]>,
    on: Cell<bool>,
    held: Cell<bool>,
}
/// What is around the knob, as a part of the height of the track.
const AROUND: f32 = 3.5 / 24.0;

impl Switch {
    /// `colours`: of the track and the knob.
    pub fn new(gfx: &Gfx, size: (f32, f32), on: bool, colours: [Color; 2]) -> Result<Switch> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(size.0, size.1))?;
        let props = c.CreatePropertySet()?;
        let paint = [c.CreateColorBrushWithColor(ui_color(colours[0]))?, c.CreateColorBrushWithColor(ui_color(colours[1]))?];
        let (track, knob) = (c.CreateRoundedRectangleGeometry()?, c.CreateRoundedRectangleGeometry()?);
        track.SetSize(v2(size.0, size.1))?;
        track.SetCornerRadius(v2(size.1 / 2.0, size.1 / 2.0))?;
        for (geo, b) in [(&track, &paint[0]), (&knob, &paint[1])] {
            let s = c.CreateSpriteShapeWithGeometry(geo)?;
            s.SetFillBrush(b)?;
            visual.Shapes()?.Append(&s)?;
        }
        let edges = Self::ends(size, on, false);
        props.InsertScalar(h!("a"), edges[0])?;
        props.InsertScalar(h!("b"), edges[1])?;
        // The longer it is the thinner it gets, as if it were soft.
        let d = size.1 * (1.0 - 2.0 * AROUND);
        let thick = format!("({d} - Clamp((p.b - p.a - {d}) * 0.16, 0, {}))", d * 0.14);
        for (name, e) in [
            (h!("Size"), format!("Vector2(Max(p.b - p.a, {}), {thick})", d * 0.9)),
            (h!("Offset"), format!("Vector2(p.a, ({} - {thick}) / 2)", size.1)),
            (h!("CornerRadius"), format!("Vector2({thick} / 2, {thick} / 2)")),
        ] {
            let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
            e.SetReferenceParameter(h!("p"), &props)?;
            knob.StartAnimation(name, &e)?;
        }
        Ok(Switch { visual, props, paint, edges: RefCell::new(edges.map(Animated::new)), size, colours: Cell::new(colours), on: Cell::new(on), held: Cell::new(false) })
    }
    /// Where the knob begins and ends. Under a finger it reaches out to the side it can go to.
    fn ends((w, h): (f32, f32), on: bool, held: bool) -> [f32; 2] {
        let (pad, more) = (h * AROUND, if held { h * 0.17 } else { 0.0 });
        let d = h - 2.0 * pad;
        if on {
            [w - pad - d - more, w - pad]
        } else {
            [pad, pad + d + more]
        }
    }
    pub fn size(&self) -> (f32, f32) {
        self.size
    }
    pub fn on(&self) -> bool {
        self.on.get()
    }
    /// `how`: the springs of the edge that goes ahead and of the one behind it. Without them it changes at once.
    pub fn set(&self, on: bool, colours: [Color; 2], how: Option<(Spring, Spring)>, time: Duration) -> Result<()> {
        let flips = self.on.replace(on) != on;
        if self.colours.replace(colours) != colours {
            for (b, c) in self.paint.iter().zip(colours) {
                // A new colour alone is no reason to be slow.
                if flips && !time.is_zero() {
                    let a = b.Compositor()?.CreateColorKeyFrameAnimation()?;
                    // Otherwise it goes round the wheel of colours, past purple on its way from grey to blue.
                    a.SetInterpolationColorSpace(CompositionColorSpace::Rgb)?;
                    a.InsertKeyFrame(1.0, ui_color(c))?;
                    a.SetDuration(span(time))?;
                    b.StartAnimation(h!("Color"), &a)?;
                } else {
                    b.StopAnimation(h!("Color"))?;
                    b.SetColor(ui_color(c))?;
                }
            }
        }
        if flips {
            self.held.set(false);
            self.slide(how)?;
        }
        Ok(())
    }
    /// The knob feels the finger on it.
    pub fn hold(&self, down: bool, how: Option<(Spring, Spring)>) -> Result<()> {
        if self.held.replace(down) == down {
            return Ok(());
        }
        self.slide(how)
    }
    fn slide(&self, how: Option<(Spring, Spring)>) -> Result<()> {
        let (now, to) = (Instant::now(), Self::ends(self.size, self.on.get(), self.held.get()));
        let c = self.props.Compositor()?;
        let mut edges = self.edges.borrow_mut();
        // The right one is ahead on the way to the right.
        let right = to[0] + to[1] > edges[0].target() + edges[1].target();
        for (i, name) in [h!("a"), h!("b")].into_iter().enumerate() {
            if edges[i].target() != to[i] {
                drive(&c, &self.props, name, &mut edges[i], to[i], how.map(|(ahead, behind)| if (i == 1) == right { ahead } else { behind }), now)?;
            }
        }
        Ok(())
    }
}

/// Bars that dance to the music.
pub struct Wave {
    pub visual: ShapeVisual,
    props: CompositionPropertySet,
    shapes: Vec<CompositionSpriteShape>,
    /// Where each bar was last sent.
    told: Cell<[f32; 5]>,
}
const BAR: [&HSTRING; 5] = [h!("a"), h!("b"), h!("c"), h!("d"), h!("e")];

impl Wave {
    pub fn new(gfx: &Gfx, r: Rect, col: Color) -> Result<Wave> {
        let c = &gfx.compositor;
        let visual = c.CreateShapeVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        let props = c.CreatePropertySet()?;
        let step = r.w / BAR.len() as f32;
        let w = (step * 0.62).round().max(2.0);
        let mut shapes = vec![];
        for (i, n) in BAR.iter().enumerate() {
            props.InsertScalar(n, 0.0)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            geo.SetCornerRadius(v2(w / 2.0, w / 2.0))?;
            let x = (i as f32 * step + (step - w) / 2.0).round();
            let tall = format!("({w} + ({} - {w}) * p.{n})", r.h);
            for (name, e) in [(h!("Size"), format!("Vector2({w}, {tall})")), (h!("Offset"), format!("Vector2({x}, ({} - {tall}) / 2)", r.h))] {
                let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
                e.SetReferenceParameter(h!("p"), &props)?;
                geo.StartAnimation(name, &e)?;
            }
            let s = c.CreateSpriteShapeWithGeometry(&geo)?;
            visual.Shapes()?.Append(&s)?;
            shapes.push(s);
        }
        let w = Wave { visual, props, shapes, told: Cell::new([0.0; 5]) };
        w.color(gfx, col)?;
        Ok(w)
    }
    pub fn color(&self, gfx: &Gfx, col: Color) -> Result<()> {
        let b = gfx.compositor.CreateColorBrushWithColor(ui_color(col))?;
        self.shapes.iter().try_for_each(|s| s.SetFillBrush(&b))
    }
    /// Loudness of each bar, 0–1; it is reached in `time`.
    pub fn set(&self, levels: &[f32; 5], time: Duration) -> Result<()> {
        // Less than half a pixel is not to be seen.
        let mut told = self.told.get();
        let far = |was: f32, v: f32| (was - v).abs() > 0.02 || v == 0.0 && was != 0.0;
        if !told.iter().zip(levels).any(|(w, v)| far(*w, *v)) {
            return Ok(());
        }
        let c = self.props.Compositor()?;
        let line = c.CreateLinearEasingFunction()?;
        for ((n, v), was) in BAR.iter().zip(levels).zip(&mut told) {
            if !far(*was, *v) {
                continue;
            }
            *was = *v;
            let a = c.CreateScalarKeyFrameAnimation()?;
            a.InsertKeyFrameWithEasingFunction(1.0, v.clamp(0.0, 1.0), &line)?;
            a.SetDuration(span(time))?;
            self.props.StartAnimation(n, &a)?;
        }
        self.told.set(told);
        Ok(())
    }
}

/// A line of text too long for its place, passing by with soft edges.
pub struct Marquee {
    pub visual: SpriteVisual,
    _text: Layer,
    _mask: Layer,
}
impl Marquee {
    pub fn new(gfx: &Rc<Gfx>, r: Rect, scale: f32, text: &str, style: TextStyle) -> Result<Marquee> {
        let c = &gfx.compositor;
        // The edge on the left lies before the text, so its first letter is whole at rest.
        const SOFT: f32 = 8.0;
        let r = rect(r.x - SOFT * scale, r.y, r.w + SOFT * scale, r.h);
        let one = gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 36.0;
        let (w, h) = (r.w / scale, r.h / scale);
        let line = gfx.layer()?;
        line.paint(one + w, h, scale, |p| {
            p.text(text, rect(SOFT, 0.0, one, h), style);
            p.text(text, rect(SOFT + one, 0.0, one, h), style);
        })?;
        let mask = gfx.layer()?;
        mask.paint(w, h, scale, |p| {
            let white = Color::WHITE;
            p.fill_gradient(p.area(), 0.0, &[(0.0, white.alpha(0.0)), (SOFT / w, white), (0.9, white), (1.0, white.alpha(0.0))], true)
        })?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(line.brush())?;
        b.SetMask(mask.brush())?;
        let visual = c.CreateSpriteVisual()?;
        visual.SetSize(v2(r.w, r.h))?;
        visual.SetOffset(v3(r.x, r.y))?;
        visual.SetBrush(&b)?;
        // Rest, pass by, rest again.
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        let (rest, go) = (3.0, one / 32.0);
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + go), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(one * scale).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + go)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        line.brush().StartAnimation(h!("Offset.X"), &a)?;
        Ok(Marquee { visual, _text: line, _mask: mask })
    }
}

/// What two lines of text say: the line that is sung and the one after it, or a song and who sings it.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub now: String,
    pub next: String,
    /// How many seconds `now` stays.
    pub lasts: f32,
}

/// Two lines of a song. The next one moves up when it is sung, and the one after that takes its place. The lines are
/// painted once each and moved by the compositor; between two of them nothing happens at all.
pub struct Verse {
    pub visual: ContainerVisual,
    at: [Rect; 2],
    style: [TextStyle; 2],
    scale: f32,
    /// For each line the one that shows and the one that comes. They change places, so nothing is made anew.
    faces: [[Layer; 2]; 2],
    front: Cell<[usize; 2]>,
    /// Lets a long line come and go softly at both ends.
    soft: CompositionLinearGradientBrush,
    said: RefCell<Option<Said>>,
}
/// Width and height each on their own, because a bolder line gets wider than it gets taller.
fn resize(v: &SpriteVisual, from: Option<(f32, f32)>, to: (f32, f32), on: Option<Spring>) -> Result<()> {
    go(v, h!("Scale.X"), from.filter(|_| on.is_some()).map(|f| f.0), to.0, on, Duration::ZERO)?;
    go(v, h!("Scale.Y"), from.filter(|_| on.is_some()).map(|f| f.1), to.1, on, Duration::ZERO)
}
/// Light that comes and goes with something on its way. It starts as softly as it ends.
fn shine(v: &SpriteVisual, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    if time.is_zero() {
        return fade(v, None, to, time, delay);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &c.CreateCubicBezierEasingFunction(v2(0.4, 0.0), v2(0.5, 1.0))?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}
/// How far the soft edges of a long line reach, in units: on the left before the first letter.
const SOFT: [f32; 2] = [8.0, 18.0];
/// Longer than any line that is sung.
const LONGEST: f32 = 1500.0;

impl Verse {
    /// `at`: the place of each line.
    pub fn new(gfx: &Rc<Gfx>, at: [Rect; 2], scale: f32, style: [TextStyle; 2]) -> Result<Verse> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        let face = |r: Rect| -> Result<Layer> {
            let l = gfx.layer()?;
            l.visual.SetOffset(v3(r.x - (SOFT[0] * scale).round(), r.y))?;
            // They grow from where the first letter begins.
            l.visual.SetCenterPoint(v3((SOFT[0] * scale).round(), r.h / 2.0))?;
            l.visual.SetOpacity(0.0)?;
            visual.Children()?.InsertAtTop(&l.visual)?;
            Ok(l)
        };
        let faces = [[face(at[0])?, face(at[0])?], [face(at[1])?, face(at[1])?]];
        let soft = c.CreateLinearGradientBrush()?;
        soft.SetMappingMode(CompositionMappingMode::Absolute)?;
        soft.SetStartPoint(v2(0.0, 0.0))?;
        let w = at[0].w + SOFT[0] * scale;
        soft.SetEndPoint(v2(w, 0.0))?;
        for (x, a) in [(0.0, 0.0), (SOFT[0] * scale / w, 1.0), (1.0 - SOFT[1] * scale / w, 1.0), (1.0, 0.0)] {
            soft.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(x, ui_color(Color::WHITE.alpha(a)))?)?;
        }
        Ok(Verse { visual, at, style, scale, faces, front: Cell::new([0; 2]), soft, said: RefCell::new(None) })
    }
    pub fn fits(&self, at: [Rect; 2], scale: f32, style: [TextStyle; 2]) -> bool {
        (self.at, self.scale, self.style) == (at, scale, style)
    }
    /// Alone, a line stands in the middle of both places.
    fn top(&self, line: usize, said: &Said) -> f32 {
        let [a, b] = self.at;
        if line == 0 && said.next.is_empty() {
            ((a.y + b.bottom() - a.h) / 2.0).round()
        } else {
            self.at[line].y
        }
    }
    /// How much wider a line gets when it is sung: its letters become larger and bolder.
    fn grows(&self, gfx: &Rc<Gfx>, text: &str) -> f32 {
        let [now, next] = self.style.map(|s| gfx.shared.measure(text, s.size, s.weight, None).0);
        if next > 1.0 {
            now / next
        } else {
            1.0
        }
    }
    /// `on` moves the lines; without it they change at once. `scrolls`: a line that is too long passes by once, otherwise
    /// it ends with an ellipsis.
    ///
    /// The line that was next turns into the one that is sung. Its small face and its large one take the same way, equally
    /// large at every moment, and the light goes over from one to the other. So the eye sees a single line that grows.
    pub fn say(&self, gfx: &Rc<Gfx>, to: &Said, on: Option<Spring>, scrolls: bool) -> Result<()> {
        let was = self.said.replace(Some(to.clone()));
        let stale = self.faces.iter().flatten().any(|l| l.stale());
        // Quick words leave less time for the way.
        let on = on.filter(|_| was.is_some() && !stale).map(|s| Spring::new(s.omega * (0.9 / to.lasts.max(0.1)).clamp(1.0, 2.5), s.zeta));
        let beats = |n: f32| on.map_or(Duration::ZERO, |s| s.period().mul_f32(n));
        // The line that was next is sung now.
        let up = was.as_ref().filter(|w| w.next == to.now && w.now != to.now && on.is_some());
        let step = self.at[1].y - self.at[0].y;
        let (wider, taller) = (up.map_or(1.0, |_| self.grows(gfx, &to.now)), self.style[0].size / self.style[1].size);
        // Where one line has to be to lie on the other.
        let onto = |line: usize, other: usize, said: &Said| self.top(other, said) + (self.at[other].h - self.at[line].h) / 2.0;
        for line in 0..2 {
            let text = |s: &Said| if line == 0 { s.now.clone() } else { s.next.clone() };
            let y = self.top(line, to);
            let old = was.as_ref().map(|w| (text(w), self.top(line, w)));
            let mut front = self.front.get();
            if !stale && old.as_ref().is_some_and(|o| o.0 == text(to)) {
                if old.is_some_and(|o| o.1 != y) {
                    go(&self.faces[line][front[line]].visual, h!("Offset.Y"), None, y, on, Duration::ZERO)?;
                }
                continue;
            }
            let leaves = &self.faces[line][front[line]].visual;
            front[line] ^= 1;
            self.front.set(front);
            let comes = &self.faces[line][front[line]];
            if on.is_some() {
                let top = old.map_or(y, |o| o.1);
                let (end, size) = match (line, up) {
                    (1, Some(_)) => (onto(1, 0, to), (wider, taller)),
                    (0, _) => (top - step * 0.8, (0.96, 0.96)),
                    _ => (top - step * 0.4, (1.0, 1.0)),
                };
                go(leaves, h!("Offset.Y"), None, end, on, Duration::ZERO)?;
                resize(leaves, None, size, on)?;
            }
            // The small face stays until the large one can be seen.
            let wait = if line == 1 && up.is_some() { 0.5 } else { 0.0 };
            shine(leaves, None, 0.0, beats(2.2), beats(wait))?;
            self.write(gfx, comes, line, &text(to), if scrolls && line == 0 { Some(to.lasts) } else { None })?;
            let (from, size, late) = match (line, up) {
                (0, Some(w)) => (onto(0, 1, w), (1.0 / wider, 1.0 / taller), 0.0),
                // Its place has to be free first.
                (1, Some(_)) => (y + step * 0.7, (1.0, 1.0), 0.8),
                _ => (y + step * 0.6, (1.0, 1.0), 0.0),
            };
            go(&comes.visual, h!("Offset.Y"), on.map(|_| from), y, on, beats(late))?;
            resize(&comes.visual, Some(size), (1.0, 1.0), on)?;
            shine(&comes.visual, on.map(|_| 0.0), 1.0, beats(if up.is_some() && line == 0 { 2.4 } else { 3.6 }), beats(late))?;
        }
        Ok(())
    }
    fn write(&self, gfx: &Rc<Gfx>, l: &Layer, line: usize, text: &str, lasts: Option<f32>) -> Result<()> {
        let (r, k, style) = (self.at[line], self.scale, self.style[line]);
        let (w, h) = (r.w / k, r.h / k);
        let long = if text.is_empty() { 0.0 } else { gfx.shared.measure(text, style.size, style.weight, None).0.ceil() + 1.0 };
        let lasts = lasts.filter(|_| long > w);
        let room = if lasts.is_some() { long.min(LONGEST) } else { w };
        l.paint(SOFT[0] + room, h, k, |p| p.text(text, rect(SOFT[0], 0.0, room, h), style))?;
        put(l.brush(), h!("Offset.X"), 0.0)?;
        let Some(lasts) = lasts else { return l.visual.SetBrush(l.brush()) };
        let c = &gfx.compositor;
        l.visual.SetSize(v2(r.w + (SOFT[0] * k).round(), r.h))?;
        let b = c.CreateMaskBrush()?;
        b.SetSource(l.brush())?;
        b.SetMask(&self.soft)?;
        l.visual.SetBrush(&b)?;
        // Rest, pass by, and stay at the end, which is reached before the line is over.
        let far = room - w + SOFT[1];
        let rest = (lasts * 0.2).clamp(0.1, 1.6);
        let pass = (far / 38.0).min((lasts * 0.65).max(0.4));
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(rest / (rest + pass), 0.0)?;
        a.InsertKeyFrameWithEasingFunction(1.0, -(far * k).round(), &linear)?;
        a.SetDuration(span(Duration::from_secs_f32(rest + pass)))?;
        l.brush().StartAnimation(h!("Offset.X"), &a)
    }
}

/// Let a strip of scrolled content fade out at the edges of its view instead of being cut off.
/// `scroller` moves the strips, `y` is the strip's place on it, `view` and `total` are heights.
pub fn soft_edges(gfx: &Gfx, strip: &Layer, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    let c = &gfx.compositor;
    let g = c.CreateLinearGradientBrush()?;
    g.SetMappingMode(CompositionMappingMode::Absolute)?;
    g.SetStartPoint(v2(0.0, 0.0))?;
    g.SetEndPoint(v2(0.0, view))?;
    let expr = |e: String| -> Result<ExpressionAnimation> {
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
        e.SetReferenceParameter(h!("s"), scroller)?;
        Ok(e)
    };
    // Nothing fades at an end that has been reached.
    let top = format!("Clamp(-s.Offset.Y, 0, {soft}) / {view}");
    let bottom = format!("1 - Clamp({total} - {view} + s.Offset.Y, 0, {soft}) / {view}");
    for (a, at) in [(0.0, None), (1.0, Some(top)), (1.0, Some(bottom)), (0.0, None)] {
        let last = g.ColorStops()?.Size()? == 3;
        let s = c.CreateColorGradientStopWithOffsetAndColor(last as u8 as f32, ui_color(Color::WHITE.alpha(a)))?;
        if let Some(e) = at {
            s.StartAnimation(h!("Offset"), &expr(e)?)?;
        }
        g.ColorStops()?.Append(&s)?;
    }
    g.StartAnimation(h!("Offset"), &expr(format!("Vector2(0, -s.Offset.Y - {y})"))?)?;
    let b = c.CreateMaskBrush()?;
    b.SetSource(strip.brush())?;
    b.SetMask(&g)?;
    strip.visual.SetBrush(&b)
}

/// The same for something small that lies on such a strip and is not part of its picture: it fades as a whole.
/// `y` is the middle of it on the scroller.
pub fn soft_edge(gfx: &Gfx, v: &Visual, scroller: &Visual, y: f32, view: f32, total: f32, soft: f32) -> Result<()> {
    if total <= view {
        v.StopAnimation(h!("Opacity"))?;
        return v.SetOpacity(1.0);
    }
    let top = format!("Clamp(({y} + s.Offset.Y) / Max(Clamp(-s.Offset.Y, 0, {soft}), 0.01), 0, 1)");
    let bottom = format!("Clamp(({view} - {y} - s.Offset.Y) / Max(Clamp({total} - {view} + s.Offset.Y, 0, {soft}), 0.01), 0, 1)");
    let e = gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("{top} * {bottom}")))?;
    e.SetReferenceParameter(h!("s"), scroller)?;
    v.StartAnimation(h!("Opacity"), &e)
}

/// The blinking line in a text field.
pub struct Caret {
    pub visual: SpriteVisual,
}
impl Caret {
    pub fn new(gfx: &Gfx, col: Color) -> Result<Caret> {
        let visual = gfx.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&gfx.compositor.CreateColorBrushWithColor(ui_color(col))?)?;
        Ok(Caret { visual })
    }
    /// Every move starts the blink over, so it is always visible while typing.
    pub fn place(&self, r: Rect) -> Result<()> {
        self.visual.SetOffset(v3(r.x.round(), r.y.round()))?;
        self.visual.SetSize(v2(r.w.max(1.0).round(), r.h.round()))?;
        let c = self.visual.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        let step = c.CreateStepEasingFunctionWithStepCount(1)?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrameWithEasingFunction(0.5, 0.0, &step)?;
        a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &step)?;
        a.SetDuration(span(Duration::from_millis(1060)))?;
        a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
        self.visual.StartAnimation(h!("Opacity"), &a)
    }
}

/// How far the pointer reaches: icons near it grow. One per bar.
pub struct Lens {
    pub props: CompositionPropertySet,
}
impl Lens {
    pub fn new(gfx: &Gfx) -> Result<Lens> {
        let props = gfx.compositor.CreatePropertySet()?;
        props.InsertScalar(h!("x"), 0.0)?;
        props.InsertScalar(h!("k"), 0.0)?;
        Ok(Lens { props })
    }
    /// Let a visual centred at `x` (in the lens' coordinates) grow up to `max` times.
    pub fn attach(&self, v: &Visual, reach: f32, max: f32) -> Result<()> {
        let c = v.Compositor()?;
        let near = "Max(0, 1 - Abs(this.Target.Offset.X + this.Target.Size.X / 2 - l.x) / r)";
        let e = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1 + l.k * m * {near} * {near} * (3 - 2 * {near}), 1)")))?;
        e.SetReferenceParameter(h!("l"), &self.props)?;
        e.SetScalarParameter(h!("r"), reach)?;
        e.SetScalarParameter(h!("m"), max - 1.0)?;
        v.StartAnimation(h!("Scale"), &e)
    }
    pub fn follow(&self, x: f32) -> Result<()> {
        self.props.InsertScalar(h!("x"), x)
    }
    /// 1 while the pointer is over the bar, 0 otherwise.
    pub fn strength(&self, k: f32, time: Duration) -> Result<()> {
        let c = self.props.Compositor()?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(1.0, k)?;
        a.SetDuration(span(time.max(Duration::from_millis(1))))?;
        self.props.StartAnimation(h!("k"), &a)
    }
}

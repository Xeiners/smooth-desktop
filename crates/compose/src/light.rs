//! Light that gathers under the pointer while something is dragged over the places it can go to. Each place shows the part
//! of it that falls there, the chosen one in full, so it seems to pass below all of them. It hangs on the pointer by springs
//! and the compositor moves it: nothing is painted on the way. On the screen sizes are physical pixels.
use crate::gfx::Gfx;
use crate::glass::{fade, go, ui_color};
use crate::painter::Painter;
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::Rect;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The places, what each of them is made of, and which one is chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Lights {
    pub places: Vec<(Rect, f32)>,
    pub ground: Color,
    pub on: Option<usize>,
    pub accent: Color,
    pub dark: bool,
}
impl Lights {
    fn strength(&self, place: usize) -> f32 {
        if self.on == Some(place) {
            1.0
        } else {
            SPILL
        }
    }
    /// The wide one, the one in its middle, and the one along the edges: how far each reaches, and its colours from the middle.
    fn all(&self) -> [(f32, Vec<(f32, Color)>); 3] {
        let (a, white) = (self.accent, Color::WHITE);
        // Away from the middle it turns a little towards the next colour of the rainbow.
        let (h, s, l) = a.hsl();
        let far = Color::from_hsl(h + TURN, s, l);
        if self.dark {
            [(330.0, falloff(a.mix(white, 0.3), far, 0.58)), (120.0, falloff(white, white, 0.36)), (300.0, falloff(white, far, 0.95))]
        } else {
            [(330.0, falloff(a, far, 0.50)), (100.0, falloff(white, white, 0.42)), (300.0, falloff(a, far, 0.95))]
        }
    }
}
/// From the middle to nothing without a step anywhere: the eye finds every bend in a gradient.
fn falloff(from: Color, to: Color, most: f32) -> Vec<(f32, Color)> {
    let at = |i: usize| {
        let t = i as f32 / STOPS as f32;
        (t, from.mix(to, (1.6 * t).min(1.0)).alpha(most * (1.0 - t).powi(2) * (1.0 + 2.0 * t) * (1.0 - 0.35 * t)))
    };
    (0..=STOPS).map(at).collect()
}
const STOPS: usize = 12;
const TURN: f32 = 32.0;

/// How much of it falls on a place that is not the chosen one.
const SPILL: f32 = 0.3;
const LINE: f32 = 1.5;

/// The same without a compositor, with the pointer at a point.
pub fn still(p: &Painter, l: &Lights, at: (f32, f32)) {
    for (i, (r, q)) in l.places.iter().enumerate() {
        p.fill(*r, *q, l.ground);
        for (n, (reach, stops)) in l.all().into_iter().enumerate() {
            let k = l.strength(i);
            let stops: Vec<_> = stops.into_iter().map(|(t, c)| (t, c.alpha(c.a * k))).collect();
            p.shine(*r, *q, at, reach, &stops, (n == 2).then_some(LINE));
        }
    }
}

pub struct Glow {
    pub visual: ContainerVisual,
    /// Where both lights are: the one in the middle is ahead of the wide one.
    spot: CompositionPropertySet,
    /// All that shines on each place.
    lit: Vec<ContainerVisual>,
    of: Lights,
    scale: f32,
    at: Option<(f32, f32)>,
}
impl Glow {
    /// Dark, until the pointer is there.
    pub fn new(gfx: &Gfx, of: &Lights, k: f32) -> Result<Glow> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        let spot = c.CreatePropertySet()?;
        for n in NAMES {
            spot.InsertScalar(n, 0.0)?;
        }
        let expr = |e: String| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(&HSTRING::from(e))?;
            x.SetReferenceParameter(h!("s"), &spot)?;
            Ok(x)
        };
        let brush = |stops: &[(f32, Color)]| -> Result<CompositionRadialGradientBrush> {
            let b = c.CreateRadialGradientBrush()?;
            for (t, col) in stops {
                b.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(*t, ui_color(*col))?)?;
            }
            Ok(b)
        };
        let [wide, middle, edge] = of.all();
        let (soft, bright) = (brush(&wide.1)?, brush(&middle.1)?);
        let mut lit = vec![];
        for (r, q) in &of.places {
            let (x, y, size) = (r.x * k, r.y * k, Vector2 { X: r.w * k, Y: r.h * k });
            let place = c.CreateContainerVisual()?;
            place.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
            place.SetSize(size)?;
            let shape = |by: f32| -> Result<CompositionRoundedRectangleGeometry> {
                let g = c.CreateRoundedRectangleGeometry()?;
                g.SetOffset(Vector2 { X: by, Y: by })?;
                g.SetSize(Vector2 { X: size.X - 2.0 * by, Y: size.Y - 2.0 * by })?;
                g.SetCornerRadius(Vector2 { X: q * k - by, Y: q * k - by })?;
                Ok(g)
            };
            place.SetClip(&c.CreateGeometricClipWithGeometry(&shape(0.0)?)?)?;
            if of.ground.a > 0.0 {
                let ground = c.CreateSpriteVisual()?;
                ground.SetSize(size)?;
                ground.SetBrush(&c.CreateColorBrushWithColor(ui_color(of.ground))?)?;
                place.Children()?.InsertAtTop(&ground)?;
            }
            let all = c.CreateContainerVisual()?;
            all.SetSize(size)?;
            all.SetOpacity(0.0)?;
            for (reach, b, at) in [(wide.0, &soft, "wx - {x}, s.wy - {y}"), (middle.0, &bright, "mx - {x}, s.my - {y}")] {
                let half = reach * k;
                let v = c.CreateSpriteVisual()?;
                v.SetSize(Vector2 { X: 2.0 * half, Y: 2.0 * half })?;
                v.SetBrush(b)?;
                let at = at.replace("{x}", &(x + half).to_string()).replace("{y}", &(y + half).to_string());
                v.StartAnimation(h!("Offset"), &expr(format!("Vector3(s.{at}, 0)"))?)?;
                all.Children()?.InsertAtTop(&v)?;
            }
            // The edge catches the light as well.
            let line = brush(&edge.1)?;
            line.SetMappingMode(CompositionMappingMode::Absolute)?;
            line.SetEllipseRadius(Vector2 { X: edge.0 * k, Y: edge.0 * k })?;
            line.StartAnimation(h!("EllipseCenter"), &expr(format!("Vector2(s.mx - {x}, s.my - {y})"))?)?;
            let s = c.CreateSpriteShapeWithGeometry(&shape(LINE * k / 2.0)?)?;
            s.SetStrokeThickness(LINE * k)?;
            s.SetStrokeBrush(&line)?;
            let rim = c.CreateShapeVisual()?;
            rim.SetSize(size)?;
            rim.Shapes()?.Append(&s)?;
            all.Children()?.InsertAtTop(&rim)?;
            place.Children()?.InsertAtTop(&all)?;
            visual.Children()?.InsertAtTop(&place)?;
            lit.push(all);
        }
        Ok(Glow { visual, spot, lit, of: of.clone(), scale: k, at: None })
    }
    /// Whether it is made for these places; which of them is chosen makes no difference.
    pub fn fits(&self, of: &Lights, k: f32) -> bool {
        self.scale == k && self.of == Lights { on: self.of.on, ..of.clone() }
    }
    pub fn choose(&mut self, on: Option<usize>, time: Duration) -> Result<()> {
        if std::mem::replace(&mut self.of.on, on) == on || self.at.is_none() {
            return Ok(());
        }
        self.burn(time)
    }
    /// The pointer is here, or has gone. Both lights go after it: the one in the middle on the first spring.
    pub fn follow(&mut self, at: Option<(f32, f32)>, springs: Option<(Spring, Spring)>, time: Duration) -> Result<()> {
        let was = std::mem::replace(&mut self.at, at);
        if was == at {
            return Ok(());
        }
        if let Some((x, y)) = at {
            // It comes up where the pointer is, and does not fly in from where it was last.
            let on = springs.filter(|_| was.is_some());
            for (i, name) in NAMES.iter().enumerate() {
                go(&self.spot, name, None, if i % 2 == 0 { x } else { y }, on.map(|s| if i < 2 { s.1 } else { s.0 }), Duration::ZERO)?;
            }
        }
        if was.is_some() != at.is_some() {
            self.burn(time)?;
        }
        Ok(())
    }
    fn burn(&self, time: Duration) -> Result<()> {
        for (i, v) in self.lit.iter().enumerate() {
            fade(v, None, if self.at.is_some() { self.of.strength(i) } else { 0.0 }, time, Duration::ZERO)?;
        }
        Ok(())
    }
}
/// Of the wide light, then of the one in its middle.
const NAMES: [&HSTRING; 4] = [h!("wx"), h!("wy"), h!("mx"), h!("my")];

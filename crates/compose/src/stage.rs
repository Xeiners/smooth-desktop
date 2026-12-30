//! What a song stands on: its cover, on a ground made of the same picture out of focus. While the song plays the ground
//! drifts, and the next song fades in over this one. The pictures are painted once for each song, and the compositor
//! does the rest. On the screen sizes are physical pixels.
use crate::gfx::{Gfx, Layer};
use crate::glass::{fade, scale, span};
use crate::painter::{Bitmap, Painter};
use smooth_motion::Spring;
use smooth_shapes::color::Color;
use smooth_shapes::{rect, Rect};
use std::rc::Rc;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// The ground, the picture on it, and their corners.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub card: Rect,
    pub round: f32,
    pub art: Rect,
    pub corner: f32,
}
#[derive(Clone)]
pub struct Scene {
    pub at: Place,
    pub art: Rc<Bitmap>,
    pub haze: Rc<Bitmap>,
    pub plays: bool,
}

/// Room for the shadow around the picture.
const ROOM: f32 = 12.0;
/// How large the picture is while the song rests.
const RESTS: f32 = 0.93;
/// As many pixels are enough for something without any edges.
const SOFT: f32 = 160.0;
/// Both layers of the ground: how far beside the middle, at what angle, how strong, and how long they take to turn round once.
/// They go against each other, so nobody sees anything turn.
const LAYERS: [(f32, f32, f32, f32); 2] = [(0.0, 0.0, 1.0, 74.0), (0.16, 150.0, 0.55, -101.0)];

fn picture(p: &Painter, art: &Bitmap, r: Rect, corner: f32) {
    for i in 1..=8 {
        let by = i as f32 * 1.2;
        p.fill(rect(r.x - by, r.y - by + 2.5, r.w + 2.0 * by, r.h + 2.0 * by), corner + by, Color::BLACK.alpha(0.042));
    }
    p.image(art, r, corner, 1.0);
}
/// The same without a compositor.
pub fn still(p: &Painter, s: &Scene) {
    p.image(&s.haze, s.at.card, s.at.round, 1.0);
    picture(p, &s.art, s.at.art, s.at.corner);
}

/// One song.
struct Song {
    holder: ContainerVisual,
    ground: Layer,
    others: Vec<SpriteVisual>,
    art: Layer,
    of: Rc<Bitmap>,
    /// Is the picture taken away?
    bare: bool,
}
impl Song {
    fn grounds(&self) -> impl Iterator<Item = (&SpriteVisual, f32)> {
        std::iter::once(&self.ground.visual).chain(&self.others).zip(LAYERS.iter().map(|l| l.3))
    }
}
pub struct Stage {
    pub visual: ContainerVisual,
    at: Place,
    scale: f32,
    song: Option<Song>,
    /// Does it play, and does the ground drift? `None`: nobody has said yet.
    on: Option<(bool, bool)>,
}
impl Stage {
    pub fn new(gfx: &Gfx, at: Place, scale: f32) -> Result<Stage> {
        let c = &gfx.compositor;
        let visual = c.CreateContainerVisual()?;
        let r = at.card;
        visual.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0.0 })?;
        visual.SetSize(Vector2 { X: r.w, Y: r.h })?;
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetSize(Vector2 { X: r.w, Y: r.h })?;
        shape.SetCornerRadius(Vector2 { X: at.round, Y: at.round })?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        Ok(Stage { visual, at, scale, song: None, on: None })
    }
    pub fn fits(&self, at: Place, scale: f32) -> bool {
        (self.at, self.scale) == (at, scale)
    }
    /// Bring this song in `time`. What it takes the place of is to be taken away after that.
    pub fn show(&mut self, gfx: &Rc<Gfx>, s: &Scene, time: Duration) -> Result<Option<Visual>> {
        if self.song.as_ref().is_some_and(|n| Rc::ptr_eq(&n.of, &s.art) && !n.art.stale()) {
            return Ok(None);
        }
        let c = &gfx.compositor;
        let holder = c.CreateContainerVisual()?;
        let kids = holder.Children()?;
        let card = self.at.card;
        let ground = gfx.layer()?;
        ground.paint(SOFT, SOFT, 1.0, |p| p.image(&s.haze, p.area(), 0.0, 1.0))?;
        ground.stretch()?;
        let mut others = vec![];
        for (i, (beside, turn, light, _)) in LAYERS.into_iter().enumerate() {
            let v = if i == 0 { ground.visual.clone() } else { c.CreateSpriteVisual()? };
            v.SetBrush(ground.brush())?;
            // However it is turned, it reaches the furthest corner.
            let x = card.w * (0.5 + beside);
            let half = (x.hypot(card.h / 2.0) * 1.02).ceil();
            v.SetSize(Vector2 { X: 2.0 * half, Y: 2.0 * half })?;
            v.SetOffset(Vector3 { X: x - half, Y: card.h / 2.0 - half, Z: 0.0 })?;
            v.SetCenterPoint(Vector3 { X: half, Y: half, Z: 0.0 })?;
            v.SetRotationAngleInDegrees(turn)?;
            v.SetOpacity(light)?;
            kids.InsertAtTop(&v)?;
            if i > 0 {
                others.push(v);
            }
        }
        let (art, r, k) = (gfx.layer()?, self.at.art, self.scale);
        let (w, h) = (r.w / k + 2.0 * ROOM, r.h / k + 2.0 * ROOM);
        art.paint(w, h, k, |p| picture(p, &s.art, p.area().inset(ROOM, ROOM), self.at.corner / k))?;
        let room = (ROOM * k).round();
        art.visual.SetOffset(Vector3 { X: r.x - card.x - room, Y: r.y - card.y - room, Z: 0.0 })?;
        art.visual.SetCenterPoint(Vector3 { X: room + r.w / 2.0, Y: room + r.h / 2.0, Z: 0.0 })?;
        kids.InsertAtTop(&art.visual)?;
        self.visual.Children()?.InsertAtTop(&holder)?;
        let new = Song { holder, ground, others, art, of: s.art.clone(), bare: false };
        let old = self.song.replace(new);
        self.on = None;
        if let (Some(_), Some(new)) = (&old, &self.song) {
            fade(&new.holder, Some(0.0), 1.0, time, Duration::ZERO)?;
        }
        old.map(|o| o.holder.cast()).transpose()
    }
    /// Only the ground, without the picture on it.
    pub fn bare(&mut self, bare: bool) -> Result<()> {
        match &mut self.song {
            Some(s) if s.bare != bare => {
                s.bare = bare;
                s.art.visual.SetOpacity(if bare { 0.0 } else { 1.0 })
            }
            _ => Ok(()),
        }
    }
    /// The picture steps back while the song rests, and the ground stays where it has got to.
    pub fn play(&mut self, plays: bool, drifts: bool, spring: Option<Spring>) -> Result<()> {
        let to = (plays, plays && drifts);
        let (Some(song), true) = (&self.song, self.on != Some(to)) else { return Ok(()) };
        // One that has just come is there already as it should be.
        scale(&song.art.visual, None, if plays { 1.0 } else { RESTS }, spring.filter(|_| self.on.is_some()), Duration::ZERO)?;
        let name = h!("RotationAngleInDegrees");
        for (v, round) in song.grounds() {
            if !to.1 {
                if self.on.is_some_and(|o| o.1) {
                    v.StopAnimation(name)?;
                }
                continue;
            }
            let c = v.Compositor()?;
            let a = c.CreateScalarKeyFrameAnimation()?;
            let linear = c.CreateLinearEasingFunction()?;
            a.InsertExpressionKeyFrame(0.0, h!("this.StartingValue"))?;
            a.InsertExpressionKeyFrameWithEasingFunction(1.0, &HSTRING::from(format!("this.StartingValue + {}", 360.0 * round.signum())), &linear)?;
            a.SetDuration(span(Duration::from_secs_f32(round.abs())))?;
            a.SetIterationBehavior(AnimationIterationBehavior::Forever)?;
            v.StartAnimation(name, &a)?;
        }
        self.on = Some(to);
        Ok(())
    }
}

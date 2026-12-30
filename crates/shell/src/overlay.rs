//! One screen: its two windows, the islands and whatever is open above them.
use crate::clips::{Flight, Hanging};
use crate::layout;
use crate::state::*;
use crate::surface::{px, Cx, Place, Surface};
use crate::ui::{Ctx, Spot};
use crate::views;
use crate::win;
use smooth_compose::drip::{bead, Neck, COMES, GOES};
use smooth_compose::parts::{Frame, Lens};
use smooth_compose::play::{Away, Carrier, Held, Touch};
use smooth_compose::{Backdrop, Bitmap, Coming, Gfx, GlassStyle, Layer, Path, Shape, Thumbs};
use smooth_core::config::{Edge, Hide, Island, Lyrics};
use smooth_core::{rect, Rect};
use smooth_motion::{Drip, Motion};
use smooth_platform::taskbar::Strip;
use smooth_platform::util::Monitor;
use smooth_platform::wins::Landing;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;

/// Something open on a screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub what: What,
    pub monitor: isize,
    /// What it belongs to: an island, a button, the point of a click.
    pub from: Rect,
}

/// A window taken from the bar by its picture, on its way to another place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cargo {
    pub win: isize,
    /// The pointer, on the desktop, and where on the picture it holds it, in units of the interface.
    pub at: (i32, i32),
    pub grip: (f32, f32),
    /// The part of the desktop where letting go puts it back.
    pub home: Rect,
    /// Where it goes when it is let go now, if anywhere.
    pub to: Option<Landing>,
}

/// How far beyond the edge of the screen a hidden bar waits.
const FAR: f32 = 76.0;
/// So long an island takes to come back from there.
const COMING: Duration = Duration::from_millis(600);

/// Take a panel away: a drop back into its bead, and anything else fades. First its bead, and how far the island it is in is out of its
/// place, and then whether it hangs on by another drop: it goes along with the end of that.
fn leave(s: Surface, (from, rides): (Option<(Shape, f32)>, bool), motion: Motion, leaving: &mut Vec<(Surface, Option<Carrier>)>) -> Result<()> {
    match (&s.neck, motion.drain(), from) {
        (Some(_), Some(how), Some((bead, _))) if rides => s.glass.drain(bead, how.riding())?,
        (Some(n), Some(how), Some((bead, out))) => {
            n.joined(out == 0.0)?;
            s.glass.drain(bead, how)?;
        }
        _ => s.glass.pop_out(motion.popover().mul_f32(0.8))?,
    }
    leaving.push((s, None));
    Ok(())
}
/// One that was just going is wanted after all, or another out of the same island.
fn take_back(s: &Surface, from: Option<(Shape, f32)>, rides: bool, how: Option<Drip>) -> Result<()> {
    if let Some(n) = &s.neck {
        n.joined(rides || from.is_some_and(|f| f.1 == 0.0))?;
    }
    match how {
        Some(how) => s.glass.drip_again(s.glass.target(), how),
        None => s.glass.show(),
    }
}
/// Which island a panel grows out of, if it does.
pub fn grows_from(st: &State, w: &What) -> Option<Island> {
    panel_owner(w).filter(|_| matches!(w, What::Shot | What::Retouch(true) | What::Quick(_)) && !st.cfg.bar.floating_panels)
}
/// Which one a panel comes out of like a drop, if it does. The bar stays as it is under it, and what was clicked to open the panel is
/// there to close it.
pub fn drips_from(st: &State, w: &What) -> Option<Island> {
    match w {
        What::Find => Some(Island::Pill),
        What::Seek => Some(Island::Apps),
        What::Shot | What::Retouch(true) => None,
        w => panel_owner(w).filter(|_| grows_from(st, w).is_none()),
    }
}

/// Do all the words of a song stand beside this panel? These are equally large, so from one to the other the words do not move.
fn has_words(w: &What) -> bool {
    matches!(w, What::Home | What::Zone | What::Drop)
}

/// The island a panel belongs to, however it opens.
pub fn panel_owner(w: &What) -> Option<Island> {
    match w {
        w if w.hangs_off_the_pill() => Some(Island::Pill),
        What::Start => Some(Island::Apps),
        What::Shot | What::Retouch(true) => Some(Island::Shot),
        What::Quick(_) => Some(Island::Status),
        _ => None,
    }
}
pub fn in_the_middle(w: &What) -> bool {
    matches!(w, What::Settings(_) | What::Welcome(_) | What::Switcher)
}

/// How much of the bar a screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Here,
    /// Only what has something to say: the pill, a screenshot, or both.
    News {
        pill: bool,
        shot: bool,
    },
    /// Nothing of it, but there is a panel in the middle of the screen.
    Panel,
    /// Nothing at all, and the window is gone too.
    Gone,
}

/// What decides about that.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    /// The bar is not wanted right now.
    pub away: bool,
    /// The pointer called it back.
    pub revealed: bool,
    /// Something belonging to the bar is open.
    pub used: bool,
    pub middle: bool,
    /// The pill has something to say.
    pub news: bool,
    /// There is a screenshot to take along.
    pub shot: bool,
}
impl Side {
    pub fn of(s: Scene) -> Side {
        match s {
            _ if !s.away || s.revealed || s.used => Side::Here,
            _ if s.news || s.shot => Side::News { pill: s.news, shot: s.shot },
            _ if s.middle => Side::Panel,
            _ => Side::Gone,
        }
    }
    pub fn shows(self, i: Island) -> bool {
        match self {
            Side::Here => true,
            Side::News { pill, shot } => pill && i == Island::Pill || shot && i == Island::Shot,
            Side::Panel | Side::Gone => false,
        }
    }
}

#[derive(Default, Clone)]
pub struct Shown {
    pub panel: Option<Panel>,
    pub menu: Option<Panel>,
    pub tip: Option<Panel>,
    /// The colour preview outlives hover and the bar itself.
    pub picker: Option<Panel>,
    /// Where the lyrics are while they are being dragged; see `Bar::lyrics_at`.
    pub lyrics: Option<[f32; 2]>,
    /// An island under the pointer while it is being dragged, and the pointer's place.
    pub held: Option<(Island, f32)>,
    pub cargo: Option<Cargo>,
}

/// The layers of a screen, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Menu,
    /// The lyrics in an island of their own.
    Lyrics,
    Sheet,
    Pop,
    /// The line of the search, over Start.
    Seek,
    /// All the words of a song, beside the home panel.
    Beside,
    Bar(Island),
}

pub struct Overlay {
    pub m: Monitor,
    pub scale: f32,
    pub ctx: Ctx,
    pub show: isize,
    pub input: isize,
    pub input_bounds: (i32, i32, i32, i32),
    gfx: Rc<Gfx>,
    _target: DesktopWindowTarget,
    /// What comes out from behind the islands, the islands, and what opens above them.
    drops: ContainerVisual,
    bars: ContainerVisual,
    panels: ContainerVisual,
    touch: Touch,
    style: GlassStyle,
    wall: Option<Layer>,
    lens: Lens,
    thumbs: Thumbs,
    strip: Option<Strip>,
    strip_at: Option<Instant>,
    pub bar: Vec<(Island, Surface)>,
    /// What takes each of them over the edge and back.
    carriers: Vec<(Island, Carrier)>,
    pop: Option<Surface>,
    seek: Option<Surface>,
    sheet: Option<Surface>,
    menu: Option<Surface>,
    tip: Option<Surface>,
    beside: Option<Surface>,
    lyrics: Option<Surface>,
    /// They lie over the settings, not under them.
    lyrics_over: bool,
    /// The picture under the pointer, and the outline and the shade of the place the window goes to.
    cargo: Option<Surface>,
    target: Option<[Frame; 2]>,
    leaving: Vec<(Surface, Option<Carrier>)>,
    /// Drag previews fading out after a drop, and when to remove them.
    fading_drags: Vec<(ContainerVisual, Instant)>,
    /// Only one screenshot is on offer. Fading clipboard drags are independent.
    shot_flight: Option<ContainerVisual>,
    /// What is being dragged out of the stash.
    held: Option<Held>,
    region: Vec<(i32, i32, i32, i32, i32)>,
    pub side: Side,
    /// The pill is out without the others, so it takes the middle of the screen.
    alone: bool,
    /// What was out of sight goes to its new place unseen.
    unseen: bool,
    /// When the pill last came from beyond the edge.
    came: Option<Instant>,
    /// Something is full screen here, and the edge belongs to it.
    kept_off: bool,
    /// A window lies behind the bar, as a game in full screen does under what is in front of it.
    pub under: bool,
    hide_at: Option<Instant>,
}

impl Overlay {
    pub fn new(gfx: &Rc<Gfx>, st: &State, m: &Monitor) -> Result<Overlay> {
        let (show, input) = win::pair(m.x, m.y, m.w, m.h)?;
        Self::inside(gfx, st, m, show, input).inspect_err(|_| {
            win::destroy(input);
            win::destroy(show);
        })
    }
    fn inside(gfx: &Rc<Gfx>, st: &State, m: &Monitor, show: isize, input: isize) -> Result<Overlay> {
        let scale = m.scale * st.cfg.general.size.factor();
        let c = &gfx.compositor;
        // Not the topmost layer: live pictures of windows go above it.
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(show), false)? };
        let root = c.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        let (drops, bars, panels) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let glow = st.pal.accent;
        let touch = Touch::new(gfx, (620.0 * scale, 150.0 * scale), glow.alpha(0.55))?;
        root.Children()?.InsertAtTop(&touch.visual)?;
        root.Children()?.InsertAtTop(&drops)?;
        root.Children()?.InsertAtTop(&bars)?;
        root.Children()?.InsertAtTop(&panels)?;
        let o = Overlay {
            ctx: Ctx { apps: 0, monitor: m.id, w: m.w as f32 / scale, h: m.h as f32 / scale },
            m: m.clone(),
            scale,
            show,
            input,
            input_bounds: (0, 0, 1, 1),
            gfx: gfx.clone(),
            _target: target,
            drops,
            bars,
            panels,
            touch,
            style: GlassStyle::new(gfx, Backdrop::Solid, scale, Self::shadow(st))?,
            wall: None,
            lens: Lens::new(gfx)?,
            thumbs: Thumbs::new(show),
            strip: None,
            strip_at: None,
            bar: vec![],
            carriers: vec![],
            pop: None,
            seek: None,
            sheet: None,
            menu: None,
            tip: None,
            beside: None,
            lyrics: None,
            lyrics_over: false,
            cargo: None,
            target: None,
            leaving: vec![],
            fading_drags: vec![],
            shot_flight: None,
            held: None,
            region: vec![],
            side: Side::Here,
            alone: false,
            unseen: false,
            came: None,
            kept_off: false,
            under: false,
            hide_at: None,
        };
        win::visible(show, true);
        win::visible(input, true);
        Ok(o)
    }
    fn shadow(st: &State) -> f32 {
        if st.pal.dark {
            0.45
        } else {
            0.25
        }
    }
    /// Pixels of the window as units of the interface.
    pub fn point(&self, x: i32, y: i32) -> (f32, f32) {
        (x as f32 / self.scale, y as f32 / self.scale)
    }
    /// Pixels of the desktop as units of the interface on this screen.
    pub fn desktop_point(&self, sx: i32, sy: i32) -> (f32, f32) {
        self.point(sx - self.m.x, sy - self.m.y)
    }

    /// Glass made of a blurred picture of the wallpaper; `None` for live blur or a plain colour.
    pub fn restyle(&mut self, st: &State, motion: Motion, solid: bool, wall: Option<&Rc<Bitmap>>, live: bool) -> Result<()> {
        let mut still = None;
        let backdrop = match wall {
            _ if solid => Backdrop::Solid,
            Some(b) => {
                let l = self.gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush = l.brush().cast()?;
                self.wall = Some(l);
                if live {
                    still = Some(brush);
                    Backdrop::Live
                } else {
                    Backdrop::Wallpaper(brush)
                }
            }
            None => Backdrop::Live,
        };
        self.style = GlassStyle::new(&self.gfx, backdrop, self.scale, Self::shadow(st))?;
        self.style.still = still;
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let open = [&mut self.pop, &mut self.seek, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.beside, &mut self.lyrics, &mut self.cargo];
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain(open.into_iter().flatten()) {
            s.redo(&cx, &self.style)?;
        }
        self.target = None;
        Ok(())
    }

    /// Keep maximised windows off the bar.
    pub fn reserve(&mut self, st: &State, on: bool) {
        if !on {
            self.strip = None;
            self.strip_at = None;
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        self.strip.get_or_insert_with(|| Strip::new(self.show, win::STRIP)).set(&self.m, st.cfg.bar.edge == Edge::Top, height);
        self.strip_at = Some(Instant::now());
    }
    /// Re-apply the reserved strip if Explorer dropped it from this screen's work area.
    pub fn check_strip(&mut self, st: &State) {
        if self.strip.is_none() || self.strip_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        let height = (layout::STRIP * self.scale).round() as i32;
        let top = st.cfg.bar.edge == Edge::Top;
        if smooth_platform::taskbar::work_area(self.m.id).is_some_and(|w| smooth_platform::taskbar::strip_uncovered(w, &self.m, top, height)) {
            self.reserve(st, true);
        }
    }
    /// The part of the monitor the bar needs, down to the edge: `left, top, right, bottom`.
    pub fn area(&self, st: &State) -> (i32, i32, i32, i32) {
        let (m, h) = (&self.m, ((layout::STRIP - layout::MARGIN) * self.scale).round() as i32);
        match st.cfg.bar.edge {
            Edge::Bottom => (m.x, m.y + m.h - h, m.x + m.w, m.y + m.h),
            Edge::Top => (m.x, m.y, m.x + m.w, m.y + h),
        }
    }
    /// Where the pills are. The inner edge of `area` is left out: a maximised window may hang a little into it.
    pub fn pills(&self, st: &State) -> (i32, i32, i32, i32) {
        let ((l, t, r, b), off) = (self.area(st), (10.0 * self.scale).round() as i32);
        match st.cfg.bar.edge {
            Edge::Bottom => (l, t + off, r, b),
            Edge::Top => (l, t, r, b - off),
        }
    }
    pub fn forget_strip(&mut self) {
        self.strip = None;
        self.strip_at = None;
    }

    /// Bring everything on this screen in line with the state.
    pub fn refresh(&mut self, st: &State, motion: Motion, shown: &Shown, dirty: u32) -> Result<()> {
        let sh = self.gfx.shared.clone();
        let mine = |p: &Option<Panel>| p.clone().filter(|p| p.monitor == self.m.id);
        let (panel, menu, tip) = (mine(&shown.panel), mine(&shown.menu), mine(&shown.picker).or_else(|| mine(&shown.tip)));
        let grown = panel.as_ref().and_then(|p| Some((grows_from(st, &p.what)?, views::size(st, &sh, self.ctx, &p.what))));
        let mut places = layout::islands(st, &sh, &mut self.ctx, grown);
        if self.alone {
            if let Some(p) = places.iter_mut().find(|p| p.0 == Island::Pill) {
                p.1.x = ((self.ctx.w - p.1.w) / 2.0).round();
            }
        }
        if let Some((i, x)) = shown.held {
            if let Some(p) = places.iter_mut().find(|p| p.0 == i) {
                p.1.x = x - p.1.w / 2.0;
            }
        }
        let bottom = st.cfg.bar.edge == Edge::Bottom;
        let edge = if bottom { (0.5, 1.0) } else { (0.5, 0.0) };
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let first = self.bar.is_empty();
        // Windows keep off a bar that never hides, so mostly only the wallpaper is behind it.
        let clear = !self.under && st.cfg.bar.hide == Hide::Never && self.side == Side::Here && !self.alone;
        let calm = |w: &What| clear && matches!(w, What::Island(_));
        let unseen = std::mem::take(&mut self.unseen);

        let mut old = std::mem::take(&mut self.bar);
        for (i, r) in &places {
            let what = panel.as_ref().map(|p| &p.what).filter(|_| grown.is_some_and(|(owner, _)| owner == *i)).cloned().unwrap_or(What::Island(*i));
            match old.iter().position(|b| b.0 == *i) {
                Some(k) => {
                    let (_, mut s) = old.remove(k);
                    let held = shown.held.is_some_and(|h| h.0 == *i);
                    let opens = matches!(s.what, What::Island(_)) && !matches!(what, What::Island(_));
                    // Growing swings a little, going back does not.
                    let spring = match panel {
                        _ if held || unseen => None,
                        None if r.w <= s.rect.w && r.h <= s.rect.h => motion.retreat(),
                        _ => motion.panel(),
                    };
                    s.update(&cx, &what, *r, dirty, spring)?;
                    // Opening, it is live at once: the pill looks the same either way. Closing, it waits
                    // until it is small again, or the wallpaper would flash up in all of the panel.
                    let on = calm(&what);
                    let (time, delay) = if on && !first { (motion.content_in(), motion.content_in() * 2) } else { (Duration::ZERO, Duration::ZERO) };
                    s.glass.calm(on, time, delay)?;
                    s.glass.wake(!matches!(what, What::Island(_)))?;
                    if opens || held {
                        s.glass.lift(0.0, motion.feedback())?;
                        // Panels lie above the other islands.
                        if let Some((_, c)) = self.carriers.iter().find(|c| c.0 == *i) {
                            self.bars.Children()?.Remove(&c.visual)?;
                            self.bars.Children()?.InsertAtTop(&c.visual)?;
                        }
                    }
                    if *i == Island::Apps {
                        s.page.turn(&cx, panel.as_ref().is_some_and(|p| p.what == What::Start))?;
                    }
                    self.bar.push((*i, s));
                }
                None => {
                    let s = Surface::new(&cx, &self.style, size, &what, *r, edge, false)?;
                    // The pills of the bar cast no shadow.
                    s.glass.flat()?;
                    s.glass.calm(calm(&what), Duration::ZERO, Duration::ZERO)?;
                    let c = Carrier::new(&self.gfx, &s.glass)?;
                    self.bars.Children()?.InsertAtTop(&c.visual)?;
                    if first || !self.side.shows(*i) {
                        c.stow()?;
                        s.glass.show()?;
                    } else {
                        s.glass.pop_in(px(*r, self.scale).center_point(), motion.popover())?;
                    }
                    self.carriers.push((*i, c));
                    self.bar.push((*i, s));
                }
            }
        }
        for (i, s) in old {
            s.glass.pop_out(motion.popover())?;
            let c = self.carriers.iter().position(|c| c.0 == i).map(|k| self.carriers.remove(k).1);
            self.leaving.push((s, c));
        }

        if first {
            self.carry(st, motion, None, |i| self.side.shows(i).then_some(true));
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };

        // What floats: at most one popover, one sheet, one menu, one tooltip.
        let floating = |p: &Option<Panel>, sheet: bool| p.clone().filter(|p| grown.is_none() && in_the_middle(&p.what) == sheet);
        let apps = places.iter().find(|i| i.0 == Island::Apps && st.cfg.bar.magnify).map(|i| i.1);
        let pill = places.iter().find(|i| i.0 == Island::Pill).map_or(rect(self.ctx.w / 2.0, if bottom { self.ctx.h } else { 0.0 }, 0.0, 0.0), |i| i.1);
        let start = |s| layout::start(st, cx.ctx, places.iter().find(|i| i.0 == Island::Apps).map_or(pill, |i| i.1), s, views::find::FIELD);
        let rect_of = |p: &Panel| {
            let s = views::size(st, &sh, cx.ctx, &p.what);
            match &p.what {
                What::Start => start(s).0,
                w if drips_from(st, w) == Some(Island::Pill) => layout::drop(st, cx.ctx, pill, s),
                w if in_the_middle(w) => layout::middle(cx.ctx, s),
                What::Menu(_) => layout::at(st, cx.ctx, p.from.x, p.from.y, s),
                // Magnified apps reach above the bar.
                What::Tip(_) => layout::above(st, cx.ctx, p.from, s, if apps.is_some_and(|a| a.contains(p.from.cx(), p.from.cy())) { 19.0 } else { 9.0 }),
                w if st.cfg.bar.floating_panels && panel_owner(w).is_some() => layout::popover(st, cx.ctx, p.from, s),
                _ => layout::above(st, cx.ctx, p.from, s, 10.0),
            }
        };
        let under = [&self.pop, &self.seek, &self.sheet, &self.lyrics].into_iter().flatten().map(|s| s.rect).collect::<Vec<_>>();
        let (scale, side, came) = (self.scale, self.side, self.came.is_none_or(|t| t.elapsed() > COMING));
        // Where a drop comes from and goes to: its bead, and how far the island is away, as it may be waiting beyond the edge.
        let bead = |w: &What, r: Rect, high: f32| {
            let i = drips_from(st, w)?;
            let owner = places.iter().find(|p| p.0 == i)?.1;
            let at = if i == Island::Apps { layout::button(owner) } else { r.cx() };
            let out = if side.shows(i) && came { 0.0 } else { FAR * scale };
            Some((bead(px(owner, scale), at * scale, bottom, high, out, scale), out))
        };
        // Of Start and the line over it, one hangs on by the other: the one that is further from the bar.
        let rides = |w: &What| *w == if bottom { What::Seek } else { What::Start };
        let pop = floating(&panel, false);
        let line = pop.as_ref().filter(|p| p.what == What::Start).map(|p| start(views::size(st, &sh, cx.ctx, &p.what)).1);
        // Panels out of the same island turn into one another. The quick search is no panel like the others.
        let kind = |w: &What| (drips_from(st, w), *w == What::Find);
        if let Some(s) = self.pop.take_if(|s| pop.as_ref().is_some_and(|p| kind(&p.what) != kind(&s.what))) {
            let to = (bead(&s.what, s.rect, GOES), rides(&s.what));
            leave(s, to, motion, &mut self.leaving)?;
        }
        let slots = [(&mut self.pop, pop, edge), (&mut self.sheet, floating(&panel, true), (0.5, 0.5)), (&mut self.menu, menu, (0.0, 0.0)), (&mut self.tip, tip, edge)];
        let mut opened = None;
        let lower: Vec<Rect> = self.bar.iter().map(|b| b.1.rect).chain(under).collect();
        for (slot, want, anchor) in slots {
            match (slot.as_mut(), want) {
                (Some(s), Some(p)) => {
                    let mut r = rect_of(&p);
                    let jump = matches!(p.what, What::Menu(_)) && s.what != p.what;
                    // From one app to the next the pointer is waiting for the pictures.
                    let quick = s.what == p.what || matches!((&s.what, &p.what), (What::Windows(_), What::Windows(_)));
                    let mut spring = motion.follow().filter(|_| quick).or(motion.panel());
                    if p.what != What::Find && drips_from(st, &p.what).is_some() {
                        // Growing swings a little, going back does not.
                        spring = if r.w <= s.rect.w && r.h <= s.rect.h { motion.retreat() } else { motion.panel() };
                        // The middle of the pill lies on half a unit now and then, as its width changes with the song.
                        if r.w == s.rect.w && (r.x - s.rect.x).abs() <= 1.0 {
                            r.x = s.rect.x;
                        }
                    }
                    s.update(&cx, &p.what, r, dirty, spring.filter(|_| !jump))?;
                }
                (None, Some(p)) => {
                    // A menu blurs what is under it, and that must not be the menu before it.
                    if matches!(p.what, What::Menu(_)) {
                        for (s, _) in self.leaving.iter().filter(|l| matches!(l.0.what, What::Menu(_))) {
                            s.glass.hide()?;
                        }
                    }
                    let r = rect_of(&p);
                    let from = bead(&p.what, r, COMES);
                    let how = if p.what == What::Find { motion.drip() } else { motion.pour() };
                    let how = how.map(|h| if rides(&p.what) { h.riding() } else { h });
                    if let Some(k) = self.leaving.iter().position(|l| l.0.what != What::Seek && kind(&l.0.what) == kind(&p.what)).filter(|_| from.is_some()) {
                        // It was just going.
                        let mut s = self.leaving.remove(k).0;
                        s.update(&cx, &p.what, r, u32::MAX, motion.follow())?;
                        take_back(&s, from, rides(&p.what), how)?;
                        *slot = Some(s);
                        continue;
                    }
                    let over = matches!(p.what, What::Menu(_)) && lower.iter().any(|b| b.x < r.right() && r.x < b.right() && b.y < r.bottom() && r.y < b.bottom());
                    let mut s = Surface::new(&cx, &self.style, size, &p.what, r, anchor, over)?;
                    let host = drips_from(st, &p.what).and_then(|i| self.bar.iter().find(|b| b.0 == i));
                    if let (Some((_, host)), Some((bead, out)), Some(how)) = (host, from, how) {
                        self.drops.Children()?.InsertAtTop(&s.glass.root)?;
                        if !rides(&p.what) {
                            let n = Neck::new(&self.gfx, &s.glass, &host.glass, bottom, self.scale, size)?;
                            n.style(&self.gfx, &self.style, &st.pal)?;
                            n.joined(out == 0.0)?;
                            self.panels.Children()?.InsertAtBottom(&n.root)?;
                            s.neck = Some(n);
                        }
                        s.glass.wake(true)?;
                        s.glass.drip(bead, s.glass.target(), how)?;
                        *slot = Some(s);
                        continue;
                    }
                    let kids = self.panels.Children()?;
                    match &self.held {
                        // What hangs on the pointer stays above what opens for it.
                        Some(h) => kids.InsertBelow(&s.glass.root, &h.root)?,
                        None => kids.InsertAtTop(&s.glass.root)?,
                    }
                    let at = match &p.what {
                        What::Menu(_) => (p.from.x, p.from.y),
                        w if in_the_middle(w) => (r.cx(), r.cy()),
                        _ => (p.from.cx(), if bottom { r.bottom() } else { r.y }),
                    };
                    let time = if p.what == What::Switcher { motion.popover().mul_f32(0.6) } else { motion.popover() };
                    let from = (at.0 * self.scale, at.1 * self.scale);
                    s.glass.wake(true)?;
                    s.glass.pop_in(from, time)?;
                    if !s.page.out.thumbs.is_empty() {
                        opened = Some(Coming { wait: Duration::ZERO, time, zoom: Some((from, 0.93, time)), out: Duration::ZERO });
                    }
                    *slot = Some(s);
                }
                (Some(_), None) => {
                    let s = slot.take().unwrap();
                    let to = (bead(&s.what, s.rect, GOES), rides(&s.what));
                    leave(s, to, motion, &mut self.leaving)?;
                }
                (None, None) => {}
            }
        }
        let line_from = line.or(self.seek.as_ref().map(|s| s.rect)).and_then(|r| bead(&What::Seek, r, if line.is_some() { COMES } else { GOES }));
        self.seek(st, motion, dirty, line, line_from)?;
        self.accompany(st, motion, dirty)?;
        self.float(st, motion, shown.lyrics, dirty)?;
        self.haul(st, motion, shown.cargo.as_ref(), dirty)?;
        if self.cargo.is_none() {
            self.pictures(motion, opened);
        }
        self.mask(st);
        Ok(())
    }

    /// The line of the search stands over Start for as long as that is open. `from`: its bead, which is that of Start too.
    fn seek(&mut self, st: &State, motion: Motion, dirty: u32, r: Option<Rect>, from: Option<(Shape, f32)>) -> Result<()> {
        // It comes out of the far end of Start, or that out of the line, when the bar is at the top.
        let up = st.cfg.bar.edge == Edge::Bottom;
        let how = motion.pour().map(|h| if up { h.riding() } else { h });
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let Some(r) = r else {
            return self.seek.take().map_or(Ok(()), |s| leave(s, (from, up), motion, &mut self.leaving));
        };
        if let Some(s) = &mut self.seek {
            return s.update(&cx, &What::Seek, r, dirty, motion.follow());
        }
        if let Some(k) = self.leaving.iter().position(|l| l.0.what == What::Seek) {
            let mut s = self.leaving.remove(k).0;
            s.update(&cx, &What::Seek, r, u32::MAX, motion.follow())?;
            take_back(&s, from, up, how)?;
            self.seek = Some(s);
            return Ok(());
        }
        let mut s = Surface::new(&cx, &self.style, size, &What::Seek, r, (0.5, if up { 1.0 } else { 0.0 }), false)?;
        s.glass.wake(true)?;
        let apps = self.bar.iter().find(|b| b.0 == Island::Apps).map(|b| &b.1);
        if let (Some(menu), Some(apps), Some((bead, out)), Some(how)) = (&mut self.pop, apps, from, how) {
            let kids = self.drops.Children()?;
            if up { kids.InsertAtBottom(&s.glass.root)? } else { kids.InsertAtTop(&s.glass.root)? }
            let neck = |drop: &Surface, owner: &Surface| -> Result<Neck> {
                let n = Neck::new(&self.gfx, &drop.glass, &owner.glass, up, self.scale, size)?;
                n.style(&self.gfx, &self.style, &st.pal)?;
                self.panels.Children()?.InsertAtBottom(&n.root)?;
                Ok(n)
            };
            if up {
                s.neck = Some(neck(&s, menu)?);
            } else {
                menu.neck = Some(neck(menu, &s)?);
                let n = neck(&s, apps)?;
                n.joined(out == 0.0)?;
                s.neck = Some(n);
            }
            s.glass.drip(bead, s.glass.target(), how)?;
        } else {
            self.panels.Children()?.InsertAtTop(&s.glass.root)?;
            let from = px(rect(r.cx(), if up { r.bottom() } else { r.y }, 0.0, 0.0), self.scale);
            s.glass.pop_in((from.x, from.y), motion.popover())?;
        }
        self.seek = Some(s);
        Ok(())
    }

    /// All the words of the song stand beside the home panel for as long as that is open, and stay when it turns into the Drop Zone.
    fn accompany(&mut self, st: &State, motion: Motion, dirty: u32) -> Result<()> {
        let home = self.bar.iter().map(|b| &b.1).chain(&self.pop).find(|s| has_words(&s.what)).map(|s| s.rect);
        let r = home.filter(|_| st.words_at_home()).and_then(|h| Some((h, layout::beside(st, self.ctx, h, views::lyrics::WORDS)?)));
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        match (self.beside.as_mut(), r) {
            (Some(s), Some((_, r))) => s.update(&cx, &What::Words, r, dirty, motion.panel())?,
            (None, Some((home, r))) => {
                let s = Surface::new(&cx, &self.style, (self.m.w as f32, self.m.h as f32), &What::Words, r, (0.5, 0.5), false)?;
                self.panels.Children()?.InsertAtBottom(&s.glass.root)?;
                s.glass.wake(true)?;
                // Out of the side of the panel.
                let from = rect(if r.x > home.x { r.x } else { r.right() }, r.cy(), 0.0, 0.0);
                s.glass.pop_in(px(from, self.scale).center_point(), motion.popover())?;
                self.beside = Some(s);
            }
            (_, None) => {
                if let Some(s) = self.beside.take() {
                    s.glass.pop_out(motion.popover().mul_f32(0.8))?;
                    self.leaving.push((s, None));
                }
            }
        }
        Ok(())
    }

    /// Is this the place and the moment for the lyrics in an island of their own? One screen is enough.
    pub fn wants_lyrics(&self, st: &State) -> bool {
        st.cfg.bar.lyrics_now() == Lyrics::Floating && self.m.id == st.main && !self.kept_off && st.lyrics.is_some() && st.track.as_ref().is_some_and(|t| t.playing)
    }
    /// Bring them, move them, or take them away. `held`: where they are being dragged.
    fn float(&mut self, st: &State, motion: Motion, held: Option<[f32; 2]>, dirty: u32) -> Result<()> {
        if self.lyrics.is_none() && !self.wants_lyrics(st) {
            return Ok(());
        }
        let r = layout::lyrics(st, self.ctx, views::size(st, &self.gfx.shared, self.ctx, &What::Lyrics), held.unwrap_or(st.cfg.bar.lyrics_at));
        // Over the settings, where they are switched on. They give way to any other panel.
        let over = self.sheet.as_ref().is_some_and(|s| matches!(s.what, What::Settings(_)));
        let panels = self.bar.iter().map(|b| &b.1).filter(|s| !matches!(s.what, What::Island(_))).chain([&self.pop, &self.seek, &self.beside].into_iter().flatten()).chain(self.sheet.as_ref().filter(|_| !over));
        let taken = panels.map(|s| s.rect).any(|p| p.x < r.right() && r.x < p.right() && p.y < r.bottom() && r.y < p.bottom());
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let kids = self.panels.Children()?;
        let place = |s: &Surface| match self.sheet.as_ref().filter(|_| over) {
            Some(sheet) => kids.InsertAbove(&s.glass.root, &sheet.glass.root),
            None => kids.InsertAtBottom(&s.glass.root),
        };
        let on = !taken && self.wants_lyrics(st);
        match (self.lyrics.as_mut(), on) {
            (Some(s), true) => {
                s.update(&cx, &What::Lyrics, r, dirty, motion.follow().filter(|_| held.is_none()))?;
                if self.lyrics_over != over {
                    kids.Remove(&s.glass.root)?;
                    place(s)?;
                }
            }
            (None, true) => {
                let s = Surface::new(&cx, &self.style, (self.m.w as f32, self.m.h as f32), &What::Lyrics, r, (0.5, 0.5), false)?;
                place(&s)?;
                s.glass.pop_in(px(r, self.scale).center_point(), motion.popover())?;
                self.lyrics = Some(s);
            }
            (_, false) => {
                if let Some(s) = self.lyrics.take() {
                    s.glass.pop_out(motion.popover())?;
                    self.leaving.push((s, None));
                }
            }
        }
        self.lyrics_over = over;
        Ok(())
    }
    /// They are on the pointer, at a point in units of the interface. Nothing is painted and nothing else looked at.
    pub fn drag_lyrics(&mut self, st: &State, x: f32, y: f32) -> Option<[f32; 2]> {
        let s = self.lyrics.as_mut()?;
        let at = layout::lyrics_at(st, self.ctx, (s.rect.w, s.rect.h), x, y);
        let r = layout::lyrics(st, self.ctx, (s.rect.w, s.rect.h), at);
        if r != s.rect {
            s.rect = r;
            let _ = s.glass.move_to(Shape { rect: px(r, self.scale), radius: views::radius(&What::Lyrics, r) * self.scale }, None);
        }
        Some(at)
    }

    /// The picture of a carried window, if any of it is on this screen.
    fn card(&self, c: &Cargo) -> Option<Rect> {
        let (x, y) = self.point(c.at.0 - self.m.x, c.at.1 - self.m.y);
        let (w, h) = views::widgets::PREVIEW;
        let r = rect(x - c.grip.0, y - c.grip.1, w, h);
        (r.right() > 0.0 && r.x < self.ctx.w && r.bottom() > 0.0 && r.y < self.ctx.h).then_some(r)
    }
    pub fn concerns(&self, c: &Cargo) -> bool {
        c.to.is_some_and(|l| l.monitor == self.m.id) || self.card(c).is_some()
    }
    /// The pointer moves with a window, or without one again. Screens next to each other each show
    /// their part of the picture.
    pub fn haul(&mut self, st: &State, motion: Motion, cargo: Option<&Cargo>, dirty: u32) -> Result<()> {
        if cargo.is_none() && self.cargo.is_none() && self.target.is_none() {
            return Ok(());
        }
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let size = (self.m.w as f32, self.m.h as f32);
        let card = cargo.and_then(|c| Some((What::Carried(c.win), self.card(c)?)));
        match (self.cargo.as_mut(), &card) {
            (Some(s), Some((what, r))) => s.update(&cx, what, *r, dirty, None)?,
            (None, Some((what, r))) => {
                // At once: it takes the place of what the pointer was on.
                let s = Surface::new(&cx, &self.style, size, what, *r, (0.0, 0.0), false)?;
                self.panels.Children()?.InsertAtTop(&s.glass.root)?;
                s.glass.show()?;
                self.cargo = Some(s);
            }
            (Some(_), None) => {
                let s = self.cargo.take().unwrap();
                s.glass.pop_out(motion.popover())?;
                self.leaving.push((s, None));
                self.thumbs.clear();
            }
            (None, None) => {}
        }
        if self.cargo.is_some() {
            let list = self.wanted_pictures();
            self.thumbs.show(&list, 9.0 * self.scale, Coming::default(), &Path::default());
        }

        let k = self.scale;
        let to = cargo.and_then(|c| c.to).filter(|l| l.monitor == self.m.id).map(|l| l.seen.offset(-self.m.x as f32, -self.m.y as f32).inset(3.0 * k, 3.0 * k));
        match (to, &self.target) {
            (Some(to), t) => {
                if t.is_none() {
                    let accent = st.pal.accent;
                    let f = [Frame::new(&self.gfx, size, (2.0 * k).round(), accent)?, Frame::new(&self.gfx, size, 0.0, accent.alpha(0.12))?];
                    for f in &f {
                        self.panels.Children()?.InsertAtBottom(&f.visual)?;
                    }
                    self.target = Some(f);
                }
                for f in self.target.iter().flatten() {
                    // It opens out of the picture.
                    if let (None, Some((_, r))) = (f.at(), &card) {
                        f.go(px(*r, k), 15.0 * k, None, motion.popover())?;
                    }
                    f.go(to, 11.0 * k, motion.follow(), motion.popover())?;
                }
            }
            (None, Some(t)) => {
                for f in t {
                    f.hide(motion.popover())?;
                }
            }
            (None, None) => {}
        }
        Ok(())
    }
    /// The open popover and what is between it and the edge, on the desktop.
    pub fn nest(&self, st: &State) -> Option<Rect> {
        let r = self.pop.as_ref()?.rect;
        let r = if st.cfg.bar.edge == Edge::Bottom { rect(r.x, r.y, r.w, self.ctx.h - r.y) } else { rect(r.x, 0.0, r.w, r.bottom()) };
        Some(px(r, self.scale).offset(self.m.x as f32, self.m.y as f32))
    }
    /// After a reset of the display or the graphics: pictures on a new device, at once.
    pub fn recover_thumbs(&mut self) {
        self.thumbs.recover();
        let list = self.wanted_pictures();
        if !list.is_empty() {
            self.thumbs.show(&list, 9.0 * self.scale, Coming::default(), &Path::default());
        }
    }
    pub fn check_thumbs(&mut self) {
        if !self.thumbs.healthy() {
            self.recover_thumbs();
        }
    }
    /// Live pictures of windows belong to the compositor, not to our glass, so they are placed by hand.
    /// They come with the glass that `opened`, or with the new page of one that was there.
    fn pictures(&mut self, motion: Motion, opened: Option<Coming>) {
        let list = self.wanted_pictures();
        if list.is_empty() {
            // With the glass, or with the page that was on it.
            let stays = self.pop.is_some() || self.sheet.is_some();
            let (time, size) = if stays { (motion.content_out(), None) } else { (motion.popover().mul_f32(0.8), Some(0.96)) };
            self.thumbs.leave(time, size);
        } else {
            let on = [&self.sheet, &self.pop].into_iter().flatten().find(|s| !s.page.out.thumbs.is_empty());
            let path = on.map(|s| s.glass.path(Instant::now())).unwrap_or_default();
            // Like a page: see `Surface::update`.
            let (out, into) = (motion.content_out(), motion.content_in());
            let page = Coming { wait: out / 2, time: into, zoom: Some((path.to, 0.95, into * 3)), out };
            self.thumbs.show(&list, 9.0 * self.scale, opened.unwrap_or(page), &path);
        }
    }
    fn wanted_pictures(&self) -> Vec<(isize, Rect)> {
        let k = self.scale;
        [&self.sheet, &self.pop, &self.cargo].into_iter().flatten().flat_map(|s| s.page.out.thumbs.iter().map(move |(h, r)| (*h, px(r.offset(s.rect.x, s.rect.y), k)))).collect()
    }

    /// Take clicks exactly where there is glass.
    fn mask(&mut self, st: &State) {
        let k = self.scale;
        let mut v: Vec<_> = vec![];
        if self.side != Side::Here && !self.kept_off {
            // A thread at the edge brings the bar back.
            let strip = (2.0 * k).round().max(2.0) as i32;
            let y = if st.cfg.bar.edge == Edge::Bottom { self.m.h - strip } else { 0 };
            v.push((0, y, self.m.w, y + strip, 0));
        }
        let resting: Vec<Rect> = self.bar.iter().filter(|b| self.side.shows(b.0) && matches!(b.1.what, What::Island(_))).map(|b| self.to_the_edge(st, b.0, b.1.rect)).collect();
        for r in resting {
            let r = px(r, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, 0));
        }
        for s in self.bar.iter().filter(|b| self.side.shows(b.0)).map(|b| &b.1).chain([&self.pop, &self.seek, &self.beside, &self.sheet, &self.menu, &self.lyrics].into_iter().flatten()) {
            let r = px(s.rect, k);
            v.push((r.x as i32, r.y as i32, r.right() as i32, r.bottom() as i32, (views::radius(&s.what, s.rect) * k) as i32));
        }
        // What is dragged from the pill to the panel that opened for it does not leave us on the way.
        let hangs = self.pop.as_ref().filter(|s| st.zone.drag.is_some() && drips_from(st, &s.what) == Some(Island::Pill));
        if let Some((s, pill)) = hangs.zip(self.island(Island::Pill)) {
            let (a, b) = (px(s.rect, k), px(pill, k));
            v.push((a.x.max(b.x) as i32, a.bottom().min(b.bottom()) as i32, a.right().min(b.right()) as i32, a.y.max(b.y) as i32, 0));
        }
        if v != self.region {
            let bounds = smooth_core::layout::input_bounds(&v, self.m.w, self.m.h);
            if bounds != self.input_bounds {
                win::place(self.input, self.m.x + bounds.0, self.m.y + bounds.1, bounds.2, bounds.3);
                self.input_bounds = bounds;
            }
            win::region(self.input, (bounds.0, bounds.1), &v);
            self.region = v;
        }
    }

    /// The part between the middle of an island and the edge of the screen. It belongs to the island
    /// too: the edge is easy to hit, and the pointer is there when it has called the bar. What stands in the
    /// corner has all of it.
    fn to_the_edge(&self, st: &State, i: Island, r: Rect) -> Rect {
        let corner = matches!(i, Island::ShowDesktop | Island::Shot) && r.right() > self.ctx.w - layout::MARGIN - 1.0;
        let r = if corner { rect(r.x, r.y, self.ctx.w - r.x, r.h) } else { r };
        match st.cfg.bar.edge {
            Edge::Bottom => rect(r.x, r.cy(), r.w, self.ctx.h - r.cy()),
            Edge::Top => rect(r.x, 0.0, r.w, r.cy()),
        }
    }

    /// The places whose list changed under its chrome since anyone asked.
    pub fn swapped(&mut self) -> Vec<Slot> {
        let mut out = vec![];
        for (i, s) in &mut self.bar {
            if std::mem::take(&mut s.swapped) {
                out.push(Slot::Bar(*i));
            }
        }
        for (slot, s) in [(Slot::Pop, &mut self.pop), (Slot::Seek, &mut self.seek), (Slot::Sheet, &mut self.sheet), (Slot::Menu, &mut self.menu), (Slot::Beside, &mut self.beside)] {
            if let Some(s) = s {
                if std::mem::take(&mut s.swapped) {
                    out.push(slot);
                }
            }
        }
        for s in [&mut self.tip, &mut self.cargo].into_iter().flatten() {
            s.swapped = false;
        }
        out
    }
    pub fn surface(&self, s: Slot) -> Option<&Surface> {
        match s {
            Slot::Menu => self.menu.as_ref(),
            Slot::Lyrics => self.lyrics.as_ref(),
            Slot::Sheet => self.sheet.as_ref(),
            Slot::Pop => self.pop.as_ref(),
            Slot::Seek => self.seek.as_ref(),
            Slot::Beside => self.beside.as_ref(),
            Slot::Bar(i) => self.bar.iter().find(|b| b.0 == i).map(|b| &b.1),
        }
    }
    /// Do something to a surface that may paint.
    pub fn with<R>(&mut self, st: &State, motion: Motion, s: Slot, f: impl FnOnce(&Cx, &mut Surface) -> R) -> Option<R> {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let surface = match s {
            Slot::Menu => self.menu.as_mut(),
            Slot::Lyrics => self.lyrics.as_mut(),
            Slot::Sheet => self.sheet.as_mut(),
            Slot::Pop => self.pop.as_mut(),
            Slot::Seek => self.seek.as_mut(),
            Slot::Beside => self.beside.as_mut(),
            Slot::Bar(i) => self.bar.iter_mut().find(|b| b.0 == i).map(|b| &mut b.1),
        }?;
        let out = f(&cx, surface);
        let _ = surface.glass.renew(Duration::from_millis(300));
        Some(out)
    }
    /// Where a sprite is, or is heading.
    pub fn sprite(&self, s: Slot, key: &str) -> Option<Rect> {
        let s = self.surface(s)?;
        s.page.out.sprites.iter().find(|x| x.key == key).map(|x| x.r.offset(s.rect.x, s.rect.y))
    }
    /// What is at a point, from the top layer down.
    pub fn hit(&self, st: &State, x: f32, y: f32) -> Option<(Slot, Option<Place>)> {
        let mut slots = vec![Slot::Menu, Slot::Lyrics, Slot::Sheet, Slot::Pop, Slot::Seek, Slot::Beside];
        // An open panel covers its neighbours.
        let (open, rest): (Vec<_>, Vec<_>) = self.bar.iter().filter(|b| self.side.shows(b.0)).partition(|b| !matches!(b.1.what, What::Island(_)));
        slots.extend(open.into_iter().chain(rest).map(|b| Slot::Bar(b.0)));
        slots.into_iter().find_map(|s| {
            let f = self.surface(s)?;
            let below = || {
                let What::Island(i) = f.what else { return None };
                self.to_the_edge(st, i, f.rect).contains(x, y).then(|| ((x - f.rect.x).min(f.rect.w - 1.0), f.rect.h / 2.0))
            };
            let (lx, ly) = f.local(x, y).or_else(below)?;
            Some((s, f.page.hit(lx, ly)))
        })
    }
    pub fn spot(&self, s: Slot, p: Place) -> Option<(&Spot, Rect)> {
        let f = self.surface(s)?;
        Some((f.page.spot(p)?, f.page.place(p)?.offset(f.rect.x, f.rect.y)))
    }
    /// Whether what the bar has to tell fits at the end of the row.
    pub fn room_to_tell(&self, st: &State) -> bool {
        layout::islands(st, &self.gfx.shared, &mut self.ctx.clone(), None).iter().any(|i| i.0 == Island::Told)
    }
    pub fn island(&self, i: Island) -> Option<Rect> {
        self.bar.iter().find(|b| b.0 == i).map(|b| b.1.rect)
    }

    /// The pointer is over the apps, at `x` in units of the interface, or no longer there.
    pub fn magnify(&self, x: Option<f32>, motion: Motion) {
        let _ = match x {
            Some(x) => {
                let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
                self.lens.follow((x - left) * self.scale)
            }
            None => Ok(()),
        }
        .and_then(|_| self.lens.strength(x.is_some() as u8 as f32, motion.popover()));
    }
    pub fn lens_to(&self, x: f32) {
        let left = self.island(Island::Apps).map_or(0.0, |r| r.x);
        let _ = self.lens.follow((x - left) * self.scale);
    }

    pub fn levels(&self, v: &[f32; 5], time: Duration) {
        for (_, s) in &self.bar {
            s.page.levels(v, time);
        }
    }
    pub fn has_wave(&self) -> bool {
        self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_wave())
    }

    pub fn has_verse(&self) -> bool {
        self.lyrics.is_some() || self.beside.is_some() || self.bar.iter().any(|b| self.side.shows(b.0) && b.1.page.has_verse())
    }
    /// The next line, wherever lines are shown.
    pub fn sing(&mut self, st: &State, motion: Motion) {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let side = self.side;
        for s in self.bar.iter_mut().filter(|b| side.shows(b.0)).map(|b| &mut b.1).chain(&mut self.lyrics).chain(&mut self.beside) {
            if s.page.sing(&cx, &s.what).unwrap_or(false) {
                let _ = s.glass.renew(Duration::from_millis(700));
            }
        }
    }

    /// Send islands over the edge (`false`) or bring them back (`true`), in a wave that starts at
    /// `from`, a place along the bar, or ends there. Returns how long the last one is on its way.
    fn carry(&self, st: &State, motion: Motion, from: Option<f32>, which: impl Fn(Island) -> Option<bool>) -> Duration {
        let cx = Cx { gfx: &self.gfx, st, motion, ctx: self.ctx, scale: self.scale, lens: &self.lens };
        let x = from.unwrap_or(self.ctx.w / 2.0);
        let dy = if st.cfg.bar.edge == Edge::Bottom { FAR } else { -FAR } * self.scale;
        // The pill alone comes out from below itself.
        let far = |r: Rect| if self.alone { 0.0 } else { (r.x - x).max(x - r.right()).max(0.0) };
        let list: Vec<_> = self.bar.iter().filter_map(|(i, s)| Some((*i, s, &self.carriers.iter().find(|c| c.0 == *i)?.1, which(*i)?))).collect();
        let (first, last) = list.iter().map(|l| far(l.1.rect)).fold((f32::MAX, 0.0f32), |a, f| (a.0.min(f), a.1.max(f)));
        let mut longest = Duration::ZERO;
        for (i, s, c, on) in list {
            let f = far(s.rect);
            // Gathered under the pointer, from where they spread out.
            let pull = if self.alone || i == Island::Shot { 0.0 } else { ((x - s.rect.cx()) * 0.24).clamp(-150.0, 150.0) * self.scale };
            let _ = if on {
                let after = motion.wave(f - first);
                if i == Island::Apps {
                    let _ = s.page.emerge(&cx, x - s.rect.x, after);
                }
                // What grows from less swings further, so the place of the pointer stands out.
                let near = (1.0 - f / 600.0).max(0.0);
                c.enter(Away { x: pull, y: dy, scale: 0.66 - 0.36 * near }, motion.emerge(near), after, motion.content_out())
            } else {
                // The furthest go first, the last one is where the pointer was.
                let after = motion.wave((last - f) * 0.4);
                longest = longest.max(after);
                c.leave(Away { x: pull * 0.6, y: dy, scale: 0.72 }, motion.sink(), after, motion.popover())
            };
        }
        longest + motion.popover()
    }

    /// Step aside, or come back. `from`: where along the bar the pointer is, if it is on this screen.
    pub fn step_aside(&mut self, st: &State, motion: Motion, side: Side, from: Option<f32>) {
        let was = std::mem::replace(&mut self.side, side);
        if was == side {
            return;
        }
        if side.shows(Island::Pill) {
            let alone = side != Side::Here;
            self.unseen |= !was.shows(Island::Pill) && self.alone != alone;
            if !was.shows(Island::Pill) {
                self.came = Some(Instant::now());
            }
            self.alone = alone;
        }
        let time = self.carry(st, motion, from, |i| Some(side.shows(i)).filter(|on| *on != was.shows(i)));
        if side == Side::Gone {
            // Gone from the screen altogether, so the system can hand it to the video or the game.
            self.hide_at = Some(Instant::now() + time + Duration::from_millis(60));
            if !self.kept_off {
                win::raise(self.input);
            }
        } else if was == Side::Gone {
            self.wake();
        }
        self.mask(st);
    }
    fn wake(&mut self) {
        self.hide_at = None;
        win::visible(self.show, true);
        win::raise(self.show);
        win::raise(self.input);
    }
    /// Leave the edge to what is full screen: neither the pointer nor clicks end up with us there. Says whether that is new.
    pub fn keep_off(&mut self, st: &State, on: bool) -> bool {
        let changed = std::mem::replace(&mut self.kept_off, on) != on;
        if changed {
            self.mask(st);
        }
        changed
    }
    /// The pointer touches the edge where the bar is hidden: answer at once.
    pub fn touched(&mut self, st: &State, motion: Motion, x: f32) {
        let time = motion.bloom();
        if time.is_zero() || self.side == Side::Here {
            return;
        }
        if self.side == Side::Gone {
            self.wake();
            self.hide_at = Some(Instant::now() + time);
        }
        let _ = self.touch.at(x * self.scale, if st.cfg.bar.edge == Edge::Bottom { self.m.h as f32 } else { 0.0 }, time);
    }
    /// Would something of this size show here, with the pointer there on the desktop?
    pub fn touches(&self, (w, h): (f32, f32), at: (i32, i32)) -> bool {
        // As it leans, it takes a little more.
        let (x, y, r) = (at.0 - self.m.x, at.1 - self.m.y, (w.max(h) * self.scale) as i32 + 40);
        x > -r && x < self.m.w + r && y > -r && y < self.m.h + r
    }
    /// Something hangs on the pointer. Screens next to each other show their part of it.
    pub fn hold(&mut self, motion: Motion, t: &Hanging) -> Result<()> {
        let (k, at) = (self.scale, t.at);
        // Whole pixels, or it would be out of focus.
        let whole = |(x, y): (f32, f32)| ((x * k).round(), (y * k).round());
        let (size, grip) = (whole(t.size), whole(t.grip));
        if self.held.is_none() {
            if !self.touches(t.size, at) {
                return Ok(());
            }
            let v = Held::new(&self.gfx, &t.look, size, grip, k, motion.follow())?;
            self.panels.Children()?.InsertAtTop(&v.root)?;
            self.held = Some(v);
            // Over windows that stay on top as well.
            self.raise();
        }
        let v = self.held.as_mut().unwrap();
        v.look(&self.gfx, &t.look, size, grip, k)?;
        v.at((at.0 - self.m.x) as f32, (at.1 - self.m.y) as f32)?;
        v.lean(t.lean, motion.swing())
    }
    /// What comes from another program is at this point of the interface, or has gone: the light goes after it.
    pub fn shine(&mut self, motion: Motion, at: Option<(f32, f32)>) {
        let k = self.scale;
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain([&mut self.pop, &mut self.sheet].into_iter().flatten()) {
            let _ = s.page.shine(motion, at.map(|(x, y)| (x - s.rect.x, y - s.rect.y)), k);
        }
    }
    /// The button is up. What was held goes into the program below, or is gone at once.
    pub fn let_go(&mut self, motion: Motion, gently: bool) {
        let Some(v) = self.held.take() else { return };
        let time = if gently { motion.popover() } else { Duration::ZERO };
        if !time.is_zero() {
            let _ = v.leave(motion.retreat(), time);
        }
        self.fading_drags.push((v.root, Instant::now() + time));
    }
    pub fn end_flight(&mut self) -> bool {
        let Some(v) = self.shot_flight.take() else { return false };
        let _ = self.panels.Children().and_then(|c| c.Remove(&v));
        true
    }
    /// The picture of a screenshot flies from the pointer into its island. Says when it is there; `None`
    /// if it cannot go.
    pub fn fly(&mut self, st: &State, motion: Motion, f: &Flight) -> Option<Duration> {
        let (b, at) = (&f.picture, f.at);
        let time = motion.flight();
        let k = self.scale;
        let island = self.surface(Slot::Bar(Island::Shot)).filter(|s| !time.is_zero() && self.side.shows(Island::Shot) && matches!(s.what, What::Island(_)))?.rect;
        let to = px(views::bar::shot_place(st)?.offset(island.x, island.y), k);
        // As large as the pointer can hold, and all of it on the screen.
        let w = (f.width * k).min(self.m.w as f32 / 3.0);
        let h = w * to.h / to.w;
        let on = |at: i32, size: f32, all: i32| (at as f32 - size / 2.0).clamp(12.0 * k, (all as f32 - size - 12.0 * k).max(12.0 * k));
        let from = rect(on(at.0 - self.m.x, w, self.m.w), on(at.1 - self.m.y, h, self.m.h), w, h);
        let v = smooth_compose::play::fly(&self.gfx, b, k, from, to, views::bar::SHOT_ROUND * k, f.fresh, time).ok()?;
        self.panels.Children().and_then(|c| c.InsertAtTop(&v)).ok()?;
        self.shot_flight = Some(v);
        Some(time)
    }
    /// Something has landed in an island: it gives way for a moment.
    pub fn land(&self, i: Island, motion: Motion) {
        if let Some(s) = self.surface(Slot::Bar(i)).filter(|_| !motion.reduced && self.side.shows(i)) {
            let _ = s.glass.press(true, None).and_then(|_| s.glass.press(false, motion.bounce()));
        }
    }
    /// For games: not even the thread at the edge stays.
    pub fn vanish(&self, gone: bool) {
        win::visible(self.input, !gone);
    }

    /// Finish what was scheduled. Returns when to look again.
    pub fn tick(&mut self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut soon = |t: Option<Instant>| {
            if let Some(t) = t {
                next = Some(next.map_or(t, |n| n.min(t)));
            }
        };
        let open = [&mut self.pop, &mut self.seek, &mut self.sheet, &mut self.menu, &mut self.tip, &mut self.beside, &mut self.lyrics, &mut self.cargo];
        for s in self.bar.iter_mut().map(|b| &mut b.1).chain(open.into_iter().flatten()) {
            soon(s.tick(now));
        }
        self.leaving.retain_mut(|(s, c)| {
            let t = s.tick(now);
            soon(t);
            // A surface on its way out lives until its glass is hidden.
            let keep = s.glass.leaving();
            if !keep {
                let _ = match c {
                    Some(c) => self.bars.Children().and_then(|k| k.Remove(&c.visual)),
                    None => s.glass.root.Parent().and_then(|p| p.Children()).and_then(|k| k.Remove(&s.glass.root)),
                };
                if let Some(n) = &s.neck {
                    let _ = self.panels.Children().and_then(|k| k.Remove(&n.root));
                }
            }
            keep
        });
        soon(self.thumbs.tick(now));
        let panels = &self.panels;
        self.fading_drags.retain(|(v, t)| {
            if now >= *t {
                let _ = panels.Children().and_then(|c| c.Remove(v));
            }
            now < *t
        });
        soon(self.fading_drags.iter().map(|f| f.1).min());
        if self.hide_at.is_some_and(|t| now >= t) && !self.leaving.is_empty() {
            // A drop may still be on its way back.
            self.hide_at = Some(now + Duration::from_millis(50));
        }
        if self.hide_at.is_some_and(|t| now >= t) {
            self.hide_at = None;
            win::visible(self.show, false);
        }
        soon(self.hide_at);
        next
    }
    pub fn raise(&self) {
        if self.side != Side::Gone {
            win::raise(self.show);
            win::raise(self.input);
        } else if !self.kept_off {
            win::raise(self.input);
        }
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.thumbs.clear();
        self.strip = None;
        crate::uia::forget(self.input);
        crate::drop::refuse(self.input);
        win::destroy(self.input);
        win::destroy(self.show);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panels_leave_what_opened_them_in_place() {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        for floating in [false, true, false] {
            st.cfg.bar.floating_panels = floating;
            for what in [What::Home, What::Clips, What::Retouch(false), What::Code, What::Zone, What::Drop] {
                assert_eq!((grows_from(&st, &what), drips_from(&st, &what)), (None, Some(Island::Pill)));
            }
            // It comes out of its button, and the quick search always out of the pill.
            assert_eq!((grows_from(&st, &What::Start), drips_from(&st, &What::Start)), (None, Some(Island::Apps)));
            assert_eq!(drips_from(&st, &What::Find), Some(Island::Pill));
            // These two fill their island, unless everything is to float.
            let quick = What::Quick(Quick::Main);
            assert_eq!((grows_from(&st, &quick), drips_from(&st, &quick)), if floating { (None, Some(Island::Status)) } else { (Some(Island::Status), None) });
            for what in [What::Shot, What::Retouch(true)] {
                assert_eq!((grows_from(&st, &what), drips_from(&st, &what)), ((!floating).then_some(Island::Shot), None));
            }
            for what in [What::Widget(Island::Github), What::Windows("a".into()), What::Weather, What::Settings(Page::General)] {
                assert_eq!((grows_from(&st, &what), drips_from(&st, &what)), (None, None));
            }
        }
    }
    #[test]
    fn all_the_words_stay_from_the_home_panel_to_the_drop_zone() {
        for what in [What::Home, What::Zone, What::Drop] {
            assert!(has_words(&what) && panel_owner(&what) == Some(Island::Pill));
        }
        assert!(![What::Start, What::Clips, What::Code, What::Find].iter().any(has_words));
    }
    #[test]
    fn the_bar_leaves_only_when_nobody_needs_it() {
        let away = Scene { away: true, ..Default::default() };
        assert_eq!(Side::of(Scene { news: true, middle: true, ..Default::default() }), Side::Here);
        assert_eq!(Side::of(away), Side::Gone);
        assert_eq!(Side::of(Scene { revealed: true, ..away }), Side::Here);
        assert_eq!(Side::of(Scene { used: true, news: true, ..away }), Side::Here);
        let pill = Side::of(Scene { news: true, middle: true, ..away });
        let shot = Side::of(Scene { shot: true, ..away });
        let both = Side::of(Scene { news: true, shot: true, ..away });
        for (side, shown) in [(pill, [true, false, false]), (shot, [false, true, false]), (both, [true, true, false])] {
            assert_eq!([Island::Pill, Island::Shot, Island::Apps].map(|i| side.shows(i)), shown, "{side:?}");
        }
        assert_eq!(Side::of(Scene { middle: true, ..away }), Side::Panel);
    }
}

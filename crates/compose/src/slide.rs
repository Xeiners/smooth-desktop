//! One desktop slides out and the next one in, below everything that is always in front. Windows does this in a window that
//! lies above all others, ours included, and the bar is gone until it is over. The pictures are live, and the window manager
//! draws and moves them. All sizes are physical pixels.
use crate::thumbs::function;
use smooth_motion::Spring;
use smooth_shapes::Rect;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;

// Not in the documentation, but what Windows itself is made of. The first is a picture of one window, the others one of all.
type Single = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
type Many = unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;
type Choose = unsafe extern "system" fn(isize, *const HWND, u32, *const HWND, u32, *const RECT, *const SIZE, u32) -> HRESULT;
/// Everything there is to see, apart from what is left out.
const ALL: u32 = 1;

/// What a page shows.
pub struct Scene<'a> {
    /// The window with the wallpaper, and where it begins.
    pub wall: (isize, (i32, i32)),
    /// Windows that belong to it, also if they are hidden now.
    pub with: &'a [isize],
    pub without: &'a [isize],
}

struct Page {
    visual: IDCompositionVisual2,
    pictures: [isize; 2],
}
/// The part on one screen.
struct Sheet {
    win: HWND,
    /// All pages, one beside the other.
    row: IDCompositionVisual2,
    at: Rect,
    pages: Vec<Page>,
    _target: IDCompositionTarget,
}
/// A way between two places in the row, counted in pages.
#[derive(Clone, Copy, Debug)]
struct Way {
    from: f32,
    /// How fast it is at the beginning, in pages a second.
    speed: f32,
    to: f32,
    spring: Spring,
    since: Instant,
    /// How long it is to be seen. The rest is less than a pixel.
    time: f32,
}
impl Way {
    fn rest(at: f32) -> Way {
        Way { from: at, speed: 0.0, to: at, spring: Spring::new(1.0, 1.0), since: Instant::now(), time: 0.0 }
    }
    fn new((from, speed): (f32, f32), to: f32, spring: Spring, since: Instant, eps: f32) -> Way {
        const STEP: f32 = 0.004;
        let far = |i: &u32| (spring.sample(from, speed, to, *i as f32 * STEP).0 - to).abs() > eps;
        let time = (0..1000).rev().find(far).map_or(0.0, |i| (i + 1) as f32 * STEP);
        Way { from, speed, to, spring, since, time }
    }
    /// Where it is after so many seconds, and how fast.
    fn after(&self, t: f32) -> (f32, f32) {
        if t >= self.time {
            (self.to, 0.0)
        } else {
            self.spring.sample(self.from, self.speed, self.to, t)
        }
    }
    fn at(&self, now: Instant) -> (f32, f32) {
        self.after(now.saturating_duration_since(self.since).as_secs_f32())
    }
    /// For the window manager, which knows no springs: pieces of a curve that meet with the same speed. As `(seconds, position,
    /// and what it gains with the time, its square and its cube)`, for pages of this width.
    fn pieces(&self, wide: f32) -> Vec<(f32, [f32; 4])> {
        // Shorter ones would not look any different.
        let n = (self.time / 0.03).ceil().max(1.0) as usize;
        let h = self.time / n as f32;
        let at = |i: usize| self.spring.sample(self.from, self.speed, self.to, i as f32 * h);
        let piece = |i: usize| {
            let ((x, v), (y, w)) = (at(i), at(i + 1));
            let d = (y - x) / h;
            (i as f32 * h, [x, v, (3.0 * d - 2.0 * v - w) / h, (v + w - 2.0 * d) / (h * h)].map(|c| -c * wide))
        };
        if self.time > 0.0 {
            (0..n).map(piece).collect()
        } else {
            vec![]
        }
    }
}

pub struct Slide {
    dev: IDCompositionDesktopDevice,
    single: Single,
    many: Many,
    choose: Choose,
    sheets: Vec<Sheet>,
    /// The places of the pages, in the order in which they were made.
    places: Vec<i32>,
    way: Way,
}
impl Slide {
    /// `None` where Windows has no such pictures.
    pub fn new() -> Option<Slide> {
        unsafe {
            let (single, many, choose) = (function(147)?, function(163)?, function(164)?);
            Some(Slide {
                dev: DCompositionCreateDevice2(None).ok()?,
                single: std::mem::transmute::<unsafe extern "system" fn() -> isize, Single>(single),
                many: std::mem::transmute::<unsafe extern "system" fn() -> isize, Many>(many),
                choose: std::mem::transmute::<unsafe extern "system" fn() -> isize, Choose>(choose),
                sheets: vec![],
                places: vec![],
                way: Way::rest(0.0),
            })
        }
    }
    /// The device is lost when the display or the graphics driver starts over.
    pub fn healthy(&self) -> bool {
        unsafe { self.dev.cast::<IDCompositionDevice>().map_or(true, |d| d.CheckDeviceState().is_ok_and(|ok| ok.as_bool())) }
    }
    pub fn runs(&self) -> bool {
        !self.sheets.is_empty()
    }
    /// A window that covers one screen, which is `at`.
    pub fn sheet(&mut self, win: isize, at: Rect) -> Result<()> {
        unsafe {
            let win = HWND(win as _);
            let target = self.dev.CreateTargetForHwnd(win, true)?;
            let row = self.dev.CreateVisual()?;
            target.SetRoot(&row)?;
            self.sheets.push(Sheet { win, row, at, pages: vec![], _target: target });
        }
        Ok(())
    }
    pub fn has(&self, place: i32) -> bool {
        self.places.contains(&place)
    }
    /// Put a page into the row, on every screen.
    pub fn page(&mut self, place: i32, s: &Scene) -> Result<()> {
        for i in 0..self.sheets.len() {
            let p = self.picture(&self.sheets[i], place, s)?;
            self.sheets[i].pages.push(p);
        }
        self.places.push(place);
        Ok(())
    }
    fn picture(&self, sheet: &Sheet, place: i32, s: &Scene) -> Result<Page> {
        let (at, dev) = (sheet.at, self.dev.as_raw());
        let (w, h) = (at.w as i32, at.h as i32);
        let (x, y) = (at.x as i32, at.y as i32);
        let list = |l: &[isize]| l.iter().map(|h| HWND(*h as _)).collect::<Vec<_>>();
        let (with, without) = (list(s.with), list(s.without));
        unsafe {
            let visual = self.dev.CreateVisual()?;
            let mut page = Page { visual, pictures: [0; 2] };
            let (wall, (left, top)) = s.wall;
            let part = RECT { left: x - left, top: y - top, right: x - left + w, bottom: y - top + h };
            let how = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE,
                rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
                rcSource: part,
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            let mut out = std::ptr::null_mut();
            (self.single)(sheet.win, HWND(wall as _), 2, &how, dev, &mut out, &mut page.pictures[0]).ok()?;
            let ground = IDCompositionVisual2::from_raw(out);
            let mut out = std::ptr::null_mut();
            let made = (self.many)(sheet.win, dev, &mut out, &mut page.pictures[1]).ok();
            let windows = made.map(|_| IDCompositionVisual2::from_raw(out));
            let done = windows.and_then(|v| {
                let (from, size) = (RECT { left: x, top: y, right: x + w, bottom: y + h }, SIZE { cx: w, cy: h });
                (self.choose)(page.pictures[1], with.as_ptr(), with.len() as u32, without.as_ptr(), without.len() as u32, &from, &size, ALL).ok()?;
                page.visual.SetOffsetX2(place as f32 * at.w)?;
                page.visual.AddVisual(&ground, true, None)?;
                page.visual.AddVisual(&v, true, &ground)?;
                sheet.row.AddVisual(&page.visual, true, None)
            });
            if let Err(e) = done {
                page.end();
                return Err(e);
            }
            Ok(page)
        }
    }
    /// Hand over what was changed. Afterwards it is on the screen.
    pub fn settle(&self) {
        unsafe {
            let _ = self.dev.Commit().and_then(|_| self.dev.WaitForCommitCompletion());
            let _ = DwmFlush();
        }
    }
    /// Go to a page from wherever the row is by now, and without a jolt if it is moving. Returns how long it takes.
    pub fn go(&mut self, place: i32, spring: Spring) -> Result<Duration> {
        let now = Instant::now();
        let widest = self.sheets.iter().map(|s| s.at.w).fold(1.0, f32::max);
        self.way = Way::new(self.way.at(now), place as f32, spring, now, 0.5 / widest);
        for s in &self.sheets {
            unsafe {
                let a = self.dev.CreateAnimation()?;
                for (t, [x, v, b, c]) in self.way.pieces(s.at.w) {
                    a.AddCubic(t as f64, x, v, b, c)?;
                }
                a.End(self.way.time as f64, -place as f32 * s.at.w)?;
                s.row.SetOffsetX(&a)?;
            }
        }
        unsafe { self.dev.Commit()? };
        Ok(Duration::from_secs_f32(self.way.time))
    }
    /// All of it is over. The windows are for whoever made them to take away.
    pub fn end(&mut self) {
        for s in self.sheets.drain(..) {
            s.pages.into_iter().for_each(Page::end);
        }
        self.places.clear();
        self.way = Way::rest(0.0);
        let _ = unsafe { self.dev.Commit() };
    }
}
impl Page {
    fn end(self) {
        for p in self.pictures.into_iter().filter(|p| *p != 0) {
            let _ = unsafe { DwmUnregisterThumbnail(p) };
        }
    }
}
impl Drop for Slide {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_goes_on_from_where_it_is() {
        let (t0, ms) = (Instant::now(), Duration::from_millis);
        let spring = smooth_motion::Motion::default().travel().unwrap();
        const PX: f32 = 0.5 / 1920.0;
        let way = Way::new((0.0, 0.0), 1.0, spring, t0, PX);
        assert_eq!((way.at(t0), way.at(t0 + ms(9000))), ((0.0, 0.0), (1.0, 0.0)));
        assert!((0.6..1.3).contains(&way.time) && (1.0 - way.after(way.time - 0.001).0).abs() < 2.0 * PX, "it arrives without a jump: {}", way.time);
        // Gently: hardly anything in the first moment, most of the way soon after.
        let [soon, half, most] = [20, 170, 450].map(|t| way.at(t0 + ms(t)).0);
        assert!(soon < 0.03 && (0.4..0.6).contains(&half) && (0.9..1.0).contains(&most), "{soon} {half} {most}");
        // Back again before it has arrived: it is as fast as before in that moment, and turns round.
        let now = t0 + ms(100);
        let back = Way::new(way.at(now), 0.0, spring, now, PX);
        assert!((back.at(now).0 - way.at(now).0).abs() < 1e-4 && (back.at(now).1 - way.at(now).1).abs() < 1e-3);
        assert!(back.at(now + ms(15)).0 > back.at(now).0 && back.at(now + ms(9000)).0 == 0.0);
        assert!(Way::rest(2.0).pieces(100.0).is_empty() && Way::rest(2.0).at(now) == (2.0, 0.0));
    }
    #[test]
    fn the_pieces_are_the_spring() {
        let way = Way::new((0.3, 2.0), 1.0, Spring::new(10.0, 1.0), Instant::now(), 0.5 / 1920.0);
        let all = way.pieces(1920.0);
        for i in 0..200 {
            let t = way.time * i as f32 / 200.0;
            let (from, [x, v, b, c]) = *all.iter().rev().find(|p| p.0 <= t).unwrap();
            let h = t - from;
            let there = x + h * (v + h * (b + h * c));
            assert!((there + way.after(t).0 * 1920.0).abs() < 0.5, "{t}: {there}");
        }
    }
}

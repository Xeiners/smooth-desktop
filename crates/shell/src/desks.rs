//! Win+Ctrl+← and →: to the next desktop, while the bar stays where it is. While Windows does this, a window of its own lies over
//! everything. Explorer and the window manager may take their time, so this has a thread to itself, which sleeps between the keys.
use crate::jobs::{Link, Msg};
use smooth_compose::slide::{Scene, Slide};
use smooth_core::rect;
use smooth_motion::Spring;
use smooth_platform::desks::{self, Desk, Desks, Spread};
use smooth_platform::{swipe, util};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

const GO: u32 = WM_APP + 1;
static BEGUN: AtomicBool = AtomicBool::new(false);
/// The thread, once Explorer has answered.
static THREAD: AtomicU32 = AtomicU32::new(0);
static PAD: AtomicBool = AtomicBool::new(false);

/// Can it be done here? Otherwise the keys are better left to Windows.
pub fn ready() -> bool {
    THREAD.load(SeqCst) != 0
}
/// And is there a touchpad to do it with?
pub fn pad() -> bool {
    PAD.load(SeqCst)
}
/// Get ready, if that has not been done. `Msg::Desks` says that `ready` has changed.
pub fn start(link: &Link) {
    if BEGUN.swap(true, SeqCst) {
        return;
    }
    let link = link.clone();
    util::thread("desktops", move || {
        if let Some(desks) = Desks::new() {
            let mut m = MSG::default();
            let mut trip = Trip { desks, slide: None, windows: vec![], places: vec![] };
            unsafe {
                // Nothing can be posted to a thread before it has looked for messages.
                let _ = PeekMessageW(&mut m, None, WM_USER, WM_USER, PM_NOREMOVE);
                PAD.store(swipe::there(), SeqCst);
                THREAD.store(GetCurrentThreadId(), SeqCst);
                link.send(Msg::Desks);
                let mut end = 0;
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    match m.message {
                        GO if m.hwnd.is_invalid() => {
                            match trip.go(m.wParam.0 != 0, unpack(m.lParam.0 as u64)) {
                                Ok(Some(time)) => end = SetTimer(None, end, time.as_millis() as u32 + 30, None),
                                Ok(None) => {}
                                // Explorer is gone, and there is no other yet. When there is, `start` is called again.
                                Err(_) => break,
                            }
                        }
                        WM_TIMER if m.hwnd.is_invalid() => {
                            let _ = KillTimer(None, end);
                            end = 0;
                            trip.over();
                        }
                        _ => {
                            DispatchMessageW(&m);
                        }
                    }
                }
                trip.over();
            }
            THREAD.store(0, SeqCst);
            BEGUN.store(false, SeqCst);
            return link.send(Msg::Desks);
        }
        BEGUN.store(false, SeqCst);
    });
}
/// To the desktop on that side, if there is one. Without a spring the pictures do not slide.
pub fn go(right: bool, spring: Option<Spring>) {
    let _ = unsafe { PostThreadMessageW(THREAD.load(SeqCst), GO, WPARAM(right as _), LPARAM(pack(spring) as _)) };
}
// So that it fits into a message.
fn pack(s: Option<Spring>) -> u64 {
    s.map_or(0, |s| (s.omega.to_bits() as u64) << 32 | s.zeta.to_bits() as u64)
}
fn unpack(n: u64) -> Option<Spring> {
    (n != 0).then(|| Spring::new(f32::from_bits((n >> 32) as u32), f32::from_bits(n as u32)))
}

struct Trip {
    desks: Desks,
    slide: Option<Slide>,
    /// One on each screen, while something moves.
    windows: Vec<HWND>,
    /// The desktops that have been in sight since it began to move, and where in the row they are.
    places: Vec<(Desk, i32)>,
}
impl Trip {
    /// It is on its way for so long, and `over` has to be called at the end.
    fn go(&mut self, right: bool, spring: Option<Spring>) -> Result<Option<Duration>> {
        let here = match self.desks.here() {
            Ok(d) => d,
            // Explorer has started over.
            Err(e) => {
                self.over();
                self.desks = Desks::new().ok_or(e)?;
                self.desks.here()?
            }
        };
        let Some(next) = self.desks.beside(&here, right) else { return Ok(None) };
        let all = self.desks.spread();
        let there = all.on(&next);
        let to = spring.and_then(|s| Some((self.prepare(here, &next, right, &all).ok()?, s)));
        if to.is_none() {
            // Better without the pictures than not at all.
            self.over();
        }
        self.desks.go(&next)?;
        let time = to.and_then(|(to, spring)| self.slide.as_mut()?.go(to, spring).ok());
        self.desks.settle(&there);
        Ok(time)
    }
    /// Lay a picture of this desktop over it, with the next one beside it. Returns the place of that.
    fn prepare(&mut self, here: Desk, next: &Desk, right: bool, all: &Spread) -> Result<i32> {
        let lost = || Error::from(E_FAIL);
        if !self.slide.as_ref().is_some_and(Slide::healthy) {
            self.over();
            self.slide = Slide::new();
        }
        let known = self.places.iter().find(|p| p.0 == here).map(|p| p.1);
        if known.is_none() {
            self.over();
        }
        let slide = self.slide.as_mut().ok_or_else(lost)?;
        let wall = desks::wall().ok_or_else(lost)?;
        let at = known.unwrap_or(0);
        if known.is_none() {
            let below = desks::lowest_in_front();
            for m in util::monitors() {
                let w = window(&m, below)?;
                self.windows.push(w);
                slide.sheet(w.0 as isize, rect(m.x as f32, m.y as f32, m.w as f32, m.h as f32))?;
            }
            slide.page(at, &Scene { wall, with: &all.on(&here), without: &all.off(&here) })?;
            self.places.push((here, at));
        }
        let to = if right { at + 1 } else { at - 1 };
        if !slide.has(to) {
            slide.page(to, &Scene { wall, with: &all.on(next), without: &all.off(next) })?;
            self.places.push((next.clone(), to));
            slide.settle();
        }
        Ok(to)
    }
    fn over(&mut self) {
        if let Some(s) = &mut self.slide {
            s.end();
        }
        for w in self.windows.drain(..) {
            let _ = unsafe { DestroyWindow(w) };
        }
        self.places.clear();
    }
}

/// A window over all of a screen, but below everything that is always in front. It lets every click through.
fn window(m: &util::Monitor, below: isize) -> Result<HWND> {
    unsafe {
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED;
        let h = CreateWindowExW(ex, w!("STATIC"), w!(""), WS_POPUP, m.x, m.y, m.w, m.h, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        let _ = SetPropW(h, w!("NonRudeHWND"), Some(HANDLE(1 as _)));
        let on = BOOL(1);
        for what in [DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_EXCLUDED_FROM_PEEK] {
            // Without the second one there are no pictures of the whole desktop in it.
            let _ = DwmSetWindowAttribute(h, what, &on as *const _ as _, 4);
        }
        let _ = SetWindowPos(h, Some(HWND(below as _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        Ok(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_spring_fits_into_a_message() {
        for s in [None, smooth_motion::Motion::default().travel()] {
            assert_eq!(unpack(pack(s)), s);
        }
    }
}

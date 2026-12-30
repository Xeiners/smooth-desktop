//! Virtual desktops: what is on which, and going to another one. Programs may only ask Windows where a window is, so for the
//! rest this talks to Explorer the way its own parts do. Where Explorer does not know exactly the interface of Windows 11 24H2
//! there are no `Desks`, and the keys stay with Windows.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Only as far down as anything of it is needed.
#[interface("53f5ca0b-158f-4124-900c-057158060b27")]
unsafe trait IManager: IUnknown {
    unsafe fn count(&self, n: *mut i32) -> HRESULT;
    unsafe fn move_view(&self, view: *mut c_void, to: *mut c_void) -> HRESULT;
    unsafe fn can_move(&self, view: *mut c_void, can: *mut BOOL) -> HRESULT;
    unsafe fn current(&self, out: *mut Option<IDesk>) -> HRESULT;
    unsafe fn all(&self, out: *mut *mut c_void) -> HRESULT;
    unsafe fn next_to(&self, from: *mut c_void, way: i32, out: *mut Option<IDesk>) -> HRESULT;
    /// At once, without the pictures sliding by.
    unsafe fn go(&self, to: *mut c_void) -> HRESULT;
}
#[interface("3f07f4be-b107-441a-af0f-39d82529072c")]
unsafe trait IDesk: IUnknown {
    unsafe fn shows(&self, view: *mut c_void, out: *mut BOOL) -> HRESULT;
    unsafe fn id(&self, out: *mut GUID) -> HRESULT;
}
#[interface("6d5140c1-7436-11ce-8034-00aa006009fa")]
pub(crate) unsafe trait IServices: IUnknown {
    pub(crate) unsafe fn query(&self, service: *const GUID, what: *const GUID, out: *mut *mut c_void) -> HRESULT;
}
const EXPLORER: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
/// Where the parts of Explorer ask for each other. It may take its time to answer.
pub(crate) fn explorer() -> Option<IServices> {
    unsafe { CoCreateInstance(&EXPLORER, None, CLSCTX_LOCAL_SERVER).ok() }
}
const MANAGER: GUID = GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);
/// Where a window is that was told to show on all desktops, or whose program was. These are not desktops.
const EVERYWHERE: [GUID; 2] = [GUID::from_u128(0xc2ddea68_66f2_4cf9_8264_1bfd00fbbbac), GUID::from_u128(0xbb64d5b7_4de3_4ab2_a87c_db7601aea7dc)];

#[derive(Clone)]
pub struct Desk {
    desk: IDesk,
    id: GUID,
}
impl PartialEq for Desk {
    fn eq(&self, other: &Desk) -> bool {
        self.id == other.id
    }
}
impl Desk {
    fn new(desk: Option<IDesk>) -> Result<Desk> {
        let desk = desk.ok_or(Error::from(E_POINTER))?;
        let mut id = GUID::zeroed();
        unsafe { desk.id(&mut id) }.ok()?;
        Ok(Desk { desk, id })
    }
}

/// All open windows, those in front first.
#[derive(Default)]
pub struct Spread {
    on: Vec<(isize, GUID)>,
    /// On no desktop and always in front, as our bar is: they stay where they are while the desktops change.
    fixed: Vec<isize>,
}
impl Spread {
    fn pick(&self, id: GUID, here: bool) -> impl Iterator<Item = isize> + '_ {
        self.on.iter().filter(move |w| (w.1 == id) == here).map(|w| w.0)
    }
    pub fn on(&self, d: &Desk) -> Vec<isize> {
        self.pick(d.id, true).collect()
    }
    /// What a picture of this desktop must not show.
    pub fn off(&self, d: &Desk) -> Vec<isize> {
        self.pick(d.id, false).chain(self.fixed.iter().copied()).collect()
    }
}

pub struct Desks {
    manager: IManager,
    places: IVirtualDesktopManager,
}
impl Desks {
    /// Asks Explorer, so not on a thread that must not wait.
    pub fn new() -> Option<Desks> {
        unsafe {
            let mut out = std::ptr::null_mut();
            explorer()?.query(&MANAGER, &IManager::IID, &mut out).ok().ok()?;
            let manager = (!out.is_null()).then(|| IManager::from_raw(out))?;
            let places = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL).ok()?;
            let all = Desks { manager, places };
            // It is what it says if the desktop it calls the current one is the one the public interface knows windows to be on.
            all.here().ok()?;
            Some(all)
        }
    }
    pub fn here(&self) -> Result<Desk> {
        let mut d = None;
        unsafe { self.manager.current(&mut d) }.ok()?;
        Desk::new(d)
    }
    pub fn beside(&self, d: &Desk, right: bool) -> Option<Desk> {
        let mut to = None;
        unsafe { self.manager.next_to(d.desk.as_raw(), if right { 4 } else { 3 }, &mut to) }.ok().ok()?;
        Desk::new(to).ok()
    }
    pub fn go(&self, to: &Desk) -> Result<()> {
        unsafe { self.manager.go(to.desk.as_raw()) }.ok()
    }
    pub fn spread(&self) -> Spread {
        let mut out = Spread::default();
        for h in windows() {
            let mut hidden = 0u32;
            unsafe {
                if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                    continue;
                }
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut _ as _, 4);
                if hidden & !(DWM_CLOAKED_SHELL) != 0 {
                    continue;
                }
                // A dialog goes where its window is.
                let of = |h| self.places.GetWindowDesktopId(h).ok().filter(|id| *id != GUID::zeroed());
                match of(h).or_else(|| of(GetAncestor(h, GA_ROOTOWNER))).filter(|id| !EVERYWHERE.contains(id)) {
                    Some(id) => out.on.push((h.0 as isize, id)),
                    None if hidden == 0 && in_front(h) => out.fixed.push(h.0 as isize),
                    None => {}
                }
            }
        }
        out
    }
    /// The keyboard may still be with a window of the desktop that was left. Then it goes to the one in front here.
    pub fn settle(&self, here: &[isize]) {
        unsafe {
            let front = GetForegroundWindow();
            let mut hidden = 0u32;
            let _ = DwmGetWindowAttribute(front, DWMWA_CLOAKED, &mut hidden as *mut _ as _, 4);
            if !front.is_invalid() && hidden == 0 {
                return;
            }
            match here.iter().map(|h| HWND(*h as _)).find(|h| IsWindowVisible(*h).as_bool() && !IsIconic(*h).as_bool()) {
                Some(h) => crate::wins::front(h.0 as isize),
                None => {
                    if let Ok(desk) = FindWindowW(w!("Progman"), None) {
                        crate::util::foreground(desk);
                    }
                }
            }
        }
    }
}
fn in_front(h: HWND) -> bool {
    WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32).contains(WS_EX_TOPMOST)
}
fn windows() -> Vec<HWND> {
    unsafe extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
        unsafe { (*(l.0 as *mut Vec<HWND>)).push(h) };
        true.into()
    }
    let mut all = Vec::with_capacity(256);
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&mut all as *mut _ as _)) };
    all
}
/// The last of the windows that are always in front.
pub fn lowest_in_front() -> isize {
    windows().into_iter().rev().find(|h| in_front(*h)).map_or(0, |h| h.0 as isize)
}
/// The window with the wallpaper and the icons on it, and its place.
pub fn wall() -> Option<(isize, (i32, i32))> {
    unsafe {
        let h = FindWindowW(w!("Progman"), None).ok()?;
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        Some((h.0 as isize, (r.left, r.top)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_of_a_desktop_has_its_windows_and_no_others() {
        let (a, b) = (GUID::from_u128(1), GUID::from_u128(2));
        let s = Spread { on: vec![(10, a), (11, b), (12, a)], fixed: vec![99] };
        assert_eq!((s.pick(a, true).collect::<Vec<_>>(), s.pick(a, false).collect::<Vec<_>>()), (vec![10, 12], vec![11]), "the one in front first");
        assert_eq!(s.pick(b, true).collect::<Vec<_>>(), [11]);
    }
    /// Only looks. Nothing changes on the screen.
    #[test]
    fn explorer_answers_or_the_keys_stay_with_windows() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Some(d) = Desks::new() else { return };
        let here = d.here().unwrap();
        assert!(d.here().unwrap() == here);
        for right in [true, false] {
            if let Some(n) = d.beside(&here, right) {
                assert!(n != here && d.beside(&n, !right).unwrap() == here, "there and back again");
            }
        }
        let all = d.spread();
        assert!(all.on(&here).iter().all(|h| !all.off(&here).contains(h)));
    }
}

//! One file that was asked about elsewhere, as the search of the bar does: the whole menu Explorer has for it, the programs that
//! open it, its properties, the way to the Recycle Bin. For that Windows loads what other programs have added to it, so it
//! happens in a process of its own, which ends a little after its last window has closed.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

pub(crate) const ARG: &str = "--on-file";
/// What was chosen from the menu may take a moment to show something.
const STAYS: Duration = Duration::from_secs(15);
const NOW: u32 = WM_APP + 1;
thread_local! {
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone, Debug, PartialEq)]
struct Asked { what: String, at: (i32, i32), path: PathBuf }
/// `--on-file menu 200 300 C:\a.txt`
fn parse(mut args: impl Iterator<Item = String>) -> Option<Asked> {
    if args.next()? != ARG { return None; }
    let (what, x, y) = (args.next()?, args.next()?.parse().ok()?, args.next()?.parse().ok()?);
    let path = PathBuf::from(args.next()?);
    path.is_absolute().then_some(Asked { what, at: (x, y), path })
}
pub(crate) fn asked() -> bool { winrust_common::launch::args().nth(1).as_deref() == Some(ARG) }

/// The window behind it, never shown.
pub(crate) unsafe fn start(inst: HINSTANCE) -> HWND {
    let class = w("SmoothOnFile");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: inst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() });
    let h = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), ptr::null(), WS_POPUP, 0, 0, 0, 0, 0 as _, 0 as _, inst, ptr::null());
    LAST.set(Some(Instant::now()));
    SetTimer(h, 1, 500, None);
    PostMessageW(h, NOW, 0, 0);
    h
}
unsafe extern "system" fn on_message(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        NOW => {
            BUSY.set(true);
            if let Some(a) = parse(winrust_common::launch::args().skip(1)) { answer(h, &a); }
            BUSY.set(false);
            LAST.set(Some(Instant::now()));
            0
        }
        WM_TIMER => {
            if BUSY.get() || ondesk::shown() { LAST.set(Some(Instant::now())); } else if LAST.get().is_some_and(|t| t.elapsed() > STAYS) {
                // what was copied stays on the clipboard
                let _ = sh::when_free(|| windows::Win32::System::Ole::OleFlushClipboard());
                PostQuitMessage(0);
            }
            0
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}
unsafe fn answer(h: HWND, a: &Asked) {
    match a.what.as_str() {
        "menu" => {
            winrust_common::fg::force(h);
            let at = POINT { x: a.at.0, y: a.at.1 };
            if let Ok(sh::MenuChoice::Custom(MENU_PROPERTIES)) = sh::show(h, std::slice::from_ref(&a.path), &[], Some(at), false) { properties(&a.path); }
        }
        "open-with" => openwith::open_with(h, &a.path),
        "properties" => properties(&a.path),
        "delete" => recycle_file(h, &a.path),
        _ => {}
    }
}
/// Windows asks by itself where it is set to, and always before something would be gone for good.
unsafe fn recycle_file(h: HWND, path: &Path) {
    use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};
    winrust_common::fg::force(h);
    let mut from = w(&path.to_string_lossy());
    from.push(0); // the list of files ends with an empty one
    let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
    (op.hwnd, op.wFunc, op.pFrom, op.fFlags) = (h, FO_DELETE, from.as_ptr(), (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING) as u16);
    SHFileOperationW(&mut op);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_asked_is_understood() {
        let of = |a: &[&str]| parse(a.iter().map(|s| s.to_string()));
        let it = of(&[ARG, "menu", "-200", "300", r"C:\my files\a.txt"]).unwrap();
        assert_eq!((it.what.as_str(), it.at, it.path.to_str().unwrap()), ("menu", (-200, 300), r"C:\my files\a.txt"));
        for no in [&["--on-desktop", "menu", "1", "2", r"C:\a"][..], &[ARG, "menu", "1", "2"], &[ARG, "menu", "x", "2", r"C:\a"], &[ARG, "delete", "1", "2", "a.txt"]] {
            assert_eq!(of(no), None);
        }
    }
}

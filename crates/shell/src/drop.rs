//! Files and text dragged onto the bar from other programs.
use crate::take::Load;
use crate::win::{push, Ev};
use smooth_platform::clipboard;
use smooth_platform::util::hwnd;
use std::cell::Cell;
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Whether there is anything we can keep in what is being dragged, and whether it is files.
    good: Cell<bool>,
    files: Cell<bool>,
    /// Draws what we have no place for under the pointer, as Explorer does. What we have one for hangs there as a card
    /// of ours: this would draw it below our own windows.
    helper: Option<IDropTargetHelper>,
}

fn format(cf: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC { cfFormat: cf.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
/// Those that have none of it may also say so with a code that is no error.
fn has(d: &IDataObject, cf: CLIPBOARD_FORMAT) -> bool {
    unsafe { d.QueryGetData(&format(cf)) == S_OK }
}
fn files(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut m) = d.GetData(&format(CF_HDROP)) else { return vec![] };
        let v = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::dropped(HDROP(m.u.hGlobal.0)) } else { vec![] };
        ReleaseStgMedium(&mut m);
        v
    }
}
fn text(d: &IDataObject) -> Option<String> {
    unsafe {
        let mut m = d.GetData(&format(CF_UNICODETEXT)).ok()?;
        let s = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::text_in(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        s
    }
}

impl Target {
    fn effect(&self) -> DROPEFFECT {
        if self.good.get() {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let ok = !crate::take::OURS.load(Relaxed) && d.as_ref().is_some_and(|d| has(d, CF_HDROP) || has(d, CF_UNICODETEXT));
            self.good.set(ok);
            self.files.set(ok && d.as_ref().is_some_and(|d| has(d, CF_HDROP)));
            *out = self.effect();
            if let (Some(h), Some(d), false) = (&self.helper, d.as_ref(), ok) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        if let Some(d) = d.as_ref().filter(|_| self.good.get()) {
            let load = if self.files.get() { Load::Files(files(d)) } else { Load::Text(text(d).unwrap_or_default()) };
            push(Ev::Guest(load));
            push(Ev::Drag(self.win, Some((pt.x, pt.y)), self.files.get()));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.effect();
            if let Some(h) = self.helper.as_ref().filter(|_| !self.good.get()) {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y)), self.files.get()));
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = self.helper.as_ref().filter(|_| !self.good.get()) {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        if self.good.get() {
            push(Ev::Drag(self.win, None, self.files.get()));
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        // Nobody lets go of what we have no place for: then this is not called.
        unsafe { *out = self.effect() };
        if let Some(d) = d.as_ref().filter(|_| self.good.get()) {
            let f = files(d);
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drop(self.win, f, t));
        }
        Ok(())
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, good: Cell::new(false), files: Cell::new(false), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{take, win};
    #[test]
    fn what_comes_in_is_known_before_it_is_let_go() {
        let dir = std::env::temp_dir().join(format!("smooth-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let names: Vec<String> = ["pier.txt", "tide table.txt"].iter().map(|n| dir.join(n).to_string_lossy().into_owned()).collect();
        names.iter().for_each(|n| std::fs::write(n, "x").unwrap());
        unsafe {
            let _ = OleInitialize(None);
            let t: IDropTarget = Target { win: 7, good: Cell::new(false), files: Cell::new(false), helper: None }.into();
            let events = || std::iter::from_fn(win::next).collect::<Vec<_>>();
            let mut effect = DROPEFFECT_COPY;
            let at = |x| POINTL { x, y: 5 };

            let d = take::files(&names).unwrap();
            t.DragEnter(&d, MODIFIERKEYS_FLAGS(1), at(1), &mut effect).unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            // Many steps of the pointer at once are one: only where it is now matters.
            (2..9).for_each(|x| t.DragOver(MODIFIERKEYS_FLAGS(1), at(x), &mut effect).unwrap());
            match events().as_slice() {
                [Ev::Guest(Load::Files(f)), Ev::Drag(7, Some((8, 5)), true)] => assert_eq!(*f, names),
                e => panic!("{} events", e.len()),
            }
            t.DragLeave().unwrap();
            assert!(matches!(events().as_slice(), [Ev::Drag(7, None, true)]));

            let d = take::text("Dinner at eight").unwrap();
            t.DragEnter(&d, MODIFIERKEYS_FLAGS(1), at(1), &mut effect).unwrap();
            t.Drop(&d, MODIFIERKEYS_FLAGS(0), at(1), &mut effect).unwrap();
            match events().as_slice() {
                [Ev::Guest(Load::Text(a)), Ev::Drag(7, Some(_), false), Ev::Drop(7, f, Some(b))] => assert!(a == "Dinner at eight" && a == b && f.is_empty()),
                e => panic!("{} events", e.len()),
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

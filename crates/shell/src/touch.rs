//! Retouching something that was copied, where it is chosen: drawing on a picture, cutting a part out of it, turning it, or
//! writing in a text. The original stays in the list, and what was made of it becomes a new item.
use crate::app::App;
use crate::input::Grab;
use crate::jobs::{self, Copied};
use crate::overlay::Slot;
use crate::state::*;
use crate::ui::g;
use crate::views::{retouch, topic};
use crate::win;
use smooth_compose::easel::Canvas;
use smooth_core::edit::{Steps, TextBox};
use smooth_core::i18n::tr;
use smooth_core::sketch::{Sketch, Stroke};
use smooth_core::stash::StashKind;
use smooth_core::{color, rect, Rect};
use smooth_platform::image;
use std::rc::Rc;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// How wide the line of the pencil looks, whatever the size of the picture.
const PEN: f32 = 4.5;
/// Nobody means to cut out less than this: it was only a click.
const LEAST: f32 = 8.0;

/// The part between two points of a picture.
fn between(a: (f32, f32), b: (f32, f32), (w, h): (u32, u32)) -> Rect {
    let inside = |v: f32, most: u32| v.clamp(0.0, most as f32);
    let (x, right) = (inside(a.0.min(b.0), w), inside(a.0.max(b.0), w));
    let (y, bottom) = (inside(a.1.min(b.1), h), inside(a.1.max(b.1), h));
    rect(x, y, right - x, bottom - y)
}

/// What a text has become, with the ends of lines that Windows programs expect. `None`: the same.
fn changed_text(was: &str, now: &str) -> Option<String> {
    (was != now).then(|| now.replace('\n', "\r\n"))
}

impl App {
    /// Retouch something in the list. From the card of a screenshot it opens there.
    pub fn touch(&mut self, id: u64, monitor: isize) {
        self.leave_touch();
        let Some(item) = self.st.stash.get(id).filter(|i| retouch::able(i)) else { return };
        let of = match &item.kind {
            StashKind::Text(t) => {
                let page = TextBox::page(t);
                let was = page.text.clone();
                self.st.drafts.insert(Field::Touch, page);
                Touched::Text { was, steps: Steps::default(), written: Default::default(), goal: None }
            }
            StashKind::Image(p) => {
                let known = item.picture.map(|p| (p.w, p.h)).filter(|s| s.0 > 0 && s.1 > 0);
                let Some(size) = known.filter(|_| std::path::Path::new(p).exists()).or_else(|| image::size(p).ok()) else {
                    return self.say(tr("It is no longer there"), tr("The file was moved or deleted"));
                };
                Touched::Picture { path: p.clone(), size, sketch: Rc::new(Sketch::new(size.0, size.1)), tool: Tool::Pencil, ink: 0 }
            }
            _ => return,
        };
        let card = self.panel() == Some(&What::Shot);
        self.st.touch = Some(Touch { id, of, busy: false });
        self.open(What::Retouch(card), Some(monitor), None);
    }
    pub fn retouch(&mut self, to: Touching) {
        if to == Touching::Back {
            return self.put_back();
        }
        // Not in the middle of a line, and not while the picture is being made.
        if matches!(self.grab, Grab::Ink(..) | Grab::Cut(..)) {
            return;
        }
        let Some(t) = self.st.touch.as_mut().filter(|t| !t.busy) else { return };
        match (to, &mut t.of) {
            (Touching::Done(then), _) => return self.finish_touch(then),
            (Touching::Undo | Touching::Redo, Touched::Text { steps, .. }) => {
                let Some(text) = self.st.drafts.get_mut(&Field::Touch) else { return };
                if to == Touching::Undo {
                    steps.undo(text);
                } else {
                    steps.redo(text);
                }
                self.reveal = true;
                self.dirty |= topic::EDIT;
            }
            (_, Touched::Text { .. }) | (Touching::Redo, _) => return,
            (Touching::Tool(x), Touched::Picture { tool, .. }) => *tool = x,
            (Touching::Ink(i), Touched::Picture { tool, ink, .. }) => {
                if i < retouch::INKS.len() {
                    (*tool, *ink) = (Tool::Pencil, i);
                }
            }
            (Touching::Turn, Touched::Picture { sketch, .. }) => Rc::make_mut(sketch).turn(),
            (Touching::Mirror, Touched::Picture { sketch, .. }) => Rc::make_mut(sketch).mirror(),
            (Touching::Undo, Touched::Picture { sketch, .. }) => {
                Rc::make_mut(sketch).undo();
            }
            (Touching::Back, _) => {}
        }
        self.dirty |= topic::VIEW;
    }

    // The end of it.

    fn finish_touch(&mut self, then: Then) {
        let Some(t) = &mut self.st.touch else { return };
        let id = t.id;
        match &t.of {
            Touched::Text { was, .. } => {
                let now = self.st.drafts.get(&Field::Touch).map_or("", |t| &t.text);
                if now.trim().is_empty() {
                    // There is nothing left of it, so there is nothing to paste.
                    return self.put_back();
                }
                match changed_text(was, now) {
                    Some(text) => {
                        self.keep(StashKind::Text(text));
                        let new = self.st.stash.items.first().map_or(id, |i| i.id);
                        self.finished(new, then)
                    }
                    None => self.finished(id, then),
                }
            }
            Touched::Picture { path, sketch, .. } if sketch.changed() => {
                let (path, sketch) = (path.clone(), sketch.clone());
                t.busy = true;
                self.make_picture(id, path, &sketch, then);
            }
            Touched::Picture { .. } => self.finished(id, then),
        }
    }
    fn make_picture(&mut self, id: u64, path: String, sketch: &Sketch, then: Then) {
        let shot = self.st.stash.get(id).is_some_and(|i| i.shot());
        jobs::retouch(&self.link, id, path, sketch.clone(), shot, then);
    }
    /// The retouched picture is there, or could not be made. `of`: what it was made of.
    pub fn retouched(&mut self, of: u64, made: Option<Copied>, then: Then) {
        let waits = self.st.touch.as_mut().filter(|t| t.busy && t.id == of);
        let waits = waits.map(|t| t.busy = false).is_some();
        let Some(c) = made else { return self.say(tr("That did not work"), "") };
        self.keep_as(c.kind, c.picture);
        let Some(id) = self.st.stash.items.first().map(|i| i.id) else { return };
        // The screenshot on offer is the one that was just drawn on.
        if let Some(s) = self.st.shot.as_mut().filter(|s| s.id == of) {
            s.id = id;
            self.dirty |= topic::PILL;
        }
        if waits {
            self.finished(id, then);
        }
    }
    /// It is in the list the way it was left: go on with it.
    fn finished(&mut self, id: u64, then: Then) {
        self.st.touch = None;
        match then {
            Then::Paste => return self.paste(id, false),
            Then::Copy => return self.copy_item(id),
            Then::Save => self.save_picture(id),
            Then::Keep => {}
        }
        self.back_to_list(id);
    }
    /// Never mind: back to where it was chosen.
    fn put_back(&mut self) {
        if let Some(t) = self.st.touch.take() {
            self.back_to_list(t.id);
        }
    }
    /// The list is as it was left, and this one is chosen in it.
    fn back_to_list(&mut self, id: u64) {
        self.st.drafts.remove(&Field::Touch);
        self.thin_out();
        if self.panel() != Some(&What::Retouch(false)) {
            return self.close(true);
        }
        let (sort, search) = (self.st.sort, self.st.drafts.get(&Field::Clips).cloned());
        self.open(What::Clips, None, None);
        self.st.sort = sort;
        self.st.drafts.insert(Field::Clips, search.unwrap_or_default());
        self.list_clips();
        self.st.selected = self.st.clips.iter().position(|c| *c == id).unwrap_or_else(|| self.st.newest());
        self.reveal = true;
    }
    /// Something else is opened, or everything is closed. What was done so far is not lost: it is in the list.
    pub fn leave_touch(&mut self) {
        let Some(t) = self.st.touch.take() else { return };
        let text = self.st.drafts.remove(&Field::Touch);
        self.thin_out();
        match t.of {
            _ if t.busy => {}
            Touched::Text { was, .. } => {
                if let Some(text) = text.filter(|t| !t.text.trim().is_empty()).and_then(|t| changed_text(&was, &t.text)) {
                    self.keep(StashKind::Text(text));
                }
            }
            Touched::Picture { path, sketch, .. } => {
                if sketch.changed() {
                    self.make_picture(t.id, path, &sketch, Then::Keep);
                }
            }
        }
    }
    /// Put a copy of a picture among those of the user.
    pub fn save_picture(&mut self, id: u64) {
        let Some(StashKind::Image(p)) = self.st.stash.get(id).map(|i| &i.kind) else { return };
        if !self.run.hands_off {
            jobs::save_picture(&self.link, p.clone());
        }
    }
    pub fn saved(&mut self, to: Option<String>) {
        let Some(path) = to else { return self.say(tr("It could not be saved"), "") };
        let says = tr("Picture saved");
        crate::uia::announce(self, says);
        if !self.tell_beside(g::CHECK, None, says, Act::Reveal(path.clone()), 3500) {
            self.say(says, &path);
        }
    }

    // The mouse.

    /// The picture on screen `n`, and where its page is.
    fn canvas(&self, n: usize, slot: Slot) -> Option<(Canvas, (f32, f32))> {
        let s = self.screens[n].surface(slot)?;
        Some((s.page.out.easel.clone()?, (s.rect.x, s.rect.y)))
    }
    pub fn sketch_from(&mut self, n: usize, slot: Slot, x: f32, y: f32) -> Grab {
        let Some((c, at)) = self.canvas(n, slot) else { return Grab::None };
        let Some(Touch { of: Touched::Picture { tool, ink, .. }, busy: false, .. }) = &self.st.touch else { return Grab::None };
        let p = c.pixel((x - at.0, y - at.1));
        match tool {
            Tool::Crop => Grab::Cut(slot, p),
            Tool::Pencil => {
                let s = Stroke { color: color::rgb(retouch::INKS[*ink]), width: PEN * c.fine(), points: vec![c.sketch.view.from(p)] };
                self.show_ink(n, slot, Some(&s));
                Grab::Ink(slot, s)
            }
        }
    }
    pub fn sketch_to(&mut self, n: usize, x: f32, y: f32) {
        let slot = match &self.grab {
            Grab::Ink(s, _) | Grab::Cut(s, _) => *s,
            _ => return,
        };
        // It may have been closed with the keyboard in the meantime.
        let Some((c, at)) = self.canvas(n, slot).filter(|_| self.st.touch.is_some()) else {
            win::capture(None);
            return self.let_go();
        };
        let p = c.pixel((x - at.0, y - at.1));
        match &mut self.grab {
            Grab::Ink(_, s) => {
                let q = c.sketch.view.from(p);
                // Less than that cannot be seen.
                if s.points.last().is_some_and(|l| (l.0 - q.0).hypot(l.1 - q.1) < c.fine()) {
                    return;
                }
                s.points.push(q);
                let s = s.clone();
                self.show_ink(n, slot, Some(&s));
            }
            Grab::Cut(_, from) => {
                let r = between(*from, p, c.sketch.view.size()).scale(1.0 / c.fine());
                let seen = c.seen();
                let r = (r.w >= LEAST && r.h >= LEAST).then(|| r.offset(seen.x, seen.y));
                let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.choose(cx.motion, r));
            }
            _ => {}
        }
    }
    /// The button was let go: the line stays, or only the part that was framed.
    pub fn sketched(&mut self, n: usize, g: Grab, at: Option<(f32, f32)>) {
        let slot = match &g {
            Grab::Ink(s, _) | Grab::Cut(s, _) => *s,
            _ => return,
        };
        let canvas = self.canvas(n, slot);
        let _ = self.screens[n].with(&self.st, self.motion, slot, |cx, s| s.page.choose(cx.motion, None));
        let Some(Touch { of: Touched::Picture { sketch, .. }, busy: false, .. }) = &mut self.st.touch else { return self.show_ink(n, slot, None) };
        match (g, canvas.zip(at)) {
            (Grab::Ink(_, s), _) => Rc::make_mut(sketch).draw(s),
            (Grab::Cut(_, from), Some(((c, o), (x, y)))) => {
                let r = between(from, c.pixel((x - o.0, y - o.1)), c.sketch.view.size());
                if r.w.min(r.h) >= LEAST * c.fine() {
                    Rc::make_mut(sketch).cut(r);
                }
            }
            _ => {}
        }
        self.dirty |= topic::VIEW;
    }
    fn show_ink(&mut self, n: usize, slot: Slot, line: Option<&Stroke>) {
        let _ = self.screens[n].with(&self.st, self.motion, slot, |_, s| s.page.ink(line));
    }

    // The keyboard.

    /// `false`: the key means what it means everywhere.
    pub fn touch_key(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) -> bool {
        if !matches!(self.panel(), Some(What::Retouch(_))) || self.shown.menu.is_some() {
            return false;
        }
        let Some(t) = &self.st.touch else { return false };
        let text = matches!(t.of, Touched::Text { .. });
        let chosen = text && self.st.drafts.get(&Field::Touch).is_some_and(|t| !t.selected().is_empty());
        let to = match k {
            VK_ESCAPE => Touching::Back,
            // On a button these belong to that.
            VK_RETURN | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END if self.focus.is_some() => return false,
            VK_RETURN if text && !ctrl => {
                self.rewrite(|t| t.insert("\n"));
                return true;
            }
            VK_RETURN if ctrl && !text => Touching::Done(Then::Copy),
            VK_RETURN => Touching::Done(Then::Paste),
            VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_HOME | VK_END if text => {
                self.touch_line(k, ctrl, shift);
                return true;
            }
            VK_Z if ctrl && shift => Touching::Redo,
            VK_Z if ctrl => Touching::Undo,
            VK_Y if ctrl => Touching::Redo,
            VK_S if ctrl => Touching::Done(if text { Then::Keep } else { Then::Save }),
            VK_C if ctrl && !chosen => Touching::Done(Then::Copy),
            _ if text || ctrl => return false,
            VK_P => Touching::Tool(Tool::Pencil),
            VK_C => Touching::Tool(Tool::Crop),
            VK_R => Touching::Turn,
            VK_M => Touching::Mirror,
            VK_1 | VK_2 | VK_3 | VK_4 | VK_5 => Touching::Ink((k.0 - VK_1.0) as usize),
            _ => return false,
        };
        self.retouch(to);
        true
    }
    /// To another line, as straight up or down as it goes, or to one of the ends of this one.
    fn touch_line(&mut self, k: VIRTUAL_KEY, ctrl: bool, shift: bool) {
        let Some(Touch { of: Touched::Text { written, goal, .. }, .. }) = &mut self.st.touch else { return };
        let Some(t) = self.st.drafts.get_mut(&Field::Touch) else { return };
        let w = written.borrow();
        let c = w.caret(t.caret);
        // Across a short line the caret does not forget where it came from.
        let x = goal.filter(|g| g.0 == t.caret).map_or(c.x, |g| g.1);
        let to = match k {
            VK_HOME if ctrl => 0,
            VK_END if ctrl => t.len(),
            VK_HOME => w.line(t.caret).0,
            VK_END => w.line(t.caret).1,
            VK_UP => w.at(x, c.y - 2.0),
            VK_DOWN => w.at(x, c.bottom() + 2.0),
            VK_PRIOR => w.at(x, c.cy() - retouch::PAGE),
            _ => w.at(x, c.cy() + retouch::PAGE),
        };
        t.place(to, shift);
        *goal = (!matches!(k, VK_HOME | VK_END)).then_some((to, x));
        self.reveal = true;
        self.dirty |= topic::EDIT;
    }
    /// Change the text, in a way that can be taken back.
    pub fn rewrite(&mut self, f: impl FnOnce(&mut TextBox)) {
        let Some(t) = self.st.drafts.get_mut(&Field::Touch) else { return };
        let before = t.clone();
        f(t);
        self.rewritten(before);
    }
    pub fn rewritten(&mut self, before: TextBox) {
        let Some(t) = self.st.drafts.get(&Field::Touch) else { return };
        if let Some(Touch { of: Touched::Text { steps, .. }, .. }) = &mut self.st.touch {
            steps.note(TextBox { preedit: None, ..before }, t);
        }
        self.reveal = true;
        self.dirty |= topic::EDIT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_changed_text_is_a_new_one() {
        let page = TextBox::page("one\r\ntwo");
        assert_eq!(changed_text(&page.text, &page.text), None);
        assert_eq!(changed_text(&page.text, "one\ntwo\n").as_deref(), Some("one\r\ntwo\r\n"));
    }
    #[test]
    fn a_frame_stays_on_the_picture() {
        assert_eq!(between((30.0, 5.0), (10.0, 15.0), (100, 50)), rect(10.0, 5.0, 20.0, 10.0));
        assert_eq!(between((-9.0, 20.0), (500.0, 90.0), (100, 50)), rect(0.0, 20.0, 100.0, 30.0));
        assert_eq!(between((120.0, 10.0), (140.0, 20.0), (100, 50)).w, 0.0);
    }
}

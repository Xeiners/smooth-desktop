//! What is dragged here from another program hangs on the pointer as a card, for as long as it is over our glass. Windows
//! has a picture of it too, but keeps it below windows that stay on top, and ours do.
use crate::app::{App, Tick};
use crate::clips::Hanging;
use crate::jobs::Msg;
use crate::state::*;
use crate::take::Load;
use crate::ui::{Ctx, Ui};
use crate::views::{self, topic};
use smooth_compose::Bitmap;
use smooth_core::config::Edge;
use smooth_core::stash::is_picture;
use smooth_platform::util::{monitor_at, thread};

/// What there is to say about it.
pub struct Card {
    pub load: Load,
    /// As soon as somebody has looked.
    pub weight: Option<Weight>,
}
impl Card {
    /// Where its picture is found: the first one that is a picture, or just the first.
    pub fn face(&self) -> Option<String> {
        let Load::Files(f) = &self.load else { return None };
        f.iter().find(|f| is_picture(f)).or(f.first()).map(|f| format!("preview:{f}"))
    }
}
pub struct Guest {
    pub card: Card,
    /// On the pointer; not before it is known where that is.
    pub on: Option<Hanging>,
}

/// How much there is of some files.
#[derive(Clone, Debug, PartialEq)]
pub struct Weight {
    of: Vec<String>,
    /// There is a folder among them, and nobody counts what is in there.
    pub folder: bool,
    pub bytes: u64,
}
pub fn weigh(of: Vec<String>) -> Option<Weight> {
    let all = of.iter().map(|f| std::fs::metadata(f).ok()).collect::<Option<Vec<_>>>()?;
    Some(Weight { folder: all.iter().any(|m| m.is_dir()), bytes: all.iter().map(|m| m.len()).sum(), of })
}

/// Longer than the pointer needs from one piece of glass to the next, in milliseconds.
pub const GAP: u64 = 70;
/// It is a wide card, so it must not lean as far as a picture does.
const LEAN: f32 = 4.0;

impl App {
    /// Something comes in. The pointer follows.
    pub fn welcome(&mut self, load: Load) {
        if self.guest.as_ref().is_some_and(|g| g.card.load == load) {
            return;
        }
        if let Load::Files(f) = &load {
            // Not here: they may be on the other side of a slow network.
            let (link, of) = (self.link.clone(), f.clone());
            thread("weigh", move || {
                if let Some(w) = weigh(of) {
                    link.send(Msg::Weighed(w));
                }
            });
        }
        self.see_off(false);
        self.guest = Some(Guest { card: Card { load, weight: None }, on: None });
    }
    pub fn weighed(&mut self, w: Weight) {
        if let Some(g) = self.guest.as_mut().filter(|g| matches!(&g.card.load, Load::Files(f) if *f == w.of)) {
            g.card.weight = Some(w);
            self.dress();
        }
    }
    /// The pointer is here with it.
    pub fn lead(&mut self, at: (i32, i32)) {
        self.cancel(Tick::Guest);
        let most = if self.motion.flight().is_zero() { 0.0 } else { LEAN };
        let Some(g) = &mut self.guest else { return };
        let Some(on) = &mut g.on else { return self.dress() };
        if on.at != at {
            on.go(at, most);
            self.later(Tick::Level, 70);
            self.hang();
            self.light();
        }
    }
    /// The light of the page goes where the pointer is with it; also when the page has only just come.
    pub fn light(&mut self) {
        if self.guest.is_none() {
            return;
        }
        let (at, motion) = (self.last, self.motion);
        let screen = monitor_at(at.0, at.1);
        for s in &mut self.screens {
            let here = (s.m.id == screen).then(|| s.desktop_point(at.0, at.1));
            s.shine(motion, here);
        }
    }
    /// Paint the card, and again as soon as there is more to show on it.
    pub fn dress(&mut self) {
        let at = self.last;
        let screen = monitor_at(at.0, at.1);
        let Some((g, k)) = self.guest.as_ref().zip(self.screens.iter().find(|s| s.m.id == screen).map(|s| s.scale)) else { return };
        let (w, h) = views::guest::size(&self.gfx.shared, &g.card);
        let (pw, ph) = ((w * k).round() as u32, (h * k).round() as u32);
        let drawn = self.gfx.offscreen(pw, ph, k, |p| views::guest::draw(&mut Ui::new(p, &self.st, Ctx { apps: 0, monitor: screen, w, h }), &g.card));
        let Ok(bgra) = drawn else { return };
        // Its picture is on the way then.
        self.dirty |= topic::ZONE;
        let (look, grip) = (Bitmap::new(pw, ph, bgra), views::guest::grip(h, self.st.cfg.bar.edge == Edge::Bottom));
        let Some(g) = &mut self.guest else { return };
        match &mut g.on {
            Some(on) => (on.look, on.size, on.grip) = (look, (w, h), grip),
            None => g.on = Some(Hanging::new(look, (w, h), grip, at)),
        }
        self.hang();
    }
    /// It has left our glass, or somebody has changed their mind.
    pub fn guest_gone(&mut self) {
        self.see_off(true);
        for s in &mut self.screens {
            s.shine(self.motion, None);
        }
        if self.panel() == Some(&What::Drop) {
            // As many places as before, until the panel closes.
            self.st.zone.drag.iter_mut().for_each(|d| d.over = None);
        } else {
            self.st.zone.drag = None;
        }
        self.dirty |= topic::ZONE;
    }
    /// Take the card off the pointer: `gently`, it sinks into what is below it.
    pub fn see_off(&mut self, gently: bool) {
        let Some(g) = self.guest.take() else { return };
        self.cancel(Tick::Guest);
        self.cancel(Tick::Level);
        if let Some(k) = g.card.face() {
            // Whoever else shows it asks for it again.
            self.st.icons.borrow_mut().remove(&k);
        }
        for s in self.screens.iter_mut().filter(|_| g.on.is_some()) {
            s.let_go(self.motion, gently);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_weighed_together_and_folders_are_not() {
        let dir = std::env::temp_dir().join(format!("smooth-weigh-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, n: usize| {
            let f = dir.join(name);
            std::fs::write(&f, vec![7u8; n]).unwrap();
            f.to_string_lossy().into_owned()
        };
        let (a, b) = (file("a.txt", 1200), file("b.txt", 300));
        let both = weigh(vec![a.clone(), b]).unwrap();
        assert!(!both.folder && both.bytes == 1500);
        assert!(weigh(vec![a.clone(), dir.to_string_lossy().into_owned()]).unwrap().folder);
        // Some programs name files that are not there before they are let go of.
        assert_eq!(weigh(vec![a, dir.join("not yet").to_string_lossy().into_owned()]), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn a_picture_stands_for_all_that_comes_with_it() {
        let card = |f: &[&str]| Card { load: Load::Files(f.iter().map(|f| f.to_string()).collect()), weight: None };
        assert_eq!(card(&[r"C:\a\list.txt", r"C:\a\pier.jpg"]).face().as_deref(), Some(r"preview:C:\a\pier.jpg"));
        assert_eq!(card(&[r"C:\a\list.txt", r"C:\a\more.txt"]).face().as_deref(), Some(r"preview:C:\a\list.txt"));
        assert_eq!(card(&[]).face(), None);
        assert_eq!(Card { load: Load::Text("pier.jpg".into()), weight: None }.face(), None);
    }
}

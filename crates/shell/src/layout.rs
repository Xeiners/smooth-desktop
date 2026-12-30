//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::drip;
use smooth_compose::painter::Shared;
use smooth_core::config::{Edge, Island};
use smooth_core::layout::{fit_apps, grow, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const GAP: f32 = 8.0;
pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub const STRIP: f32 = bar::PILL_H + MARGIN * 2.0;

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let order = &st.cfg.bar.order;
    let mid = order.iter().position(|i| *i == Island::Pill).unwrap_or(0);
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { bar::size(st, sh, *ctx, *i).0 } }).collect();
    if st.zone.bubble().is_some() {
        let at = items.iter().position(|i| i.kind == Island::Pill).map_or(items.len(), |i| i + 1);
        items.insert(at, Item { kind: Island::Zone, w: bar::size(st, sh, *ctx, Island::Zone).0 });
    }
    if bar::shot_place(st).is_some() {
        let at = items.iter().rposition(|i| i.kind != Island::ShowDesktop).map_or(0, |i| i + 1);
        items.insert(at, Item { kind: Island::Shot, w: bar::size(st, sh, *ctx, Island::Shot).0 });
    }
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + GAP).sum();
        let (least, room) = (10.0 + bar::SLOT, ctx.w - MARGIN * 2.0 - others);
        ctx.apps = fit_apps(n, bar::SLOT, least, room);
        if ctx.apps >= n.min(4) && room >= least {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        let Some(out) = items.iter().filter(|i| !i.kind.fixed()).max_by_key(|i| far(i)).map(|i| i.kind) else { break };
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = bar::size(st, sh, *ctx, Island::Apps).0;
    }
    // At the end of the row, the button for the desktop goes to the corner, where Windows has its own. A screenshot waits
    // beside it. The rest stays in the middle and does not move when one comes or goes.
    let mut corner: Vec<Placed<Island>> = vec![];
    while let Some(i) = items.pop_if(|i| matches!(i.kind, Island::ShowDesktop | Island::Shot)) {
        let edge = corner.first().map_or(ctx.w - MARGIN, |c| c.x - GAP);
        corner.insert(0, Placed { kind: i.kind, x: (edge - i.w).floor(), w: i.w });
    }
    let end = |corner: &[Placed<Island>]| corner.first().map_or(ctx.w - MARGIN, |c| c.x - GAP);
    let mut placed = side_by_side(&items, ctx.w, end(&corner));
    let free = |placed: &[Placed<Island>], c: &Placed<Island>| placed.last().is_none_or(|p| p.x + p.w + GAP <= c.x);
    // Without room to stand apart they are part of the row.
    while corner.first().is_some_and(|c| !free(&placed, c)) {
        let c = corner.remove(0);
        items.push(Item { kind: c.kind, w: c.w });
        placed = side_by_side(&items, ctx.w, end(&corner));
    }
    if let Some((c, s)) = grown.and_then(|(i, s)| Some((corner.iter_mut().find(|c| c.kind == i)?, s))) {
        // Out of the corner it opens to the left, and pushes the row only as far as it has to.
        (c.x, c.w) = ((c.x + c.w - s.0).max(MARGIN), s.0);
        let over = placed.last().map_or(0.0, |p| (p.x + p.w + GAP - c.x).max(0.0));
        placed.iter_mut().for_each(|p| p.x -= over);
        placed.retain(|p| p.x >= MARGIN);
    } else if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(if i == Island::Shot { order.len() } else { mid });
        let hold = match at.cmp(&mid) {
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, ctx.w, GAP, MARGIN);
    }
    // Like everything next to a panel, it leaves when there is no room for both.
    corner.retain(|c| free(&placed, c));
    // What was just copied is told at the end of the row, if there is room: nothing moves for something that is gone in a moment.
    if st.told.is_some() {
        let x = placed.last().map_or(MARGIN, |p| p.x + p.w + GAP);
        let w = bar::size(st, sh, *ctx, Island::Told).0;
        if x + w <= end(&corner) {
            placed.push(Placed { kind: Island::Told, x, w });
        }
    }
    placed.extend(corner);
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    let line = if bottom { ctx.h - MARGIN - bar::PILL_H / 2.0 } else { MARGIN + bar::PILL_H / 2.0 };
    let place = |p: Placed<Island>| {
        let rest = if matches!(p.kind, Island::Pill | Island::Shot) { bar::PILL_H } else { bar::H };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => rest,
        };
        // A taller pill, with a notification, keeps to the edge of its neighbours.
        let rest = if p.kind == Island::Pill && h > rest && grown.is_none_or(|g| g.0 != p.kind) { bar::H } else { rest };
        // Panels grow away from the edge.
        (p.kind, rect(p.x, if bottom { line + rest / 2.0 - h } else { line - rest / 2.0 }, p.w, h))
    };
    placed.into_iter().map(place).collect()
}

/// The row in the middle of the screen. What the drop zone puts beside the pill comes and goes, so it moves only what is on that
/// side of it: the pill, and a panel that is open there, stay where they are for as long as the row does not reach `end`.
fn side_by_side(items: &[Item<Island>], width: f32, end: f32) -> Vec<Placed<Island>> {
    let Some(at) = items.iter().position(|i| i.kind == Island::Zone).filter(|at| *at > 0) else { return row(items, width, GAP) };
    let rest: Vec<_> = items.iter().copied().filter(|i| i.kind != Island::Zone).collect();
    let mut v = row(&rest, width, GAP);
    let new = Placed { kind: Island::Zone, x: v[at - 1].x + v[at - 1].w + GAP, w: items[at].w };
    v[at..].iter_mut().for_each(|p| p.x += new.w + GAP);
    v.insert(at, new);
    let over = v.last().map_or(0.0, |p| p.x + p.w - end).ceil().min(v[0].x - MARGIN).max(0.0);
    v.iter_mut().for_each(|p| p.x -= over);
    v
}

/// Keep the whole row clear, even when a notification makes the pill taller.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let inset = MARGIN + bar::pill_height(st) + drip::GAP;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - MARGIN - bar::PILL_H;
    let y = if st.cfg.bar.edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(MARGIN + bar::PILL_H - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// Next to an open panel, level with the end of it that is away from the bar, and clear of the bar. On the right if there is room.
pub fn beside(st: &State, ctx: Ctx, of: Rect, s: (f32, f32)) -> Option<Rect> {
    const LEAST: (f32, f32) = (240.0, 150.0);
    let bar = STRIP + GAP;
    let (top, bottom) = match st.cfg.bar.edge {
        Edge::Bottom => (of.y, of.bottom().min(ctx.h - bar)),
        Edge::Top => (of.y.max(bar), of.bottom()),
    };
    let h = s.1.min(bottom - top);
    let (left, right) = (of.x - GAP - MARGIN, ctx.w - MARGIN - of.right() - GAP);
    let w = if right >= LEAST.0 { right } else { left }.min(s.0);
    let x = if right >= LEAST.0 { of.right() + GAP } else { of.x - GAP - w };
    (w >= LEAST.0 && h >= LEAST.1).then(|| rect(x, top, w, h))
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let bottom = st.cfg.bar.edge == Edge::Bottom;
    if if bottom { y > ctx.h - STRIP } else { y < STRIP } {
        return above(st, ctx, rect(x, if bottom { ctx.h - STRIP } else { STRIP }, 0.0, 0.0), s, 4.0);
    }
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

/// Where the island with the lyrics can be: anywhere but over the bar and beyond the edges. Its left upper corner stays in here.
fn room(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let bar = STRIP - MARGIN;
    let top = if st.cfg.bar.edge == Edge::Top { MARGIN + bar } else { MARGIN };
    rect(MARGIN, top, (ctx.w - s.0 - 2.0 * MARGIN).max(0.0), (ctx.h - s.1 - 2.0 * MARGIN - bar).max(0.0))
}
/// Its place, from where the settings say it is; see `Bar::lyrics_at`.
pub fn lyrics(st: &State, ctx: Ctx, s: (f32, f32), at: [f32; 2]) -> Rect {
    let r = room(st, ctx, s);
    rect((r.x + r.w * at[0]).round(), (r.y + r.h * at[1]).round(), s.0, s.1)
}
/// The other way round: it was dragged so that its corner is at `x`, `y`. The middle of the screen draws it in.
pub fn lyrics_at(st: &State, ctx: Ctx, s: (f32, f32), x: f32, y: f32) -> [f32; 2] {
    const PULL: f32 = 14.0;
    let r = room(st, ctx, s);
    let part = |v: f32, from: f32, all: f32| if all > 0.0 { ((v - from) / all).clamp(0.0, 1.0) } else { 0.5 };
    let across = part(x, r.x, r.w);
    [if ((across - 0.5) * r.w).abs() < PULL { 0.5 } else { across }, part(y, r.y, r.h)]
}

/// Start hangs off the button it belongs to, level with the end of the apps where that is, and as far from the edge as the panels
/// of the pill. The line of the search floats over it: the first is Start, the second the line.
pub fn start(st: &State, ctx: Ctx, apps: Rect, s: (f32, f32), line: f32) -> (Rect, Rect) {
    let bar = MARGIN + bar::PILL_H + drip::GAP;
    let h = s.1.min((ctx.h - bar - line - drip::GAP - MARGIN).max(1.0));
    let x = apps.x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)).round();
    // With the bar at the top the line is next to it, and still over what it finds.
    let y = if st.cfg.bar.edge == Edge::Bottom { ctx.h - bar - h } else { bar + line + drip::GAP };
    (rect(x, y, s.0, h), rect(x, y - drip::GAP - line, s.0, line))
}
/// Where the button is behind which Start comes out of the apps.
pub fn button(apps: Rect) -> f32 {
    apps.x + bar::SLOT / 2.0
}
/// What comes out of the pill hangs off it, away from the edge: the end next to it stays where it is, whatever the size.
pub fn drop(st: &State, ctx: Ctx, pill: Rect, s: (f32, f32)) -> Rect {
    let x = (pill.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)).round();
    let up = st.cfg.bar.edge == Edge::Bottom;
    let room = if up { pill.y } else { ctx.h - pill.bottom() } - drip::GAP - MARGIN;
    let h = s.1.min(room.max(1.0));
    rect(x, if up { pill.y - drip::GAP - h } else { pill.bottom() + drip::GAP }, s.0, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Act, Shot, Told, What};
    use smooth_compose::Gfx;
    use std::time::Instant;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        (Ctx { apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }
    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        // It makes the island of the clock wider, and there is no other one.
        let wide = |v: &[(Island, Rect)]| v.iter().find(|i| i.0 == Island::Status).unwrap().1.w;
        assert!(shown.len() == original.len() && (24.0..40.0).contains(&(wide(&shown) - wide(&original))));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Status).0 - wide(&original);
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn what_was_copied_is_told_without_moving_anything() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (640.0, 480.0)] {
            for shot in [false, true] {
                for grown in [None, Some((Island::Pill, (456.0, 400.0)))] {
                    let (mut ctx, mut st) = screen(w, h);
                    st.shot = shot.then(|| Shot { id: 1, until: Instant::now(), away: false });
                    let before = islands(&st, &sh, &mut ctx, grown);
                    st.told = Some(Told { glyph: 'x', color: None, says: "Text copied", act: Act::Toggle(What::Clips), until: Instant::now(), turn: 0 });
                    let mut after = islands(&st, &sh, &mut ctx, grown);
                    let told = after.iter().position(|i| i.0 == Island::Told).map(|i| after.remove(i).1);
                    assert_eq!(after, before, "{w}x{h}");
                    assert!(told.is_some() || w < 1920.0, "there is room for it on a wide screen");
                    let Some(r) = told else { continue };
                    assert!(r.right() <= w - MARGIN && before.iter().all(|(_, b)| b.right() < r.x || b.x > r.right()), "{r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn popovers_share_an_anchor() {
        let (ctx, st) = screen(1920.0, 1080.0);
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - drip::GAP);
        }
    }
    #[test]
    fn the_button_for_the_desktop_goes_to_the_corner() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1536.4, 864.0);
        let before = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.order.push(Island::ShowDesktop);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, r) = after.pop().unwrap();
        assert_eq!((i, r.w, r.h), (Island::ShowDesktop, bar::H, bar::H));
        assert!((ctx.w - MARGIN - 1.0..=ctx.w - MARGIN).contains(&r.right()));
        assert_eq!(after, before, "the others do not make room for it");
        // It gives way to a panel that needs its place.
        for (w, stays) in [(300.0, true), (1500.0, false)] {
            let v = islands(&st, &sh, &mut ctx, Some((Island::Pill, (w, 500.0))));
            assert_eq!(v.iter().any(|(i, _)| *i == Island::ShowDesktop), stays);
        }
        // Anywhere else, and without room to stand apart, it is one of the row.
        st.cfg.bar.order.rotate_right(1);
        let v = islands(&st, &sh, &mut ctx, None);
        assert_eq!((v[0].0, v[0].1.right() + GAP), (Island::ShowDesktop, v[1].1.x));
        st.cfg.bar.order.rotate_left(1);
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + bar::H;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn a_screenshot_comes_and_goes_without_moving_the_rest() {
        use smooth_core::stash::{Picture, StashKind};
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let offer = |st: &mut State| {
            st.stash.push(StashKind::Image("a.png".into()), 1, Some(Picture { w: 1920, h: 1080, bytes: 1, shot: true }));
            st.shot = Some(crate::state::Shot { id: st.stash.items[0].id, until: std::time::Instant::now(), away: false });
        };
        let before = islands(&st, &sh, &mut ctx, None);
        offer(&mut st);
        let mut after = islands(&st, &sh, &mut ctx, None);
        let (i, shot) = after.pop().unwrap();
        assert_eq!((i, shot.right(), shot.h), (Island::Shot, ctx.w - MARGIN, bar::PILL_H));
        assert_eq!(after, before);
        // Beside the button for the desktop, which keeps its corner.
        st.cfg.bar.order.push(Island::ShowDesktop);
        let v = islands(&st, &sh, &mut ctx, None);
        let [.., (Island::Shot, a), (Island::ShowDesktop, b)] = v[..] else { panic!("{v:?}") };
        assert_eq!((a.right() + GAP, b.right()), (b.x, ctx.w - MARGIN));
        assert_eq!(v[..v.len() - 2], before);
        // Its preview opens to the left. Where there is room the others stay.
        let size = (380.0, 300.0);
        for w in [2560.0, 1920.0, 1366.0, 900.0] {
            let mut ctx = screen(w, 900.0).0;
            let rest = islands(&st, &sh, &mut ctx, None);
            let open = islands(&st, &sh, &mut ctx, Some((Island::Shot, size)));
            let r = open.iter().find(|i| i.0 == Island::Shot).unwrap().1;
            assert_eq!((r.w, r.h), size);
            for (_, r) in rest.iter().chain(&open) {
                assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.bottom() <= 900.0, "{r:?} on {w}");
            }
            for all in [&rest, &open] {
                assert!(all.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.5), "{all:?} on {w}");
            }
            assert!(w < 2000.0 || open[..open.len() - 2] == rest[..rest.len() - 2], "{open:?} {rest:?}");
        }
        // No room beside the row: it is the end of it.
        st.cfg.bar.order.pop();
        let w = before.last().unwrap().1.right() - before[0].1.x + 2.0 * MARGIN + GAP + shot.w;
        let v = islands(&st, &sh, &mut screen(w, 864.0).0, None);
        assert_eq!((v.len(), v[v.len() - 1].0), (before.len() + 1, Island::Shot));
        assert_eq!(v[v.len() - 2].1.right() + GAP, v[v.len() - 1].1.x);
    }
    #[test]
    fn the_drop_zone_tells_how_it_is_going_beside_the_pill() {
        use crate::zone::{Stage, Upload};
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let before = islands(&st, &sh, &mut ctx, None);
        let up = |moved, pace| {
            let mut u = Upload::new(1, vec!["a.mp4".into()], 24);
            (u.stage, u.size, u.moved, u.pace) = (Stage::Going, 1 << 30, moved, pace);
            u
        };
        let mut last: Option<Vec<(Island, Rect)>> = None;
        for (moved, pace) in [(0, 0.0), (90 << 20, 3.4e6), (1 << 30, 88.8e6)] {
            st.zone.uploads = vec![up(moved, pace)];
            let v = islands(&st, &sh, &mut ctx, None);
            let pill = v.iter().position(|i| i.0 == Island::Pill).unwrap();
            let r = v[pill + 1].1;
            assert_eq!((v[pill + 1].0, v.len(), r.x, r.h), (Island::Zone, before.len() + 1, v[pill].1.right() + GAP, bar::H));
            assert_eq!(v[..=pill], before[..=pill], "the pill stays where it is");
            // No number moves anything.
            assert!(last.replace(v.clone()).is_none_or(|l| l == v));
        }
        // Nor does a panel move that is open when it comes.
        let panel = |v: Vec<(Island, Rect)>| v.into_iter().find(|i| i.0 == Island::Pill).unwrap().1;
        let size = Some((Island::Pill, (456.0, 654.0)));
        let open = islands(&st, &sh, &mut ctx, size);
        assert!(open.iter().any(|i| i.0 == Island::Zone), "it can be seen beside the open panel");
        // However little room there is, all of the row is on the screen.
        for w in [1920.0, 1366.0, 1000.0, 860.0, 700.0] {
            for order in [vec![Island::Pill, Island::Apps, Island::Status], vec![Island::Apps, Island::Status, Island::Pill], vec![Island::Apps, Island::Pill, Island::Status, Island::ShowDesktop]] {
                st.cfg.bar.order = order;
                let v = islands(&st, &sh, &mut screen(w, 900.0).0, None);
                assert!(v[0].1.x >= MARGIN && v[v.len() - 1].1.right() <= w - MARGIN, "{v:?} on {w}");
                assert!(v.windows(2).all(|p| p[0].1.right() + GAP <= p[1].1.x + 0.5), "{v:?} on {w}");
            }
        }
        st = screen(0.0, 0.0).1;
        assert_eq!(islands(&st, &sh, &mut ctx, None), before);
        assert_eq!(panel(islands(&st, &sh, &mut ctx, size)), panel(open));
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        // One that may stand apart from the row has a test of its own.
        st.cfg.bar.order = Island::ALL.iter().copied().filter(|i| *i != Island::ShowDesktop).collect();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn start_stands_on_its_button_with_the_line_over_it() {
        let sh = shared();
        for (w, h) in [(1536.0, 864.0), (1024.0, 420.0), (660.0, 1200.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                for order in [[Island::Apps, Island::Pill, Island::Status], [Island::Status, Island::Pill, Island::Apps]] {
                    (st.cfg.bar.edge, st.cfg.bar.order) = (edge, order.to_vec());
                    let row = islands(&st, &sh, &mut ctx, None);
                    let apps = row.iter().find(|i| i.0 == Island::Apps).unwrap().1;
                    let (menu, line) = start(&st, ctx, apps, (432.0, 648.0), 54.0);
                    assert!(menu.w == line.w && menu.x == line.x && line.h == 54.0 && menu.y - line.bottom() == drip::GAP);
                    assert!(menu.x == apps.x.round() || menu.right() == w - MARGIN, "{menu:?} {apps:?}");
                    // Over the button, with the pointer on that, or as near as the screen allows.
                    assert!((menu.x..menu.right()).contains(&button(apps)));
                    for r in [menu, line] {
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        assert!(row.iter().all(|(_, i)| r.bottom() + drip::GAP <= i.y || i.bottom() + drip::GAP <= r.y), "{r:?} {row:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn the_quick_search_hangs_off_the_pill() {
        for (w, h) in [(1536.0, 864.0), (1024.0, 420.0), (660.0, 1200.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let pill = islands(&st, &shared(), &mut ctx, None).into_iter().find(|i| i.0 == Island::Pill).unwrap().1;
                let (line, list) = (drop(&st, ctx, pill, (640.0, 54.0)), drop(&st, ctx, pill, (640.0, 420.0)));
                // The end next to the pill does not move, and is always as far from it.
                if edge == Edge::Bottom {
                    assert_eq!((line.x, line.bottom()), (list.x, list.bottom()));
                    assert_eq!(pill.y - list.bottom(), drip::GAP);
                } else {
                    assert_eq!((line.x, line.y), (list.x, list.y));
                    assert_eq!(list.y - pill.bottom(), drip::GAP);
                }
                for r in [line, list] {
                    assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                }
                // Over the middle of the pill, wherever that is, as long as there is room.
                let r = drop(&st, ctx, rect(w / 2.0 - 40.0, pill.y, 80.0, pill.h), (300.0, 54.0));
                assert_eq!(r.cx(), w / 2.0);
                assert_eq!(drop(&st, ctx, rect(0.0, pill.y, 80.0, pill.h), (300.0, 54.0)).x, MARGIN);
            }
        }
    }
    #[test]
    fn the_lyrics_go_anywhere_but_over_the_bar() {
        let size = (396.0, 46.0);
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (420.0, 300.0)] {
            let (ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                for x in [-500.0, 0.0, 300.0, w / 2.0, w, 9000.0] {
                    for y in [-500.0, 0.0, 200.0, h, 9000.0] {
                        let at = lyrics_at(&st, ctx, size, x, y);
                        let r = lyrics(&st, ctx, size, at);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h}");
                        assert!(if edge == Edge::Bottom { r.bottom() <= h - STRIP } else { r.y >= STRIP }, "{r:?} is on the bar");
                        let again = lyrics(&st, ctx, size, lyrics_at(&st, ctx, size, r.x, r.y));
                        assert!((again.x - r.x).abs() <= 1.0 && (again.y - r.y).abs() <= 1.0, "it creeps: {r:?} {again:?}");
                    }
                }
            }
        }
        let (ctx, st) = screen(1920.0, 1080.0);
        let r = lyrics(&st, ctx, size, smooth_core::config::Bar::LYRICS_AT);
        assert_eq!((r.cx(), r.y), (960.0, MARGIN));
        assert_eq!(lyrics_at(&st, ctx, size, r.x + 9.0, 400.0)[0], 0.5);
        assert_ne!(lyrics_at(&st, ctx, size, r.x + 40.0, 400.0)[0], 0.5);
    }
    #[test]
    fn the_words_stand_beside_the_home_panel_and_clear_of_the_bar() {
        let words = crate::views::lyrics::WORDS;
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1024.0, 640.0)] {
            let (ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                for x in [MARGIN, (w - 456.0) / 2.0, w - 456.0 - MARGIN] {
                    let home = rect(x, if edge == Edge::Bottom { h - MARGIN - 620.0 } else { MARGIN }, 456.0, 620.0);
                    let r = beside(&st, ctx, home, words).unwrap();
                    assert!(r.x >= MARGIN && r.right() <= w - MARGIN && (r.x == home.right() + GAP || r.right() + GAP == home.x), "{r:?} on {w}");
                    assert!(if edge == Edge::Bottom { r.y == home.y && r.bottom() <= h - STRIP } else { r.y >= STRIP && r.bottom() <= home.bottom() }, "{r:?} on {h}");
                }
            }
        }
        // Neither beside a low panel nor on a narrow screen.
        let (ctx, st) = screen(1920.0, 1080.0);
        assert_eq!(beside(&st, ctx, rect(700.0, 900.0, 456.0, 172.0), words), None);
        assert_eq!(beside(&st, screen(800.0, 1080.0).0, rect(172.0, 400.0, 456.0, 672.0), words), None);
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }
}

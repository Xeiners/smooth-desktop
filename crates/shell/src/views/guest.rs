//! The card that hangs on the pointer while something is dragged here from another program.
use super::clips::{base, tile, title};
use crate::guest::Card;
use crate::take::Load;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::{plural, tr};
use smooth_core::rect;
use smooth_core::stash::{is_picture, StashItem, StashKind};

const H: f32 = 62.0;
const PAD: f32 = 9.0;
const TILE: f32 = 44.0;
const ROUND: f32 = 17.0;
/// How wide the words may get.
const WORDS: (f32, f32) = (64.0, 196.0);
/// How far each of several things looks out behind the one before.
const STEP: f32 = 4.0;

fn text(t: &str) -> StashItem {
    StashItem { id: 0, at: 0, pinned: false, kind: StashKind::Text(t.into()), picture: None, rich: None }
}
/// How many more there are to be seen behind the first.
fn behind(c: &Card) -> usize {
    match &c.load {
        Load::Files(f) => f.len().saturating_sub(1).min(2),
        Load::Text(_) => 0,
    }
}
fn words(c: &Card) -> (String, String) {
    let name = match &c.load {
        Load::Files(f) => match f.as_slice() {
            [] => tr("Files").into(),
            [one] => Some(base(one)).filter(|b| !b.is_empty()).unwrap_or(one).into(),
            all => plural(all.len() as u64, "item", "items"),
        },
        Load::Text(t) => title(&text(t)),
    };
    let more = c.weight.as_ref().map(|w| if w.folder { tr("Folder").into() } else { bytes(w.bytes) });
    // Of several things one may well be a folder; that says nothing about all of them.
    (name, more.filter(|_| behind(c) == 0 || c.weight.as_ref().is_some_and(|w| !w.folder)).unwrap_or_default())
}
fn left(c: &Card) -> f32 {
    PAD + TILE + behind(c) as f32 * STEP + 12.0
}
pub fn size(shared: &Shared, c: &Card) -> (f32, f32) {
    let (name, more) = words(c);
    let w = shared.measure(&name, 13.5, 600, None).0.max(shared.measure(&more, 12.0, 400, None).0);
    ((left(c) + w.clamp(WORDS.0, WORDS.1) + 18.0).ceil(), H)
}
/// Where the pointer has it: at the end from which it came, so that the rest does not lie between it and where it goes.
pub fn grip(h: f32, below: bool) -> (f32, f32) {
    (PAD + TILE / 2.0, if below { h - 3.0 } else { -20.0 })
}

pub fn draw(ui: &mut Ui, card: &Card) {
    let c = ui.c;
    let a = ui.p.area();
    ui.p.fill(a, ROUND, if c.dark { rgb(0x2b2b31) } else { Color::WHITE });
    ui.p.stroke(a, ROUND, 1.0, if c.dark { c.rim } else { c.line });
    let t = rect(PAD, PAD, TILE, TILE);
    for i in (1..=behind(card)).rev() {
        let by = i as f32 * STEP;
        // Smaller the further back it is.
        let r = rect(t.x + 2.0 * by, t.y + by, t.w - by, t.h - 2.0 * by);
        ui.p.fill(r, 10.0, if c.dark { rgb(0x2b2b31) } else { Color::WHITE });
        ui.p.fill(r, 10.0, c.track);
        ui.p.stroke(r, 10.0, 1.0, c.line);
    }
    match (&card.load, card.face()) {
        (Load::Text(s), _) => tile(ui, &text(s), t, 10.0),
        (_, Some(key)) => {
            let picture = is_picture(&key);
            if behind(card) > 0 {
                ui.p.fill(t, 10.0, if c.dark { rgb(0x2b2b31) } else { Color::WHITE });
            }
            match ui.st.icon(&key) {
                Some(b) if picture => {
                    ui.p.image(&b, t, 10.0, 1.0);
                    ui.p.stroke(t, 10.0, 1.0, c.line);
                }
                Some(b) if behind(card) == 0 => ui.p.image_fit(&b, t.inset(1.0, 1.0), 1.0),
                b => {
                    ui.p.fill(t, 10.0, c.track);
                    if let Some(b) = b {
                        ui.p.image_fit(&b, t.inset(6.0, 6.0), 1.0);
                    }
                }
            }
        }
        _ => {
            ui.p.fill(t, 10.0, c.track);
            ui.p.icon_mid(g::SHARE, t, 18.0, c.dim);
        }
    }
    let (name, more) = words(card);
    let w = a.w - left(card) - 14.0;
    if more.is_empty() {
        return ui.text(&name, rect(left(card), 0.0, w, a.h), 13.5, 600, c.text);
    }
    ui.text(&name, rect(left(card), 12.0, w, 20.0), 13.5, 600, c.text);
    ui.text(&more, rect(left(card), 32.0, w, 18.0), 12.0, 400, c.dim);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guest::weigh;
    #[test]
    fn a_card_says_what_it_is_and_never_gets_large() {
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let files = |f: &[&str]| Card { load: Load::Files(f.iter().map(|f| f.to_string()).collect()), weight: None };
        let said = |c: &Card| words(c).0;
        assert_eq!(said(&files(&[r"C:\Harbour\pier.jpg"])), "pier.jpg");
        assert_eq!(said(&files(&[r"C:\Harbour\"])), "Harbour");
        assert_eq!(said(&files(&["a", "b", "c"])), plural(3, "item", "items"));
        assert_eq!(said(&Card { load: Load::Text("https://www.example.org/pier/".into()), weight: None }), "example.org/pier");
        let long = "a very long name of a file that nobody would ever want to read to its end ".repeat(9);
        let all = [
            files(&[]),
            files(&["a"]),
            files(&[&long]),
            files(&["a", "b"]),
            files(&["a", "b", "c", "d"]),
            Card { load: Load::Text(long.clone()), weight: None },
            Card { load: Load::Text(String::new()), weight: None },
        ];
        for c in &all {
            let (w, h) = size(&sh, c);
            assert!(h == H && w <= 300.0 && w > left(c) + WORDS.0, "{w} {:?}", said(c));
        }
        // The pointer has the first of them, and the rest does not lie where it goes.
        assert!(grip(H, true).1 > H * 0.9 && grip(H, false).1 < 0.0);
    }
    #[test]
    fn a_folder_among_others_does_not_stand_for_all_of_them() {
        let dir = std::env::temp_dir().to_string_lossy().into_owned();
        let one = Card { load: Load::Files(vec![dir.clone()]), weight: weigh(vec![dir.clone()]) };
        assert_eq!(words(&one).1, tr("Folder"));
        let two = Card { load: Load::Files(vec![dir.clone(), dir.clone()]), weight: weigh(vec![dir.clone(), dir]) };
        assert_eq!(words(&two).1, "");
    }
}

//! Small folders in the colour of what is in them, painted sharp at any size: a dark back, a sheet of paper and a lighter front
//! with a sign on it.
use smooth_compose::{Align, Painter, TextStyle};
use smooth_core::color::{rgb, Color};
use smooth_core::projects::{Place, Project};
use smooth_core::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folder {
    pub color: Color,
    pub sign: Sign,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    None,
    /// The short name of a language.
    Name(&'static str),
    /// Three orbits around a dot: React.
    Atom,
    /// Several folders in one.
    Many,
    /// On another computer.
    Far,
}

/// A folder whose language nobody knows.
const PLAIN: Color = rgb(0x8c9ab3);

impl Folder {
    pub fn of(p: &Project) -> Folder {
        let sign = match p.stack.map(|s| s.short) {
            Some("atom") => Sign::Atom,
            Some(s) => Sign::Name(s),
            None if p.workspace => Sign::Many,
            None if matches!(p.at, Place::Remote(_)) => Sign::Far,
            None => Sign::None,
        };
        Folder { color: p.stack.map_or(PLAIN, |s| s.color), sign }
    }
}

/// In the middle of `a`, as large as fits.
pub fn draw(p: &Painter, a: Rect, f: &Folder) {
    // Made for a box of 28.
    let k = a.w.min(a.h) / 28.0;
    let (x, y) = (a.cx() - 13.0 * k, a.cy() - 10.5 * k);
    let at = |l: f32, t: f32, w: f32, h: f32| rect(x + l * k, y + t * k, w * k, h * k);
    // White as a colour of a language would leave nothing of the paper to be seen.
    let front = if f.color.luminance() > 0.7 { f.color.mix(Color::BLACK, 0.12) } else { f.color };
    let back = front.mix(Color::BLACK, 0.34);
    p.fill(at(0.0, 0.0, 11.5, 9.0), 3.0 * k, back);
    p.polygon(&[(x + 9.0 * k, y + 0.9 * k), (x + 13.2 * k, y + 4.0 * k), (x + 9.0 * k, y + 6.0 * k)], 1.8 * k, back);
    p.fill(at(0.0, 3.0, 26.0, 17.0), 3.4 * k, back);
    p.fill(at(2.6, 4.9, 20.8, 9.0), 1.6 * k, Color::WHITE.alpha(0.88));
    p.fill(at(0.0, 7.2, 26.0, 13.8), 3.4 * k, front);
    // The upper edge of the front catches a little light.
    p.fill(at(3.0, 7.2, 20.0, 0.9), 0.4 * k, Color::WHITE.alpha(0.32));
    let ink = if front.luminance() > 0.2 { front.mix(Color::BLACK, 0.78) } else { Color::WHITE };
    let face = at(0.0, 7.6, 26.0, 13.4);
    match f.sign {
        Sign::None => {}
        Sign::Name(s) => p.text(s, face.offset(0.0, -0.2 * k), TextStyle { size: if s.chars().count() > 2 { 7.6 } else { 9.2 } * k, weight: 700, color: ink, align: Align::Center, wrap: false }),
        Sign::Atom => {
            for i in 0..3 {
                p.orbit(face.cx(), face.cy(), (5.3 * k, 2.1 * k), i as f32 * std::f32::consts::FRAC_PI_3, 0.85 * k, ink);
            }
            p.circle(face.cx(), face.cy(), 1.05 * k, ink);
        }
        Sign::Many => {
            for (i, j) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                p.fill(at(9.0 + i * 4.4, 10.4 + j * 4.4, 3.6, 3.6), 1.0 * k, ink.alpha(0.8));
            }
        }
        Sign::Far => p.icon_mid(crate::ui::g::GLOBE, face, 9.0 * k, ink),
    }
}

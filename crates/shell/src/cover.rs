//! The cover of what plays, and the ground the player makes of it: worked out once for each cover, then only drawn.
use smooth_compose::painter::Bitmap;
use smooth_core::color::{accent, Color};
use smooth_platform::image::Pixels;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub struct Cover {
    pub from: Arc<Pixels>,
    pub art: Rc<Bitmap>,
    /// Its colour, if it has one.
    pub tint: Option<Color>,
    /// The same picture far out of focus, and never too bright for white words.
    pub haze: Rc<Bitmap>,
}
impl Cover {
    pub fn new(from: Arc<Pixels>) -> Cover {
        let bitmap = |p: &Pixels| Bitmap::new(p.w, p.h, p.bgra.clone());
        Cover { art: bitmap(&from), tint: accent(&from.rgba()), haze: bitmap(&haze(&from)), from }
    }
}

/// How large the ground is before it is stretched over the card, which makes it even softer.
const SMALL: u32 = 40;
const SOFT: usize = 4;
/// As bright as the ground gets, however bright the cover is.
const MOST: f32 = 0.37;
/// Less colour than this is none: what is grey has to stay grey.
const GREY: f32 = 0.05;

fn haze(p: &Pixels) -> Pixels {
    let mut s = p.shrink(SMALL, SMALL);
    s.blur(SOFT);
    for px in s.bgra.as_chunks_mut::<4>().0 {
        let c = [px[0], px[1], px[2]].map(|v| v as f32 / 255.0);
        let grey = 0.114 * c[0] + 0.587 * c[1] + 0.299 * c[2];
        let (least, most) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        // Out of focus colours turn pale. The paler they are, the more of them it takes to make up for it.
        let has = (most - least) / most.max(0.01);
        let more = 1.0 + (1.0 / has.max(GREY).sqrt() - 1.0) * (has / GREY).min(1.0);
        // Dark places stay as they are, bright ones come closer and closer to the limit.
        let k = if grey > 0.0 { MOST * (1.0 - (-grey / MOST).exp()) / grey } else { 1.0 };
        for (v, c) in px.iter_mut().zip(c) {
            *v = ((grey + (c - grey) * more) * k * 255.0).clamp(0.0, 255.0).round() as u8;
        }
        px[3] = 255;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn white_words_can_be_read_on_every_cover() {
        for hex in [0xffffff, 0xffff00, 0x00ffff, 0xff2020, 0x20ff20, 0x2020ff, 0x808080, 0x000000] {
            let one = [hex as u8, (hex >> 8) as u8, (hex >> 16) as u8, 255];
            let h = haze(&Pixels { w: 200, h: 200, bgra: one.repeat(200 * 200) });
            assert_eq!((h.w, h.h), (SMALL, SMALL));
            for p in h.bgra.as_chunks::<4>().0 {
                let ground = Color { r: p[2] as f32 / 255.0, g: p[1] as f32 / 255.0, b: p[0] as f32 / 255.0, a: 1.0 };
                assert!(Color::WHITE.contrast(ground) > 4.5, "{hex:06x}: {}", Color::WHITE.contrast(ground));
            }
        }
    }
    #[test]
    fn a_cover_of_any_shape_will_do() {
        for (w, h) in [(1, 1), (400, 225), (3, 90)] {
            let p = haze(&Pixels { w, h, bgra: vec![90; (w * h * 4) as usize] });
            assert_eq!(p.bgra.len(), (p.w * p.h * 4) as usize);
        }
    }
}

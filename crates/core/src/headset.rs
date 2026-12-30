//! Headphones that come and go.
use std::time::{Duration, Instant};

/// Windows adds to the name what an output of the device is for.
const PURPOSES: [&str; 6] = [" Hands-Free AG Audio", " Hands-Free HF Audio", " Hands-Free", " Stereo", " Headset", " Headphones"];
/// What only programs play to.
const NOT_REAL: [&str; 8] = ["virtual audio", "virtual cable", "virtual desktop", "vb-audio", "voicemeeter", "steam streaming", "nvidia broadcast", "sonar"];

/// The name of the device without that.
pub fn plain(name: &str) -> &str {
    let name = name.trim();
    PURPOSES.iter().find_map(|p| name.strip_suffix(p)).filter(|n| !n.trim().is_empty()).unwrap_or(name).trim()
}
pub fn real(name: &str) -> bool {
    let name = name.to_lowercase();
    !NOT_REAL.iter().any(|w| name.contains(w))
}
/// Whether this is worn in the ears. Windows does not say, but those who name them mostly do.
pub fn in_ears(name: &str) -> bool {
    let name = name.to_lowercase();
    // Over the ears whatever else they are called.
    !name.contains("max")
        && (["bud", "pods", "airdopes", "liberty"].iter().any(|w| name.contains(w))
            || name.split(|c: char| !c.is_alphanumeric()).any(|w| ["ear", "écouteur", "wf", "tws"].iter().any(|b| w.starts_with(b))))
}

/// What there is to tell.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Came(String),
    Went(String),
}
/// Tells when headphones come or go, once. A pair that is only gone for a moment, as when it changes from music to a
/// call, has never been away.
#[derive(Default)]
pub struct Watch {
    /// Those there are. `None` until the first look: what was there before us is no news.
    there: Option<Vec<String>>,
    /// Those that are away, and since when.
    away: Vec<(String, Instant)>,
}
impl Watch {
    const MOMENT: Duration = Duration::from_millis(1800);
    /// `now`: the names of all there are, one for each output. After `next`, ask again.
    pub fn look(&mut self, now: &[&str], at: Instant) -> Option<News> {
        let names = |there: &[String]| now.iter().filter(|n| !there.iter().any(|t| t == *n)).map(|n| n.to_string()).collect::<Vec<_>>();
        let Some(there) = &mut self.there else {
            self.there = Some(now.iter().map(|n| n.to_string()).collect());
            return None;
        };
        self.away.retain(|a| !now.contains(&a.0.as_str()));
        for t in there.iter().filter(|t| !now.contains(&t.as_str())) {
            if !self.away.iter().any(|a| a.0 == *t) {
                self.away.push((t.clone(), at));
            }
        }
        let mut news = None;
        self.away.retain(|(name, since)| {
            let gone = at.duration_since(*since) >= Self::MOMENT;
            if gone {
                there.retain(|t| t != name);
                news = Some(News::Went(name.clone()));
            }
            !gone
        });
        for new in names(there) {
            // The first of the outputs counts, and one that comes matters more than one that goes.
            if !matches!(news, Some(News::Came(_))) {
                news = Some(News::Came(new.clone()));
            }
            if !there.contains(&new) {
                there.push(new);
            }
        }
        news
    }
    /// When there may be something to tell though nothing has happened.
    pub fn next(&self) -> Option<Instant> {
        self.away.iter().map(|a| a.1 + Self::MOMENT).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_what_people_call_them() {
        for (name, want) in [
            ("Buds Core Hands-Free", "Buds Core"),
            ("WH-1000XM5 Hands-Free AG Audio", "WH-1000XM5"),
            ("AirPods Pro Stereo", "AirPods Pro"),
            ("AirPods Pro", "AirPods Pro"),
            (" Hands-Free", "Hands-Free"),
            ("", ""),
        ] {
            assert_eq!(plain(name), want);
        }
        assert!(real("HyperX Virtual Surround Sound") && real("Galaxy Buds2 Pro") && !real("CABLE Input (VB-Audio Virtual Cable)"));
    }
    #[test]
    fn small_ones_and_large_ones() {
        for n in ["Galaxy Buds2 Pro", "AirPods Pro", "Buds Core", "WF-1000XM4", "Nothing Ear (2)", "Redmi Buds 5", "Écouteurs"] {
            assert!(in_ears(n), "{n}");
        }
        for n in ["AirPods Max", "WH-1000XM5", "Bose QC45", "HyperX Cloud II", "SteelGear 3", "Casque", "Beats Studio Pro", "Headphones"] {
            assert!(!in_ears(n), "{n}");
        }
    }
    #[test]
    fn they_are_told_about_once() {
        let (mut w, t) = (Watch::default(), Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        let came = |n: &str| Some(News::Came(n.into()));
        assert_eq!(w.look(&["Desk"], at(0)), None, "it was there before us");
        // Two outputs of one pair, one after the other.
        assert_eq!(w.look(&["Desk", "Buds"], at(100)), came("Buds"));
        assert_eq!(w.look(&["Desk", "Buds", "Buds"], at(300)), None);
        // From music to a call and back.
        assert_eq!(w.look(&["Desk"], at(5000)), None);
        assert_eq!(w.next(), Some(at(6800)));
        assert_eq!(w.look(&["Desk", "Buds"], at(5900)), None);
        assert_eq!((w.look(&["Desk", "Buds"], at(9000)), w.next()), (None, None));
        // Really gone, and here again.
        assert_eq!(w.look(&["Desk"], at(10_000)), None);
        assert_eq!(w.look(&["Desk"], at(11_800)), Some(News::Went("Buds".into())));
        assert_eq!((w.look(&["Desk"], at(12_000)), w.next()), (None, None));
        assert_eq!(w.look(&["Desk", "Buds"], at(20_000)), came("Buds"));
        // One goes for good as another one comes.
        assert_eq!(w.look(&["Desk"], at(30_000)), None);
        assert_eq!(w.look(&["Desk", "Max"], at(32_000)), came("Max"));
        assert_eq!(w.next(), None);
    }
}

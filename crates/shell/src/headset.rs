//! The card in the pill that tells of headphones that come or go.
use crate::app::{App, Tick};
use crate::state::Headset;
use crate::views::topic;
use smooth_core::headset::{in_ears, real, News, Watch};
use smooth_platform::{audio, net};
use std::time::{Duration, Instant};

/// How long the card stays, and at least from the moment the battery is known.
const STAYS: Duration = Duration::from_millis(4500);
const TOLD: Duration = Duration::from_millis(3000);
/// It takes less time to say that they are gone.
const GONE: Duration = Duration::from_millis(2500);

/// Those there are, one name for each output.
#[derive(Default)]
pub struct Heads {
    watch: Watch,
    there: Vec<String>,
}

pub fn names(devices: &[audio::Device]) -> Vec<String> {
    devices.iter().filter(|d| d.headphones && real(&d.name) && !d.plain.is_empty()).map(|d| d.plain.clone()).collect()
}
/// The battery of a Bluetooth device that sounds are played on under this name. One of the names may be cut short.
fn battery(devices: &[net::Bluetooth], name: &str) -> Option<u8> {
    let same = |d: &&net::Bluetooth| d.connected && (name.starts_with(&d.name) || d.name.starts_with(name));
    devices.iter().find(|d| d.connected && d.name == name).or_else(|| devices.iter().find(same))?.battery
}

impl App {
    pub fn headphones(&mut self, there: Vec<String>) {
        self.heads.there = there;
        self.look_at_headphones();
    }
    /// Also when nothing has happened for a moment: only then are they really gone.
    pub fn look_at_headphones(&mut self) {
        let now = Instant::now();
        let there: Vec<&str> = self.heads.there.iter().map(String::as_str).collect();
        let news = self.heads.watch.look(&there, now);
        self.cancel(Tick::Headphones);
        if let Some(t) = self.heads.watch.next() {
            self.at(Tick::Headphones, t);
        }
        let (name, here) = match news {
            Some(News::Came(n)) => (n, true),
            Some(News::Went(n)) => (n, false),
            None => return,
        };
        // For the battery, and the Bluetooth tile shows who is there.
        let _ = self.to.net.send(net::Cmd::Devices);
        if !self.st.cfg.alerts.headphones {
            return;
        }
        let battery = battery(&self.st.net.devices, &name).filter(|_| here);
        self.st.headset = Some(Headset { in_ears: in_ears(&name), battery, until: now + if here { STAYS } else { GONE }, name, here });
        self.dirty |= topic::PILL;
        if here {
            self.later(Tick::Battery, 1200);
        }
        crate::uia::announce(self, &crate::views::bar::headset_says(&self.st));
    }
    /// Windows learns of the battery a moment after the sound.
    pub fn ask_battery(&mut self) {
        let now = Instant::now();
        if self.st.headset.as_ref().is_some_and(|h| h.here && h.battery.is_none() && h.until > now) {
            let _ = self.to.net.send(net::Cmd::Devices);
            self.after(Tick::Battery, 1500);
        }
    }
    pub fn battery_came(&mut self) {
        let now = Instant::now();
        let Some(h) = self.st.headset.as_mut().filter(|h| h.here && h.until > now) else { return };
        let is = battery(&self.st.net.devices, &h.name);
        if is.is_some() && is != h.battery {
            (h.battery, h.until) = (is, h.until.max(now + TOLD));
            self.dirty |= topic::PILL;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_is_worn_and_real_is_told_of() {
        let d = |name: &str, plain: &str, headphones| audio::Device { id: name.into(), name: name.into(), plain: plain.into(), headphones, link: audio::Link::Bluetooth };
        let all = [
            d("Headphones (Buds)", "Buds", true),
            d("Speakers (Desk)", "Desk", false),
            d("Headphones (VB-Audio Virtual Cable)", "VB-Audio Virtual Cable", true),
            d("Headset (Buds)", "Buds", true),
            d("Headphones", "", true),
        ];
        assert_eq!(names(&all), ["Buds", "Buds"]);
    }
    #[test]
    fn the_battery_is_that_of_the_same_device() {
        let b = |name: &str, connected, battery| net::Bluetooth { name: name.into(), connected, battery };
        let all = [b("Buds", false, Some(10)), b("Buds Core", true, Some(70)), b("Buds Core Max", true, Some(30)), b("Mouse", true, None)];
        assert_eq!(battery(&all, "Buds Core Max"), Some(30));
        assert_eq!(battery(&all, "Buds Core"), Some(70));
        assert_eq!(battery(&all, "Buds Core Ste"), Some(70), "Windows cuts long names short");
        assert_eq!((battery(&all, "Mouse"), battery(&all, "Desk")), (None, None));
    }
}

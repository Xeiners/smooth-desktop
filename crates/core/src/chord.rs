//! The keys of a shortcut, such as `Alt+Space`: how they are written, and which of them may be one at all.
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub win: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}
impl Mods {
    pub const NONE: Mods = Mods { win: false, ctrl: false, alt: false, shift: false };
    fn all(self) -> [(&'static str, bool); 4] {
        [("Win", self.win), ("Ctrl", self.ctrl), ("Alt", self.alt), ("Shift", self.shift)]
    }
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        self.all().into_iter().filter(|m| m.1).map(|m| m.0)
    }
}

/// `key` is what Windows calls a virtual key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Chord {
    pub mods: Mods,
    pub key: u16,
}

/// Why keys cannot be a shortcut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// On its own the key is for writing.
    Alone,
    /// We, Windows or nearly every program do something else with them.
    Taken,
}

const NAMES: [(&str, u16); 17] = [
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Pause", 0x13),
    ("ScrollLock", 0x91),
    ("NumStar", 0x6A),
    ("NumPlus", 0x6B),
    ("NumMinus", 0x6D),
    ("NumPoint", 0x6E),
    ("NumSlash", 0x6F),
];

/// The keys for signs. What stands on them depends on the keyboard.
fn sign(key: u16) -> bool {
    matches!(key, 0xBA..=0xC0 | 0xDB..=0xDF | 0xE2)
}
/// The same on every keyboard, apart from the signs.
fn name(key: u16) -> Option<String> {
    match key {
        0x30..=0x39 | 0x41..=0x5A => Some((key as u8 as char).to_string()),
        0x60..=0x69 => Some(format!("Num{}", key - 0x60)),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => NAMES.iter().find(|n| n.1 == key).map(|n| n.0.into()),
    }
}
fn key(s: &str) -> Option<u16> {
    if let Some(hex) = s.strip_prefix("0x") {
        return u16::from_str_radix(hex, 16).ok().filter(|k| sign(*k));
    }
    (0..=0xFF).find(|k| name(*k).is_some_and(|n| n.eq_ignore_ascii_case(s)))
}

impl Chord {
    pub const FIND: Chord = Chord { mods: Mods { alt: true, ..Mods::NONE }, key: 0x20 };
    pub const PICK: Chord = Chord { mods: Mods { ctrl: true, shift: true, ..Mods::NONE }, key: b'C' as u16 };
    pub const CLIPS: Chord = Chord { mods: Mods { win: true, ..Mods::NONE }, key: b'V' as u16 };
    /// May this be a shortcut that works in every program?
    pub fn check(self) -> Result<(), Refusal> {
        let (m, k) = (self.mods, self.key);
        let is = |c: char| k == c as u16;
        let digit = (0x31..=0x39).contains(&k);
        if name(k).is_none() && !sign(k) {
            // Enter, Tab, Esc and the like.
            return Err(if m == Mods::NONE { Refusal::Alone } else { Refusal::Taken });
        }
        // Nothing is written with these.
        let quiet = matches!(k, 0x7C..=0x87 | 0x13 | 0x91);
        if !(m.win || m.ctrl || m.alt || quiet) {
            return Err(Refusal::Alone);
        }
        let taken = match m {
            // What the bar answers itself, and locking the computer, which no program can prevent.
            Mods { win: true, ctrl: false, alt: false, .. } if digit => true,
            Mods { win: true, ctrl: false, alt: false, shift: false } => "ABENQSL".chars().any(is),
            Mods { win: true, ctrl: false, alt: false, shift: true } => is('S'),
            Mods { win: true, ctrl: true, alt: false, shift: false } => is('V'),
            // Nobody wants to be without copying, undoing and saving.
            Mods { win: false, ctrl: true, alt: false, shift: false } => "ACSVXYZ".chars().any(is),
            // Closes the window.
            Mods { win: false, ctrl: false, alt: true, .. } => k == 0x73,
            _ => false,
        };
        if taken {
            Err(Refusal::Taken)
        } else {
            Ok(())
        }
    }
    /// Its parts as a person reads them. `sign`: what stands on a key that is another one on every keyboard.
    pub fn parts(self, sign: impl Fn(u16) -> Option<String>) -> Vec<String> {
        let last = name(self.key).or_else(|| sign(self.key)).unwrap_or_else(|| format!("0x{:X}", self.key));
        self.mods.names().map(String::from).chain([last]).collect()
    }
    /// As one number, never 0.
    pub fn pack(self) -> u32 {
        self.mods.all().iter().enumerate().fold(self.key as u32 & 0xFF, |n, (i, m)| n | (m.1 as u32) << (8 + i))
    }
    pub fn unpack(n: u32) -> Option<Chord> {
        let on = |i: u32| n >> (8 + i) & 1 != 0;
        (n & 0xFF != 0).then(|| Chord { mods: Mods { win: on(0), ctrl: on(1), alt: on(2), shift: on(3) }, key: (n & 0xFF) as u16 })
    }
}
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.parts(|_| None).join("+"))
    }
}
impl From<Chord> for String {
    fn from(c: Chord) -> String {
        c.to_string()
    }
}
impl TryFrom<String> for Chord {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Chord, &'static str> {
        const NO: &str = "no shortcut";
        let mut mods = Mods::NONE;
        let mut parts = s.split('+').map(str::trim).rev();
        let key = parts.next().and_then(key).ok_or(NO)?;
        for m in parts {
            let on = match m.to_ascii_lowercase().as_str() {
                "win" => &mut mods.win,
                "ctrl" => &mut mods.ctrl,
                "alt" => &mut mods.alt,
                "shift" => &mut mods.shift,
                _ => return Err(NO),
            };
            *on = true;
        }
        let c = Chord { mods, key };
        c.check().map(|_| c).map_err(|_| NO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(s: &str) -> Option<Chord> {
        Chord::try_from(s.to_string()).ok()
    }
    #[test]
    fn it_is_written_and_read() {
        for s in ["Alt+Space", "Ctrl+Q", "Win+Ctrl+Alt+Shift+F5", "Ctrl+Num7", "Alt+NumPlus", "Ctrl+0xBA", "F13", "Shift+Pause"] {
            let c = of(s).unwrap_or_else(|| panic!("{s}"));
            assert_eq!(c.to_string(), s);
            assert_eq!(Chord::unpack(c.pack()), Some(c));
        }
        assert_eq!(of("Alt+Space"), Some(Chord::FIND));
        assert_eq!(of(" shift + ctrl + k ").unwrap().to_string(), "Ctrl+Shift+K");
        for s in ["", "+", "Ctrl", "Ctrl+", "Ctrl+Ctrl", "Hyper+K", "Ctrl+0x41", "Ctrl+0x", "Ctrl+Enter"] {
            assert_eq!(of(s), None, "{s}");
        }
        assert_eq!(Chord::unpack(0), None);
        // The keyboard says what stands on a key for signs.
        assert_eq!(of("Ctrl+0xBA").unwrap().parts(|_| Some("$".into())), ["Ctrl", "$"]);
    }
    #[test]
    fn some_keys_are_needed_for_something_else() {
        let check = |win, ctrl, alt, shift, key: u16| Chord { mods: Mods { win, ctrl, alt, shift }, key }.check();
        let (k, space) = ('K' as u16, 0x20);
        // Whoever writes needs these.
        for (shift, key) in [(false, k), (true, k), (false, space), (true, space), (false, 0x70), (false, 0x0D)] {
            assert_eq!(check(false, false, false, shift, key), Err(Refusal::Alone));
        }
        for c in ["Ctrl+C", "Ctrl+V", "Ctrl+Z", "Alt+F4", "Win+3", "Win+Shift+3", "Win+L", "Win+Shift+S", "Win+Ctrl+V"] {
            assert_eq!(of(c), None, "{c}");
        }
        for key in [0x09, 0x0D, 0x1B, 0x08, 0x2E] {
            assert_eq!(check(false, true, false, false, key), Err(Refusal::Taken));
        }
        for c in ["Ctrl+Q", "Ctrl+Space", "Win+Space", "Win+V", "Win+Shift+V", "Ctrl+Shift+C", "Alt+C", "Win+K", "Ctrl+Alt+3"] {
            assert!(of(c).is_some(), "{c}");
        }
    }
}

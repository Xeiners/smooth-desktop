//! A swipe on the touchpad to another desktop. By itself Windows lets the pictures follow the fingers, above everything. But a
//! swipe can also press keys, which is "Custom shortcut" in the settings of Windows. With Win+Ctrl+← and → it means the same to
//! Windows, and we hear it: see `keys::DESKS`. Nobody listens to the touchpad for that.
//!
//! Explorer keeps these settings in memory and has to be told what has changed, as the settings of Windows do.
use crate::desks::{explorer, IServices};
use crate::{taskbar, util};
use windows::core::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_LEFT, VK_RIGHT};
use windows::Win32::UI::Input::*;

const PAD: &str = r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad";
/// Next to each value that is ours: what it was before. Another copy, or a later one, finds it there whatever happens to us.
const BEFORE: &str = " before Smooth Desktop";
const MISSING: u32 = u32::MAX - 1;

/// What Explorer remembers of the settings.
#[interface("4214f6fa-eb36-4e2f-9ca2-23fdc1832df7")]
unsafe trait ISettings: IUnknown {
    /// Read it again.
    unsafe fn changed(&self, id: i32) -> HRESULT;
    unsafe fn flag(&self, id: i32, out: *mut BOOL) -> HRESULT;
    unsafe fn number(&self, id: i32, out: *mut u32) -> HRESULT;
}
const SETTINGS: GUID = GUID::from_u128(0x53660488_8855_460b_a9ab_5cfc6b5012ca);

/// Swipes with so many fingers. Each value has a name, a number that Explorer knows it by, and what it is if nobody has set it.
struct Fingers {
    name: &'static str,
    mode: (i32, u32),
    /// Left, right, up and down. The keys that belong to one have the next number.
    ways: [(i32, u32); 4],
}
const FINGERS: [Fingers; 2] = [
    Fingers { name: "ThreeFinger", mode: (0x11, 1), ways: [(0x14, 1), (0x18, 1), (0x16, TASK_VIEW), (0x1a, DESKTOP)] },
    Fingers { name: "FourFinger", mode: (0x12, 2), ways: [(0x1c, DESKS), (0x1e, DESKS), (0x20, TASK_VIEW), (0x22, DESKTOP)] },
];
const WAYS: [&str; 4] = ["Left", "Right", "Up", "Down"];
// What all four ways can be set to at once.
const ALL_DESKS: u32 = 2;
const EACH: u32 = 0xffff;
// And each of them.
const TASK_VIEW: u32 = 2;
const DESKTOP: u32 = 3;
const DESKS: u32 = 4;
const KEYS: u32 = 0xffff;
/// Win and Ctrl with this key.
const fn keys(k: VIRTUAL_KEY) -> u32 {
    (k.0 as u32) << 16 | 4 | 1
}
/// Fingers to the left bring what is on the right.
const TO: [u32; 2] = [keys(VK_RIGHT), keys(VK_LEFT)];

#[derive(Clone, Debug, PartialEq)]
struct Value {
    id: i32,
    name: String,
    to: u32,
}
impl Fingers {
    /// Everything there is to know about them: number, name, and what it is by itself.
    fn all(&self) -> Vec<(i32, String, u32)> {
        let ways = self.ways.iter().zip(WAYS).flat_map(|((id, by_itself), way)| {
            let name = format!("{}{way}", self.name);
            [(id + 1, format!("{name}KeyParams"), 0), (*id, name, *by_itself)]
        });
        ways.chain([(self.mode.0, format!("{}SlideEnabled", self.name), self.mode.1)]).collect()
    }
    /// What has to change so that they press the keys, in the order in which nothing else happens meanwhile. Nothing if they do
    /// not go to other desktops now.
    fn plan(&self, now: &dyn Fn(&str) -> u32) -> Vec<Value> {
        let all = self.all();
        let set = |i: usize, to| Value { id: all[i].0, name: all[i].1.clone(), to };
        let (each, desks) = match now(&all[8].1) {
            ALL_DESKS => (false, [true; 2]),
            EACH => (true, [1, 3].map(|i| now(&all[i].1) == DESKS)),
            _ => return vec![],
        };
        let mut out = vec![];
        for (i, _) in desks.iter().enumerate().filter(|d| *d.1) {
            out.extend([set(2 * i, TO[i]), set(2 * i + 1, KEYS)]);
        }
        if !each {
            // The other two do what they did together with these.
            out.extend([set(5, TASK_VIEW), set(7, DESKTOP), set(8, EACH)]);
        }
        out
    }
}

/// A swipe to another desktop presses the keys from now on.
pub fn take() {
    taskbar::ask(|| {
        let Some(s) = settings() else { return };
        let get = |name: &str| by_hand(PAD, name);
        // Elsewhere these numbers may stand for something else.
        let known = FINGERS.iter().flat_map(Fingers::all).all(|(id, name, by_itself)| number(&s, id) == Some(get(&name).unwrap_or(by_itself)));
        if known {
            take_at(PAD, &|id| tell(&s, id));
        }
    });
}
/// It is as it was. Does not wait; `taskbar::finish` does.
pub fn give_back() {
    taskbar::ask(give);
}
/// The same for programs that do nothing else.
pub fn give_back_now() {
    let t = std::thread::spawn(|| {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        give();
    });
    let _ = t.join();
}
fn give() {
    // Explorer is only asked if there is something to tell.
    let s = std::cell::OnceCell::new();
    give_at(PAD, &|id| {
        if let Some(s) = s.get_or_init(settings) {
            tell(s, id);
        }
    });
}

fn settings() -> Option<ISettings> {
    let mut out = std::ptr::null_mut();
    let e: IServices = explorer()?;
    unsafe {
        e.query(&SETTINGS, &ISettings::IID, &mut out).ok().ok()?;
        (!out.is_null()).then(|| ISettings::from_raw(out))
    }
}
fn tell(s: &ISettings, id: i32) {
    let _ = unsafe { s.changed(id) };
}
fn number(s: &ISettings, id: i32) -> Option<u32> {
    let mut n = 0;
    unsafe { s.number(id, &mut n) }.is_ok().then_some(n)
}
fn by_hand(key: &str, name: &str) -> Option<u32> {
    util::reg_u32(HKEY_CURRENT_USER, key, name).or_else(|| util::reg_u32(HKEY_LOCAL_MACHINE, key, name))
}

fn take_at(key: &str, tell: &dyn Fn(i32)) {
    for f in &FINGERS {
        let all = f.all();
        let now = |name: &str| by_hand(key, name).or_else(|| all.iter().find(|a| a.1 == name).map(|a| a.2)).unwrap_or(0);
        for v in f.plan(&now) {
            let (was, note) = (util::reg_u32(HKEY_CURRENT_USER, key, &v.name), format!("{}{BEFORE}", v.name));
            // First what it was: nobody could tell afterwards. What an earlier copy has written down is older, and right.
            let noted = util::reg_u32(HKEY_CURRENT_USER, key, &note).is_some();
            if !noted && util::reg_set_u32(HKEY_CURRENT_USER, key, &note, was.unwrap_or(MISSING)).is_err() {
                return;
            }
            let _ = util::reg_set_u32(HKEY_CURRENT_USER, key, &v.name, v.to);
            tell(v.id);
        }
    }
}
fn give_at(key: &str, tell: &dyn Fn(i32)) {
    for f in &FINGERS {
        let ours = |name: &str, now: u32| match name {
            n if n.ends_with("SlideEnabled") => now == EACH,
            n if n.ends_with("KeyParams") => TO.contains(&now),
            n if n.ends_with("Up") => now == TASK_VIEW,
            n if n.ends_with("Down") => now == DESKTOP,
            _ => now == KEYS,
        };
        // The one for all of them goes first.
        for (id, name, _) in f.all().into_iter().rev() {
            let note = format!("{name}{BEFORE}");
            let Some(before) = util::reg_u32(HKEY_CURRENT_USER, key, &note) else { continue };
            // Whoever has chosen something else in the meantime meant it.
            if util::reg_u32(HKEY_CURRENT_USER, key, &name).is_some_and(|now| ours(&name, now)) {
                if before == MISSING {
                    util::reg_delete(HKEY_CURRENT_USER, key, &name);
                } else {
                    let _ = util::reg_set_u32(HKEY_CURRENT_USER, key, &name, before);
                }
                tell(id);
            }
            util::reg_delete(HKEY_CURRENT_USER, key, &note);
        }
    }
}

/// Is there a touchpad that Windows knows swipes from?
pub fn there() -> bool {
    unsafe {
        let one = size_of::<RAWINPUTDEVICELIST>() as u32;
        let mut n = 0;
        GetRawInputDeviceList(None, &mut n, one);
        // One may be plugged in right now.
        n += 8;
        let mut all = vec![RAWINPUTDEVICELIST::default(); n as usize];
        let got = GetRawInputDeviceList(Some(all.as_mut_ptr()), &mut n, one);
        all.truncate(if got == u32::MAX { 0 } else { got as usize });
        all.iter().filter(|d| d.dwType == RIM_TYPEHID).any(|d| {
            let mut size = size_of::<RID_DEVICE_INFO>() as u32;
            let mut info = RID_DEVICE_INFO { cbSize: size, ..Default::default() };
            let ok = GetRawInputDeviceInfoW(Some(d.hDevice), RIDI_DEVICEINFO, Some(&mut info as *mut _ as _), &mut size);
            // A digitizer, and among these a touchpad.
            ok != u32::MAX && ok != 0 && (info.Anonymous.hid.usUsagePage, info.Anonymous.hid.usUsage) == (0x0d, 0x05)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// Not the key of Windows, and gone when the user signs out even if a test does not get to the end.
    fn play(name: &str, f: impl Fn(&str)) {
        let (above, name) = (format!(r"Software\Smooth Desktop tests {name}"), format!("swipe-{}", std::process::id()));
        util::reg_volatile(HKEY_CURRENT_USER, &above, &name).unwrap();
        f(&format!(r"{above}\{name}"));
        util::reg_delete_tree(HKEY_CURRENT_USER, &above);
    }
    fn look(key: &str) -> Vec<(String, u32)> {
        let names = FINGERS.iter().flat_map(Fingers::all).flat_map(|a| [a.1.clone(), format!("{}{BEFORE}", a.1)]);
        names.filter_map(|n| Some((n.clone(), util::reg_u32(HKEY_CURRENT_USER, key, &n)?))).collect()
    }
    #[test]
    fn a_swipe_to_the_side_presses_the_keys_and_the_others_stay() {
        play("a", |key| {
            let set = |n: &str, v| util::reg_set_u32(HKEY_CURRENT_USER, key, n, v).unwrap();
            let get = |n: &str| util::reg_u32(HKEY_CURRENT_USER, key, n);
            // Three fingers go to desktops, four are for the sound.
            set("ThreeFingerSlideEnabled", ALL_DESKS);
            set("ThreeFingerLeft", DESKS);
            set("FourFingerSlideEnabled", 3);
            let before = look(key);
            let told = RefCell::new(vec![]);
            let tell = |id| told.borrow_mut().push(id);
            take_at(key, &tell);
            assert_eq!([get("ThreeFingerLeft"), get("ThreeFingerRight"), get("ThreeFingerUp"), get("ThreeFingerDown")], [Some(KEYS), Some(KEYS), Some(TASK_VIEW), Some(DESKTOP)]);
            assert_eq!([get("ThreeFingerLeftKeyParams"), get("ThreeFingerRightKeyParams")], [Some(0x27_0005), Some(0x25_0005)], "Win+Ctrl+→ and ←");
            assert_eq!([get("ThreeFingerSlideEnabled"), get("FourFingerSlideEnabled"), get("FourFingerLeft")], [Some(EACH), Some(3), None]);
            assert_eq!(told.take(), [0x15, 0x14, 0x19, 0x18, 0x16, 0x1a, 0x11], "all at once in the end");
            // Another copy after one that did not get to give it back.
            let taken = look(key);
            take_at(key, &tell);
            assert!(look(key) == taken && told.take().is_empty());
            give_at(key, &tell);
            assert_eq!(look(key), before);
            assert_eq!(told.take(), [0x11, 0x1a, 0x16, 0x18, 0x19, 0x14, 0x15]);
            give_at(key, &tell);
            assert!(look(key) == before && told.take().is_empty());
        });
    }
    #[test]
    fn what_the_user_has_chosen_is_not_touched() {
        play("b", |key| {
            let set = |n: &str, v| util::reg_set_u32(HKEY_CURRENT_USER, key, n, v).unwrap();
            let get = |n: &str| util::reg_u32(HKEY_CURRENT_USER, key, n);
            // Nothing set at all: four fingers go to desktops, three from app to app.
            take_at(key, &|_| {});
            assert_eq!([get("ThreeFingerSlideEnabled"), get("FourFingerSlideEnabled"), get("FourFingerLeft")], [None, Some(EACH), Some(KEYS)]);
            // Something else chosen while we run.
            set("FourFingerLeft", 9);
            give_at(key, &|_| {});
            assert_eq!(look(key), [("FourFingerLeft".to_string(), 9)]);
            // Only one way goes to a desktop.
            set("FourFingerSlideEnabled", EACH);
            take_at(key, &|_| {});
            assert_eq!([get("FourFingerLeft"), get("FourFingerRight"), get("FourFingerUp")], [Some(9), Some(KEYS), None]);
            give_at(key, &|_| {});
            assert_eq!(look(key), [("FourFingerLeft".to_string(), 9), ("FourFingerSlideEnabled".to_string(), EACH)]);
            // Off.
            set("FourFingerSlideEnabled", 0);
            let off = look(key);
            take_at(key, &|_| {});
            assert_eq!(look(key), off);
        });
    }
    /// Only looks. If this fails, `take` does nothing on this version of Windows.
    #[test]
    fn explorer_knows_them_by_these_numbers() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let Some(s) = settings() else { return };
        for (id, name, by_itself) in FINGERS.iter().flat_map(Fingers::all) {
            assert_eq!(number(&s, id), Some(by_hand(PAD, &name).unwrap_or(by_itself)), "{name}");
        }
        let _ = there();
    }
}

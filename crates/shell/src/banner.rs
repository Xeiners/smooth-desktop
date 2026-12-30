//! The banner Windows shows for a screenshot, while we show the screenshot ourselves. It is the switch under Settings →
//! System → Notifications → Snipping Tool, which Windows reads anew for each banner. The notification still goes into
//! the list of Windows. What was set before comes back when we end; see also `guard`.
use smooth_platform::util;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const SNIPPING: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Microsoft.ScreenSketch_8wekyb3d8bbwe!App";
/// Missing means that there are banners.
const SHOWN: &str = "ShowBanner";
/// Next to it: that it was us, and what it was before. Another copy, or a later one, finds it here whatever happens to this one.
const BEFORE: &str = "ShowBanner before Smooth Desktop";
const MISSING: u32 = u32::MAX;

/// No banner, for as long as we run.
pub fn take() {
    take_at(SNIPPING);
}
/// The banner is as it was.
pub fn give() {
    give_at(SNIPPING);
}

fn take_at(key: &str) {
    let get = |name| util::reg_u32(HKEY_CURRENT_USER, key, name);
    let now = get(SHOWN);
    // The user does not want it either. That is not ours to undo.
    if now == Some(0) {
        return;
    }
    // First what it was: nobody could tell afterwards.
    if get(BEFORE).is_none() && util::reg_set_u32(HKEY_CURRENT_USER, key, BEFORE, now.unwrap_or(MISSING)).is_err() {
        return;
    }
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, key, SHOWN, 0);
}
fn give_at(key: &str) {
    let get = |name| util::reg_u32(HKEY_CURRENT_USER, key, name);
    let Some(before) = get(BEFORE) else { return };
    // Whoever has switched it on again in the meantime meant it.
    if get(SHOWN) == Some(0) {
        if before == MISSING {
            util::reg_delete(HKEY_CURRENT_USER, key, SHOWN);
        } else {
            let _ = util::reg_set_u32(HKEY_CURRENT_USER, key, SHOWN, before);
        }
    }
    util::reg_delete(HKEY_CURRENT_USER, key, BEFORE);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_banner_comes_back_as_it_was() {
        // Not the key of Windows, and gone when the user signs out even if this test does not get to the end.
        let (above, name) = (r"Software\Smooth Desktop tests", format!("banner-{}", std::process::id()));
        util::reg_volatile(HKEY_CURRENT_USER, above, &name).unwrap();
        let key = format!(r"{above}\{name}");
        let get = |n| util::reg_u32(HKEY_CURRENT_USER, &key, n);
        let set = |v| util::reg_set_u32(HKEY_CURRENT_USER, &key, SHOWN, v).unwrap();
        let both = || (get(SHOWN), get(BEFORE).is_some());
        // Never touched by the user, and taken twice.
        take_at(&key);
        take_at(&key);
        assert_eq!(both(), (Some(0), true));
        give_at(&key);
        assert_eq!(both(), (None, false));
        // Switched on, and switched on again while we were running.
        set(1);
        take_at(&key);
        assert_eq!(both(), (Some(0), true));
        give_at(&key);
        assert_eq!(both(), (Some(1), false));
        take_at(&key);
        set(1);
        give_at(&key);
        assert_eq!(both(), (Some(1), false));
        // Switched off by the user: it stays off.
        set(0);
        take_at(&key);
        give_at(&key);
        assert_eq!(both(), (Some(0), false));
        util::reg_delete_tree(HKEY_CURRENT_USER, above);
    }
}

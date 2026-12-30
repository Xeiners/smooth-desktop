//! What the quick settings of Windows switch: the mobile hotspot, airplane mode, night light, nearby sharing, live
//! captions, and which screens show the picture. Nothing is watched. It is looked at when somebody opens our own.
#![allow(non_snake_case)]
use crate::util::{reg_bytes, reg_text, reg_u32};
use crate::Post;
use std::os::windows::process::CommandExt;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::HostNameType;
use windows::Networking::NetworkOperators::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Airplane,
    Night,
    Nearby,
    Captions,
}
impl Switch {
    const ALL: [Switch; 4] = [Switch::Airplane, Switch::Night, Switch::Nearby, Switch::Captions];
    fn name(self) -> &'static str {
        match self {
            Switch::Airplane => "airplane",
            Switch::Night => "night",
            Switch::Nearby => "nearby",
            Switch::Captions => "captions",
        }
    }
}
/// Which screens show the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Project {
    First,
    Same,
    Extend,
    Second,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hotspot {
    pub on: bool,
    /// On its way to on or off.
    pub busy: bool,
    pub name: String,
    pub guests: u32,
    pub most: u32,
    /// What the devices call themselves, or their addresses.
    pub devices: Vec<String>,
}
/// `None`: this computer does not have it, or Windows does not say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Switches {
    pub airplane: Option<bool>,
    pub night: Option<bool>,
    pub nearby: Option<bool>,
    pub captions: Option<bool>,
    pub project: Option<Project>,
    pub hotspot: Option<Hotspot>,
    /// Whether anybody has looked for the hotspot at all.
    pub asked: bool,
}
impl Switches {
    pub fn get(&self, s: Switch) -> Option<bool> {
        match s {
            Switch::Airplane => self.airplane,
            Switch::Night => self.night,
            Switch::Nearby => self.nearby,
            Switch::Captions => self.captions,
        }
    }
    pub fn set(&mut self, s: Switch, on: bool) {
        *match s {
            Switch::Airplane => &mut self.airplane,
            Switch::Night => &mut self.night,
            Switch::Nearby => &mut self.nearby,
            Switch::Captions => &mut self.captions,
        } = Some(on);
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// See how everything stands. The hotspot takes a few system libraries, so only if it is shown.
    Look {
        hotspot: bool,
    },
    Hotspot(bool),
    Switch(Switch, bool),
    Project(Project),
    Done(Option<Refused>),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    Hotspot { no_wifi: bool },
    Switch(Switch),
    Project,
}

const CDP: &str = r"Software\Microsoft\Windows\CurrentVersion\CDP";
const RADIO: &str = r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState";
const NIGHT: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";
const CAPTIONS: &str = "LiveCaptions.exe";

/// The record of the night light has one more field while the light is warm.
fn is_warm(record: &[u8]) -> Option<bool> {
    const HEAD: [u8; 4] = [0x43, 0x42, 1, 0];
    let inner = record.strip_prefix(&HEAD)?.windows(HEAD.len()).position(|w| w == HEAD)? + 2 * HEAD.len();
    match record.get(inner..inner + 2)? {
        [0x10, 0] => Some(true),
        [0xd0, 0x0a] => Some(false),
        _ => None,
    }
}
fn look(hotspot: bool) -> Switches {
    let captions = std::path::Path::new(&crate::util::expand(r"%SystemRoot%\System32")).join(CAPTIONS).exists();
    Switches {
        airplane: reg_u32(HKEY_LOCAL_MACHINE, RADIO, "").map(|v| v != 0),
        // Without a record nobody has used it yet.
        night: reg_bytes(HKEY_CURRENT_USER, NIGHT, "Data").map_or(Some(false), |r| is_warm(&r)),
        nearby: reg_u32(HKEY_CURRENT_USER, CDP, "NearShareChannelUserAuthzPolicy").map(|v| v != 0),
        captions: captions.then(|| running(CAPTIONS).is_some()),
        project: project(),
        hotspot: if hotspot { read_hotspot().ok() } else { None },
        asked: hotspot,
    }
}

fn running(exe: &str) -> Option<u32> {
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(s, &mut p).is_ok();
        while more && found.is_none() {
            found = crate::util::text(&p.szExeFile).eq_ignore_ascii_case(exe).then_some(p.th32ProcessID);
            more = Process32NextW(s, &mut p).is_ok();
        }
        let _ = CloseHandle(s);
        found
    }
}
/// Asks the captions to close, as their own button does.
fn close_windows(pid: u32) {
    unsafe {
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, None, None) {
            if crate::wins::pid(h) == pid && IsWindowVisible(h).as_bool() {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            last = Some(h);
        }
    }
}

// The hotspot.

/// It shares the connection to the internet. Without one it may still be on from before.
fn tethering() -> Result<NetworkOperatorTetheringManager> {
    if let Ok(p) = NetworkInformation::GetInternetConnectionProfile() {
        if NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&p)? != TetheringCapability::Enabled {
            return Err(E_NOTIMPL.into());
        }
        return NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p);
    }
    let on = |m: &NetworkOperatorTetheringManager| m.TetheringOperationalState().is_ok_and(|s| s == TetheringOperationalState::On);
    let all = NetworkInformation::GetConnectionProfiles()?;
    all.into_iter().filter_map(|p| NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p).ok()).find(on).ok_or_else(|| E_NOTIMPL.into())
}
fn read_hotspot() -> Result<Hotspot> {
    let m = tethering()?;
    let state = m.TetheringOperationalState()?;
    let on = state == TetheringOperationalState::On;
    let devices = || -> Result<Vec<String>> {
        let called = |c: &NetworkOperatorTetheringClient| {
            let names = c.HostNames().ok()?;
            names.into_iter().find(|n| n.Type().is_ok_and(|t| t == HostNameType::DomainName)).and_then(|n| n.DisplayName().ok()).map(|n| n.to_string())
        };
        Ok(m.GetTetheringClients()?.into_iter().filter_map(|c| called(&c).filter(|n| !n.is_empty()).or_else(|| c.MacAddress().ok().map(|a| a.to_string()))).collect())
    };
    Ok(Hotspot {
        on,
        busy: state == TetheringOperationalState::InTransition,
        name: m.GetCurrentAccessPointConfiguration().and_then(|c| c.Ssid()).map(|s| s.to_string()).unwrap_or_default(),
        guests: if on { m.ClientCount().unwrap_or(0) } else { 0 },
        most: m.MaxClientCount().unwrap_or(0),
        devices: if on { devices().unwrap_or_default() } else { vec![] },
    })
}
fn switch_hotspot(on: bool) -> Option<Refused> {
    let go = || -> Result<TetheringOperationStatus> {
        let m = tethering()?;
        let r = if on { m.StartTetheringAsync()? } else { m.StopTetheringAsync()? };
        r.join()?.Status()
    };
    match go() {
        Ok(TetheringOperationStatus::Success | TetheringOperationStatus::AlreadyOn) => None,
        r => Some(Refused::Hotspot { no_wifi: r == Ok(TetheringOperationStatus::WiFiDeviceOff) }),
    }
}

// Screens.

fn project() -> Option<Project> {
    unsafe {
        let (mut p, mut m, mut now) = (0, 0, DISPLAYCONFIG_TOPOLOGY_ID::default());
        GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut p, &mut m).ok().ok()?;
        let (mut paths, mut modes) = (vec![DISPLAYCONFIG_PATH_INFO::default(); p as usize], vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize]);
        QueryDisplayConfig(QDC_DATABASE_CURRENT, &mut p, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), Some(&mut now)).ok().ok()?;
        match now {
            DISPLAYCONFIG_TOPOLOGY_INTERNAL => Some(Project::First),
            DISPLAYCONFIG_TOPOLOGY_CLONE => Some(Project::Same),
            DISPLAYCONFIG_TOPOLOGY_EXTEND => Some(Project::Extend),
            DISPLAYCONFIG_TOPOLOGY_EXTERNAL => Some(Project::Second),
            _ => None,
        }
    }
}
fn set_project(p: Project) -> Option<Refused> {
    let to = match p {
        Project::First => SDC_TOPOLOGY_INTERNAL,
        Project::Same => SDC_TOPOLOGY_CLONE,
        Project::Extend => SDC_TOPOLOGY_EXTEND,
        Project::Second => SDC_TOPOLOGY_EXTERNAL,
    };
    (unsafe { SetDisplayConfig(None, None, SDC_APPLY | to) } != 0).then_some(Refused::Project)
}

// The switches of Windows' own settings.

/// One entry of the settings of Windows. The names are those of `SystemSettings.DataModel.winmd`.
#[interface("40c037cc-d8bf-489e-8697-d66baa3221bf")]
unsafe trait ISettingItem: IUnknown {
    // What every object of WinRT begins with.
    fn GetIids(&self, count: *mut u32, v: *mut *mut GUID) -> HRESULT;
    fn GetRuntimeClassName(&self, v: *mut *mut std::ffi::c_void) -> HRESULT;
    fn GetTrustLevel(&self, v: *mut i32) -> HRESULT;
    fn Id(&self, v: *mut *mut std::ffi::c_void) -> HRESULT;
    fn Type(&self, v: *mut i32) -> HRESULT;
    fn IsSetByGroupPolicy(&self, v: *mut bool) -> HRESULT;
    fn IsEnabled(&self, v: *mut bool) -> HRESULT;
    fn IsApplicable(&self, v: *mut bool) -> HRESULT;
    fn Description(&self, v: *mut *mut std::ffi::c_void) -> HRESULT;
    fn IsUpdating(&self, v: *mut bool) -> HRESULT;
    fn GetValue(&self, name: *mut std::ffi::c_void, v: *mut *mut std::ffi::c_void) -> HRESULT;
    fn SetValue(&self, name: *mut std::ffi::c_void, v: *mut std::ffi::c_void) -> HRESULT;
}
/// What the button for airplane mode talks to.
#[interface("db3afbfb-08e6-46c6-aa70-bf9a34c30ab7")]
unsafe trait IRadioManager: IUnknown {
    fn IsRMSupported(&self, v: *mut u32) -> HRESULT;
    fn GetUIRadioInstances(&self, v: *mut *mut std::ffi::c_void) -> HRESULT;
    fn GetSystemRadioState(&self, on: *mut i32, other: *mut i32, reason: *mut i32) -> HRESULT;
    fn SetSystemRadioState(&self, on: i32) -> HRESULT;
}
const RADIO_MANAGER: GUID = GUID::from_u128(0x581333f6_28db_41be_bc7a_ff201f12f3f6);

struct Setting(ISettingItem);
impl Setting {
    /// Windows keeps a list of which library looks after which setting.
    fn find(s: Switch) -> Result<Setting> {
        let id = match s {
            Switch::Night => "SystemSettings_Display_BlueLight_ManualToggleQuickAction",
            Switch::Nearby => "SystemSettings_SharedExperiences_NearShareQuickAction",
            _ => return Err(E_NOTIMPL.into()),
        };
        let path = reg_text(HKEY_LOCAL_MACHINE, &format!(r"SOFTWARE\Microsoft\SystemSettings\SettingId\{id}"), "DllPath").ok_or(E_NOTIMPL)?;
        unsafe {
            // It stays loaded: the setting lives in it, and this process ends soon.
            let lib = LoadLibraryExW(&HSTRING::from(path), None, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)?;
            let get = GetProcAddress(lib, s!("GetSetting")).ok_or(E_NOTIMPL)?;
            type Get = unsafe extern "system" fn(*mut std::ffi::c_void, *mut Option<ISettingItem>, *mut std::ffi::c_void) -> HRESULT;
            let get: Get = std::mem::transmute(get);
            let (id, mut item) = (HSTRING::from(id), None);
            get(raw(&id), &mut item, std::ptr::null_mut()).ok()?;
            item.map(Setting).ok_or_else(|| E_POINTER.into())
        }
    }
    fn value(&self) -> Option<bool> {
        unsafe {
            let mut v = std::ptr::null_mut();
            self.0.GetValue(raw(h!("Value")), &mut v).ok().ok()?;
            (!v.is_null()).then(|| IInspectable::from_raw(v))?.cast::<windows::Foundation::IReference<bool>>().ok()?.Value().ok()
        }
    }
    fn ready(&self) -> bool {
        let (mut on, mut busy) = (false, false);
        unsafe { self.0.IsEnabled(&mut on).is_ok() && self.0.IsUpdating(&mut busy).is_ok() && on && !busy }
    }
    fn set(&self, on: bool) -> Result<()> {
        let v = windows::Foundation::PropertyValue::CreateBoolean(on)?;
        unsafe { self.0.SetValue(raw(h!("Value")), v.as_raw()).ok() }
    }
}
fn raw(s: &HSTRING) -> *mut std::ffi::c_void {
    // A string of WinRT is one pointer, and none when it is empty.
    unsafe { std::mem::transmute_copy(s) }
}
fn wait(for_it: impl Fn() -> bool, at_most: Duration) -> bool {
    let start = Instant::now();
    while !for_it() {
        if start.elapsed() > at_most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    true
}
/// What `--switch` does, in a process of its own: these libraries belong to the settings of Windows, and whatever
/// they load or do wrong stays out of the bar.
pub fn flip(name: &str, on: bool) -> bool {
    let Some(s) = Switch::ALL.into_iter().find(|s| s.name() == name) else { return false };
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        if s == Switch::Airplane {
            // It counts the radios, which are off in airplane mode.
            return CoCreateInstance::<_, IRadioManager>(&RADIO_MANAGER, None, CLSCTX_ALL).is_ok_and(|m| m.SetSystemRadioState(!on as i32).is_ok());
        }
    }
    let Ok(x) = Setting::find(s) else { return false };
    // Some need a moment to find out about themselves.
    if !wait(|| x.ready(), Duration::from_secs(2)) || x.set(on).is_err() {
        return false;
    }
    let done = wait(|| x.value() == Some(on), Duration::from_secs(3));
    // It tells the rest of Windows after it has changed.
    std::thread::sleep(Duration::from_millis(400));
    done
}
fn switch(s: Switch, on: bool) -> Option<Refused> {
    let go = || -> Option<bool> {
        if s == Switch::Captions {
            match (on, running(CAPTIONS)) {
                (true, None) => {
                    if !crate::util::open(&crate::util::expand(&format!(r"%SystemRoot%\System32\{CAPTIONS}"))) {
                        return Some(false);
                    }
                }
                (false, Some(pid)) => close_windows(pid),
                _ => {}
            }
            return Some(wait(|| running(CAPTIONS).is_some() == on, Duration::from_secs(4)));
        }
        let me = std::env::current_exe().ok()?;
        let mut child = std::process::Command::new(me).args(["--switch", s.name(), if on { "on" } else { "off" }]).creation_flags(CREATE_NO_WINDOW.0).spawn().ok()?;
        let start = Instant::now();
        loop {
            match child.try_wait().ok()? {
                Some(end) => return Some(end.success()),
                None if start.elapsed() > Duration::from_secs(9) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                None => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    };
    (go() != Some(true)).then_some(Refused::Switch(s))
}

/// Tells how everything stands whenever it is asked, and what Windows would not do.
pub fn start(post: Post<(Switches, Option<Refused>)>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("switches", move || {
        let mut shown = false;
        while let Ok(cmd) = rx.recv() {
            let work: Box<dyn FnOnce() -> Option<Refused> + Send> = match cmd {
                Cmd::Look { hotspot } => {
                    shown = hotspot;
                    post((look(shown), None));
                    continue;
                }
                Cmd::Done(refused) => {
                    post((look(shown), refused));
                    continue;
                }
                Cmd::Hotspot(on) => Box::new(move || switch_hotspot(on)),
                Cmd::Switch(s, on) => Box::new(move || switch(s, on)),
                Cmd::Project(p) => Box::new(move || set_project(p)),
            };
            // The hotspot takes seconds, and the other switches should not have to wait for it.
            let done = own.clone();
            crate::util::thread("switch", move || {
                let _ = done.send(Cmd::Done(work()));
            });
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_night_light_tells_by_one_more_field() {
        let record = |inner: &[u8]| [&[0x43, 0x42, 1, 0, 0x0a, 2, 1, 0, 0x2a, 6, 0x85, 0xfd, 0xfe, 0xd8, 6, 0x2a, 0x2b, 0x0e, inner.len() as u8], inner, &[0, 0, 0, 0]].concat();
        let rest = [0xd0, 0x0a, 2, 0xc6, 0x14, 0xb0, 0xaf, 0x83, 0xed, 0xa1, 0xf6, 0xe2, 0xee, 1];
        assert_eq!(is_warm(&record(&[&[0x43, 0x42, 1, 0][..], &rest].concat())), Some(false));
        assert_eq!(is_warm(&record(&[&[0x43, 0x42, 1, 0, 0x10, 0][..], &rest].concat())), Some(true));
        // A record this version of Windows does not write: then nobody pretends to know.
        assert_eq!(is_warm(&record(&[0x43, 0x42, 1, 0, 0x77, 0])), None);
        assert_eq!(is_warm(&[]), None);
        assert_eq!(is_warm(&[0x43, 0x42, 1, 0]), None);
    }
    #[test]
    fn every_switch_is_found_by_its_name() {
        for s in Switch::ALL {
            let mut all = Switches::default();
            assert_eq!(all.get(s), None);
            all.set(s, true);
            assert_eq!(Switch::ALL.into_iter().filter(|o| all.get(*o) == Some(true)).collect::<Vec<_>>(), [s]);
            assert_eq!(Switch::ALL.iter().filter(|o| o.name() == s.name()).count(), 1);
        }
        assert!(!flip("nothing of the kind", true));
    }
    #[test]
    #[ignore = "reads this computer and changes nothing; run with --ignored --nocapture"]
    fn how_this_computer_stands() {
        let start = Instant::now();
        let quick = look(false);
        let first = start.elapsed();
        let all = look(true);
        println!("without the hotspot {first:?}, with it {:?}", start.elapsed() - first);
        let h = all.hotspot.as_ref().map(|h| (h.on, h.busy, h.guests, h.most, h.devices.len(), h.name.len()));
        println!("airplane {:?} night {:?} nearby {:?} captions {:?} project {:?} hotspot {h:?}", quick.airplane, quick.night, quick.nearby, quick.captions, quick.project);
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let m: IRadioManager = CoCreateInstance(&RADIO_MANAGER, None, CLSCTX_ALL).unwrap();
            let (mut on, mut other, mut reason) = (0, 0, 0);
            m.GetSystemRadioState(&mut on, &mut other, &mut reason).ok().unwrap();
            assert_eq!(quick.airplane, Some(on == 0));
        }
        for s in [Switch::Night, Switch::Nearby] {
            let x = Setting::find(s).unwrap();
            assert!(wait(|| x.ready(), Duration::from_secs(2)));
            // What Windows' own switch says is what we read without it.
            assert_eq!(x.value(), quick.get(s), "{s:?}");
        }
    }
}

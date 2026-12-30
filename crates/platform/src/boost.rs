//! Apps louder than Windows lets them be, with nothing to install. The app is turned down until nobody hears it, Windows
//! hands us what it plays, and we play that again, as loud as wanted. There is one thread for each app that is louder,
//! which sleeps while the app is silent, and one that looks after them. With no such app there are none.
//!
//! An app is turned down by the volumes of its channels. The volume everybody sees, and which some apps set themselves,
//! stays as it is and goes on working. `FLOOR` is our mark at the same time: channels at exactly that were turned down by
//! us, so whoever comes after us can put them right without a note of what there was.
use crate::audio::{enumerator, Listener, OURS};
use crate::util::{process_path, reg_bytes, reg_delete, reg_keys, take, thread};
use smooth_core::boost::{belongs, key, stretch, Frame, Louder, Queue, FLOOR, MOST};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VT_BLOB;

type Levels = BTreeMap<String, f32>;
/// Something has changed: it is called on other threads.
type Changed = Arc<dyn Fn() + Send + Sync>;

/// An app that is as loud as usual again stays with us for a moment: whoever drags a slider may come back.
const LINGER: Duration = Duration::from_millis(1500);
/// A song that is paused goes on soon, more often than not.
const REST: Duration = Duration::from_secs(3);
/// An app takes 30 to 40 ms to follow when its volume is changed. After this long it is down, in 100 ns.
const DOWN_AFTER: i64 = 600_000;
/// And until then it is not yet up.
const UP_AFTER: i64 = 250_000;
/// Until the last of what was taken has been heard.
const LEAVE: Duration = Duration::from_millis(100);

/// Windows hands out the sound of one program since the first version of Windows 11.
pub fn possible() -> bool {
    static YES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *YES.get_or_init(crate::util::win11)
}

enum Msg {
    Look,
    /// Another output, or it was changed.
    Outputs,
    /// Give everything back, and say so.
    Stop(Sender<()>),
}

/// The apps that are louder, by the names of their programs.
pub struct Booster {
    levels: Arc<Mutex<Levels>>,
    /// While it is switched off: how loud they will be when it is on again.
    off: Option<Levels>,
    changed: Changed,
    keeper: Option<Sender<Msg>>,
}
impl Booster {
    pub fn new(levels: Levels, on: bool, changed: Changed) -> Booster {
        let levels = if possible() { levels } else { Levels::new() };
        let (levels, off) = if on { (levels, None) } else { (Levels::new(), Some(levels)) };
        let mut b = Booster { levels: Arc::new(Mutex::new(levels)), off, changed, keeper: None };
        if !b.levels().is_empty() {
            b.look();
        } else if possible() {
            // The copy of us before this one may have ended badly. It takes 10 ms.
            give_back();
        }
        b
    }
    fn levels(&self) -> MutexGuard<'_, Levels> {
        self.levels.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Off: every app is as loud as by itself, and what was chosen comes back with it.
    pub fn switch(&mut self, on: bool) {
        match self.off.take() {
            Some(kept) if on => self.levels().extend(kept),
            None if !on => {
                self.off = Some(self.louder());
                self.levels().values_mut().for_each(|l| *l = 1.0);
            }
            as_it_was => return self.off = as_it_was,
        }
        self.look();
    }
    /// How many times as loud as by itself this program is.
    pub fn level(&self, exe: &str) -> f32 {
        self.levels().get(&key(exe)).copied().unwrap_or(1.0)
    }
    /// The programs that are louder, or will be when it is on again, and by how much.
    pub fn louder(&self) -> Levels {
        if let Some(l) = &self.off {
            return l.clone();
        }
        self.levels().iter().filter(|l| *l.1 > 1.0).map(|l| (l.0.clone(), *l.1)).collect()
    }
    /// At most `MOST`; 1 and less is as loud as the app itself.
    pub fn set(&mut self, exe: &str, level: f32) {
        let (key, level) = (key(exe), level.clamp(1.0, MOST));
        if let Some(l) = &mut self.off {
            // Another volume was chosen since.
            l.remove(&key);
            return;
        }
        if !possible() || key.is_empty() || self.level(exe) == level {
            return;
        }
        self.levels().insert(key, level);
        self.look();
    }
    fn look(&mut self) {
        if self.keeper.as_ref().is_none_or(|k| k.send(Msg::Look).is_err()) {
            let (tx, rx) = channel();
            let (own, levels, changed) = (tx.clone(), self.levels.clone(), self.changed.clone());
            thread("louder", move || {
                Keeper { levels, changed, tx: own, streams: vec![], loud: Loud::default(), ears: vec![], linger: HashMap::new(), down: HashSet::new(), tries: HashMap::new(), sweeps: vec![] }.run(rx)
            });
            let _ = tx.send(Msg::Look);
            self.keeper = Some(tx);
        }
    }
    /// Every app plays by itself again when this returns.
    pub fn stop(&mut self) {
        let Some(k) = self.keeper.take() else { return };
        let (tx, rx) = channel();
        if k.send(Msg::Stop(tx)).is_ok() {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }
}

/// What a program plays through, on one output.
struct Session {
    control: IAudioSessionControl2,
    channels: IChannelAudioVolume,
    pid: u32,
    key: String,
    output: String,
    playing: bool,
}
impl Session {
    fn down(&self) -> bool {
        unsafe {
            let mut v = vec![1.0; self.channels.GetChannelCount().unwrap_or(0) as usize];
            !v.is_empty() && self.channels.GetAllVolumes(&mut v).is_ok() && v.iter().all(|v| *v == FLOOR)
        }
    }
    fn turn(&self, to: f32) {
        unsafe {
            let v = vec![to; self.channels.GetChannelCount().unwrap_or(0) as usize];
            let _ = self.channels.SetAllVolumes(&v, std::ptr::null());
        }
    }
}
/// The sessions of all programs but ours, on all outputs, and the output that is used if nobody chooses.
fn sessions() -> Result<(Vec<Session>, String)> {
    unsafe {
        let e = enumerator()?;
        let usual = e.GetDefaultAudioEndpoint(eRender, eMultimedia).and_then(|d| d.GetId()).map(take).unwrap_or_default();
        let all = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut out = vec![];
        for d in (0..all.GetCount()?).filter_map(|i| all.Item(i).ok()) {
            let Ok(list) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).and_then(|m| m.GetSessionEnumerator()) else { continue };
            let output = d.GetId().map(take).unwrap_or_default();
            for i in 0..list.GetCount().unwrap_or(0) {
                let Ok(control) = list.GetSession(i).and_then(|c| c.cast::<IAudioSessionControl2>()) else { continue };
                let (Ok(channels), Ok(state)) = (control.cast(), control.GetState()) else { continue };
                let pid = control.GetProcessId().unwrap_or(0);
                if state == AudioSessionStateExpired || pid == 0 || pid == std::process::id() || control.IsSystemSoundsSession() == S_OK {
                    continue;
                }
                let key = process_path(pid).map(|p| key(&p)).unwrap_or_default();
                out.push(Session { control, channels, pid, key, output: output.clone(), playing: state == AudioSessionStateActive });
            }
        }
        Ok((out, usual))
    }
}
/// Which process started which.
fn parents() -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(s, &mut e).is_ok();
        while more {
            out.insert(e.th32ProcessID, e.th32ParentProcessID);
            more = Process32NextW(s, &mut e).is_ok();
        }
        let _ = CloseHandle(s);
    }
    out
}

/// Windows keeps the volumes of an app when it ends, for the next time it starts. Ours must not be among them: without us
/// the app would be silent. It writes them down a moment after the end, and an app that is running does not mind.
fn sweep() {
    const KEPT: &str = r"Software\Microsoft\Internet Explorer\LowRegistry\Audio\PolicyConfig\PropertyStore";
    const VOLUMES: &str = "{219ED5A0-9CBF-4F3A-B927-37C9E5C5F14F}";
    const CHANNELS: &str = "4";
    for k in reg_keys(HKEY_CURRENT_USER, KEPT) {
        let path = format!(r"{KEPT}\{k}\{VOLUMES}");
        if reg_bytes(HKEY_CURRENT_USER, &path, CHANNELS).is_some_and(|v| ours(&v)) {
            reg_delete(HKEY_CURRENT_USER, &path, CHANNELS);
        }
    }
}
/// A list of floating point numbers as Windows writes it down, and all of them our mark.
fn ours(kept: &[u8]) -> bool {
    const LIST: [u8; 2] = [0x04, 0x20];
    const HEAD: usize = 24;
    let numbers = kept.get(HEAD..).unwrap_or_default().as_chunks::<4>();
    kept.starts_with(&LIST) && !numbers.0.is_empty() && numbers.1.is_empty() && numbers.0.iter().all(|n| f32::from_le_bytes(*n) == FLOOR)
}
/// The same as `give_back`, for programs that do nothing else with sound.
pub fn give_back_now() {
    let t = std::thread::spawn(|| {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        give_back();
    });
    let _ = t.join();
}
/// Whatever became of the copy of us that turned them down: every app plays by itself again.
fn give_back() {
    for s in sessions().map(|s| s.0).unwrap_or_default().iter().filter(|s| s.down()) {
        s.turn(1.0);
    }
    sweep();
}

/// What becomes of the sessions while nobody looks. It is called on a thread of Windows.
#[implement(IAudioSessionNotification, IAudioSessionEvents)]
struct Ear(Box<dyn Fn(Heard)>);
enum Heard {
    /// This process has a new one.
    New(u32),
    /// It begins to play, pauses, or has ended.
    State,
    /// Its channels were changed, and not to what we make them.
    Up,
}
impl IAudioSessionNotification_Impl for Ear_Impl {
    fn OnSessionCreated(&self, new: Ref<IAudioSessionControl>) -> Result<()> {
        self.0(Heard::New(unsafe { new.ok()?.cast::<IAudioSessionControl2>()?.GetProcessId().unwrap_or(0) }));
        Ok(())
    }
}
impl IAudioSessionEvents_Impl for Ear_Impl {
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        self.0(Heard::State);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        self.0(Heard::State);
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, n: u32, volumes: *const f32, _: u32, _: *const GUID) -> Result<()> {
        // SAFETY: Windows says how many there are.
        if volumes.is_null() || unsafe { std::slice::from_raw_parts(volumes, n as usize) }.iter().any(|v| *v != FLOOR) {
            self.0(Heard::Up);
        }
        Ok(())
    }
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
}
/// The apps that have a stream, for those who hear of something first.
type Loud = Arc<Mutex<Vec<(u32, Arc<Now>)>>>;

/// Looks after the streams: which there should be, and which apps are turned down.
struct Keeper {
    levels: Arc<Mutex<Levels>>,
    changed: Changed,
    tx: Sender<Msg>,
    streams: Vec<Stream>,
    loud: Loud,
    /// The apps that are turned down, by which we hear what becomes of them. Kept for the events.
    ears: Vec<(IAudioSessionControl2, IAudioSessionEvents)>,
    /// Apps that are as loud as usual again, and until when they stay.
    linger: HashMap<String, Instant>,
    /// The processes that were turned down when we last looked.
    down: HashSet<u32>,
    /// How often Windows would not hand out the sound of an app, one time after the other.
    tries: HashMap<String, u8>,
    /// When to look into what Windows keeps, or once more for an app.
    sweeps: Vec<Instant>,
}
/// Hears of new sessions and outputs, until it is dropped.
struct Watch {
    e: IMMDeviceEnumerator,
    outputs: IMMNotificationClient,
    managers: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
}
impl Watch {
    /// Whatever may bring an app up again silences its stream at once. It takes a look to go on.
    fn new(tx: &Sender<Msg>, loud: &Loud) -> Result<Watch> {
        unsafe {
            let all = {
                let (tx, loud) = (tx.clone(), loud.clone());
                move || {
                    // Apps move to another output, and are new there.
                    loud.lock().unwrap_or_else(|e| e.into_inner()).iter().for_each(|l| l.1.mute());
                    let _ = tx.send(Msg::Outputs);
                }
            };
            let (e, outputs) = (enumerator()?, Listener(Box::new(all)).into());
            let mut w = Watch { e, outputs, managers: vec![] };
            w.e.RegisterEndpointNotificationCallback(&w.outputs)?;
            let all = w.e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for d in (0..all.GetCount()?).filter_map(|i| all.Item(i).ok()) {
                let Ok(m) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
                let (tx, loud) = (tx.clone(), loud.clone());
                let new: IAudioSessionNotification = Ear(Box::new(move |what| {
                    if let Heard::New(pid) = what {
                        let loud = loud.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        let among: HashSet<u32> = loud.iter().map(|l| l.0).collect();
                        let its = if among.contains(&pid) || among.is_empty() { Some(pid) } else { belongs(pid, &among, &parents()) };
                        loud.iter().filter(|l| Some(l.0) == its).for_each(|l| l.1.mute());
                    }
                    let _ = tx.send(Msg::Look);
                }))
                .into();
                let _ = m.RegisterSessionNotification(&new);
                // Windows tells of new ones only once the old ones were counted.
                let _ = m.GetSessionEnumerator().and_then(|l| l.GetCount());
                w.managers.push((m, new));
            }
            Ok(w)
        }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            for (m, new) in &self.managers {
                let _ = m.UnregisterSessionNotification(new);
            }
            let _ = self.e.UnregisterEndpointNotificationCallback(&self.outputs);
        }
    }
}

impl Keeper {
    fn run(mut self, rx: Receiver<Msg>) {
        // Before anything else: what an earlier copy may have left behind.
        sweep();
        let mut watch = None;
        let mut next = Msg::Look;
        let done = loop {
            let mut outputs = matches!(next, Msg::Outputs) || watch.is_none();
            while let Ok(m) = rx.try_recv() {
                match m {
                    Msg::Stop(_) => {
                        next = m;
                        break;
                    }
                    m => outputs |= matches!(m, Msg::Outputs),
                }
            }
            if let Msg::Stop(done) = next {
                break Some(done);
            }
            if outputs {
                // First hear, then look, or something could happen in between.
                watch = Watch::new(&self.tx, &self.loud).ok();
            }
            self.pass();
            let now = Instant::now();
            let times = self.sweeps.len();
            self.sweeps.retain(|t| *t > now);
            if self.sweeps.len() < times {
                sweep();
            }
            let wake = self.linger.values().chain(&self.sweeps).min().copied();
            if wake.is_none() && self.wanted().is_empty() {
                // Nothing left to do or to hear of, until somebody wants something again.
                watch = None;
            }
            next = match wake.map_or_else(|| rx.recv().map_err(|_| RecvTimeoutError::Disconnected), |t| rx.recv_timeout(t.saturating_duration_since(now))) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => Msg::Look,
                Err(_) => break None,
            };
        };
        drop(watch);
        self.end(|_| true);
        self.deaf();
        give_back();
        if let Some(d) = done {
            let _ = d.send(());
        }
    }
    fn wanted(&self) -> MutexGuard<'_, Levels> {
        self.levels.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn deaf(&mut self) {
        for (c, e) in self.ears.drain(..) {
            let _ = unsafe { c.UnregisterAudioSessionNotification(&e) };
        }
    }
    fn tell_ears(&self) {
        *self.loud.lock().unwrap_or_else(|e| e.into_inner()) = self.streams.iter().map(|s| (s.pid, s.now.clone())).collect();
    }
    /// These apps play by themselves again.
    fn end(&mut self, which: impl Fn(&Stream) -> bool) {
        let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut self.streams).into_iter().partition(|s| which(s));
        self.streams = stay;
        if gone.is_empty() {
            return;
        }
        self.tell_ears();
        gone.iter().for_each(|s| s.now.end());
        let (parents, among) = (parents(), gone.iter().map(|s| s.pid).collect());
        for s in sessions().map(|s| s.0).unwrap_or_default() {
            if belongs(s.pid, &among, &parents).is_some() && s.down() {
                s.turn(1.0);
            }
        }
        gone.into_iter().for_each(|s| drop(s.thread.join()));
    }

    /// Make it so: everything that is wanted, and nothing else.
    fn pass(&mut self) {
        let now = Instant::now();
        // As loud as usual: that is over after a while.
        let mut levels = self.wanted().clone();
        for (k, l) in &levels {
            if *l > 1.0 {
                self.linger.remove(k);
            } else {
                self.linger.entry(k.clone()).or_insert(now + LINGER);
            }
        }
        let over: Vec<_> = self.linger.extract_if(|_, t| *t <= now).map(|l| l.0).collect();
        for k in &over {
            levels.remove(k);
            // Not if somebody has just changed their mind.
            let mut wanted = self.levels.lock().unwrap_or_else(|e| e.into_inner());
            if wanted.get(k).is_some_and(|l| *l <= 1.0) {
                wanted.remove(k);
            }
        }
        // Whatever is heard from here on needs another look.
        let mutes: HashMap<u32, u32> = self.streams.iter().map(|s| (s.pid, s.now.mutes.load(SeqCst))).collect();
        let Ok((all, usual)) = sessions() else {
            self.sweeps.push(now + Duration::from_millis(700));
            return;
        };
        let parents = if levels.is_empty() && self.streams.is_empty() { HashMap::new() } else { parents() };
        let among: HashSet<u32> = all.iter().filter(|s| levels.contains_key(&s.key)).map(|s| s.pid).collect();
        // One of these has started us: its sound would have ours in it.
        let mine = belongs(std::process::id(), &among, &parents);
        // Process → its program, and the output it plays on.
        let mut roots: BTreeMap<u32, (String, String)> = BTreeMap::new();
        for s in &all {
            let Some(root) = belongs(s.pid, &among, &parents).filter(|r| Some(*r) != mine) else { continue };
            let key = all.iter().find(|a| a.pid == root).map(|a| a.key.clone()).unwrap_or_default();
            let r = roots.entry(root).or_insert((key, String::new()));
            // Where it can be heard; the usual output if it is heard there too.
            if s.playing && (r.1.is_empty() || s.output == usual) {
                r.1.clone_from(&s.output);
            }
        }
        // One was closed. Windows takes its time to write down its volumes.
        if self.down.iter().any(|p| !all.iter().any(|s| s.pid == *p)) {
            self.sweeps.extend([600, 4000].map(|ms| now + Duration::from_millis(ms)));
        }
        // Those that are not wanted any more, have ended, or play somewhere else now.
        self.end(|s| s.thread.is_finished() || roots.get(&s.pid).is_none_or(|r| !r.1.is_empty() && r.1 != s.output));
        for (pid, (key, output)) in &roots {
            let level = levels.get(key).copied().unwrap_or(1.0);
            if let Some(s) = self.streams.iter().find(|s| s.pid == *pid) {
                s.now.level.store(level.to_bits(), SeqCst);
                continue;
            }
            // An app that is silent gets a stream when it plays something.
            if output.is_empty() {
                continue;
            }
            let tx = self.tx.clone();
            match Stream::new(*pid, output, level, move || drop(tx.send(Msg::Look))) {
                Ok(s) => {
                    self.streams.push(s);
                    self.tries.remove(key);
                }
                Err(_) => {
                    // It may just have ended, or its output has. But if Windows does not hand it out, it stays as loud
                    // as it is, and says so.
                    let tries = self.tries.entry(key.clone()).or_default();
                    *tries += 1;
                    if *tries < 4 {
                        self.sweeps.push(now + Duration::from_millis(700));
                    } else {
                        self.tries.remove(key);
                        self.wanted().remove(key);
                        (self.changed)();
                    }
                }
            }
        }
        self.tell_ears();
        // Down with those we play, up with all others that carry our mark.
        let played: HashSet<u32> = self.streams.iter().map(|s| s.pid).collect();
        let mut told = HashSet::new();
        let mut active = HashSet::new();
        self.deaf();
        self.down.clear();
        for s in all {
            let Some(root) = belongs(s.pid, &played, &parents) else {
                if s.down() {
                    s.turn(1.0);
                }
                continue;
            };
            self.down.insert(s.pid);
            let Some(stream) = self.streams.iter().find(|s| s.pid == root) else { continue };
            // The stream should not have to wait for us to look.
            let (now, tx) = (stream.now.clone(), self.tx.clone());
            let e: IAudioSessionEvents = Ear(Box::new(move |what| {
                match what {
                    Heard::Up => now.mute(),
                    _ => now.rest(false),
                }
                let _ = tx.send(Msg::Look);
            }))
            .into();
            let hears = unsafe { s.control.RegisterAudioSessionNotification(&e) }.is_ok();
            // Only now, or something could happen between the two, and nobody would know.
            if !s.down() {
                s.turn(FLOOR);
                told.insert(root);
            }
            if hears {
                if unsafe { s.control.GetState() }.is_ok_and(|s| s == AudioSessionStateActive) {
                    active.insert(root);
                }
                self.ears.push((s.control, e));
            }
        }
        for s in &self.streams {
            // Also if it was silenced and is down after all: it may have been up in between.
            if told.contains(&s.pid) || s.now.from.load(SeqCst) == i64::MAX {
                s.now.hear(clock() + DOWN_AFTER, mutes.get(&s.pid).copied().unwrap_or(0));
            }
            s.now.rest(!active.contains(&s.pid));
        }
    }
}

/// What a stream is told while it runs.
struct Now {
    level: AtomicU32,
    /// Only sound from between these is played: the app was down then.
    from: AtomicI64,
    until: AtomicI64,
    /// How often it was silenced because the app may be up again.
    mutes: AtomicU32,
    /// The app is silent.
    rest: AtomicBool,
    end: AtomicBool,
    wake: HANDLE,
}
// SAFETY: the handle of an event may be used from any thread.
unsafe impl Send for Now {}
unsafe impl Sync for Now {}
impl Now {
    fn rest(&self, on: bool) {
        if self.rest.swap(on, SeqCst) && !on {
            let _ = unsafe { SetEvent(self.wake) };
        }
    }
    fn mute(&self) {
        // The end is a matter of milliseconds, and expected.
        if !self.end.load(SeqCst) {
            self.mutes.fetch_add(1, SeqCst);
            self.from.store(i64::MAX, SeqCst);
        }
    }
    /// The app is down from then on, unless it was silenced again since there were so many `mutes`.
    fn hear(&self, from: i64, mutes: u32) {
        self.from.store(from, SeqCst);
        if self.mutes.load(SeqCst) != mutes {
            self.from.store(i64::MAX, SeqCst);
        }
    }
    /// The app is about to be turned up.
    fn end(&self) {
        self.until.store(clock() + UP_AFTER, SeqCst);
        self.end.store(true, SeqCst);
        let _ = unsafe { SetEvent(self.wake) };
    }
}
impl Drop for Now {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.wake) };
    }
}
struct Stream {
    pid: u32,
    output: String,
    now: Arc<Now>,
    thread: std::thread::JoinHandle<()>,
}
impl Stream {
    /// Silent at first. `look` is called when somebody should look: a sound is too loud to be from an app that is down.
    fn new(pid: u32, output: &str, level: f32, look: impl Fn() + Send + 'static) -> Result<Stream> {
        let wake = unsafe { CreateEventW(None, false, false, None)? };
        let now = Arc::new(Now {
            level: AtomicU32::new(level.to_bits()),
            from: AtomicI64::new(i64::MAX),
            until: AtomicI64::new(i64::MAX),
            mutes: AtomicU32::new(0),
            rest: AtomicBool::new(false),
            end: AtomicBool::new(false),
            wake,
        });
        let (tx, rx) = channel();
        let (its, to) = (now.clone(), HSTRING::from(output));
        let thread = std::thread::Builder::new().name("louder app".into()).stack_size(256 * 1024).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let ends = match Ends::open(pid, &to) {
                Ok(e) => e,
                Err(e) => return drop(tx.send(Err(e))),
            };
            let _ = tx.send(Ok(()));
            // It ends with an error when the output is gone. Then another look finds out what to do.
            let _ = ends.play(&its, &look);
            look();
        });
        let thread = thread.map_err(|_| Error::from(E_FAIL))?;
        rx.recv_timeout(Duration::from_secs(4)).map_err(|_| Error::from(E_FAIL))??;
        Ok(Stream { pid, output: output.into(), now, thread })
    }
}

/// The time by which Windows says when a sound was played, in 100 ns.
fn clock() -> i64 {
    let (mut n, mut hz) = (0, 1);
    unsafe {
        let _ = QueryPerformanceCounter(&mut n);
        let _ = QueryPerformanceFrequency(&mut hz);
    }
    (n as i128 * 10_000_000 / hz.max(1) as i128) as i64
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}
/// What a process and those it started play.
struct Tap {
    client: IAudioClient,
    packets: IAudioCaptureClient,
    /// There are some.
    came: HANDLE,
}
impl Tap {
    fn open(pid: u32, rate: u32) -> Result<Tap> {
        unsafe {
            let client = whole(pid)?;
            let size = size_of::<Frame>() as u16;
            let pair = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: rate, nAvgBytesPerSec: rate * size as u32, nBlockAlign: size, wBitsPerSample: 32, cbSize: 0 };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, &pair, None)?;
            let t = Tap { packets: client.GetService()?, client, came: CreateEventW(None, false, false, None)? };
            t.client.SetEventHandle(t.came)?;
            t.client.Start()?;
            Ok(t)
        }
    }
}
impl Drop for Tap {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
            let _ = CloseHandle(self.came);
        }
    }
}
fn whole(pid: u32) -> Result<IAudioClient> {
    unsafe {
        let mut p = AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, ..Default::default() };
        p.Anonymous.ProcessLoopbackParams = AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE };
        // It points to something that is not on the heap, so it must not be cleared.
        let mut v = ManuallyDrop::new(PROPVARIANT::default());
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB { cbSize: size_of_val(&p) as u32, pBlobData: &raw mut p as *mut u8 };
        let (tx, rx) = channel();
        let done: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*v), &done)?;
        rx.recv_timeout(Duration::from_secs(3)).map_err(|_| Error::from(E_FAIL))?;
        let (mut hr, mut out) = (E_FAIL, None);
        op.GetActivateResult(&mut hr, &mut out)?;
        hr.ok()?;
        out.ok_or(Error::from(E_FAIL))?.cast()
    }
}

/// Both ends of a stream: the app, and the output.
struct Ends {
    pid: u32,
    tap: Tap,
    to: IAudioClient,
    given: IAudioRenderClient,
    room: u32,
    channels: usize,
    rate: u32,
    period: usize,
}
impl Drop for Ends {
    fn drop(&mut self) {
        unsafe {
            let _ = self.to.Stop();
        }
    }
}
impl Ends {
    fn open(pid: u32, output: &HSTRING) -> Result<Ends> {
        unsafe {
            let to: IAudioClient = enumerator()?.GetDevice(output)?.Activate(CLSCTX_ALL, None)?;
            let f = to.GetMixFormat()?;
            let (channels, rate, bits) = ((*f).nChannels as usize, (*f).nSamplesPerSec, (*f).wBitsPerSample);
            // Windows need not remember our volume: it is always all of it.
            let r = to.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_NOPERSIST, 1_000_000, 0, f, Some(&OURS));
            CoTaskMemFree(Some(f as _));
            r?;
            // The shared mix is always 32-bit float.
            if bits != 32 || channels == 0 {
                return Err(AUDCLNT_E_UNSUPPORTED_FORMAT.into());
            }
            let mut period = 0;
            to.GetDevicePeriod(Some(&mut period), None)?;
            // So that it is not listed among the apps, and stays as loud during a call: it may be the call.
            if let Ok(c) = to.GetService::<IAudioSessionControl>() {
                let _ = c.SetGroupingParam(&OURS, std::ptr::null());
                let _ = c.cast::<IAudioSessionControl2>().and_then(|c| c.SetDuckingPreference(true));
            }
            Ok(Ends { pid, tap: Tap::open(pid, rate)?, given: to.GetService()?, room: to.GetBufferSize()?, to, channels, rate, period: (rate as i64 * period / 10_000_000) as usize })
        }
    }
    fn play(mut self, now: &Now, look: &dyn Fn()) -> Result<()> {
        unsafe {
            let mut task = 0;
            let _ = AvSetMmThreadCharacteristicsW(w!("Audio"), &mut task);
            let (mut louder, mut queue) = (Louder::new(self.rate as f32), Queue::new(self.period));
            let (mut sound, mut made) = (vec![], vec![]);
            // Since when the app is silent, and since when we are to end.
            let (mut silent, mut ends) = (None, None::<Instant>);
            let mut looked = None::<Instant>;
            self.to.Start()?;
            loop {
                let _ = WaitForMultipleObjects(&[self.tap.came, now.wake], false, if ends.is_some() { 20 } else { 1000 });
                if now.end.load(SeqCst) && ends.get_or_insert_with(Instant::now).elapsed() > LEAVE {
                    return Ok(());
                }
                if !now.rest.load(SeqCst) {
                    silent = None;
                } else if silent.get_or_insert_with(Instant::now).elapsed() > REST && ends.is_none() {
                    // Not a single step until there is something to hear again.
                    let _ = self.tap.client.Stop();
                    self.to.Stop()?;
                    self.to.Reset()?;
                    while now.rest.load(SeqCst) && !now.end.load(SeqCst) {
                        WaitForSingleObject(now.wake, INFINITE);
                    }
                    if now.end.load(SeqCst) {
                        return Ok(());
                    }
                    // Once stopped, the old one never says a word again.
                    self.tap = Tap::open(self.pid, self.rate)?;
                    self.to.Start()?;
                    (louder, silent) = (Louder::new(self.rate as f32), None);
                    continue;
                }
                while self.tap.packets.GetNextPacketSize()? > 0 {
                    let (mut p, mut n, mut flags, mut when) = (std::ptr::null_mut(), 0, 0, 0u64);
                    self.tap.packets.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut when))?;
                    sound.clear();
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                        sound.resize(n as usize, [0.0; 2]);
                    } else {
                        sound.extend_from_slice(std::slice::from_raw_parts(p as *const Frame, n as usize));
                    }
                    self.tap.packets.ReleaseBuffer(n)?;
                    let (when, long) = (when as i64, n as i64 * 10_000_000 / self.rate as i64);
                    let down = when >= now.from.load(SeqCst) && when + long <= now.until.load(SeqCst);
                    if !louder.pass(&mut sound, f32::from_bits(now.level.load(SeqCst)), down) && looked.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
                        looked = Some(Instant::now());
                        look();
                    }
                    let (silence, n) = queue.take(self.to.GetCurrentPadding()? as usize, sound.len());
                    made.clear();
                    made.resize(silence, [0.0; 2]);
                    stretch(&sound, n, &mut made);
                    self.give(&made)?;
                }
            }
        }
    }
    fn give(&self, sound: &[Frame]) -> Result<()> {
        unsafe {
            let n = (sound.len() as u32).min(self.room - self.to.GetCurrentPadding()?);
            if n == 0 {
                return Ok(());
            }
            let out = std::slice::from_raw_parts_mut(self.given.GetBuffer(n)? as *mut f32, n as usize * self.channels);
            for (out, [l, r]) in out.chunks_exact_mut(self.channels).zip(sound) {
                match out {
                    [one] => *one = (l + r) / 2.0,
                    [a, b, rest @ ..] => {
                        (*a, *b) = (*l, *r);
                        rest.fill(0.0);
                    }
                    [] => {}
                }
            }
            self.given.ReleaseBuffer(n, 0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_was_chosen_comes_back_when_it_is_switched_on_again() {
        if !possible() {
            return;
        }
        let levels = Levels::from([("a.exe".into(), 2.0), ("b.exe".into(), 1.5)]);
        // Somebody to talk to, or a real one would begin to work.
        let (tx, _rx) = channel();
        let mut b = Booster { levels: Default::default(), off: Some(levels.clone()), changed: Arc::new(|| {}), keeper: Some(tx) };
        assert_eq!((b.level("a.exe"), b.louder()), (1.0, levels.clone()));
        b.switch(true);
        assert_eq!((b.level("a.exe"), b.level("b.exe"), b.louder()), (2.0, 1.5, levels.clone()));
        b.switch(false);
        assert_eq!((b.level("a.exe"), b.louder()), (1.0, levels));
        // Another volume is chosen by hand meanwhile.
        b.set(r"C:\B.exe", 0.4);
        b.switch(false);
        b.switch(true);
        assert_eq!((b.level("a.exe"), b.level("b.exe"), b.louder()), (2.0, 1.0, Levels::from([("a.exe".into(), 2.0)])));
    }
    #[test]
    fn only_our_own_mark_is_taken_out_of_what_windows_keeps() {
        let kept = |v: &[f32]| [&[4u8, 0x20][..], &[0; 6], &[0x18], &[0; 15], &v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()].concat();
        // As Windows wrote it down: 04200000000000001800000000000000 0000000000000000 6f12833a 6f12833a.
        assert_eq!(kept(&[FLOOR, FLOOR])[24..], [0x6f, 0x12, 0x83, 0x3a, 0x6f, 0x12, 0x83, 0x3a]);
        assert!(ours(&kept(&[FLOOR, FLOOR])) && ours(&kept(&[FLOOR; 6])));
        for other in [&[1.0, 1.0][..], &[FLOOR, 1.0], &[0.0, 0.0], &[0.0011, 0.0011], &[]] {
            assert!(!ours(&kept(other)), "{other:?}");
        }
        assert!(!ours(&[]) && !ours(&FLOOR.to_le_bytes()));
    }
}

//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use smooth_core::agents::Agent;
use smooth_core::color::Color;
use smooth_core::date::{self, Date};
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::lyrics::Lyrics;
use smooth_core::projects::Project;
use smooth_core::removal::Remove;
use smooth_core::song::{self, Song};
use smooth_core::sketch::Sketch;
use smooth_core::stash::{is_shot, Picture, StashKind};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, thread, to_local};
use smooth_platform::Post;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    Key(os::keys::Key),
    Playing(os::media::Playing),
    Players(Vec<os::media::Player>),
    Levels([f32; os::audio::BANDS]),
    /// The words of a song, or that it has none; an error if nobody answered.
    Lyrics(Song, Result<Option<Arc<Lyrics>>, ()>),
    Sound(os::audio::Sound),
    Net(os::net::Net),
    /// How the switches of Windows stand, and what it would not do.
    Switches((os::switches::Switches, Option<os::switches::Refused>)),
    Screens(Vec<os::power::Screen>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Tray(os::tray::Event),
    Windows(os::wins::Change),
    Stats(os::stats::Stats),
    Top(Vec<os::stats::Process>),
    Release(crate::update::Answer),
    /// The new version is here and works, or what went wrong.
    Fetched(Result<smooth_core::release::Version, String>),
    /// It has taken the place of this one, which can end.
    Swapped(Result<(), String>),
    /// How much memory the cleaning gave.
    Freed(u64),
    Copied(Copied),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    /// What VS Code had open lately; `None` without it.
    Projects(Option<Vec<Project>>),
    Weather(Option<Weather>),
    Towns(Vec<Town>),
    Events(Vec<Event>),
    Github(Vec<(Date, u8, u32)>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// A picture was retouched and is a new one now, or that did not work. First which one it was.
    Retouched(u64, Option<Copied>, crate::state::Then),
    /// Where a picture was saved.
    Saved(Option<String>),
    /// How an upload goes on.
    Upload(u64, crate::zone::Step),
    /// Files were chosen, to go that way.
    Chosen(crate::zone::Way, Vec<String>),
    /// A phone can come in now, or why it cannot.
    Shared(Result<os::share::Sharing, crate::zone::Trouble>),
    Talk(os::share::News),
    /// What came from a phone could not be put where it was to stay.
    Undecided,
    /// How much there is of what is being dragged here.
    Weighed(crate::guest::Weight),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
    /// Going to another desktop works now, or no longer does.
    Desks,
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads. What was asked
/// for last comes first: that is what is on the screen now.
pub struct Loader(Arc<(Mutex<Vec<(String, Option<isize>)>>, Condvar)>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let all = Arc::new((Mutex::new(vec![]), Condvar::new()));
        for _ in 0..4 {
            let (all, link) = (all.clone(), link.clone());
            thread("pictures", move || loop {
                let mut list = all.1.wait_while(all.0.lock().unwrap(), |l: &mut Vec<(String, Option<isize>)>| l.is_empty()).unwrap();
                let Some((key, window)) = list.pop() else { continue };
                drop(list);
                let p = crate::icons::load(&key, window);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(all)
    }
    pub fn load(&self, key: String, window: Option<isize>) {
        self.0 .0.lock().unwrap().push((key, window));
        self.0 .1.notify_one();
    }
}

pub struct Copied {
    pub kind: StashKind,
    /// The file that says how a text looked.
    pub rich: Option<String>,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let mut sequence = 0;
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, rich: None, picture: None, small: None });
            let c = os::clipboard::read_changed(0, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Rich(t, looks) => {
                    let rich = keep_looks(&t, &looks);
                    plain(StashKind::Text(t)).map(|c| Copied { rich, ..c })
                }
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, is_shot(&from, os::keys::since_snip())),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), is_shot(&from, os::keys::since_snip())),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// Another picture made of one in the list. Every pixel of it is touched, so nobody waits for that here.
pub fn retouch(link: &Link, of: u64, path: String, sketch: Sketch, shot: bool, then: crate::state::Then) {
    let link = link.clone();
    thread("retouch", move || {
        let made = os::image::load(&path, 0).ok().map(|p| sketch.finish(p.w, p.h, &p.bgra));
        let made = made.and_then(|(w, h, bgra)| keep_picture(&Pixels { w, h, bgra }, None, shot));
        link.send(Msg::Retouched(of, made, then));
    });
}
/// Put a picture among those of the user, in a folder of ours.
pub fn save_picture(link: &Link, path: String) {
    let link = link.clone();
    thread("save", move || {
        let save = || {
            let dir = os::apps::pictures()?.join(smooth_core::APP);
            std::fs::create_dir_all(&dir).ok()?;
            let name = std::path::Path::new(&path).file_name()?.to_string_lossy().into_owned();
            let to = dir.join(smooth_core::share::free(&name, |n| dir.join(n).exists()));
            std::fs::copy(&path, &to).ok()?;
            Some(to.to_string_lossy().into_owned())
        };
        link.send(Msg::Saved(save()));
    });
}

/// A quick sum that differs for different contents.
fn sum(start: u64, b: &[u8]) -> u64 {
    let step = |h: u64, v: u64| (h.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    let (words, rest) = b.as_chunks::<8>();
    rest.iter().fold(words.iter().fold(start, |h, c| step(h, u64::from_le_bytes(*c))), |h, c| step(h, *c as u64))
}
/// How a text looked goes into a file, as it may be a hundred times longer than the text itself.
fn keep_looks(text: &str, looks: &[u8]) -> Option<String> {
    let dir = data_dir().join("stash");
    let path = dir.join(format!("text-{:016x}.html", sum(sum(looks.len() as u64, looks), text.as_bytes())));
    if !path.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        smooth_core::store::write_atomic(&path, looks).ok()?;
    }
    Some(path.to_string_lossy().into_owned())
}

/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, shot: bool) -> Option<Copied> {
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    // An odd pixel at the end does not count: names given by earlier versions would change.
    let own = dir.join(format!("{:016x}", sum(p.w as u64 * 31 + p.h as u64, p.bgra.as_chunks::<8>().0.as_flattened())));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => smooth_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        rich: None,
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

#[derive(Clone, Copy)]
pub struct StatsAsk {
    pub disks: bool,
    pub disk_activity: bool,
    /// Also list which programs take the most.
    pub top: bool,
}

/// Measures the computer when asked.
pub fn stats(link: &Link) -> Sender<StatsAsk> {
    let (tx, rx) = channel::<StatsAsk>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = StatsAsk { top: ask.top || next.top, ..next };
            }
            // The list first: a disk that has to wake up can hold up the rest for seconds.
            if ask.top {
                link.send(Msg::Top(s.top(6)));
            }
            link.send(Msg::Stats(s.sample(ask.disks, ask.disk_activity)));
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(a) = v.iter_mut().find(|a| smooth_core::tasks::same_steam_game(&a.id, &a.name, &g.id, &g.name)) {
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| smooth_core::search::fold(c).to_lowercase()).collect::<String>());
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
/// Have the icons of all apps on the disk, so that Start has them at once. Costs something only the first
/// time and after a while, and then takes it easy.
pub fn keep_icons(ids: Vec<String>) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    thread("icons", move || {
        os::util::low_priority();
        std::thread::sleep(Duration::from_secs(4));
        for id in ids {
            if TURN.load(SeqCst) != turn {
                return;
            }
            if crate::icons::keep(&id) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        crate::icons::sweep();
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn projects(link: &Link) {
    let link = link.clone();
    thread("projects", move || link.send(Msg::Projects(os::vscode::projects())));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
pub fn files(link: &Link, query: String) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 24;
        // With so many there is no need to trouble the index of Windows.
        const ENOUGH: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        if let Some(path) = os::files::typed_path(&query) {
            let hits = os::files::at(&path, MAX);
            if current() {
                link.send(Msg::Files(query, hits));
            }
            return;
        }
        // What is in memory first, then what only the index of Windows knows.
        let mut hits = os::files::quick(&query, MAX);
        // The names may be some minutes old.
        hits.retain(|h| std::fs::symlink_metadata(&h.path).is_ok());
        if !hits.is_empty() && current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < ENOUGH && current() {
            for h in os::files::search(&query, MAX).unwrap_or_default() {
                if hits.len() < MAX && !hits.iter().any(|x| x.path.eq_ignore_ascii_case(&h.path)) {
                    hits.push(h);
                }
            }
            if current() {
                link.send(Msg::Files(query.clone(), hits.clone()));
            }
        }
        if hits.len() < ENOUGH && current() {
            let more = os::files::elsewhere(&query, MAX - hits.len());
            if !more.is_empty() && current() {
                hits.extend(more);
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let link = link.clone();
    thread("weather", move || link.send(Msg::Weather(os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
pub fn towns(link: &Link, name: &str) {
    // It knows `zh`, but not `zh-tw`.
    let lang = smooth_core::i18n::language_code().split('-').next().unwrap_or("en");
    let url = format!("https://geocoding-api.open-meteo.com/v1/search?count=6&language={lang}&name={}", smooth_core::search::encode(name));
    let link = link.clone();
    thread("towns", move || link.send(Msg::Towns(os::web::get(&url).map(|j| feeds::towns(&j)).unwrap_or_default())));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Look for the words of a song. Only the last one asked for counts.
pub fn lyrics(link: &Link, song: Song) {
    static TURN: AtomicU64 = AtomicU64::new(0);
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    let link = link.clone();
    thread("lyrics", move || {
        os::util::low_priority();
        if let Some(words) = words(&song, &|url| os::web::get(url), &|| TURN.load(SeqCst) == turn) {
            link.send(Msg::Lyrics(song, words));
        }
    });
}
/// Ask in every way there is, one after another, until something surely fits. `None` when nobody waits any more.
fn words(song: &Song, get: &dyn Fn(&str) -> windows::core::Result<String>, wanted: &dyn Fn() -> bool) -> Option<Result<Option<Arc<Lyrics>>, ()>> {
    let readings = song::readings(song);
    let (mut all, mut failed) = (Vec::<song::Found>::new(), 0);
    for url in song::asks(song, &readings) {
        if !wanted() {
            return None;
        }
        match get(&url).map(|t| song::found(&t)) {
            Ok(Some(more)) => {
                for f in more {
                    if !all.iter().any(|a| a.id == f.id) {
                        all.push(f);
                    }
                }
            }
            Err(e) if os::web::missing(&e) => {}
            _ => failed += 1,
        }
        if failed > 1 || song::best(song, &readings, &all).is_some_and(|b| b.1 >= song::SURE) {
            break;
        }
    }
    let best = song::best(song, &readings, &all).and_then(|b| Lyrics::parse(b.0.words.as_deref()?)).map(Arc::new);
    // That it has none is only certain once all have answered.
    Some(if best.is_none() && failed > 0 { Err(()) } else { Ok(best) })
}

pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| smooth_core::agents::agents(&r))));
    });
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>) {
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = smooth_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / 8).max(1) as u32, (h / 8).max(1) as u32);
                p.blur(9);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use windows::core::{Error, HRESULT};

    fn yellow() -> Song {
        Song { title: "Yellow".into(), artist: "Coldplay".into(), album: "Parachutes".into(), seconds: 267.0, browser: false }
    }
    const SUNG: &str = r#"{"id":1,"trackName":"Yellow","artistName":"Coldplay","albumName":"Parachutes","duration":267,"syncedLyrics":"[00:33.00]Look at the stars"}"#;
    fn missing() -> Error {
        Error::from_hresult(HRESULT(0x8019_0194u32 as i32))
    }
    fn ask(get: impl Fn(&str) -> windows::core::Result<String>) -> (Result<bool, ()>, u32) {
        let n = Cell::new(0);
        let r = words(
            &yellow(),
            &|u| {
                n.set(n.get() + 1);
                get(u)
            },
            &|| true,
        )
        .unwrap();
        (r.map(|w| w.is_some()), n.get())
    }

    #[test]
    fn asking_ends_with_what_surely_fits() {
        assert_eq!(ask(|_| Ok(SUNG.into())), (Ok(true), 1));
        // Only the search knows it.
        assert_eq!(ask(|u| if u.contains("/get?") { Err(missing()) } else { Ok(format!("[{SUNG}]")) }), (Ok(true), 2));
    }
    #[test]
    fn a_song_without_words_is_not_the_same_as_no_answer() {
        assert_eq!(ask(|_| Err(missing())), (Ok(false), 4));
        assert_eq!(ask(|_| Ok("[]".into())), (Ok(false), 4));
        assert_eq!(ask(|_| Err(Error::empty())), (Err(()), 2), "nobody is there: twice is enough");
        let once = Cell::new(true);
        assert_eq!(ask(|_| if once.replace(false) { Err(Error::empty()) } else { Ok("[]".into()) }), (Err(()), 4), "it may have been that one");
    }
    #[test]
    fn nobody_waits_for_the_song_before() {
        assert!(words(&yellow(), &|_| panic!(), &|| false).is_none());
    }
}

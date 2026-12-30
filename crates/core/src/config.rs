//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::boost;
use crate::chord::{Chord, Refusal};
use crate::color::Color;
use crate::feeds::Town;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(
    /// Where the line that is being sung shows: nowhere, in the pill, or in a small island of its own.
    Lyrics { Off, Pill, Floating }
);
choice!(Glass { Live, Wallpaper, Solid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(MotionSpeed { Normal, Relaxed, Snappy });
choice!(Clock { Auto, H24, H12 });
choice!(Units { Celsius, Fahrenheit });
choice!(Size { Normal, Small, Large, Larger });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Github,
    ScreenTime,
    Wallpaper,
    ShowDesktop,
    /// The screenshot that was just taken. It comes and goes by itself and has no place in the order.
    Shot,
    /// What the drop zone is doing, beside the pill. It comes and goes too.
    Zone,
    /// That something was copied, for a moment, at the end of the row.
    Told,
}

impl Island {
    /// Those that can be put in order.
    pub const ALL: &'static [Island] =
        &[Island::Status, Island::Pill, Island::Apps, Island::Memory, Island::Cpu, Island::Disk, Island::Network, Island::Github, Island::ScreenTime, Island::Wallpaper, Island::ShowDesktop];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

choice!(
    /// What the quick settings can show.
    Tile { Network, Bluetooth, Sound, Power, Hotspot, Airplane, Quiet, Focus, Theme, NightLight, Screenshot, Picker, Captions, Nearby, Cast, Project, Vpn, Accessibility }
);

/// The two places for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shelf {
    Large,
    Small,
}

choice!(
    /// What the quick settings consist of: the two shelves, brightness and volume, the icons in the background.
    Block { Large, Small, Sliders, Background }
);

/// The tiles of the quick settings, in their order, and the order of what the panel consists of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tiles {
    /// From the top. Each is there once.
    pub order: Vec<Block>,
    pub large: Vec<Tile>,
    pub small: Vec<Tile>,
}
impl Tiles {
    /// More large ones would push the sliders off a small screen.
    pub const LARGE_MOST: usize = 6;

    pub fn on(&self, s: Shelf) -> &[Tile] {
        match s {
            Shelf::Large => &self.large,
            Shelf::Small => &self.small,
        }
    }
    pub fn find(&self, t: Tile) -> Option<(Shelf, usize)> {
        [Shelf::Large, Shelf::Small].into_iter().find_map(|s| Some((s, self.on(s).iter().position(|x| *x == t)?)))
    }
    /// Puts it there, or takes it out. Where there is no room for one more, everything stays as it is.
    pub fn put(&mut self, t: Tile, to: Option<(Shelf, usize)>) {
        if matches!(to, Some((Shelf::Large, _))) && self.large.len() >= Self::LARGE_MOST && !self.large.contains(&t) {
            return;
        }
        self.large.retain(|x| *x != t);
        self.small.retain(|x| *x != t);
        if let Some((s, at)) = to {
            let list = if s == Shelf::Large { &mut self.large } else { &mut self.small };
            list.insert(at.min(list.len()), t);
        }
    }
    pub fn place(&self, b: Block) -> usize {
        self.order.iter().position(|x| *x == b).unwrap_or(0)
    }
    /// Puts a part of the panel there among the others.
    pub fn move_to(&mut self, b: Block, at: usize) {
        self.order.retain(|x| *x != b);
        self.order.insert(at.min(self.order.len()), b);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub quick: Tiles,
    pub home: Home,
    pub drop: DropZone,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub sound: SoundCfg,
    pub games: Games,
    pub feeds: Feeds,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// These open our list of copied things.
    pub clips_key: bool,
    pub clips_keys: Chord,
    /// Win+Ctrl+← and → go to another desktop without anything lying over the bar.
    pub desk_keys: bool,
    /// A swipe on the touchpad does the same as these keys.
    pub desk_swipe: bool,
    /// Folders and Win+E open the file manager in here.
    #[serde(alias = "own_apps")]
    pub own_files: bool,
    /// Ctrl+Shift+Esc and Ctrl+Alt+Del open the task manager in here.
    pub own_tasks: bool,
    /// A right click on the desktop opens the menu in here, and Ctrl+V there copies with us.
    pub own_desktop: bool,
    /// These keys open the quick search.
    pub find_key: bool,
    pub find_keys: Chord,
    /// These pick a colour from the screen.
    pub pick_key: bool,
    pub pick_keys: Chord,
    pub clock: Clock,
    pub week_starts_monday: bool,
    /// New versions are fetched and put in place without a question.
    pub updates: bool,
    pub welcomed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0.3 (clear) – 0.95 (nearly solid).
    pub tint: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub style: MotionStyle,
    pub speed: MotionSpeed,
    pub marquee: bool,
    pub album_colour: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// The quick settings and the preview of a screenshot open beside the bar as well, and leave their islands in place.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    pub lyrics: Lyrics,
    /// Switched off in the player. Where they belong stays as it was chosen, for when they are wanted again.
    pub lyrics_off: bool,
    /// Where the island with the lyrics floats, as parts of the room it has: `[0, 0]` is the top left, `[1, 1]` the bottom right.
    pub lyrics_at: [f32; 2],
    /// How large the lyrics are in each of their two places.
    pub lyrics_pill: Fit,
    pub lyrics_floating: Fit,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned. They stand beside the clock and the status.
    pub tray_pins: Vec<String>,
}

impl Bar {
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
    pub const LYRICS_AT: [f32; 2] = [0.5, 0.0];
    /// Where the bar shows them at the moment.
    pub fn lyrics_now(&self) -> Lyrics {
        if self.lyrics_off {
            Lyrics::Off
        } else {
            self.lyrics
        }
    }
    /// How large the lyrics are where they are now.
    pub fn lyrics_fit(&self) -> Fit {
        if self.lyrics == Lyrics::Floating {
            self.lyrics_floating
        } else {
            self.lyrics_pill
        }
    }
    pub fn set_lyrics_fit(&mut self, f: Fit) {
        let f = f.within(self.lyrics);
        *if self.lyrics == Lyrics::Floating { &mut self.lyrics_floating } else { &mut self.lyrics_pill } = f;
    }
}

/// Lines of text: the size of the letters, and the width they have.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fit {
    pub size: f32,
    pub width: f32,
}
impl Fit {
    /// The smallest and the largest. The pill is as high as the bar allows, so its letters end sooner.
    pub fn limits(at: Lyrics) -> [Fit; 2] {
        let (small, large) = if at == Lyrics::Floating { ((11.0, 280.0), (26.0, 900.0)) } else { ((11.0, 140.0), (16.0, 480.0)) };
        [small, large].map(|(size, width)| Fit { size, width })
    }
    fn within(self, at: Lyrics) -> Fit {
        let [a, b] = Fit::limits(at);
        let keep = |v: f32, a: f32, b: f32| if v.is_finite() { v.clamp(a, b).round() } else { a };
        Fit { size: keep(self.size, a.size, b.size), width: keep(self.width, a.width, b.width) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    /// All words of the song beside the panel. Until somebody decides, they are there if the bar shows them too.
    pub lyrics: Option<bool>,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
}

/// Files on their way to a link or a phone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DropZone {
    /// What is dragged onto the pill can go to a link or a phone, not only to the stash.
    pub on: bool,
    /// How long a new link works.
    pub hours: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub units: Units,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
    pub window: Window,
}
/// How large the quick search opens: its width, and how many results show at once.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    pub width: f32,
    pub lines: u32,
}
impl Window {
    pub const LEAST: Window = Window { width: 480.0, lines: 4 };
    pub const MOST: Window = Window { width: 1100.0, lines: 16 };
    pub fn within(self) -> Window {
        let (a, b) = (Window::LEAST, Window::MOST);
        // Single units would only make it tremble under the finger.
        let width = if self.width.is_finite() { ((self.width / 10.0).round() * 10.0).clamp(a.width, b.width) } else { Window::default().width };
        Window { width, lines: self.lines.clamp(a.lines, b.lines) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait at the end of the bar for a moment, to be dragged somewhere, and Windows shows no banner for them.
    pub shots: bool,
    /// A card in the pill when headphones come or go.
    pub headphones: bool,
    /// A word at the end of the bar when something was copied.
    pub copies: bool,
    pub muted: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundCfg {
    /// Apps may be louder than by themselves: their sliders go beyond 100 %.
    pub beyond: bool,
    /// Programs that are louder than by themselves, by `boost::key`, and by how much.
    pub louder: BTreeMap<String, f32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
    /// So many copied things are kept, and two pictures for every five of them.
    pub clips_most: u32,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clips_keys: Chord::CLIPS,
            desk_keys: true,
            desk_swipe: true,
            own_files: true,
            own_tasks: true,
            own_desktop: true,
            find_key: true,
            find_keys: Chord::FIND,
            pick_key: true,
            pick_keys: Chord::PICK,
            clock: Clock::Auto,
            week_starts_monday: true,
            updates: true,
            welcomed: false,
        }
    }
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            accent: String::new(),
            font: String::new(),
            style: MotionStyle::Springy,
            speed: MotionSpeed::Normal,
            marquee: true,
            album_colour: true,
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Disk, Memory, Cpu, Status, Pill, Apps],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Never,
            reserve_space: true,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            lyrics: Lyrics::Off,
            lyrics_off: false,
            lyrics_at: Self::LYRICS_AT,
            lyrics_pill: Fit { size: 13.0, width: 300.0 },
            lyrics_floating: Fit { size: 13.0, width: 396.0 },
            pins: None,
            hidden_apps: vec![],
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Tiles {
    fn default() -> Self {
        use Tile::*;
        Self { order: Block::ALL.to_vec(), large: vec![Network, Bluetooth, Sound, Power], small: vec![Quiet, Focus, Theme, Screenshot, Picker, NightLight, Cast, Accessibility] }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self { media: true, lyrics: None, timer: true, stash: true, todo: true, notifications: true, calendar: true, focus_minutes: 25 }
    }
}
impl Default for DropZone {
    fn default() -> Self {
        Self { on: true, hours: 24 }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { engine: Engine::Google, files: true, recent: true, all_apps: true, window: Window::default() }
    }
}
impl Default for Window {
    fn default() -> Self {
        Self { width: 720.0, lines: 9 }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self { do_not_disturb: false, in_pill: true, codes: true, seconds: 6, agents: Agents::Off, shots: true, headphones: true, copies: true, muted: vec![] }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true, clips_most: crate::stash::Stash::MOST }
    }
}

/// What can be done with keys of one's own choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Find,
    Pick,
    Clips,
}
impl Shortcut {
    pub const ALL: [Shortcut; 3] = [Shortcut::Find, Shortcut::Pick, Shortcut::Clips];
    /// Its keys until others are chosen.
    pub const fn first(self) -> Chord {
        match self {
            Shortcut::Find => Chord::FIND,
            Shortcut::Pick => Chord::PICK,
            Shortcut::Clips => Chord::CLIPS,
        }
    }
}
impl General {
    /// The keys of a shortcut, and whether they do anything.
    pub fn keys(&self, s: Shortcut) -> (Chord, bool) {
        match s {
            Shortcut::Find => (self.find_keys, self.find_key),
            Shortcut::Pick => (self.pick_keys, self.pick_key),
            Shortcut::Clips => (self.clips_keys, self.clips_key),
        }
    }
    pub fn switch_keys(&mut self, s: Shortcut) {
        match s {
            Shortcut::Find => self.find_key ^= true,
            Shortcut::Pick => self.pick_key ^= true,
            Shortcut::Clips => self.clips_key ^= true,
        }
    }
    pub fn set_keys(&mut self, s: Shortcut, c: Chord) {
        match s {
            Shortcut::Find => self.find_keys = c,
            Shortcut::Pick => self.pick_keys = c,
            Shortcut::Clips => self.clips_keys = c,
        }
    }
    /// Can this be the shortcut, or does another one have the keys?
    pub fn check_keys(&self, s: Shortcut, c: Chord) -> Result<(), Refusal> {
        c.check()?;
        match Shortcut::ALL.into_iter().any(|o| o != s && self.keys(o) == (c, true)) {
            true => Err(Refusal::Taken),
            false => Ok(()),
        }
    }
}

impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(mut t) = text.parse::<toml::Table>() else { return Config::default() };
        // An island that is no more, as the one of the pinned icons, must not cost the order of the others.
        if let Some(order) = t.get_mut("bar").and_then(|b| b.get_mut("order")).and_then(|o| o.as_array_mut()) {
            order.retain(|i| i.clone().try_into::<Island>().is_ok());
        }
        // Nor may a tile that only a newer version knows.
        for shelf in ["large", "small"] {
            if let Some(list) = t.get_mut("quick").and_then(|q| q.get_mut(shelf)).and_then(|l| l.as_array_mut()) {
                list.retain(|i| i.clone().try_into::<Tile>().is_ok());
            }
        }
        if let Some(order) = t.get_mut("quick").and_then(|q| q.get_mut("order")).and_then(|o| o.as_array_mut()) {
            order.retain(|b| b.clone().try_into::<Block>().is_ok());
        }
        if let Some(louder) = t.get_mut("sound").and_then(|s| s.get_mut("louder")).and_then(|l| l.as_table_mut()) {
            louder.retain(|_, v| v.is_float() || v.is_integer());
        }
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            quick: section(&t, "quick"),
            home: section(&t, "home"),
            drop: section(&t, "drop"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            sound: section(&t, "sound"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
        };
        c.repair();
        c
    }
    pub fn lyrics_at_home(&self) -> bool {
        !self.bar.lyrics_off && self.home.lyrics.unwrap_or(self.bar.lyrics != Lyrics::Off)
    }
    /// Does anything show the words of songs? If not, nobody asks for them.
    pub fn wants_lyrics(&self) -> bool {
        self.bar.lyrics_now() != Lyrics::Off || self.lyrics_at_home()
    }
    /// The one switch for all of them: off everywhere, and then back to where they were.
    pub fn switch_lyrics(&mut self) {
        self.bar.lyrics_off = self.wants_lyrics();
        if !self.bar.lyrics_off && !self.wants_lyrics() {
            self.bar.lyrics = Lyrics::Pill;
        }
    }
    /// All the words beside the panel, or not. Who wants to see them wants the lyrics.
    pub fn switch_words(&mut self) {
        self.home.lyrics = Some(!self.lyrics_at_home());
        self.bar.lyrics_off = false;
    }
    /// Somebody chooses where the bar shows them.
    pub fn place_lyrics(&mut self, at: Lyrics) {
        self.bar.lyrics_off &= at == Lyrics::Off;
        self.bar.lyrics = at;
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| Island::ALL.contains(i) && seen.insert(*i));
        for (must, at) in [(Island::Pill, self.bar.order.len() / 2), (Island::Status, 0), (Island::Apps, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        let mut seen = vec![];
        for list in [&mut self.quick.large, &mut self.quick.small] {
            list.retain(|t| {
                !seen.contains(t) && {
                    seen.push(*t);
                    true
                }
            });
        }
        self.quick.large.truncate(Tiles::LARGE_MOST);
        let order = std::mem::take(&mut self.quick.order);
        for b in order.iter().chain(Block::ALL) {
            if !self.quick.order.contains(b) {
                self.quick.order.push(*b);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.3, 0.95) } else { 0.62 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        self.bar.lyrics_at = if self.bar.lyrics_at.iter().all(|v| v.is_finite()) { self.bar.lyrics_at.map(|v| v.clamp(0.0, 1.0)) } else { Bar::LYRICS_AT };
        self.bar.lyrics_pill = self.bar.lyrics_pill.within(Lyrics::Pill);
        self.bar.lyrics_floating = self.bar.lyrics_floating.within(Lyrics::Floating);
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.search.window = self.search.window.within();
        self.alerts.seconds = self.alerts.seconds.clamp(2, 60);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        if !crate::send::LIVES.contains(&self.drop.hours) {
            self.drop.hours = DropZone::default().hours;
        }
        // Before the least of two is taken: of a number and none that would be the number.
        let louder = std::mem::take(&mut self.sound.louder).into_iter().filter(|(k, l)| !boost::key(k).is_empty() && *l > 1.0);
        self.sound.louder = louder.map(|(k, l)| (boost::key(&k), l.min(boost::MOST))).collect();
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn the_keys_of_the_quick_search() {
        assert_eq!(Config::default().general.find_keys, Chord::FIND);
        let read = |s: &str| Config::parse(&format!("[general]\nname = \"Ola\"\nfind_keys = {s}")).general;
        assert_eq!(read("\"ctrl + q\"").find_keys.to_string(), "Ctrl+Q");
        // Nobody can lose the letter Q, or the rest of the settings.
        for bad in ["\"Q\"", "\"Ctrl+C\"", "\"\"", "7"] {
            assert_eq!((read(bad).find_keys, read(bad).name.as_str()), (Chord::FIND, "Ola"), "{bad}");
        }
        let mut c = Config::default();
        c.general.find_keys = Chord::try_from("Win+Ctrl+0xBA".to_string()).unwrap();
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn two_shortcuts_never_share_their_keys() {
        let mut g = Config::default().general;
        assert_eq!((g.keys(Shortcut::Pick), g.pick_keys.to_string()), ((Shortcut::Pick.first(), true), "Ctrl+Shift+C".into()));
        assert_eq!(g.check_keys(Shortcut::Find, Chord::PICK), Err(Refusal::Taken));
        assert_eq!(g.check_keys(Shortcut::Pick, Chord::FIND), Err(Refusal::Taken));
        assert_eq!(g.check_keys(Shortcut::Pick, Chord::PICK), Ok(()), "the ones it has are fine");
        // Switched off, it needs none.
        g.pick_key = false;
        assert_eq!(g.check_keys(Shortcut::Find, Chord::PICK), Ok(()));
        g.set_keys(Shortcut::Find, Chord::PICK);
        assert_eq!((g.find_keys, g.pick_keys), (Chord::PICK, Chord::PICK));
        // The same for the list of copied things, which has always had Win+V.
        assert_eq!(Config::parse("[general]\nclips_key = true").general.clips_keys.to_string(), "Win+V");
        assert_eq!(g.check_keys(Shortcut::Find, Chord::CLIPS), Err(Refusal::Taken));
        assert_eq!(g.check_keys(Shortcut::Clips, Chord::PICK), Err(Refusal::Taken));
        g.clips_key = false;
        assert_eq!(g.check_keys(Shortcut::Find, Chord::CLIPS), Ok(()));
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_need_no_island() {
        // They had one of their own once.
        let mut c = Config::parse("[bar]\norder = [\"apps\", \"pill\", \"tray\", \"status\"]\ntray_pins = []");
        let order = [Island::Apps, Island::Pill, Island::Status];
        assert!(c.bar.tray_pins.is_empty() && c.bar.order == order);
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert_eq!(c.bar.order, order);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222", "app:chat:1"]);
    }
    #[test]
    fn tiles_move_between_the_shelves_and_stay_single() {
        use Tile::*;
        let mut q = Tiles::default();
        assert_eq!((q.large.len(), q.small.len()), (4, 8));
        q.put(Hotspot, Some((Shelf::Large, 1)));
        assert_eq!(q.large, [Network, Hotspot, Bluetooth, Sound, Power]);
        q.put(Hotspot, Some((Shelf::Large, 99)));
        assert_eq!((q.large.last(), q.find(Hotspot)), (Some(&Hotspot), Some((Shelf::Large, 4))));
        q.put(Power, Some((Shelf::Small, 0)));
        q.put(Cast, None);
        assert_eq!((q.find(Power), q.find(Cast)), (Some((Shelf::Small, 0)), None));
        q.put(Focus, Some((Shelf::Large, 0)));
        q.put(Theme, Some((Shelf::Large, 0)));
        // Full: another one stays where it was, those that are there can still change places.
        let before = q.clone();
        assert_eq!(before.large.len(), Tiles::LARGE_MOST);
        q.put(Quiet, Some((Shelf::Large, 0)));
        assert_eq!(q, before);
        q.put(Network, Some((Shelf::Large, 0)));
        assert_eq!((q.large.len(), q.large[0]), (Tiles::LARGE_MOST, Network));
        let c = Config { quick: q, ..Config::default() };
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn a_tile_nobody_knows_costs_only_itself() {
        use Tile::*;
        let q = Config::parse("[quick]\nlarge = [\"hotspot\", \"teleporter\", \"hotspot\", \"network\"]\nsmall = [\"network\", 7, \"night-light\"]").quick;
        assert_eq!((q.large, q.small), (vec![Hotspot, Network], vec![NightLight]));
        // An empty shelf is a choice, a missing one is not.
        let q = Config::parse("[quick]\nsmall = []").quick;
        assert_eq!((q.large, q.small), (Tiles::default().large, vec![]));
        let all: Vec<String> = Tile::ALL.iter().map(|t| toml::Value::try_from(t).unwrap().to_string()).collect();
        assert_eq!(Config::parse(&format!("[quick]\nlarge = []\nsmall = [{}]", all.join(", "))).quick.small, Tile::ALL);
    }
    #[test]
    fn the_parts_of_the_panel_are_all_there_and_there_once() {
        use Block::*;
        let order = |s: &str| Config::parse(&format!("[quick]\norder = {s}")).quick.order;
        assert_eq!(Config::parse("").quick.order, [Large, Small, Sliders, Background]);
        assert_eq!(order("[\"sliders\", \"wheels\", \"sliders\", \"background\", 3]"), [Sliders, Background, Large, Small]);
        let mut q = Tiles::default();
        q.move_to(Sliders, 0);
        assert_eq!((&q.order[..], q.place(Sliders)), (&[Sliders, Large, Small, Background][..], 0));
        q.move_to(Large, 9);
        assert_eq!(q.order, [Sliders, Small, Background, Large]);
        let c = Config { quick: q, ..Config::default() };
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn words_beside_the_home_panel_follow_the_bar_until_somebody_decides() {
        let at = |s: &str| Some(Config::parse(s)).map(|c| (c.lyrics_at_home(), c.wants_lyrics())).unwrap();
        assert_eq!(at(""), (false, false), "nothing is asked for unless somebody wants it");
        assert_eq!(at("[bar]\nlyrics = \"pill\""), (true, true));
        assert_eq!(at("[bar]\nlyrics = \"pill\"\n[home]\nlyrics = false"), (false, true));
        assert_eq!(at("[home]\nlyrics = true"), (true, true));
        let c = Config::parse("[home]\nlyrics = false");
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn one_switch_takes_the_lyrics_away_and_brings_them_back_where_they_were() {
        let shown = |c: &Config| (c.bar.lyrics_now(), c.lyrics_at_home());
        for (bar, words) in [(Lyrics::Pill, None), (Lyrics::Floating, Some(false)), (Lyrics::Floating, Some(true)), (Lyrics::Off, Some(true))] {
            let mut c = Config::default();
            (c.bar.lyrics, c.home.lyrics) = (bar, words);
            let was = c.clone();
            c.switch_lyrics();
            assert_eq!((shown(&c), c.wants_lyrics()), ((Lyrics::Off, false), false));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            c.switch_lyrics();
            assert_eq!(c, was);
        }
        // They were never on.
        let mut c = Config::default();
        c.switch_lyrics();
        assert_eq!(shown(&c), (Lyrics::Pill, true));
    }
    #[test]
    fn all_the_words_come_and_go_while_the_lyrics_stay() {
        let shown = |c: &Config| (c.bar.lyrics_now(), c.lyrics_at_home());
        let mut c = Config::default();
        c.place_lyrics(Lyrics::Floating);
        c.switch_words();
        assert_eq!(shown(&c), (Lyrics::Floating, false));
        c.switch_words();
        assert_eq!(shown(&c), (Lyrics::Floating, true));
        c.switch_words();
        c.switch_lyrics();
        c.switch_words();
        assert_eq!(shown(&c), (Lyrics::Floating, true), "who wants all the words wants the lyrics");
        // In the settings a place is chosen, and that switches them on too.
        c.switch_lyrics();
        c.place_lyrics(Lyrics::Off);
        assert_eq!(shown(&c), (Lyrics::Off, false));
        c.place_lyrics(Lyrics::Pill);
        assert_eq!(shown(&c), (Lyrics::Pill, true));
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
        assert_eq!(Config::parse("[bar]\norder = [\"apps\", \"ai\", \"cpu\", \"status\", \"pill\"]").bar.order, [Island::Apps, Island::Cpu, Island::Status, Island::Pill]);
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn lyrics_are_off_until_wanted_and_stay_on_the_screen() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert_eq!((c.bar.lyrics, c.bar.lyrics_at), (Lyrics::Off, [0.5, 0.0]));
        (c.bar.lyrics, c.bar.lyrics_at) = (Lyrics::Floating, [0.25, 1.0]);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        assert_eq!(Config::parse("[bar]\nlyrics_at = [-3.0, 7.0]").bar.lyrics_at, [0.0, 1.0]);
        for bad in ["[nan, 0.5]", "[0.5]", "\"top\""] {
            assert_eq!(Config::parse(&format!("[bar]\nlyrics = \"pill\"\nlyrics_at = {bad}")).bar, Bar { lyrics: Lyrics::Pill, ..Bar::default() });
        }
    }
    #[test]
    fn the_lyrics_have_a_size_of_their_own_in_each_place() {
        let mut c = Config::default();
        c.bar.lyrics = Lyrics::Pill;
        c.bar.set_lyrics_fit(Fit { size: 99.0, width: 200.4 });
        c.bar.lyrics = Lyrics::Floating;
        c.bar.set_lyrics_fit(Fit { size: 24.0, width: f32::NAN });
        assert_eq!((c.bar.lyrics_pill, c.bar.lyrics_floating), (Fit { size: 16.0, width: 200.0 }, Fit { size: 24.0, width: 280.0 }));
        assert_eq!(c.bar.lyrics_fit().size, 24.0);
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text), c, "{text}");
        // By hand, and wrong.
        let b = Config::parse("[bar]\nlyrics = \"pill\"\norder = [\"shot\", \"zone\", \"pill\"]\n[bar.lyrics_pill]\nsize = 3\nwidth = 9000.0\n[bar.lyrics_floating]\nsize = \"big\"\n").bar;
        assert_eq!((b.lyrics, b.lyrics_pill, b.lyrics_floating), (Lyrics::Pill, Fit { size: 11.0, width: 480.0 }, Bar::default().lyrics_floating));
        assert!([Island::Shot, Island::Zone, Island::Told].iter().all(|i| !b.order.contains(i)));
    }
    #[test]
    fn the_quick_search_has_a_size() {
        let read = |s: &str| Config::parse(&format!("[search]\nfiles = false\n[search.window]\n{s}")).search;
        assert_eq!(read("width = 903.0\nlines = 12").window, Window { width: 900.0, lines: 12 });
        assert_eq!(read("width = 9000\nlines = 0").window, Window { width: 1100.0, lines: 4 });
        for bad in ["", "width = nan", "lines = \"many\"", "lines = -3"] {
            assert_eq!((read(bad).window, read(bad).files), (Window::default(), false), "{bad}");
        }
        let mut c = Config::default();
        c.search.window = Window { width: 640.0, lines: 7 };
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn a_louder_app_stays_louder_and_never_deafening() {
        let mut c = Config::default();
        assert!(!c.sound.beyond, "only for those who want it");
        c.sound.beyond = true;
        c.sound.louder.insert("vlc.exe".into(), 2.35);
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text), c, "{text}");
        let louder = Config::parse("[sound.louder]\n\"VLC.exe\" = 2\n\"a.exe\" = 900.0\n\"b.exe\" = nan\n\"c.exe\" = 0.5\n\"d.exe\" = \"loud\"\n").sound.louder;
        assert_eq!(louder, BTreeMap::from([("a.exe".into(), 3.0), ("vlc.exe".into(), 2.0)]));
    }
    #[test]
    fn values_are_clamped() {
        assert_eq!((Config::parse("[drop]\nhours = 7\non = false").drop.hours, Config::parse("[drop]\nhours = 72").drop.hours), (24, 72));
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 0\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", 2));
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}

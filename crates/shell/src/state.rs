//! Everything the interface can show, and everything it can ask for.
use crate::zone::{Way, Zone, Zoned};
use smooth_compose::parts::Said;
use smooth_compose::written::Written;
use smooth_compose::Bitmap;
use smooth_core::agents::{Agent, Phase};
use smooth_core::chord::{Mods, Refusal};
use smooth_core::color::{Color, Palette};
use smooth_core::config::{Agents, AppsOn, Block, Config, Island, Shortcut, Tile};
use smooth_core::date::{minutes, Date};
use smooth_core::edit::{Steps, TextBox};
use smooth_core::feeds::{Town, Weather};
use smooth_core::ics::Event;
use smooth_core::habits::Habits;
use smooth_core::lyrics::Lyrics;
use smooth_core::projects::{self, Project};
use smooth_core::sketch::Sketch;
use smooth_core::stash::{Sort, Stash};
use smooth_core::store::{OwnEvent, ScreenTime, Todo};
use smooth_core::tasks::Task;
use smooth_platform as os;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the pill still shows a player that was paused, in case it goes on.
const LINGER: Duration = Duration::from_secs(5);

/// Something that can be shown in a piece of glass.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Island(Island),
    Home,
    Start,
    /// The quick search: a drop that comes out of the pill.
    Find,
    /// Its line alone, on a glass of its own over Start.
    Seek,
    Code,
    /// What was copied, to choose from.
    Clips,
    /// The screenshot that was just taken.
    Shot,
    /// Something of that list, to draw on it or to write in it. `true`: it is that screenshot, and opens where that is.
    Retouch(bool),
    /// Links to files, and the talk with a phone.
    Zone,
    /// Where to let go of what is being dragged.
    Drop,
    /// A new version, and what is new in it.
    Switcher,
    Quick(Quick),
    Widget(Island),
    Weather,
    /// The lyrics in an island of their own.
    Lyrics,
    /// All the words of the song, beside the home panel.
    Words,
    /// The windows of one app.
    Windows(String),
    /// One of them, taken from there by the pointer.
    Carried(isize),
    Menu(Menu),
    Tip(String),
    Settings(Page),
    Welcome(u8),
}

impl What {
    /// It comes out of the pill and hangs over it for as long as it is open.
    pub fn hangs_off_the_pill(&self) -> bool {
        matches!(self, What::Home | What::Code | What::Clips | What::Retouch(false) | What::Zone | What::Drop)
    }
    /// So does Start on a bar with few apps.
    pub fn stands_over_the_pill(&self) -> bool {
        self.hangs_off_the_pill() || *self == What::Start
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quick {
    Main,
    Tray,
    Wifi,
    Bluetooth,
    Sound,
    Power,
    Hotspot,
    /// On which screens the picture is.
    Project,
    /// Which tiles there are, and in which order.
    Tiles,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Menu {
    App(String),
    StartApp(String),
    /// Asks first: many uninstallers do not.
    Uninstall(String),
    /// A file or a folder, and whether it is a folder.
    File(String, bool),
    /// A project of VS Code, by its key.
    Project(String),
    /// Anything else that was found, by its title and what it is.
    Result(String, &'static str),
    Bar,
    /// The languages to choose from.
    Language,
    Power,
    Stash(u64),
    /// Where the lyrics show.
    Lyrics,
    /// A tile of the quick settings, and whether the page for them is open already.
    Tile(Tile, bool),
    /// A part of the quick settings, on the page where they are put in order.
    Block(Block),
    /// A program that may have nothing but its icon in the notification area.
    Tray(Option<u32>, String),
    /// One of the signs on the bar, with what the taskbar of Windows offers for it.
    Sign(Sign),
}

/// What stands beside the clock, and the clock itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    Microphone,
    Camera,
    Network,
    Sound,
    Battery,
    Clock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Bar,
    /// What stands on the bar.
    Items,
    Home,
    /// Music, its words, and sound.
    Media,
    Alerts,
    Search,
    Clips,
    Files,
    /// Windows and desktops.
    Desks,
    Feeds,
    Keys,
    Privacy,
    About,
}
impl Page {
    #[rustfmt::skip]
    pub const ALL: [Page; 15] = [
        Page::General, Page::Look, Page::Bar, Page::Items, Page::Home, Page::Media, Page::Alerts, Page::Search, Page::Clips, Page::Files, Page::Desks, Page::Feeds, Page::Keys,
        Page::Privacy, Page::About,
    ];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Stash,
    Todo,
    Notes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Field {
    Search,
    Todo,
    Agenda,
    WifiPassword,
    Town,
    Github,
    Calendar,
    Name,
    Font,
    Filter,
    /// The search in what was copied.
    Clips,
    /// What is written to a phone.
    Talk,
    /// A copied text that is being changed. The only one with many lines.
    Touch,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Slide {
    Volume,
    Brightness(isize),
    App(String),
    Seek,
    Tint,
    IconSize,
    LyricsSize,
    LyricsWidth,
    FindWidth,
    FindLines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Session {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

/// A change to the settings.
pub type Change = Rc<dyn Fn(&mut Config)>;

/// What happens when something is clicked.
#[derive(Clone)]
pub enum Act {
    None,
    Open(What),
    Toggle(What),
    Close,
    App(String),
    Windows(String),
    Launch(String),
    Admin(String),
    NewWindow(String),
    Pin(String),
    Unpin(String),
    StartPin(String, bool),
    Uninstall(String),
    HideApp(String),
    ChooseIcon(String),
    ResetIcon(String),
    CloseApp(String),
    EndTask(String),
    EndProcess(u32),
    Window(isize),
    ShowDesktop,
    CloseWindow(isize),
    OpenPlayer,
    /// The next player comes to the front.
    Another,
    Media(os::media::Cmd),
    Timer(i64),
    /// So many seconds more or less on the timer about to be started.
    TimerPick(i64),
    /// Show or hide the hours, minutes and seconds of that timer.
    TimerExact,
    /// Set how long focus lasts, or be done with it.
    FocusLength,
    /// A column of those, in steps of so many seconds: the wheel turns it.
    TimerUnit(i64),
    Focus,
    TimerPause,
    TimerStop,
    Tab(Tab),
    /// Copy it and put it where the user was writing.
    Paste(u64),
    /// The same, but only the words.
    PastePlain(u64),
    StashCopy(u64),
    StashPin(u64),
    StashDelete(u64),
    /// Bring back what was deleted last.
    StashUndo,
    Sort(Sort),
    /// Keep a picture among those of the user.
    StashSave(u64),
    /// Retouch something in the list, right here.
    Touch(u64),
    Retouch(Touching),
    /// A picture under the pencil: it is drawn on for as long as the button is held.
    Sketch,
    /// Draw on a picture in another program.
    Edit(String),
    TodoDone(usize),
    TodoDelete(usize),
    NoteOpen(u32),
    /// Show a thread of T3 Code.
    Agent(String),
    NoteDismiss(u32),
    NotesClear,
    CopyCode,
    Day(Date),
    Month,
    EventDelete(usize),
    Field(Field),
    /// Wait for the new keys of a shortcut, or do so no longer.
    Record(Option<Shortcut>),
    Submit(Field),
    /// Go on with the song from this line of its words.
    Line(usize),
    Slide(Slide),
    Result(usize),
    /// Open it in VS Code.
    Code(Rc<Project>),
    /// Something the file manager does with a file, in a process of its own.
    OnFile(OnFile, String),
    /// The file itself, to be pasted.
    CopyFile(String),
    EmptyBin,
    Session(Session),
    Wifi(bool),
    RefreshWifi,
    Bluetooth(bool),
    Connect(String, bool),
    Disconnect,
    Hotspot(bool),
    Switch(os::switches::Switch, bool),
    Project(os::switches::Project),
    Output(String),
    Mixer,
    Mute,
    MuteApp(String, bool),
    Mode(os::power::Mode),
    Plan(u128),
    Tray(usize),
    TrayMenu(usize),
    Wallpaper(String),
    ScreenDay(i64),
    Url(String),
    /// A line as for the Run window, and whether as administrator.
    Run(String, bool),
    /// Our file manager and task manager, or those of Windows.
    Files,
    Tasks,
    Reveal(String),
    Copy(String),
    Town(Town),
    Zone(Zoned),
    Set(Change),
    Autostart(bool),
    /// Archives open in the built-in file manager, or in the program Windows has for them.
    OwnZip(bool),
    /// Ends what runs in the background for nothing.
    Clean,
    ColorPicker,
    /// Look for a new version, or put the one that is ready in place.
    Update,
    Quit,
    RestartExplorer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconRef {
    Glyph(char),
    App(String),
    File(String),
    /// A folder painted by us, for a project.
    Folder(crate::folder::Folder),
}

/// What other programs have their say in: the menu of Explorer, and the windows that belong to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnFile {
    Menu,
    OpenWith,
    Properties,
    Delete,
}

#[derive(Clone)]
pub struct Hit {
    pub title: String,
    /// The letters of it that were typed.
    pub lit: Vec<(usize, usize)>,
    pub sub: String,
    pub icon: IconRef,
    pub act: Act,
    pub kind: &'static str,
    /// Further things to do: glyph, name, action.
    pub more: Vec<(char, &'static str, Act)>,
    pub score: i32,
    /// What it is remembered by when it is chosen; empty: it is not.
    pub key: String,
    /// Where it is on this computer.
    pub path: Option<String>,
    pub folder: bool,
    /// Nothing that a single Enter should do.
    pub asks: bool,
}
impl Hit {
    pub fn is_file(&self) -> bool {
        self.key.starts_with("file:")
    }
    /// How to do it as administrator.
    pub fn admin(&self) -> Option<Act> {
        let program = |p: &&String| p.rsplit_once('.').is_some_and(|(_, e)| PROGRAMS.iter().any(|x| e.eq_ignore_ascii_case(x)));
        let file = self.path.as_ref().filter(|p| self.is_file() && !self.folder && program(p)).map(|p| Act::Admin(p.clone()));
        file.or_else(|| self.more.iter().find(|m| matches!(m.2, Act::Admin(_) | Act::Run(_, true))).map(|m| m.2.clone()))
    }
    /// How to get to the place it is in.
    pub fn place(&self, st: &State) -> Option<Act> {
        match &self.act {
            Act::Launch(id) => crate::search::place(st, id).map(|p| p.2),
            _ => self.path.clone().map(Act::Reveal),
        }
    }
    /// What is worth copying about it.
    pub fn copy(&self) -> Option<String> {
        match &self.act {
            Act::Copy(t) => Some(t.clone()),
            Act::Url(u) if u.starts_with("http") => Some(u.clone()),
            _ => self.path.clone(),
        }
    }
}
/// What was pressed so far of a new shortcut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recording {
    pub of: Shortcut,
    pub held: Mods,
    /// Why the last keys were no good.
    pub refused: Option<Refusal>,
}

/// Files that Windows can start as administrator.
pub const PROGRAMS: [&str; 6] = ["exe", "bat", "cmd", "com", "lnk", "msc"];

#[derive(Clone, Debug)]
pub struct Timer {
    pub total: i64,
    pub ends: Instant,
    pub paused: Option<Duration>,
    pub focus: bool,
}
impl Timer {
    pub fn left(&self) -> Duration {
        self.paused.unwrap_or_else(|| self.ends.saturating_duration_since(Instant::now()))
    }
}

/// Headphones that have just come or gone.
#[derive(Clone, Debug)]
pub struct Headset {
    pub name: String,
    pub in_ears: bool,
    pub here: bool,
    pub battery: Option<u8>,
    pub until: Instant,
}
/// Something the pill says for a few seconds.
#[derive(Clone, Debug)]
pub struct Toast {
    pub note: os::notify::Note,
    pub until: Instant,
    /// Where a click leads.
    pub to: To,
}
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// Whoever sent it.
    Sender,
    /// A thread of T3 Code.
    Thread(String),
    /// A page of the drop zone.
    Zone(Way),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub digits: String,
    pub from: String,
    pub copied: bool,
    pub until: Instant,
}

/// Something of the stash that is being retouched. The original stays as it is.
pub struct Touch {
    pub id: u64,
    pub of: Touched,
    /// The finished picture is on its way into the list.
    pub busy: bool,
}
pub enum Touched {
    /// What it was, and what it says now is in the field for it.
    /// `goal`: how far to the right the caret would like to be, as long as it is at that place.
    Text { was: String, steps: Steps, written: RefCell<Written>, goal: Option<(usize, f32)> },
    Picture { path: String, size: (u32, u32), sketch: Rc<Sketch>, tool: Tool, ink: usize },
}
impl Touch {
    pub fn sketch(&self) -> Option<&Sketch> {
        match &self.of {
            Touched::Picture { sketch, .. } => Some(sketch),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Pencil,
    Crop,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touching {
    Tool(Tool),
    /// A colour for the pencil, by its place.
    Ink(usize),
    Turn,
    Mirror,
    Undo,
    Redo,
    Done(Then),
    /// Never mind.
    Back,
}
/// What becomes of something that was retouched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// It stays in the list, and that is all.
    Keep,
    Paste,
    Copy,
    /// It goes to the pictures of the user.
    Save,
}

/// A first click on delete, which only asks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sure {
    pub id: u64,
    pub since: Instant,
    /// It was clicked beside the list, so the question is there and not in the row.
    pub beside: bool,
}

/// Tells that something was copied, in an island that comes and goes at the end of the bar.
#[derive(Clone)]
pub struct Told {
    pub glyph: char,
    /// A colour that was copied shows itself.
    pub color: Option<Color>,
    pub says: &'static str,
    pub act: Act,
    pub until: Instant,
    /// Another one each time, even for the same words.
    pub turn: u32,
}

/// A screenshot on offer, in an island of its own at the end of the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: u64,
    pub until: Instant,
    /// Its picture is still on the way there.
    pub away: bool,
}

/// What the pill is showing while closed; the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Pill {
    /// Agents that wait or work, when there is nothing else to tell.
    Agents,
    Volume,
    Headset,
    Toast,
    Code,
    Timer,
    Media,
    /// When it starts, and its title.
    Next(i64, String),
    Idle,
}

/// A player that waits behind another one.
#[derive(Clone)]
pub struct Behind {
    pub track: os::media::Track,
    pub cover: Option<crate::cover::Cover>,
}

pub struct State {
    pub cfg: Config,
    pub look: os::util::SystemLook,
    pub pal: Palette,
    /// Taken from the wallpaper.
    pub accent: Color,
    /// Local time in seconds.
    pub now: i64,
    pub user: String,

    pub apps: Vec<os::apps::App>,
    pub wins: Vec<os::wins::Win>,
    /// Window → app id.
    pub owner: HashMap<isize, String>,
    pub names: HashMap<String, String>,
    pub active: isize,
    pub attention: HashSet<isize>,
    pub tasks: Vec<Task>,
    pub order: Vec<String>,
    pub taskbar_pins: Vec<String>,
    /// The same pins as Windows keeps them.
    pub shortcuts: Vec<smooth_core::tasks::Shortcut>,
    pub icons: RefCell<HashMap<String, Option<Rc<Bitmap>>>>,
    pub wanted: RefCell<HashSet<String>>,

    /// The program behind a player, as long as we run: it can be started again after its window was closed.
    pub player_files: HashMap<String, String>,
    pub track: Option<os::media::Track>,
    /// Its words, if they were asked for and found, and which line is being sung.
    pub lyrics: Option<Arc<Lyrics>>,
    pub line: Option<usize>,
    /// Where those lines are on the panel for them, and until when somebody looks around there by themselves.
    pub sheet: std::cell::RefCell<Option<Rc<crate::views::lyrics::Sheet>>>,
    pub reading: Option<Instant>,
    pub players: Vec<os::media::Player>,
    pub cover: Option<crate::cover::Cover>,
    /// What the other players offer, the one that would be next first.
    pub behind: Vec<Behind>,
    pub levels: [f32; os::audio::BANDS],
    pub sound: os::audio::Sound,
    pub mixer: bool,
    /// Seconds the timer of the home panel would run.
    pub timer_pick: i64,
    pub timer_exact: bool,
    /// The timer card sets the length of focus.
    pub focus_set: bool,
    pub net: os::net::Net,
    pub switches: os::switches::Switches,
    /// The tile that is being dragged, or a whole part of the panel.
    pub tile_held: Option<crate::views::tiles::Piece>,
    /// The page for the tiles never gets lower while it is open, or they would slide away under the pointer.
    pub tile_rows: usize,
    pub battery: Option<os::power::Battery>,
    pub screens: Vec<os::power::Screen>,
    pub mode: Option<os::power::Mode>,
    pub plans: Vec<os::power::Plan>,
    pub in_use: os::privacy::InUse,

    pub stats: os::stats::Stats,
    pub cpu: VecDeque<f32>,
    pub traffic: VecDeque<(f32, f32)>,
    pub top: Vec<os::stats::Process>,

    pub notes: Vec<os::notify::Note>,
    pub notes_denied: bool,
    pub toast: Option<Toast>,
    /// The panel that is open, as the pill has to know it: see `pill` and `views::bar::whole`.
    pub open: Option<What>,
    pub headset: Option<Headset>,
    /// The threads of T3 Code, once they are known.
    pub agents: Option<Vec<Agent>>,
    pub code: Option<Code>,
    pub shot: Option<Shot>,
    pub told: Option<Told>,
    pub touch: Option<Touch>,
    pub volume_until: Option<Instant>,
    /// A player that was paused is in the pill for so long. See `State::played`.
    pub track_until: Option<Instant>,
    pub tray: Vec<os::tray::Icon>,

    pub weather: Option<Weather>,
    pub towns: Vec<Town>,
    pub events: Vec<Event>,
    pub own: Vec<OwnEvent>,
    pub todos: Vec<Todo>,
    pub stash: Stash,
    pub zone: Zone,
    pub screen: ScreenTime,
    pub github: Vec<(Date, u8, u32)>,
    pub wallpaper: Option<Rc<Bitmap>>,
    pub wallpapers: Vec<String>,
    pub recent: Vec<(String, String)>,
    pub timer: Option<Timer>,

    // The interface itself.
    pub tab: Tab,
    pub day: Date,
    pub month: bool,
    pub drafts: BTreeMap<Field, TextBox>,
    pub field: Option<Field>,
    pub results: Vec<Hit>,
    /// The projects of VS Code; `None` where that is not installed.
    pub projects: Option<Vec<Rc<Project>>>,
    /// What was chosen before.
    pub habits: Habits,
    /// The one that asked first, and is waiting for a second Enter.
    pub armed: Option<String>,
    /// Something of the stash that is to be deleted, once that was said twice.
    pub sure: Option<Sure>,
    /// The settings wait for the new keys of a shortcut.
    pub recording: Option<Recording>,
    /// Can we go to another desktop ourselves?
    pub desks: bool,
    /// And with a swipe on the touchpad?
    pub pad: bool,
    /// What the list of copied things shows, and which part of them.
    pub clips: Vec<u64>,
    pub sort: Sort,
    /// Which of them, in search, in that list and in the switcher.
    pub selected: usize,
    pub screen_day: i64,
    pub wifi_ask: Option<String>,
    pub switch: Vec<isize>,
    pub monitor: isize,
    /// The main one of the screens with a bar.
    pub main: isize,
    pub autostart: bool,
    pub own_zip: bool,
    /// Cleaning up (`None`), or the memory that gave.
    pub freed: Option<Option<u64>>,
    pub update: crate::update::Stage,
}

impl State {
    /// What to call the user: the name from the settings, else the one Windows knows.
    pub fn name(&self) -> &str {
        Some(self.cfg.general.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&self.user)
    }
    pub fn new(cfg: Config, look: os::util::SystemLook) -> State {
        let accent = smooth_core::color::rgb(0x7aa2f7);
        let now = os::util::local_now();
        State {
            pal: Palette::new(true, accent, cfg.look.tint),
            cfg,
            look,
            accent,
            now,
            user: String::new(),
            apps: vec![],
            wins: vec![],
            owner: Default::default(),
            names: Default::default(),
            active: 0,
            attention: Default::default(),
            agents: None,
            tasks: vec![],
            order: vec![],
            taskbar_pins: vec![],
            shortcuts: vec![],
            icons: Default::default(),
            wanted: Default::default(),
            track: None,
            lyrics: None,
            sheet: Default::default(),
            reading: None,
            line: None,
            player_files: HashMap::new(),
            behind: vec![],
            players: vec![],
            cover: None,
            levels: Default::default(),
            sound: Default::default(),
            mixer: false,
            timer_pick: 600,
            timer_exact: false,
            focus_set: false,
            net: Default::default(),
            switches: Default::default(),
            tile_held: None,
            tile_rows: 0,
            battery: None,
            screens: vec![],
            mode: None,
            plans: vec![],
            in_use: Default::default(),
            stats: Default::default(),
            cpu: Default::default(),
            traffic: Default::default(),
            top: vec![],
            notes: vec![],
            notes_denied: false,
            toast: None,
            open: None,
            headset: None,
            code: None,
            shot: None,
            told: None,
            touch: None,
            volume_until: None,
            track_until: None,
            tray: vec![],
            weather: None,
            towns: vec![],
            events: vec![],
            own: vec![],
            todos: vec![],
            stash: Default::default(),
            zone: Zone::default(),
            screen: Default::default(),
            github: vec![],
            wallpaper: None,
            wallpapers: vec![],
            recent: vec![],
            timer: None,
            tab: Tab::Stash,
            day: Date::of(now),
            month: false,
            drafts: Default::default(),
            field: None,
            results: vec![],
            projects: None,
            habits: Habits::default(),
            armed: None,
            sure: None,
            recording: None,
            desks: false,
            pad: false,
            clips: vec![],
            sort: Sort::All,
            selected: 0,
            screen_day: 0,
            wifi_ask: None,
            switch: vec![],
            monitor: 0,
            main: 0,
            autostart: false,
            own_zip: true,
            freed: None,
            update: Default::default(),
        }
    }
    pub fn today(&self) -> Date {
        Date::of(self.now)
    }
    pub fn h24(&self) -> bool {
        use smooth_core::config::Clock;
        match self.cfg.general.clock {
            Clock::Auto => self.look.h24,
            Clock::H24 => true,
            Clock::H12 => false,
        }
    }
    pub fn clock(&self, minutes: i64) -> String {
        smooth_core::date::clock(minutes, self.h24())
    }
    /// Whether `q` asks for the projects of VS Code, and there are any.
    pub fn lists_projects_for(&self, q: &str) -> bool {
        projects::asked(q).is_some() && self.projects.as_ref().is_some_and(|p| !p.is_empty())
    }
    pub fn lists_projects(&self) -> bool {
        self.lists_projects_for(self.draft(Field::Search))
    }
    pub fn draft(&self, f: Field) -> &str {
        self.drafts.get(&f).map_or("", |t| t.text.as_str())
    }
    /// Which of the listed clips to begin with: the one copied last. Those kept for good stand above
    /// it. In a search the best is always the first.
    pub fn newest(&self) -> usize {
        let kept = |id: &u64| self.stash.get(*id).is_some_and(|i| i.pinned);
        self.clips.iter().position(|id| !kept(id)).filter(|_| self.draft(Field::Clips).trim().is_empty()).unwrap_or(0)
    }
    /// The picture for an app or file, or nothing yet; a missing one is asked for.
    pub fn icon(&self, key: &str) -> Option<Rc<Bitmap>> {
        let icons = self.icons.borrow();
        match icons.get(key) {
            Some(i) => i.clone(),
            None => {
                self.wanted.borrow_mut().insert(key.to_string());
                None
            }
        }
    }
    /// The app behind a notification. Some programs send theirs under a name of their own.
    pub fn sender(&self, n: &os::notify::Note) -> String {
        let (id, name) = (&n.aumid, &n.app);
        let under = |a: &str| id.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
        let app = self.apps.iter().find(|a| a.id == *id).or_else(|| self.apps.iter().filter(|a| under(&a.id)).max_by_key(|a| a.id.len()));
        app.or_else(|| self.apps.iter().find(|a| !name.is_empty() && a.name == *name)).map_or(id, |a| &a.id).clone()
    }
    pub fn app_name(&self, id: &str) -> String {
        if let Some(a) = self.app(id) {
            return a.name.clone();
        }
        self.names.get(id).cloned().unwrap_or_else(|| os::util::file_stem(id))
    }
    /// The app that starts this file, given only by its name.
    pub fn program(&self, name: &str) -> Option<String> {
        let same = |p: &str| p.contains('\\') && p.rsplit('\\').next().is_some_and(|f| f.eq_ignore_ascii_case(name));
        self.apps.iter().find(|a| same(&a.target)).map(|a| a.id.clone())
    }
    pub fn app(&self, id: &str) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.id == id)
    }
    pub fn pins(&self) -> &[String] {
        self.cfg.bar.pins.as_deref().unwrap_or(&self.taskbar_pins)
    }
    /// Whether the bar of a screen leaves out what is on the others.
    fn own_only(&self, monitor: isize) -> bool {
        let b = &self.cfg.bar;
        b.all_screens && (b.apps_on == AppsOn::Own || b.apps_on == AppsOn::MainAndOwn && monitor != self.main)
    }
    /// The app buttons of one screen.
    pub fn tasks_on(&self, monitor: isize) -> Vec<Task> {
        if !self.own_only(monitor) {
            return self.tasks.clone();
        }
        smooth_core::tasks::only(&self.tasks, monitor == self.main, |h| self.wins.iter().any(|w| w.hwnd == h && w.monitor == monitor))
    }
    /// The windows an app button of that screen stands for, front to back. If they are all elsewhere, those.
    pub fn windows_on(&self, id: &str, monitor: isize) -> Vec<&os::wins::Win> {
        let all: Vec<_> = self.wins.iter().filter(|w| self.owner.get(&w.hwnd).is_some_and(|o| o == id)).collect();
        let own: Vec<_> = all.iter().copied().filter(|w| w.monitor == monitor).collect();
        if own.is_empty() || !self.own_only(monitor) {
            all
        } else {
            own
        }
    }
    pub fn pill(&self) -> Pill {
        let now = Instant::now();
        // Under an open panel it keeps its height, or that would have to make room for it.
        let room = !self.open.as_ref().is_some_and(What::stands_over_the_pill);
        if self.volume_until.is_some_and(|t| t > now) {
            Pill::Volume
        } else if room && self.headset.as_ref().is_some_and(|h| h.until > now) {
            Pill::Headset
        } else if room && self.toast.as_ref().is_some_and(|t| t.until > now) {
            Pill::Toast
        } else if self.code.as_ref().is_some_and(|c| c.until > now) {
            Pill::Code
        } else if self.timer.is_some() {
            Pill::Timer
        } else if self.plays() {
            Pill::Media
        } else if let Some((start, title)) = self.next_event() {
            Pill::Next(start, title.into())
        } else if !self.busy_agents().is_empty() {
            Pill::Agents
        } else if self.track.is_some() && (self.track_until.is_some_and(|t| t > now) || self.behind.iter().any(|b| b.track.playing)) {
            Pill::Media
        } else {
            Pill::Idle
        }
    }
    /// To be told whenever a player starts, stops or makes way for another, with whether there was music before. One that is
    /// only open somewhere, like a video in a tab, does not hold the pill: paused, it leaves it after a moment.
    pub fn played(&mut self, before: bool, now: Instant) {
        if self.plays() {
            self.track_until = None;
        } else if before {
            self.track_until = Some(now + LINGER);
        }
    }
    /// Whether the player that is followed does play.
    pub fn plays(&self) -> bool {
        self.track.as_ref().is_some_and(|t| t.playing)
    }
    /// Whether all the words stand beside the home panel while that is open.
    pub fn words_at_home(&self) -> bool {
        self.cfg.lyrics_at_home() && self.lyrics.is_some() && self.track.is_some()
    }
    /// The line that is sung and the one after it. While there is only music, or nothing at all, the song and who it is by.
    pub fn said(&self) -> Said {
        let sung = self.lyrics.as_ref().filter(|_| self.track.as_ref().is_some_and(|t| t.playing)).and_then(|l| l.verse(self.line));
        match (sung, &self.track) {
            (Some(v), _) => Said { now: v.now.into(), next: v.next.into(), lasts: v.lasts as f32 },
            (None, Some(t)) => Said { now: t.title.clone(), next: t.artist.clone(), lasts: f32::INFINITY },
            (None, None) => Said { now: String::new(), next: String::new(), lasts: f32::INFINITY },
        }
    }
    /// T3 Code, if it is installed.
    pub fn t3(&self) -> Option<&os::apps::App> {
        self.apps.iter().find(|a| a.name.starts_with("T3 Code"))
    }
    /// The agents that wait for the user, or else those at work, if that is of interest.
    pub fn busy_agents(&self) -> Vec<&Agent> {
        let all = || self.agents.iter().flatten();
        let waiting: Vec<_> = all().filter(|a| a.phase.waits()).collect();
        if waiting.is_empty() && self.cfg.alerts.agents == Agents::All {
            all().filter(|a| a.phase == Phase::Working).collect()
        } else {
            waiting
        }
    }
    /// Does a program want the user?
    pub fn alert(&self, t: &Task) -> bool {
        t.windows.iter().any(|w| self.attention.contains(w)) || !t.windows.is_empty() && self.t3().is_some_and(|a| a.id == t.id) && self.agents.iter().flatten().any(|a| a.phase.waits())
    }
    /// The first event starting within the hour, own ones included.
    fn next_event(&self) -> Option<(i64, &str)> {
        let events = self.events.iter().filter(|e| !e.all_day).map(|e| (e.start, e.title.as_str()));
        // Without a time they are kept at midnight.
        let own = self.own.iter().filter(|e| minutes(e.start) != 0).map(|e| (e.start, e.title.as_str()));
        events.chain(own).filter(|e| (self.now - 300..=self.now + 3600).contains(&e.0)).min_by_key(|e| e.0)
    }
    /// Events of one day, own ones included, in order: start, end, title, place, index of an own event.
    pub fn agenda(&self, day: Date) -> Vec<(i64, i64, String, String, Option<usize>)> {
        let (a, b) = (day.at(0), day.add(1).at(0));
        let mut v: Vec<_> = self
            .events
            .iter()
            .filter(|e| e.start < b && e.end.max(e.start + 1) > a)
            .map(|e| (if e.all_day { a } else { e.start }, if e.all_day { b } else { e.end }, e.title.clone(), e.place.clone(), None))
            .collect();
        v.extend(self.own.iter().enumerate().filter(|(_, e)| e.start >= a && e.start < b).map(|(i, e)| (e.start, e.start, e.title.clone(), String::new(), Some(i))));
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.2.cmp(&b.2)));
        v
    }
    pub fn unread(&self) -> usize {
        self.notes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(playing: bool) -> os::media::Track {
        os::media::Track {
            id: 1,
            app: "x".into(),
            title: "Song".into(),
            artist: "Singer".into(),
            album: String::new(),
            cover: None,
            playing,
            position: 0.0,
            duration: 100.0,
            at: Instant::now(),
            can_next: true,
            can_prev: true,
            can_seek: true,
        }
    }
    #[test]
    fn a_card_of_headphones_waits_for_the_volume_and_for_nothing_else() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let now = Instant::now();
        let card = |until| Some(Headset { name: "Buds".into(), in_ears: true, here: true, battery: None, until });
        st.headset = card(now + Duration::from_secs(60));
        st.timer = Some(Timer { total: 60, ends: now + Duration::from_secs(60), paused: None, focus: false });
        assert_eq!(st.pill(), Pill::Headset);
        // Whoever turns the volume has to see it.
        st.volume_until = Some(now + Duration::from_secs(60));
        assert_eq!(st.pill(), Pill::Volume);
        (st.volume_until, st.headset) = (None, card(now));
        assert_eq!(st.pill(), Pill::Timer);
    }
    #[test]
    fn a_paused_player_leaves_the_pill_after_a_moment() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let now = Instant::now();
        // A video that waits in a tab since before we came.
        st.track = Some(song(false));
        st.played(false, now);
        assert_eq!((st.pill(), st.track_until), (Pill::Idle, None));
        let play = |st: &mut State, on: bool, at: Instant| {
            let before = st.plays();
            st.track.as_mut().unwrap().playing = on;
            st.played(before, at);
        };
        play(&mut st, true, now);
        assert_eq!((st.pill(), st.track_until), (Pill::Media, None));
        play(&mut st, false, now);
        assert_eq!((st.pill(), st.track_until), (Pill::Media, Some(now + LINGER)), "it may go on");
        // What else it tells while it is paused does not count as playing.
        play(&mut st, false, now + LINGER / 2);
        assert_eq!(st.track_until, Some(now + LINGER));
        play(&mut st, true, now);
        play(&mut st, false, now - LINGER);
        assert_eq!(st.pill(), Pill::Idle);
        // There is music all the same: the one behind plays.
        st.behind = vec![Behind { track: song(true), cover: None }];
        assert_eq!(st.pill(), Pill::Media);
        st.behind.clear();
        play(&mut st, true, now);
        assert_eq!(st.pill(), Pill::Media);
    }
    #[test]
    fn the_chosen_name_goes_before_that_of_windows() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.user = "Ada Nowak".into();
        assert_eq!(st.name(), "Ada Nowak");
        st.cfg.general.name = "Ola".into();
        assert_eq!(st.name(), "Ola");
    }
    #[test]
    fn a_second_screen_shows_what_is_on_it() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        st.main = 1;
        for (hwnd, id, monitor) in [(10, "a", 1), (11, "a", 2), (12, "b", 1)] {
            st.wins.push(os::wins::Win { hwnd, title: "x".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: false, monitor });
            st.owner.insert(hwnd, id.into());
        }
        let task = |id: &str, windows: &[isize], pinned| Task { id: id.into(), windows: windows.to_vec(), pinned };
        st.tasks = vec![task("pin", &[], true), task("a", &[10, 11], false), task("b", &[12], false)];
        let shown = |st: &State, m| st.tasks_on(m).iter().map(|t| format!("{}{}", t.id, t.windows.len())).collect::<Vec<_>>().join(" ");
        let windows = |st: &State, id, m| st.windows_on(id, m).iter().map(|w| w.hwnd).collect::<Vec<_>>();
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "pin0 a2 b1".into()));
        st.cfg.bar.apps_on = AppsOn::MainAndOwn;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a2 b1".into(), "a1".into()));
        assert_eq!((windows(&st, "a", 1), windows(&st, "a", 2)), (vec![10, 11], vec![11]));
        assert_eq!(windows(&st, "b", 2), [12], "better the one elsewhere than a second one");
        st.cfg.bar.apps_on = AppsOn::Own;
        assert_eq!((shown(&st, 1), shown(&st, 2)), ("pin0 a1 b1".into(), "a1".into()));
        // With a single bar nothing may go missing.
        st.cfg.bar.all_screens = false;
        assert_eq!(shown(&st, 1), "pin0 a2 b1");
    }
    #[test]
    fn the_words_take_turns_with_the_name_of_the_song() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let says = |st: &State| (st.said().now, st.said().next);
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(says(&st), two("", ""));
        st.track = Some(song(true));
        st.line = Some(1);
        assert_eq!(says(&st), two("Song", "Singer"));
        st.lyrics = Lyrics::parse("[00:10.00]One\n[00:12.00]Two\n[00:14.00]\n[00:40.00]Three").map(Arc::new);
        for (line, now, next) in [(None, "Song", "Singer"), (Some(0), "One", "Two"), (Some(1), "Two", "Three"), (Some(2), "Song", "Singer"), (Some(3), "Three", ""), (Some(9), "Song", "Singer")] {
            st.line = line;
            assert_eq!(says(&st), two(now, next), "{line:?}");
        }
        st.line = Some(0);
        st.track.as_mut().unwrap().playing = false;
        st.played(true, Instant::now());
        assert_eq!(says(&st), two("Song", "Singer"), "nobody sings while it is paused");
        // The icons next to the pill do not move with the words.
        st.cfg.bar.lyrics = smooth_core::config::Lyrics::Pill;
        let ctx = crate::ui::Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let sh = smooth_compose::Gfx::fonts().unwrap();
        let wide = |st: &State| crate::views::bar::size(st, &sh, ctx, Island::Pill);
        let paused = wide(&st);
        st.track.as_mut().unwrap().playing = true;
        let sung = wide(&st);
        st.lyrics = None;
        st.track.as_mut().unwrap().title = "A much longer name than the one before".into();
        assert_eq!((paused, sung), (sung, wide(&st)));
    }
    #[test]
    fn a_holiday_lasts_all_day() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        st.events = vec![Event { title: "Holiday".into(), place: String::new(), start: d.at(0), end: d.add(2).at(0), all_day: true }];
        for day in [d, d.add(1)] {
            let v = st.agenda(day);
            assert_eq!((v.len(), v[0].0, v[0].1), (1, day.at(0), day.add(1).at(0)));
        }
        assert!(st.agenda(d.add(2)).is_empty());
    }
    #[test]
    fn the_pill_shows_events_of_your_own() {
        let mut st = State::new(Config::default(), os::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None });
        let d = Date::new(2026, 12, 24);
        let own = |title: &str, start| OwnEvent { title: title.into(), start };
        st.now = d.at(14 * 60 + 30);
        st.own = vec![own("Later", d.at(16 * 60)), own("Dentist", d.at(15 * 60))];
        assert_eq!(st.pill(), Pill::Next(d.at(15 * 60), "Dentist".into()));
        st.events = vec![Event { title: "Call".into(), place: String::new(), start: d.at(14 * 60 + 45), end: d.at(15 * 60), all_day: false }];
        assert_eq!(st.pill(), Pill::Next(d.at(14 * 60 + 45), "Call".into()));
        // One without a time is kept at midnight, and does not start then.
        st.now = d.at(23 * 60 + 30);
        st.own = vec![own("Birthday", d.add(1).at(0))];
        assert_eq!(st.next_event(), None);
    }
}

//! Draws any view into a file, without touching the screen: `smooth --render home out.png`.
//! Used to look at the interface while working on it, and for the pictures in the docs.
use crate::state::*;
use crate::ui::*;
use crate::zone::{Drag, Ended, Said, Stage, Talk, Trouble, Upload, Way};
use crate::{layout, views};
use smooth_compose::{Bitmap, Gfx, Painter};
use smooth_core::agents::{Agent, Phase};
use smooth_core::chord::{Chord, Mods, Refusal};
use smooth_core::color::{rgb, Color, Palette};
use smooth_core::config::{self, Agents, Config, Island, Shortcut};
use smooth_core::date::Date;
use smooth_core::edit::{Steps, TextBox};
use smooth_core::feeds::{Sky, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::Event;
use smooth_core::lyrics::Lyrics;
use smooth_core::qr::Qr;
use smooth_core::removal::{Entry, Remove};
use smooth_core::send::Sent;
use smooth_core::share::{self, Message};
use smooth_core::sketch::{Sketch, Stroke};
use smooth_core::stash::{Picture, Sort, StashItem, StashKind};
use smooth_core::store::{OwnEvent, Todo};
use smooth_core::tasks::Task;
use smooth_core::{rect, Rect};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::share::Look;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::Result;
use windows::Win32::System::WinRT::*;

/// `what out.png [light] [top] [en|pl|ru|…] [scale=1.5] [wall=picture.jpg] [accent=#rrggbb]`
/// With an accent the picture is used as it is, so that several views can be put back into one scene.
pub fn run(args: &[String]) -> Result<()> {
    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        let _queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let has = |f: &str| args.iter().any(|a| a == f);
        let val = |f: &str| args.iter().find_map(|a| a.strip_prefix(f)?.strip_prefix('='));
        smooth_core::i18n::set_language(args.iter().find(|a| smooth_core::i18n::find(a).is_some()).map_or("en", |a| a.as_str()));
        let gfx = Gfx::new()?;
        gfx.shared.set_locale(smooth_core::i18n::tag());
        let scale: f32 = val("scale").and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let mut st = demo(!has("light"), val("wall"), val("accent").and_then(Color::parse));
        if has("top") {
            st.cfg.bar.edge = config::Edge::Top;
        }
        let name = args.first().map_or("bar", |s| s.as_str());
        if name == "layers" {
            let dir = std::path::PathBuf::from(args.get(1).map_or(".", |s| s.as_str()));
            let names: Vec<_> = args[2.min(args.len())..].iter().filter(|a| *a != "light" && smooth_core::i18n::find(a).is_none() && !a.contains('=')).collect();
            // Sharp enough to be seen from up close.
            crate::icons::SIZE.store(256, std::sync::atomic::Ordering::Relaxed);
            let picture = |f: &str| val(f).and_then(|p| os::image::load(p, 512).ok()).map(|p| Bitmap::new(p.w, p.h, p.bgra));
            let mut icons = std::collections::HashMap::from([("Notes".to_string(), picture("icon"))]);
            icons.insert(format!("{}{}", crate::icons::FACE, val("face").unwrap_or("")), picture("face"));
            let staged = || {
                let mut st = demo(!has("light"), None, val("accent").and_then(Color::parse));
                st.notes[0].face = val("face").map(|f| smooth_core::toast::Face { path: f.into(), round: true });
                if let Some(p) = val("cover").and_then(|p| os::image::load(p, 640).ok()) {
                    st.cover = Some(crate::cover::Cover::new(Arc::new(p)));
                }
                st
            };
            return layers(&gfx, staged, icons, &dir, &names, scale);
        }
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            std::process::exit(2);
        };
        let out = args.get(1).cloned().unwrap_or("out.png".into());
        // The first pass finds out which pictures are needed.
        for _ in 0..2 {
            gfx.shared.cut();
            let (w, h, px) = paint(&gfx, &st, &list, scale)?;
            let wanted: Vec<String> = st.wanted.borrow_mut().drain().collect();
            for k in wanted {
                let i = crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra));
                st.icons.borrow_mut().insert(k, i);
            }
            os::image::save_png(std::path::Path::new(&out), &Pixels { w, h, bgra: px })?;
        }
        for s in gfx.shared.cut() {
            eprintln!("does not fit: {s}");
        }
        Ok(())
    }
}

fn pick(st: &mut State, name: &str) -> Option<Vec<What>> {
    let page = |s: &str| Page::ALL.into_iter().find(|p| format!("{p:?}").to_lowercase() == s);
    let island = |s: &str| Island::ALL.iter().copied().find(|i| format!("{i:?}").to_lowercase() == s);
    Some(vec![match name {
        "bar" => return Some(vec![]),
        "home" => What::Home,
        // The stash among the tabs: something was just deleted, and the next one is about to be.
        "home-undo" => {
            (st.cfg.home.stash, st.tab) = (true, Tab::Stash);
            let id = |st: &State| st.stash.items.iter().find(|i| !i.pinned).map(|i| i.id);
            let first = id(st)?;
            st.stash.throw(first, Instant::now());
            st.sure = id(st).map(|id| Sure { id, since: Instant::now(), beside: false });
            What::Home
        }
        "home-exact" => {
            (st.timer, st.timer_exact) = (None, true);
            What::Home
        }
        // All the words of a song, alone and beside the home panel.
        "words" | "home-words" | "words-break" => {
            let lines = [
                "Leave a light on in the harbour",
                "I will find my way back to you by the morning",
                "Every window that you open",
                "Lets another summer in",
                "",
                "Hold the line",
                "Hold the line until the water turns",
                "There is a road below the river and it runs all the way home",
                "Leave a light on",
                "Leave a light on in the harbour",
                "And I will find my way",
            ];
            let text: Vec<String> = lines.iter().enumerate().map(|(i, l)| format!("[00:{:02}.00]{l}", i * 5)).collect();
            st.lyrics = Lyrics::parse(&text.join("\n")).map(Arc::new);
            st.line = Some(if name == "words-break" { 4 } else { 6 });
            if name == "home-words" {
                st.tab = Tab::Todo;
                return Some(vec![What::Home, What::Words]);
            }
            What::Words
        }
        "month" => {
            st.month = true;
            st.tab = Tab::Todo;
            What::Home
        }
        "notes" => {
            st.tab = Tab::Notes;
            What::Home
        }
        "start" => What::Start,
        "seek" => {
            st.field = Some(Field::Search);
            What::Seek
        }
        "drop" | "drop-text" => {
            st.zone.drag = Some(Drag { files: name == "drop", over: Some(if name == "drop" { Way::Link } else { Way::Phone }), since: Instant::now() });
            What::Drop
        }
        "zone" => What::Zone,
        _ if name.starts_with("zone-") => {
            zone(st, name.trim_start_matches("zone-"))?;
            What::Zone
        }
        // What VS Code opened lately, and a command that asks first.
        "find-code" | "find-code-one" | "find-asks" | "search-code" => {
            st.projects = Some(projects());
            let typed = match name {
                "find-code-one" => "code har",
                "find-asks" => "restart",
                _ => "code",
            };
            st.drafts.insert(Field::Search, TextBox::new(typed));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, typed);
            st.selected = 0;
            if name == "find-asks" {
                st.selected = st.results.iter().position(|h| h.asks).unwrap_or(0);
                st.armed = st.results.get(st.selected).map(|h| h.key.clone());
            }
            if name == "search-code" {
                What::Start
            } else {
                What::Find
            }
        }
        "menu-project" => {
            let p = projects().remove(0);
            let key = p.key();
            st.projects = Some(vec![p]);
            What::Menu(Menu::Project(key))
        }
        "menu-file" => What::Menu(Menu::File(r"C:\Windows\notepad.exe".into(), false)),
        "menu-folder" => What::Menu(Menu::File(r"C:\Windows\Web".into(), true)),
        "menu-result" => {
            let h = crate::search::results(st, "2*21").remove(0);
            let m = Menu::Result(h.title.clone(), h.kind);
            st.results = vec![h];
            What::Menu(m)
        }
        "find" => {
            st.field = Some(Field::Search);
            What::Find
        }
        "find-results" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            st.selected = 0;
            What::Find
        }
        "search" => {
            st.drafts.insert(Field::Search, TextBox::new("no"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "no");
            st.selected = 0;
            What::Start
        }
        "code" => What::Code,
        "retouch" | "retouch-crop" | "retouch-text" | "retouch-shot" => {
            retouch(st, name)?;
            What::Retouch(name.ends_with("shot"))
        }
        "bar-told" | "bar-told-colour" => {
            (st.code, st.toast) = (None, None);
            let color = name.ends_with("colour").then(|| rgb(0x2f7cf6));
            let (glyph, says) = if color.is_some() { (g::PICKER, tr("Colour copied")) } else { (g::TEXT, tr("Text copied")) };
            st.told = Some(Told { glyph, color, says, act: Act::Toggle(What::Clips), until: Instant::now() + Duration::from_secs(60), turn: 0 });
            return Some(vec![]);
        }
        "clips"
        | "clips-pictures"
        | "clips-search"
        | "clips-empty"
        | "clips-rich"
        | "clips-colour"
        | "clips-sure"
        | "clips-sure-beside"
        | "clips-pictures-sure"
        | "clips-undo"
        | "clips-pinned"
        | "shot"
        | "shot-sure"
        | "bar-shot" => {
            copy(st);
            if name.contains("pictures") {
                st.sort = Sort::Pictures;
            }
            if name.ends_with("search") {
                st.drafts.insert(Field::Clips, TextBox::new("the"));
            }
            if name.ends_with("empty") {
                st.stash = Default::default();
            }
            st.field = Some(Field::Clips);
            st.clips = st.stash.find(st.draft(Field::Clips), st.sort);
            st.selected = st.newest();
            let text = |i: &StashItem, says: &str| matches!(&i.kind, StashKind::Text(t) if t.starts_with(says));
            if let Some(says) = ["The harbour", "rgb"].iter().zip(["rich", "colour"]).find_map(|(t, n)| name.ends_with(n).then_some(*t)) {
                st.selected = st.clips.iter().position(|id| st.stash.get(*id).is_some_and(|i| text(i, says)))?;
            }
            let asked = match name {
                "shot-sure" => st.shot.map(|s| s.id),
                "clips-pinned" => {
                    st.selected = 0;
                    st.clips.first().copied()
                }
                _ => st.clips.get(st.selected).copied(),
            };
            let beside = name.ends_with("beside");
            if beside || name.ends_with("sure") || name.ends_with("pinned") {
                st.sure = asked.map(|id| Sure { id, since: Instant::now(), beside });
            }
            if name.ends_with("undo") {
                st.stash.throw(asked?, Instant::now());
                st.clips = st.stash.find("", st.sort);
            }
            match name {
                "shot" | "shot-sure" => What::Shot,
                "bar-shot" => {
                    st.code = None;
                    return Some(vec![]);
                }
                _ => What::Clips,
            }
        }
        "switcher" => What::Switcher,
        "windows" => What::Windows("Notes".into()),
        "media-preview" | "media-paused" => {
            let id = "MSEdge";
            st.players.push(os::media::Player { key: 1, app: id.into(), playing: name == "media-preview", can_play_pause: true, can_prev: true, can_next: true });
            st.owner.insert(401, id.into());
            st.wins.push(os::wins::Win { hwnd: 401, title: "Northern Lights – The Quiet Hours".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized: true, monitor: 1 });
            What::Windows(id.into())
        }
        "carried" => What::Carried(61),
        "lyrics" | "lyrics-large" | "pill-lyrics" | "pill-lyrics-large" | "lyrics-break" => {
            (st.code, st.toast, st.timer) = (None, None, None);
            st.lyrics = Lyrics::parse("[01:20.00]Leave a light on in the harbour\n[01:25.10]I will find my way back to you by the morning\n[01:31.00]").map(Arc::new);
            st.line = Some(if name == "lyrics-break" { 2 } else { 0 });
            if name.ends_with("large") {
                st.cfg.bar.lyrics_pill = config::Fit::limits(config::Lyrics::Pill)[1];
                st.cfg.bar.lyrics_floating = config::Fit { size: 22.0, width: 620.0 };
            }
            if name.starts_with("pill") {
                st.cfg.bar.lyrics = config::Lyrics::Pill;
                return Some(vec![]);
            }
            What::Lyrics
        }
        "quick" => What::Quick(Quick::Main),
        // Chosen by somebody: tiles of Windows, and one of them in the hand.
        "quick-own" | "quick-order" | "quick-tiles" | "quick-tiles-drag" | "quick-tiles-order" | "quick-all" | "hotspot" | "hotspot-off" | "project" | "menu-tile" | "menu-block" => {
            use config::{Block, Shelf, Tile, Tiles};
            st.switches = os::switches::Switches {
                airplane: Some(false),
                night: Some(true),
                nearby: Some(false),
                captions: Some(false),
                project: Some(os::switches::Project::First),
                hotspot: Some(os::switches::Hotspot {
                    on: name != "hotspot-off",
                    name: "Harbour".into(),
                    guests: 3,
                    most: 8,
                    devices: vec!["Ada’s phone".into(), "tablet".into(), "3a:5c:11:7e:02:9b".into()],
                    ..Default::default()
                }),
                asked: true,
            };
            st.cfg.quick.put(Tile::Hotspot, Some((Shelf::Large, 2)));
            st.cfg.quick.put(Tile::Power, None);
            st.cfg.quick.put(Tile::Captions, Some((Shelf::Small, 5)));
            if name.ends_with("drag") {
                st.tile_held = Some(crate::views::tiles::Piece::Tile(Tile::Hotspot));
            }
            if name.ends_with("order") {
                st.cfg.quick.move_to(Block::Sliders, 0);
                st.tile_held = Some(crate::views::tiles::Piece::Block(Block::Small));
            }
            if name.ends_with("all") {
                st.cfg.quick = Tiles { large: Tile::ALL[..6].to_vec(), small: Tile::ALL[6..].to_vec(), ..Tiles::default() };
            }
            match name {
                "quick-own" | "quick-order" | "quick-all" => What::Quick(Quick::Main),
                "project" => What::Quick(Quick::Project),
                "menu-tile" => What::Menu(Menu::Tile(Tile::Hotspot, false)),
                "menu-block" => What::Menu(Menu::Block(Block::Small)),
                n if n.starts_with("hotspot") => What::Quick(Quick::Hotspot),
                _ => What::Quick(Quick::Tiles),
            }
        }
        "tray-quick" | "tray-pins" | "tray-bar" => {
            for (id, label) in [
                ("Microsoft.Windows.Explorer", "Explorer"),
                (r"C:\Windows\System32\notepad.exe", "Notepad"),
                (r"C:\Windows\System32\Taskmgr.exe", "Task Manager"),
                ("MSEdge", "Microsoft Edge"),
                (r"C:\Windows\System32\SnippingTool.exe", "Snipping Tool"),
                (r"C:\Windows\System32\mstsc.exe", "Remote Desktop"),
            ] {
                let Some(p) = crate::icons::load(id, None) else { continue };
                let i = st.tray.len();
                st.icons.borrow_mut().insert(format!("tray:{i}"), Some(Bitmap::new(p.w, p.h, p.bgra.clone())));
                let mut icon = os::tray::Icon::default();
                icon.tip = label.into();
                icon.pin_key = id.into();
                icon.image = Some(Arc::new(p));
                st.tray.push(icon);
                if matches!(i, 0 | 2 | 3) {
                    st.cfg.bar.toggle_tray_pin(id);
                }
            }
            match name {
                "tray-bar" => {
                    st.cfg.bar.order.retain(|i| !matches!(i, Island::Wallpaper | Island::Github));
                    st.tasks.retain(|t| matches!(t.id.as_str(), "Microsoft.Windows.Explorer" | "MSEdge" | "Notes"));
                    st.code = None;
                    return Some(vec![]);
                }
                "tray-quick" => What::Quick(Quick::Main),
                _ => What::Quick(Quick::Tray),
            }
        }
        "wifi" | "wifi-refreshing" => {
            st.net.scanning = name == "wifi-refreshing";
            What::Quick(Quick::Wifi)
        }
        "bluetooth" => What::Quick(Quick::Bluetooth),
        "mixer" | "mixer-empty" | "mixer-beyond" => {
            st.mixer = true;
            st.cfg.sound.beyond = name == "mixer-beyond";
            if name == "mixer-empty" {
                st.sound.sessions.clear();
            }
            What::Quick(Quick::Main)
        }
        "sound" => What::Quick(Quick::Sound),
        "power" => What::Quick(Quick::Power),
        "weather" => What::Weather,
        "menu" => What::Menu(Menu::App("Notes".into())),
        "menu-bar" => What::Menu(Menu::Bar),
        "menu-microphone" => What::Menu(Menu::Sign(Sign::Microphone)),
        "menu-camera" => What::Menu(Menu::Sign(Sign::Camera)),
        "menu-network" => What::Menu(Menu::Sign(Sign::Network)),
        "menu-sound" => What::Menu(Menu::Sign(Sign::Sound)),
        "menu-battery" => What::Menu(Menu::Sign(Sign::Battery)),
        "menu-clock" => What::Menu(Menu::Sign(Sign::Clock)),
        "find-tool" => {
            st.drafts.insert(Field::Search, TextBox::new("disk management"));
            st.field = Some(Field::Search);
            st.results = crate::search::results(st, "disk management");
            What::Find
        }
        "menu-language" => What::Menu(Menu::Language),
        "menu-lyrics" => What::Menu(Menu::Lyrics),
        // New keys for the quick search are awaited: nothing yet, some of them, and some that are no good.
        "keys-new" | "keys-held" | "keys-refused" | "keys-other" => {
            let held = Mods { ctrl: name == "keys-held", ..Mods::NONE };
            st.recording = (name != "keys-other").then_some(Recording { of: Shortcut::Find, held, refused: (name == "keys-refused").then_some(Refusal::Taken) });
            st.cfg.general.find_keys = Chord { mods: Mods { ctrl: true, ..Mods::NONE }, key: b'Q' as u16 };
            What::Settings(Page::Keys)
        }
        "menu-start" => What::Menu(Menu::StartApp("Notes".into())),
        "menu-uninstall" => What::Menu(Menu::Uninstall("Notes".into())),
        "tip" => What::Tip("Visual Studio Code".into()),
        "welcome0" => What::Welcome(0),
        "welcome1" => What::Welcome(1),
        "welcome2" => What::Welcome(2),
        _ => match name.split_once('-') {
            Some(("settings", p)) => What::Settings(page(p)?),
            Some(("widget", i)) => What::Widget(island(i)?),
            Some(("pill", mode)) => {
                if mode != "music" {
                    st.track = None;
                }
                let soon = Instant::now() + Duration::from_secs(60);
                match mode {
                    "toast" => st.toast = st.notes.first().map(|n| Toast { note: n.clone(), until: soon, to: To::Sender }),
                    "agent" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Question)]),
                    "agents" => st.agents = Some(vec![agent("Dark theme for the settings", Phase::Working), agent("Release notes", Phase::Working)]),
                    "code" => {}
                    "headphones" => st.headset = Some(headset("Northern Buds Pro", Some(80), soon)),
                    "headphones-new" => st.headset = Some(headset("NH-1000", None, soon)),
                    "headphones-gone" => st.headset = Some(Headset { here: false, ..headset("Northern Buds Pro", None, soon) }),
                    "volume" => st.volume_until = Some(soon),
                    "send" => zone(st, "links")?,
                    "phone" => zone(st, "talk")?,
                    "sent" | "unsent" => {
                        let title = if mode == "sent" { tr("Link copied") } else { tr("The service does not answer") };
                        st.zone.said = Some(Said { good: mode == "sent", title, name: "Harbour film.mp4".into(), until: soon });
                    }
                    "timer" => st.timer = Some(Timer { total: 1500, ends: Instant::now() + Duration::from_secs(1112), paused: None, focus: true }),
                    _ => {}
                }
                st.cfg.alerts.agents = Agents::All;
                if mode != "code" {
                    st.code = None;
                }
                if mode == "next" {
                    st.events[0].start = st.now + 720;
                }
                if st.zone.bubble().is_some() {
                    return Some(vec![What::Island(Island::Pill), What::Island(Island::Zone)]);
                }
                What::Island(Island::Pill)
            }
            _ => return None,
        },
    }])
}

/// The drop zone in the middle of something.
fn zone(st: &mut State, name: &str) -> Option<()> {
    let utc = os::util::now();
    if name == "links" {
        let up = |id, file: &str, stage, size, moved| {
            let mut u = Upload::new(id, vec![file.into()], 24);
            (u.stage, u.size, u.moved, u.pace) = (stage, size, moved, 3.4e6);
            u
        };
        st.zone.uploads = vec![up(1, r"C:\none\Harbour film.mp4", Stage::Going, 412 << 20, 174 << 20), up(2, r"C:\none\Tide table.pdf", Stage::Queued, 0, 0)];
        let sent = |name: &str, size, hours: i64| Sent { name: name.into(), size, link: format!("https://send.example/{name}"), ends: utc + hours * 3600 + 60 };
        st.zone.links = vec![sent("Photos of the pier + 11.zip", 38 << 20, 23), sent("Invoice.pdf", 240 << 10, 2)];
        st.zone.copied = Some(st.zone.links[0].link.clone());
        return Some(());
    }
    st.zone.way = Way::Phone;
    if name == "phone" || name == "alone" {
        st.zone.trouble = (name == "alone").then_some(Trouble::NoNetwork);
        return Some(());
    }
    let mut all = vec![];
    let mut put = |m: Message| all.push(Message { id: all.len().to_string(), at: 14 * 60 + 2 + all.len() as i64 / 5 * 20, ..m });
    let picture = r"C:\Windows\Web\Screen\img104.jpg";
    if matches!(name, "talk" | "over") {
        put(Message::words(false, "Are the keys still with you?")?);
        put(Message::words(true, "Yes, both sets. The boat leaves from the second pier at eight, so be there a little before, and bring the blue folder.")?);
        put(Message::words(false, "https://www.rust-lang.org/learn")?);
        put(Message { stage: share::Stage::Here, ..Message::file(false, "Pier.jpg", picture, 2_400_000) });
        put(Message { stage: share::Stage::Kept, ..Message::file(false, "Tickets.pdf", r"C:\Windows\win.ini", 240_000) });
        put(Message { done: 240_000, ..Message::file(true, "Tide table.docx", r"C:\Windows\win.ini", 240_000) });
        put(Message { stage: share::Stage::Coming, done: 31 << 20, ..Message::file(false, "Harbour film.mp4", "x", 74 << 20) });
        put(Message { stage: share::Stage::Waiting, ..Message::file(false, "Notes from the office.zip", "x", 5 << 20) });
    }
    let phones = if matches!(name, "talk" | "empty") { vec!["iPhone"] } else { vec![] };
    st.zone.talk = Some(Talk {
        qr: Qr::new("http://192.168.1.24:8080/k3m9x2p7qa/")?,
        typed: "192.168.1.24/4821".into(),
        look: Look { messages: all, phones },
        met: name != "code",
        code: name == "again",
        over: (name == "over").then_some(Ended::Idle),
        sizes: Default::default(),
    });
    st.field = Some(Field::Talk);
    st.drafts.insert(Field::Talk, TextBox::new(if name == "talk" { "On my way" } else { "" }));
    Some(())
}

/// Projects that nobody has.
fn projects() -> Vec<Rc<smooth_core::projects::Project>> {
    use smooth_core::projects::{project, stack};
    let list = [
        ("harbour-lights", "Cargo.toml"),
        ("tide-table", "pom.xml"),
        ("garden", "pyproject.toml"),
        ("recipes", ""),
        ("harmony", "go.mod"),
        ("snow", "composer.json"),
        ("lantern", "index.html"),
        ("pier-two", "CMakeLists.txt"),
    ];
    let one = |(name, file): (&str, &str)| {
        let mut p = project(&format!("file:///c%3A/Users/ada/dev/{name}"), false, r"C:\Users\ada")?;
        p.stack = stack(&[file.to_string()], || None);
        Some(Rc::new(p))
    };
    list.into_iter().filter_map(one).collect()
}

/// Somebody has been copying for a while; the pictures are the ones Windows comes with.
fn copy(st: &mut State) {
    let utc = os::util::now();
    let mut put = |k, ago, p| {
        st.stash.push(k, utc - ago, p);
    };
    let mut at = 86400 * 3;
    for (i, name) in [
        "Screen\\img105",
        "Wallpaper\\ThemeB\\img25",
        "Wallpaper\\ThemeC\\img30",
        "Screen\\img104",
        "Wallpaper\\ThemeD\\img33",
        "Wallpaper\\ThemeA\\img21",
        "Wallpaper\\Windows\\img19",
        "Screen\\img101",
    ]
    .into_iter()
    .enumerate()
    {
        let path = format!("C:\\Windows\\Web\\{name}.jpg");
        if let Ok(Pixels { w, h, .. }) = os::image::load(&path, 4096) {
            let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
            put(StashKind::Image(path), at, Some(Picture { w, h, bytes, shot: i % 2 == 1 }));
            at /= 3;
        }
    }
    put(StashKind::Text("rgb(47, 124, 246)".into()), 400, None);
    put(
        StashKind::Text("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.".into()),
        200,
        None,
    );
    put(StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), r"C:\Windows\win.ini".into()]), 120, None);
    put(StashKind::Text("https://www.rust-lang.org/learn".into()), 50, None);
    if let Some(i) = st.stash.items.iter_mut().find(|i| matches!(&i.kind, StashKind::Text(t) if t.starts_with("The"))) {
        i.rich = Some("text.html".into());
    }
    if let Some(i) = st.stash.items.iter().find(|i| i.shot()) {
        st.shot = Some(Shot { id: i.id, until: Instant::now() + Duration::from_secs(60), away: false });
    }
}

/// Something of it is being changed.
fn retouch(st: &mut State, name: &str) -> Option<()> {
    copy(st);
    let of = if name.ends_with("text") {
        let page = TextBox::page("The harbour office opens at eight. Bring the blue folder and both sets of keys, and ask for the tide table at the desk.\n\nThe boat leaves from the second pier.");
        let mut steps = Steps::default();
        steps.note(TextBox::new("The harbour office"), &page);
        st.drafts.insert(Field::Touch, TextBox { anchor: 45, caret: 56, ..page.clone() });
        st.field = Some(Field::Touch);
        Touched::Text { was: page.text, steps, written: Default::default(), goal: None }
    } else {
        let (path, (w, h)) = st.stash.items.iter().find_map(|i| Some((i.face()?.to_string(), i.picture.map(|p| (p.w, p.h))?)))?;
        let mut sketch = Sketch::new(w, h);
        let at = |i: i32| (w as f32 * (0.3 + 0.004 * i as f32), h as f32 * (0.55 + 0.12 * (i as f32 / 9.0).sin()));
        sketch.draw(Stroke { color: rgb(views::retouch::INKS[0]), width: w as f32 / 160.0, points: (0..80).map(at).collect() });
        let tool = if name.ends_with("crop") { Tool::Crop } else { Tool::Pencil };
        Touched::Picture { path, size: (w, h), sketch: Rc::new(sketch), tool, ink: 0 }
    };
    st.touch = Some(Touch { id: st.stash.items.first()?.id, of, busy: false });
    Some(())
}

/// What lies under the words of a list, and whether it starts from its end: found out without painting a thing.
fn marked(p: &mut Painter, st: &State, ctx: Ctx, what: &What, (r, h): (Rect, f32)) -> (Option<(Rect, f32)>, bool) {
    let mut out = Out::default();
    p.clip(rect(r.x, r.y, 0.0, 0.0));
    p.inner(rect(r.x, r.y, r.w, h), |p| {
        let mut ui = Ui::new(p, st, ctx);
        views::body(&mut ui, what);
        out = ui.out;
    });
    p.unclip();
    (out.mark, out.from_end)
}

/// The parts of views, each in a file of its own and without the glass, for putting them together elsewhere.
/// `layers.json` says where everything goes. A view can have a value: `pill-volume:0.4`, `search:timer 10`.
fn layers(gfx: &Rc<Gfx>, demo: impl Fn() -> State, mut icons: std::collections::HashMap<String, Option<Rc<Bitmap>>>, dir: &std::path::Path, names: &[&String], scale: f32) -> Result<()> {
    let _ = std::fs::create_dir_all(dir);
    let sh = &gfx.shared;
    let four = |r: Rect| serde_json::json!([r.x, r.y, r.w, r.h]);
    let hex = |c: Color| serde_json::json!([c.r, c.g, c.b, c.a]);
    let mut all = serde_json::Map::new();
    for (n, full) in names.iter().enumerate() {
        let (name, value) = full.split_once(':').unwrap_or((full, ""));
        let mut st = demo();
        let Some(list) = pick(&mut st, name) else {
            eprintln!("unknown view: {name}");
            continue;
        };
        let number = value.parse::<f32>().ok();
        match (name, number) {
            ("pill-volume", Some(v)) => st.sound.volume = v,
            ("pill-timer", Some(v)) => st.timer = Some(Timer { total: 600, ends: Instant::now(), paused: None, focus: false }).map(|t| Timer { ends: t.ends + Duration::from_secs_f32(v), ..t }),
            ("switcher", Some(v)) => {
                st.selected = v as usize;
                st.switch.truncate(6);
            }
            ("search" | "find", _) if !value.is_empty() => {
                st.drafts.insert(Field::Search, TextBox::new(value));
                st.results = crate::search::results(&st, value);
                st.selected = 0;
            }
            _ => {}
        }
        let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let whole = list.is_empty();
        let parts: Vec<(What, Rect)> = if whole {
            layout::islands(&st, sh, &mut ctx, None).into_iter().map(|(i, r)| (What::Island(i), r)).collect()
        } else {
            let s = views::size(&st, sh, ctx, &list[0]);
            vec![(list[0].clone(), rect(0.0, 0.0, s.0, s.1))]
        };
        for (what, r) in parts {
            let key = match &what {
                What::Island(i) if whole => format!("{full}/{}", format!("{i:?}").to_lowercase()),
                _ => full.to_string(),
            };
            let file = |k: &str| format!("{n}{}{k}.png", if whole { key.rsplit('/').next().unwrap_or("") } else { "" });
            let mut out = Out::default();
            // Twice: the first time finds out which pictures are needed.
            for _ in 0..2 {
                st.icons.borrow_mut().extend(icons.clone());
                let (w, h) = ((r.w * scale).ceil() as u32, (r.h * scale).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale, |p| {
                    p.inner(rect(0.0, 0.0, r.w, r.h), |p| {
                        out = page(p, &st, ctx, &what);
                        out.switches.iter().for_each(|s| draw_switch(p, &st.pal, s));
                    });
                    if let Some((a, h)) = out.body {
                        p.clip(a);
                        let (m, end) = marked(p, &st, ctx, &what, (a, h));
                        p.inner(rect(a.x, a.y - if end { (h - a.h).max(0.0) } else { 0.0 }, a.w, h), |p| {
                            if let Some((r, q)) = m {
                                p.fill(r, q, st.pal.track);
                            }
                            let mut ui = Ui::new(p, &st, ctx);
                            views::body(&mut ui, &what);
                            let o = ui.out;
                            o.switches.iter().for_each(|s| draw_switch(p, &st.pal, s));
                        });
                        p.unclip();
                    }
                })?;
                os::image::save_png(&dir.join(file("")), &Pixels { w, h, bgra })?;
                for k in st.wanted.borrow_mut().drain() {
                    icons.entry(k.clone()).or_insert_with(|| crate::icons::load(&k, None).map(|p| Bitmap::new(p.w, p.h, p.bgra)));
                }
            }
            let mut sprites = vec![];
            for (i, s) in out.sprites.iter().enumerate() {
                let (w, h) = ((s.r.w * scale * 1.5).ceil() as u32, (s.r.h * scale * 1.5).ceil() as u32);
                let bgra = gfx.offscreen(w, h, scale * 1.5, |p| draw_sprite(p, &st.pal, &s.draw, p.area()))?;
                let name = file(&format!("-{i}"));
                os::image::save_png(&dir.join(&name), &Pixels { w, h, bgra })?;
                sprites.push(serde_json::json!({ "key": s.key, "at": four(s.r), "file": name }));
            }
            let view = serde_json::json!({
                "file": file(""), "at": four(r), "radius": views::radius(&what, r), "sprites": sprites,
                "ring": out.ring.map(|(r, q)| serde_json::json!([r.x, r.y, r.w, r.h, q])),
                "wave": out.wave.map(|(r, c)| serde_json::json!({ "at": four(r), "colour": hex(c) })),
                "caret": out.caret.map(four),
                "windows": out.thumbs.iter().map(|(h, r)| serde_json::json!({ "id": h, "at": four(*r) })).collect::<Vec<_>>(),
                "spots": out.spots.iter().map(|s| serde_json::json!({ "name": s.label, "at": four(s.r) })).collect::<Vec<_>>(),
            });
            all.insert(key, view);
        }
        let p = &st.pal;
        all.insert("palette".into(), serde_json::json!({ "accent": hex(p.accent), "text": hex(p.text), "dim": hex(p.dim), "rim": hex(p.rim), "top": hex(p.tint.0), "bottom": hex(p.tint.1) }));
    }
    let _ = std::fs::write(dir.join("layers.json"), serde_json::Value::Object(all).to_string());
    Ok(())
}

fn agent(title: &str, phase: Phase) -> Agent {
    Agent { id: title.into(), title: title.into(), project: "Notes".into(), run: String::new(), phase }
}

fn glass(p: &mut Painter, st: &State, r: Rect, radius: f32) {
    for i in (1..=14).rev() {
        let g = i as f32 * 1.6;
        p.fill(rect(r.x - g, r.y - g + 2.0, r.w + 2.0 * g, r.h + 2.0 * g), radius + g, Color::BLACK.alpha(if st.pal.dark { 0.011 } else { 0.005 }));
    }
    p.fill_gradient(r, radius, &[(0.0, st.pal.tint.0), (1.0, st.pal.tint.1)], false);
    p.stroke(r, radius, 1.0, st.pal.rim);
}

fn headset(name: &str, battery: Option<u8>, until: Instant) -> Headset {
    Headset { name: name.into(), in_ears: smooth_core::headset::in_ears(name), here: true, battery, until }
}
/// All that is painted, and what lies below it.
fn page(p: &mut Painter, st: &State, ctx: Ctx, w: &What) -> Out {
    let draw = |p: &mut Painter| {
        let mut ui = Ui::new(p, st, ctx);
        views::draw(&mut ui, w);
        ui.out
    };
    let out = draw(p);
    if let Some(d) = &out.deck {
        smooth_compose::deck::still(p, d);
        p.inner(d.at, |p| {
            let mut ui = Ui::new(p, st, ctx);
            views::home::player(&mut ui, rect(0.0, 0.0, d.at.w, d.at.h));
            if let Some((r, t, s)) = &ui.out.marquee {
                ui.p.text(t, *r, *s);
            }
        });
    }
    if let Some(e) = &out.easel {
        e.still(p);
    }
    if let Some(l) = &out.light {
        // As if the pointer were a little beside the middle of the chosen place.
        let at = l.places.get(l.on.unwrap_or(0)).map_or((0.0, 0.0), |(r, _)| (r.cx() + 24.0, r.cy() + 14.0));
        smooth_compose::light::still(p, l, at);
        for (r, _) in &l.places {
            p.clip(*r);
            draw(p);
            p.unclip();
        }
    }
    out
}
/// One view the way the compositor would show it.
pub fn view(p: &mut Painter, st: &State, ctx: Ctx, w: &What, r: Rect) -> Out {
    let mut out = Out::default();
    p.inner(r, |p| {
        out = page(p, st, ctx, w);
        if let Some((r, q)) = out.ring {
            p.stroke(r, q, 2.0, st.pal.accent);
        }
        out.switches.iter().for_each(|s| draw_switch(p, &st.pal, s));
        for s in &out.sprites {
            draw_sprite(p, &st.pal, &s.draw, s.r);
        }
        if let Some((r, c)) = out.wave {
            for i in 0..5 {
                let h = r.h * [0.45, 0.8, 1.0, 0.6, 0.3][i];
                p.fill(rect(r.x + i as f32 * 5.6, r.cy() - h / 2.0, 3.4, h), 1.7, c);
            }
        }
        if let Some((pair, gauge)) = &out.headset {
            smooth_compose::headset::still(p, pair, gauge.as_ref());
        }
        if let Some((r, t, s)) = &out.marquee {
            p.text(t, *r, *s);
        }
        if let Some((at, style, said)) = &out.verse {
            p.text(&said.now, at[0], style[0]);
            p.text(&said.next, at[1], style[1]);
        }
        if let Some(r) = out.caret {
            p.fill(r, 0.8, st.pal.accent);
        }
        for (_, r) in &out.thumbs {
            p.fill_gradient(*r, 9.0, &[(0.0, rgb(0x2b3350)), (1.0, rgb(0x10131f))], false);
        }
        if let Some((r, h)) = out.body {
            // The words of a song are where the line that is sung is in the middle.
            let sung = views::lyrics::sung(st, p.shared(), r.w).filter(|_| *w == What::Words);
            let (m, end) = marked(p, st, ctx, w, (r, h));
            let up = sung.map_or(if end { h - r.h } else { 0.0 }, |(_, l)| l.cy() - r.h / 2.0).clamp(0.0, (h - r.h).max(0.0));
            p.clip(r);
            p.inner(rect(r.x, r.y - up, r.w, h), |p| {
                if let Some((r, q)) = m {
                    p.fill(r, q, st.pal.track);
                }
                let mut ui = Ui::new(p, st, ctx);
                views::body(&mut ui, w);
                let o = ui.out;
                o.switches.iter().for_each(|s| draw_switch(p, &st.pal, s));
                if let Some((r, q)) = o.ring {
                    p.stroke(r, q, 2.0, st.pal.accent);
                }
                if let Some(c) = o.caret {
                    p.fill(c, 0.8, st.pal.accent);
                }
                if let Some((i, l)) = sung {
                    p.inner(l, |p| views::lyrics::bright(p, st, i));
                }
            });
            p.unclip();
        }
    });
    out
}
fn paint(gfx: &Rc<Gfx>, st: &State, list: &[What], scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let sh = &gfx.shared;
    let mut ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
    let (w, h) = match list.first() {
        None => (1920.0, 130.0),
        Some(x) => {
            let s = views::size(st, sh, ctx, x);
            let more = list.get(1).map_or(0.0, |x| layout::GAP + views::size(st, sh, ctx, x).0);
            (s.0 + more + 80.0, s.1 + 80.0)
        }
    };
    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let px = gfx.offscreen(pw, ph, scale, |p| {
        match &st.wallpaper {
            Some(b) => p.image(b, p.area(), 0.0, 1.0),
            None => p.fill_gradient(p.area(), 0.0, &[(0.0, rgb(0x3a4a7a)), (1.0, rgb(0xb0688c))], true),
        }
        match list.first() {
            None => {
                let all = layout::islands(st, sh, &mut ctx, None);
                for (i, r) in all {
                    let r = r.offset(0.0, h - ctx.h);
                    let what = What::Island(i);
                    glass(p, st, r, views::radius(&what, r));
                    view(p, st, ctx, &what, r);
                }
            }
            Some(x) => {
                let r = rect(40.0, 40.0, views::size(st, sh, ctx, x).0, h - 80.0);
                glass(p, st, r, views::radius(x, r));
                view(p, st, ctx, x, r);
                if let Some(x) = list.get(1) {
                    let s = views::size(st, sh, ctx, x);
                    let r = rect(r.right() + layout::GAP, r.y, s.0, s.1);
                    glass(p, st, r, views::radius(x, r));
                    view(p, st, ctx, x, r);
                }
            }
        }
    })?;
    Ok((pw, ph, px))
}

/// A made-up day, so that every view has something to show.
fn demo(dark: bool, wall: Option<&str>, accent: Option<Color>) -> State {
    let mut cfg = Config::default();
    cfg.general.name = "Ada".into();
    cfg.bar.order = vec![Island::Wallpaper, Island::Github, Island::Cpu, Island::Memory, Island::Status, Island::Pill, Island::Apps, Island::Disk, Island::ShowDesktop];
    cfg.weather.town = Some(Town { name: "Kraków".into(), region: "Małopolskie, Polska".into(), lat: 50.0, lon: 20.0 });
    cfg.feeds.github = "ada".into();
    cfg.bar.hidden_apps = vec!["Hidden".into()];
    let mut st = State::new(cfg, os::util::SystemLook { dark, transparency: true, animations: true, h24: true, language: "en", accent: None });
    let day = Date::new(2026, 5, 14);
    (st.now, st.day) = (day.at(16 * 60 + 29), day);
    st.user = "Ada Nowak".into();
    let picture = match wall {
        Some(f) => os::image::load(f, if accent.is_some() { 4096 } else { 480 }).ok(),
        None => None,
    };
    if let (None, Some(a)) = (&picture, accent) {
        st.accent = a;
        st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
    }
    if let Some(mut p) = picture {
        match accent {
            Some(a) => {
                st.accent = a;
                st.cfg.bar.order.retain(|i| *i != Island::Wallpaper);
            }
            None => {
                st.accent = smooth_core::color::accent(&p.rgba()).unwrap_or(st.accent);
                p.blur(9);
            }
        }
        st.wallpaper = Some(Bitmap::new(p.w, p.h, p.bgra));
    }
    st.pal = Palette::new(dark, st.accent, st.cfg.look.tint);
    let app = |id: &str, name: &str, t: &str| os::apps::App { id: id.into(), name: name.into(), target: t.into(), ..Default::default() };
    st.apps = vec![
        app("Microsoft.Windows.Explorer", "Explorer", ""),
        app("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Notepad", ""),
        app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "Calculator", ""),
        app("Microsoft.Paint_8wekyb3d8bbwe!App", "Paint", ""),
        app("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", "Terminal", ""),
        app("MSEdge", "Microsoft Edge", ""),
        app("Notes", "Notes", ""),
        app("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", ""),
    ];
    let notes = &mut st.apps[6];
    (notes.target, notes.remove) = (r"C:\Program Files\Notes\notes.exe".into(), Remove::Entry(Entry { name: "Notes".into(), ..Default::default() }));
    let ids: Vec<String> = st.apps.iter().map(|a| a.id.clone()).collect();
    st.taskbar_pins = ids[..5].to_vec();
    st.tasks = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Task { id: id.clone(), windows: if i % 2 == 0 { (0..1 + i as isize / 3).map(|k| (i * 10) as isize + k + 1).collect() } else { vec![] }, pinned: i < 5 })
        .collect();
    for t in &st.tasks {
        for w in &t.windows {
            st.owner.insert(*w, t.id.clone());
            let title = match w {
                1 => "Pictures",
                21 => "Calculator",
                41 => "cargo build",
                42 => "~/projects",
                61 => "Packing list",
                62 => "Recipes",
                _ => "Ideas for the garden",
            };
            st.wins.push(os::wins::Win { hwnd: *w, title: title.into(), aumid: t.id.clone(), exe: String::new(), pid: 1, minimized: w % 4 == 3, monitor: 1 });
        }
    }
    st.active = 21;
    st.attention.insert(61);
    st.switch = st.wins.iter().map(|w| w.hwnd).collect();
    st.selected = 1;
    let mut cover = vec![];
    for y in 0..96u32 {
        for x in 0..96u32 {
            let d = ((x as f32 - 60.0).hypot(y as f32 - 38.0) / 26.0).min(1.0);
            cover.extend_from_slice(&[(150.0 - 70.0 * d) as u8, (120.0 + 60.0 * (1.0 - d)) as u8, (240.0 - 60.0 * d - y as f32 * 0.6) as u8, 255]);
        }
    }
    let cover = Arc::new(Pixels { w: 96, h: 96, bgra: cover });
    st.cover = Some(crate::cover::Cover::new(cover.clone()));
    st.track = Some(os::media::Track {
        id: 1,
        app: "MSEdge".into(),
        title: "Northern Lights".into(),
        artist: "The Quiet Hours".into(),
        album: "Harbour".into(),
        cover: Some(cover),
        playing: true,
        position: 83.0,
        duration: 214.0,
        at: Instant::now(),
        can_next: true,
        can_prev: true,
        can_seek: true,
    });
    let dev = |id: &str, name: &str, h| os::audio::Device { id: id.into(), name: name.into(), plain: name.into(), headphones: h, link: Default::default() };
    let ses = |exe: &str, volume, muted| os::audio::Session { exe: exe.into(), volume, muted, playing: true };
    st.sound = os::audio::Sound {
        volume: 0.62,
        muted: false,
        device: "a".into(),
        devices: vec![dev("a", "Headphones", true), dev("b", "Desk speakers", false)],
        louder: Default::default(),
        sessions: vec![ses(r"C:\Windows\explorer.exe", 1.8, false), ses(r"C:\Windows\notepad.exe", 0.4, true), ses("", 0.5, false)],
    };
    let wifi = |s: &str, signal, secure, known, connected| os::net::Wifi { ssid: s.into(), signal, secure, known, connected, profile: String::new() };
    let bt = |n: &str, connected, battery| os::net::Bluetooth { name: n.into(), connected, battery };
    st.net = os::net::Net {
        online: true,
        name: "Lighthouse".into(),
        wireless: true,
        bars: 3,
        wifi: Some(true),
        scanning: false,
        bluetooth: Some(true),
        networks: vec![wifi("Lighthouse", 90, true, true, true), wifi("Harbour Guest", 70, false, false, false), wifi("Library", 40, true, false, false)],
        blocked: false,
        failed: Some("Harbour Guest".into()),
        devices: vec![bt("Headphones", true, Some(80)), bt("Keyboard", false, None)],
    };
    st.wifi_ask = Some("Library".into());
    st.battery = Some(os::power::Battery { percent: 78, charging: false, plugged: false, saver: false, minutes: Some(312) });
    st.screens = vec![os::power::Screen { monitor: 1, level: 0.7 }];
    st.mode = Some(os::power::Mode::Balanced);
    st.plans = vec![os::power::Plan { id: 1, name: "Balanced".into(), active: true }, os::power::Plan { id: 2, name: "High performance".into(), active: false }];
    const GB: u64 = 1 << 30;
    let disk = |letter, label: &str, free, total, busy| os::stats::Disk { letter, label: label.into(), free: free * GB, total: total * GB, busy };
    st.stats = os::stats::Stats { cpu: 0.41, mem_used: 27 * GB, mem_total: 32 * GB, disks: vec![disk('C', "", 296, 953, 0.23), disk('D', "Games", 120, 1862, 0.04)], down: 1.4e6, up: 9.2e4 };
    st.cpu = (0..60).map(|i| 0.25 + 0.2 * (i as f32 * 0.35).sin().abs() + if i % 13 == 0 { 0.25 } else { 0.0 }).collect();
    st.traffic = (0..60).map(|i| (6e5 + 5e5 * (i as f32 * 0.3).sin(), 1e5 + 8e4 * (i as f32 * 0.5).cos())).collect();
    st.top = [("explorer", 0.12, 900), ("notepad", 0.06, 420), ("regedit", 0.02, 300), ("write", 0.01, 210), ("hh", 0.01, 120), ("splwow64", 0.0, 80)]
        .iter()
        .map(|p| os::stats::Process { exe: format!(r"C:\Windows\{}.exe", p.0), cpu: p.1, memory: p.2 << 20 })
        .collect();
    let utc = os::util::now();
    let note = |id, app: &str, aumid: &str, title: &str, body: &str, ago| os::notify::Note {
        id,
        app: app.into(),
        aumid: aumid.into(),
        title: title.into(),
        body: body.into(),
        at: utc - ago,
        face: None,
        link: None,
    };
    st.notes = vec![
        note(1, "Mail", "MSEdge", "Olek Kowal", "Are we still on for tomorrow? I can bring the prints.", 240),
        note(2, "Calendar", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Design review", "Starts in 15 minutes in the small room", 3000),
    ];
    st.code = Some(Code { digits: "482913".into(), from: "Messages".into(), copied: false, until: Instant::now() + Duration::from_secs(60) });
    for (t, k) in [
        (500, StashKind::Text("https://www.rust-lang.org/learn".into())),
        (90, StashKind::Files(vec![r"C:\Windows\notepad.exe".into(), "b".into()])),
        (40, StashKind::Text("Meet at the north entrance, 13:00".into())),
        (5, StashKind::Code { code: "482913".into(), from: "Messages".into() }),
    ] {
        st.stash.push(k, utc - t, None);
    }
    st.stash.items[1].pinned = true;
    st.todos = [("Send the invoice", false), ("Water the plants", false), ("Book train tickets", true)].iter().map(|t| Todo { text: t.0.into(), done: t.1, day }).collect();
    let ev = |t: &str, place: &str, d: i64, m: i64, len: i64| Event { title: t.into(), place: place.into(), start: day.add(d).at(m), end: day.add(d).at(m + len), all_day: false };
    st.events = vec![ev("Design review", "Small room", 0, 990, 45), ev("Dinner with Ola", "", 0, 1140, 90), ev("Dentist", "", 2, 600, 30), ev("Release day", "", 4, 540, 60)];
    st.own = vec![OwnEvent { title: "Call the bank".into(), start: day.at(17 * 60 + 30) }];
    st.weather = Some(Weather {
        temp: 17.0,
        feels: 15.4,
        wind: 14.0,
        humidity: 62.0,
        sky: Sky::Partly,
        day: true,
        hours: (0..24).map(|i| (((16 + i) % 24) as u8, 17.0 - i as f32 * 0.4, if i % 5 == 3 { Sky::Rain } else { Sky::Partly }, i as f32 * 7.0 % 60.0)).collect(),
        days: (0..7).map(|i| (day.add(i), 6.0 + i as f32, 15.0 + (i % 3) as f32 * 2.0, [Sky::Partly, Sky::Rain, Sky::Clear][i as usize % 3])).collect(),
    });
    st.github = (0..200).map(|i| (day.add(i - 199), [0, 2, 1, 3, 4, 0, 1][(i * i) as usize % 7], (i * i) as u32 % 7 * 2)).map(|(d, l, n)| (d, l, if l == 0 { 0 } else { n.max(1) })).collect();
    for d in 0..7 {
        for (i, a) in ids.iter().enumerate().take(5) {
            st.screen.add(day.add(-d), a, 900 * (5 - i as i64) + d * 700);
        }
    }
    st.recent = vec![("notepad.exe".into(), r"C:\Windows\notepad.exe".into()), ("win.ini".into(), r"C:\Windows\win.ini".into())];
    st.wallpapers = os::wallpaper::choices(12);
    (st.desks, st.pad) = (true, true);
    st.towns = vec![];
    st
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_drop_zone_is_as_large_as_the_home_panel() {
        let sh = Gfx::fonts().unwrap();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let shown = |name: &str| {
            let mut st = demo(true, None, None);
            let what = pick(&mut st, name).unwrap().remove(0);
            (st, what)
        };
        let size = |(st, what): &(State, What)| views::size(st, &sh, ctx, what);
        let home = size(&shown("home"));
        for name in "drop drop-text zone zone-links zone-phone zone-alone zone-code zone-again zone-talk zone-empty zone-over".split(' ') {
            let mut one = shown(name);
            assert_eq!(size(&one), home, "{name}");
            // Once it is open, nothing that happens to the home panel makes it another size.
            one.0.zone.tall = views::home::tall(&one.0);
            one.0.track = None;
            assert!(size(&shown("home")) == home && size(&one) == home, "{name}");
        }
        // It has room for its pages even when there is next to nothing on the home panel.
        let mut st = shown("zone").0;
        st.cfg.home = config::Home { media: false, timer: false, stash: false, todo: false, notifications: false, calendar: false, ..st.cfg.home };
        assert!(size(&(st, What::Zone)).1 >= 520.0);
    }
    #[test]
    fn the_whole_day_fits_on_a_low_screen() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        let sh = Gfx::fonts().unwrap();
        let gfx = Gfx::new().unwrap();
        let mut st = demo(true, None, None);
        st.cfg.home = config::Home { media: true, timer: false, stash: false, todo: true, notifications: true, calendar: true, ..st.cfg.home };
        // A month of six weeks, and more on that day than there are lines.
        let day = Date::new(2026, 8, 3);
        let one = st.events[0].clone();
        st.events = (0..6).map(|n| Event { start: day.at(600 + n * 60), end: day.at(630 + n * 60), ..one.clone() }).collect();
        (st.day, st.month) = (day, true);
        for h in [864.0, 1080.0] {
            let ctx = Ctx { apps: 10, monitor: 1, w: 1536.0, h };
            let from = rect(600.0, h - 50.0, 200.0, 42.0);
            let r = layout::popover(&st, ctx, from, views::size(&st, &sh, ctx, &What::Home));
            let mut out = Out::default();
            gfx.offscreen(r.w as u32, r.h as u32, 1.0, |p| out = page(p, &st, ctx, &What::Home)).unwrap();
            let last = out.spots.iter().filter(|s| matches!(s.act, Act::Field(Field::Agenda))).map(|s| s.r.bottom()).fold(0.0, f32::max);
            assert!(last > 0.0 && last <= r.h - 10.0, "{h}: {last} in {}", r.h);
        }
    }
    #[test]
    fn what_deletes_asks_where_it_was_clicked() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        let gfx = Gfx::new().unwrap();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        // Where something can be deleted: around the list, or in it.
        let all = |st: &State, what: &What, list: bool| {
            let (w, h) = views::size(st, &gfx.shared, ctx, what);
            let mut spots = vec![];
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::draw(&mut ui, what);
                let out = ui.out;
                match out.body.filter(|_| list) {
                    Some((a, h)) => p.inner(rect(0.0, 0.0, a.w, h), |p| {
                        let mut ui = Ui::new(p, st, ctx);
                        views::body(&mut ui, what);
                        spots = ui.out.spots;
                    }),
                    None => spots = out.spots,
                }
            })
            .unwrap();
            spots
        };
        for (name, list) in [("clips", true), ("clips", false), ("shot", false), ("home", true)] {
            let mut st = demo(true, None, None);
            let what = pick(&mut st, name).unwrap().remove(0);
            if name == "home" {
                (st.cfg.home.stash, st.tab) = (true, Tab::Stash);
            }
            let here = |spots: &[Spot]| spots.iter().filter_map(|s| if let Act::StashDelete(id) = s.act { Some((id, s.r)) } else { None }).collect::<Vec<_>>();
            let of = |st: &State, id| here(&all(st, &what, list)).into_iter().find(|s| s.0 == id).unwrap().1;
            let id = here(&all(&st, &what, list)).into_iter().find(|s| !st.stash.get(s.0).unwrap().pinned).unwrap().0;
            let sign = of(&st, id);
            st.sure = Some(Sure { id, since: Instant::now(), beside: !list });
            let word = of(&st, id);
            assert!(word.w > sign.w * 2.0 && word.contains(sign.cx(), sign.cy()), "{name} {list}: {sign:?} {word:?}");
            // Nothing that was next to the sign can be hit by mistake now.
            let spots = all(&st, &what, list);
            let under = spots.iter().filter(|s| s.r.w < 60.0 && word.contains(s.r.cx(), s.r.cy())).count();
            assert_eq!(under, 0, "{name} {list}");
        }
    }
    #[test]
    fn the_clipboard_and_the_drop_zone_open_from_the_home_panel() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        let sh = Gfx::fonts().unwrap();
        let gfx = Gfx::new().unwrap();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        for (clips, zone) in [(true, true), (true, false), (false, true), (false, false)] {
            for tabs in [true, false] {
                let mut st = demo(true, None, None);
                st.cfg.home = config::Home { stash: tabs, todo: tabs, notifications: tabs, ..st.cfg.home };
                (st.cfg.feeds.clipboard, st.cfg.drop.on, st.tab) = (clips, zone, Tab::Todo);
                let (w, h) = views::size(&st, &sh, ctx, &What::Home);
                let mut out = Out::default();
                gfx.offscreen(w as u32, h as u32, 1.0, |p| out = page(p, &st, ctx, &What::Home)).unwrap();
                let ways: Vec<_> = out.spots.iter().filter(|s| matches!(s.act, Act::Open(What::Clips | What::Zone))).collect();
                assert_eq!(ways.iter().any(|s| matches!(s.act, Act::Open(What::Clips))), clips, "{tabs}");
                assert_eq!(ways.iter().any(|s| matches!(s.act, Act::Open(What::Zone))), zone, "{tabs}");
                // A sign alone says its name to those who point at it, and to a screen reader.
                assert!(ways.iter().all(|s| !s.label.is_empty() && s.tip.is_some() == tabs));
                let apart = |a: &Rect, b: &Rect| a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
                for (i, s) in ways.iter().enumerate() {
                    assert!(out.spots.iter().filter(|o| matches!(o.act, Act::Tab(_))).chain(ways[..i].iter().copied()).all(|o| apart(&s.r, &o.r)));
                }
            }
        }
    }
    /// Another player with a cover of one colour, or without any.
    fn waiting(st: &State, id: u64, colour: Option<[u8; 4]>) -> Behind {
        let cover = colour.map(|c| crate::cover::Cover::new(Arc::new(Pixels { w: 2, h: 2, bgra: c.repeat(4) })));
        let track = os::media::Track { id, title: format!("Song {id}"), playing: false, cover: cover.as_ref().map(|c| c.from.clone()), ..st.track.clone().unwrap() };
        Behind { track, cover }
    }
    #[test]
    fn each_sign_on_the_bar_has_a_menu_of_its_own() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE }).unwrap()
        };
        let gfx = Gfx::new().unwrap();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let mut st = demo(true, None, None);
        let sign = |a: &Act| match a {
            Act::Open(What::Menu(Menu::Sign(s))) => Some(*s),
            _ => None,
        };
        // From left to right, a menu every two pixels, and how wide each one is.
        let menus = |st: &State| {
            let mut out = Out::default();
            let (w, h) = views::size(st, &gfx.shared, ctx, &What::Island(Island::Status));
            gfx.offscreen(w as u32, h as u32, 1.0, |p| out = page(p, st, ctx, &What::Island(Island::Status))).unwrap();
            let s = out.spots.iter().find(|s| matches!(s.act, Act::Toggle(What::Quick(Quick::Main))) && !s.parts.is_empty()).unwrap();
            let mut all: Vec<(Sign, f32)> = vec![];
            for x in (0..(s.r.w / 2.0) as u32).map(|x| x as f32 * 2.0) {
                let now = sign(s.alt_at(x)).unwrap();
                match all.last_mut() {
                    Some(l) if l.0 == now => l.1 += 2.0,
                    _ => all.push((now, 2.0)),
                }
            }
            assert!(all.iter().all(|a| a.1 >= 18.0), "wide enough to be hit: {all:?}");
            assert!(out.spots.iter().any(|s| sign(&s.alt) == Some(Sign::Clock)));
            all.into_iter().map(|a| a.0).collect::<Vec<_>>()
        };
        (st.in_use.microphone, st.in_use.camera) = Default::default();
        assert_eq!(menus(&st), [Sign::Network, Sign::Sound, Sign::Battery]);
        (st.in_use.microphone, st.in_use.camera) = (vec!["Chat".into()], vec!["Chat".into()]);
        assert_eq!(menus(&st), [Sign::Microphone, Sign::Camera, Sign::Network, Sign::Sound, Sign::Battery]);
        st.battery = None;
        assert_eq!(menus(&st), [Sign::Microphone, Sign::Camera, Sign::Network, Sign::Sound]);
    }
    #[test]
    fn players_lie_on_each_other_and_change_places() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        use smooth_compose::deck::Deck;
        let gfx = Gfx::new().unwrap();
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let mut st = demo(true, None, None);
        let out = |st: &State| {
            let mut out = Out::default();
            gfx.offscreen(460, 780, 1.0, |p| out = page(p, st, ctx, &What::Home)).unwrap();
            out
        };
        let asks = |out: &Out| out.spots.iter().filter(|s| matches!(s.act, Act::Another)).count();
        let alone = views::home::tall(&st);
        assert_eq!(asks(&out(&st)), 0, "there is no other one to ask for");
        st.behind = vec![waiting(&st, 2, Some([40, 90, 200, 255])), waiting(&st, 3, None), waiting(&st, 4, None)];
        let all = out(&st);
        let cards = all.deck.clone().unwrap();
        assert_eq!((asks(&all), cards.faces.len()), (2, 4), "the sign on the card, and the cards behind it");
        assert!((1.0..24.0).contains(&(views::home::tall(&st) - alone)));
        assert!(cards.faces[2].ground.a == 1.0, "nothing shows through what lies on something else");

        let motion = smooth_motion::Motion::default();
        let mut deck = Deck::new(&gfx, cards.at, 1.0).unwrap();
        let mut painted = 0;
        let mut deal = |deck: &mut Deck, cards: &smooth_compose::deck::Cards, m: &smooth_motion::Motion| {
            deck.deal(&gfx, cards, m, |_| {
                painted += 1;
                None
            })
            .unwrap()
        };
        let order = |deck: &Deck| deck.order().to_vec();
        deal(&mut deck, &cards, &motion);
        assert_eq!(order(&deck), [1, 2, 3, 4]);
        // The one that goes stays above the one that comes until they are clear of each other.
        let mut next = cards.clone();
        next.faces.rotate_left(1);
        let start = Instant::now();
        deal(&mut deck, &next, &motion);
        assert_eq!(order(&deck), [1, 2, 3, 4]);
        let clear = deck.tick(start).unwrap();
        assert!(clear > start && clear < start + motion.shuffle() / 2);
        // Something else on the panel changes on the way.
        deal(&mut deck, &next, &motion);
        assert_eq!((order(&deck), deck.tick(start)), (vec![1, 2, 3, 4], Some(clear)));
        // Then it is right behind that one, until nobody can see it go below the rest.
        let hidden = deck.tick(clear).unwrap();
        assert_eq!(order(&deck), [2, 1, 3, 4]);
        assert!(hidden > clear && hidden < start + motion.shuffle());
        deck.tick(hidden);
        assert_eq!(order(&deck), [2, 3, 4, 1]);
        assert_eq!(deck.tick(start + motion.shuffle() * 3), None, "and then it is quiet");
        // Back before they were clear of each other: it is still on top.
        deal(&mut deck, &cards, &motion);
        assert_eq!(order(&deck)[..2], [2, 1]);
        deal(&mut deck, &next, &motion);
        assert_eq!(order(&deck), [2, 3, 4, 1]);
        // A program ends, and nobody waits for something that does not move.
        next.faces.remove(0);
        deal(&mut deck, &next, &smooth_motion::Motion { reduced: true, ..motion });
        assert_eq!(order(&deck), [3, 4, 1]);
        assert_eq!(painted, 6, "only the words of the one in front, once each time");
    }
    #[test]
    fn every_page_of_the_settings_is_in_sight() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        let gfx = Gfx::new().unwrap();
        let st = demo(true, None, None);
        for h in [1080.0, 720.0, 560.0] {
            let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h };
            for p in Page::ALL {
                let what = What::Settings(p);
                let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
                let mut out = Out::default();
                gfx.offscreen(w as u32, h as u32, 1.0, |q| out = page(q, &st, ctx, &what)).unwrap();
                let list: Vec<&Spot> = out.spots.iter().filter(|s| matches!(s.act, Act::Open(What::Settings(_)))).collect();
                let to: Vec<Page> = list.iter().map(|s| if let Act::Open(What::Settings(p)) = s.act { p } else { unreachable!() }).collect();
                assert_eq!(to, Page::ALL, "each of them once");
                assert!(list.iter().all(|s| s.r.h >= 18.0 && s.r.bottom() <= h - 10.0), "{h}");
                assert!(out.ring.is_some() && out.body.is_some_and(|b| b.1 > 60.0), "{p:?}");
            }
        }
    }
    #[test]
    fn a_picture_is_drawn_on_turned_and_cut() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        use smooth_compose::easel::{Canvas, Easel};
        let gfx = Gfx::new().unwrap();
        let mut c = Canvas { at: rect(0.0, 0.0, 600.0, 400.0), picture: Bitmap::new(4, 2, vec![255; 32]), size: (400, 200), sketch: Rc::new(Sketch::new(400, 200)), rim: Color::WHITE };
        let mut e = Easel::new(&gfx, c.at, 1.0).unwrap();
        let motion = smooth_motion::Motion::default();
        let parts = |e: &Easel| e.visual.Children().unwrap().Count().unwrap();
        e.show(&gfx, &c, &motion).unwrap();
        let rest = parts(&e);
        assert!(e.tick(Instant::now()).is_none(), "it is there at once, and nobody waits for anything");
        // A line goes from under the pencil into the picture, in place.
        let line = Stroke { color: Color::BLACK, width: 4.0, points: vec![(10.0, 10.0), (60.0, 40.0)] };
        e.ink(Some((&c.sketch.view, &line))).unwrap();
        Rc::make_mut(&mut c.sketch).draw(line);
        e.show(&gfx, &c, &motion).unwrap();
        assert_eq!((parts(&e), e.tick(Instant::now())), (rest, None));
        // It turns as one picture, and what is cut away is gone after a moment.
        Rc::make_mut(&mut c.sketch).turn();
        Rc::make_mut(&mut c.sketch).mirror();
        e.show(&gfx, &c, &motion).unwrap();
        assert_eq!((parts(&e), e.tick(Instant::now())), (rest, None));
        assert_eq!(c.sketch.view.size(), (200, 400));
        assert!(Rc::make_mut(&mut c.sketch).cut(rect(0.0, 0.0, 100.0, 100.0)));
        e.show(&gfx, &c, &motion).unwrap();
        let until = e.tick(Instant::now()).unwrap();
        assert_eq!(parts(&e), rest + 1);
        assert_eq!((e.tick(until), parts(&e)), (None, rest));
        // Without movement there is nothing on its way either.
        Rc::make_mut(&mut c.sketch).undo();
        e.show(&gfx, &c, &smooth_motion::Motion { reduced: true, ..motion }).unwrap();
        e.tick(Instant::now() + Duration::from_secs(1));
        assert_eq!(parts(&e), rest);
    }
    #[test]
    fn the_next_song_takes_the_stage_of_the_one_before() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        use smooth_compose::stage::Stage;
        let gfx = Gfx::new().unwrap();
        let scene = |st: &State| {
            let mut found = None;
            let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
            gfx.offscreen(460, 750, 1.0, |p| found = page(p, st, ctx, &What::Home).deck).unwrap();
            let cards = found.unwrap();
            cards.scene(&cards.faces[0])
        };
        let mut st = demo(true, None, None);
        let (one, motion) = (scene(&st).unwrap(), smooth_motion::Motion::default());
        let mut stage = Stage::new(&gfx, one.at, 1.0).unwrap();
        assert!(stage.fits(one.at, 1.0) && !stage.fits(one.at, 1.25));
        let mut show = |s: &smooth_compose::stage::Scene| {
            let old = stage.show(&gfx, s, motion.scenery()).unwrap();
            stage.play(s.plays, motion.drifts(), motion.panel()).unwrap();
            old.is_some()
        };
        assert!(!show(&one) && !show(&one), "the first one comes at once, and once");
        st.track.as_mut().unwrap().playing = false;
        assert!(!show(&scene(&st).unwrap()), "it rests, and is the same one");
        st.cover = Some(crate::cover::Cover::new(Arc::new(Pixels { w: 2, h: 2, bgra: vec![200; 16] })));
        assert!(show(&scene(&st).unwrap()));
        // Whoever does not want its colours gets a card like the others.
        st.cfg.look.album_colour = false;
        assert!(scene(&st).is_none());
    }
    #[test]
    fn the_light_goes_from_place_to_place_and_nothing_is_painted_for_it() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        use smooth_compose::light::Glow;
        let gfx = Gfx::new().unwrap();
        let mut st = demo(true, None, None);
        let what = pick(&mut st, "drop").unwrap().remove(0);
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let (w, h) = views::size(&st, &gfx.shared, ctx, &what);
        let mut over = |way: Option<Way>| {
            st.zone.drag.as_mut().unwrap().over = way;
            let mut light = None;
            let px = gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::draw(&mut ui, &what);
                light = ui.out.light;
            });
            (px.unwrap(), light.unwrap())
        };
        let ((none, dark), (link, one), (phone, two)) = (over(None), over(Some(Way::Link)), over(Some(Way::Phone)));
        assert!(none == link && link == phone && dark.on.is_none() && one.on.is_some() && one.on != two.on);
        let motion = smooth_motion::Motion::default();
        let mut glow = Glow::new(&gfx, &dark, 1.25).unwrap();
        for (l, at) in [(&dark, Some((90.0, 700.0))), (&one, Some((300.0, 200.0))), (&two, None)] {
            assert!(glow.fits(l, 1.25));
            glow.choose(l.on, motion.content_in()).unwrap();
            glow.follow(at, motion.follow().zip(motion.panel()), motion.content_in()).unwrap();
        }
        assert!(!glow.fits(&one, 1.0) && !glow.fits(&smooth_compose::light::Lights { dark: false, ..one }, 1.25));
        // On the open page there is one place: all of it, and only while something is dragged.
        let (mut st, page) = (demo(true, None, None), |st: &State| {
            let mut light = None;
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let mut ui = Ui::new(p, st, ctx);
                views::draw(&mut ui, &What::Zone);
                light = ui.out.light;
            })
            .unwrap();
            light
        });
        assert!(page(&st).is_none());
        st.zone.drag = Some(Drag { files: true, over: Some(Way::Link), since: Instant::now() });
        assert!(page(&st).is_some_and(|l| l.places.len() == 1 && l.on == Some(0)));
    }
    /// Light under the pointer that all but touches what is beside it looks like a mistake.
    #[test]
    fn highlights_keep_apart() {
        let _queue = unsafe {
            let _ = RoInitialize(RO_INIT_SINGLETHREADED);
            CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA }).unwrap()
        };
        let gfx = Gfx::new().unwrap();
        let sh = &gfx.shared;
        let mut names: Vec<String> = "home home-exact home-undo month notes start search search:file search-code find find-results find-code find-asks menu-microphone menu-camera menu-network menu-sound menu-battery menu-clock menu-project menu-file menu-folder menu-result code clips clips-pictures clips-search clips-rich clips-colour clips-sure clips-sure-beside clips-pictures-sure clips-undo clips-pinned shot-sure retouch retouch-crop retouch-text retouch-shot shot switcher windows media-preview quick tray-quick tray-pins wifi bluetooth mixer sound power weather menu menu-language menu-start menu-uninstall welcome0 welcome1 welcome2 pill-toast pill-agent pill-code pill-timer pill-music drop zone zone-links zone-phone zone-code zone-again zone-talk zone-over lyrics lyrics-large menu-lyrics words"
            .split(' ')
            .map(String::from)
            .collect();
        names.extend(Page::ALL.iter().map(|p| format!("settings-{p:?}").to_lowercase()));
        names.extend(Island::ALL.iter().map(|i| format!("widget-{i:?}").to_lowercase()));
        let mut bad = vec![];
        for full in &names {
            let mut st = demo(true, None, None);
            let name = full.split(':').next().unwrap();
            let Some(list) = pick(&mut st, name) else { panic!("{name}") };
            let Some(what) = list.first() else { continue };
            if full.ends_with(":file") {
                let f = os::files::Hit { name: "win.ini".into(), path: r"C:\Windows\win.ini".into(), folder: false };
                st.results = vec![crate::search::file_hit(&f, 59)];
                st.selected = 0;
            }
            let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
            let (w, h) = views::size(&st, sh, ctx, what);
            let mut all = vec![];
            gfx.offscreen(w as u32, h as u32, 1.0, |p| {
                let mut ui = Ui::new(p, &st, ctx);
                views::draw(&mut ui, what);
                let out = ui.out;
                let (body, end) = (out.body, out.from_end);
                all.push(out.spots);
                if let Some((a, h)) = body {
                    p.inner(rect(0.0, 0.0, a.w, h), |p| {
                        let mut ui = Ui::new(p, &st, ctx);
                        views::body(&mut ui, what);
                        // The page asks the chrome, before there is a list: it would be seen scrolling to its end.
                        assert_eq!(ui.out.from_end, end, "{full} starts at the wrong end");
                        all.push(ui.out.spots);
                    });
                }
            })
            .unwrap();
            for spots in all {
                let lit: Vec<&Spot> = spots.iter().filter(|s| s.glow.is_some()).collect();
                for (i, a) in lit.iter().enumerate() {
                    for b in &lit[i + 1..] {
                        let dx = (b.r.x - a.r.right()).max(a.r.x - b.r.right());
                        let dy = (b.r.y - a.r.bottom()).max(a.r.y - b.r.bottom());
                        let gap = dx.max(dy);
                        // The parts of a switch share one trough, and in a menu there is never more than one light.
                        let switch = dx > dy && matches!((&a.role, &b.role), (Role::Radio(_), Role::Radio(_)));
                        let menu = full.starts_with("menu");
                        if gap > -0.5 && gap < 3.9 && dx.min(dy) < -4.0 && !switch && !menu {
                            bad.push(format!("{full}: {gap:.1} {} {:?} | {:?}", if dy > dx { "v" } else { "h" }, a.label, b.label));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}\n{}", bad.len(), bad.join("\n"));
    }
}

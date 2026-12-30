//! What typing in Start and in the quick search finds.
use crate::state::*;
use crate::ui::g;
use smooth_core::i18n::tr;
use smooth_core::projects::{self, Place, Project};
use smooth_core::removal::Remove;
use smooth_core::{calc, quickadd, search};
use smooth_platform::util;
use std::rc::Rc;

/// More than anyone goes through; the web comes last and has to stay within reach.
pub const LISTED: usize = 50;

/// Pages of Windows settings people look for, with words they might type.
const PAGES: &[(&str, &str, char)] = &[
    ("Display", "ms-settings:display", g::SCREEN),
    ("Sound", "ms-settings:sound", g::SPEAKER),
    ("Bluetooth and devices", "ms-settings:bluetooth", g::BLUETOOTH),
    ("Wi-Fi", "ms-settings:network-wifi", g::WIFI[4]),
    ("Network and internet", "ms-settings:network", g::NETWORK),
    ("Wallpaper", "ms-settings:personalization-background", g::PICTURE),
    ("Colours", "ms-settings:personalization-colors", g::BRUSH),
    ("Installed apps", "ms-settings:appsfeatures", g::APPS),
    ("Default apps", "ms-settings:defaultapps", g::APPS),
    ("Startup apps", "ms-settings:startupapps", g::APPS),
    ("Windows Update", "ms-settings:windowsupdate", g::RESTART),
    ("Power and sleep", "ms-settings:powersleep", g::POWER),
    ("Storage", "ms-settings:storagesense", g::DISK),
    ("Mouse", "ms-settings:mousetouchpad", g::SETTINGS),
    ("Keyboard", "ms-settings:easeofaccess-keyboard", g::KEYBOARD),
    ("Language and region", "ms-settings:regionlanguage", g::GLOBE),
    ("Date and time", "ms-settings:dateandtime", g::CLOCK),
    ("Printers and scanners", "ms-settings:printers", g::FILE),
    ("Accounts", "ms-settings:yourinfo", g::PERSON),
    ("Privacy and security", "ms-settings:privacy", g::SHIELD),
    ("Windows Security", "windowsdefender:", g::SHIELD),
    ("Night light", "ms-settings:nightlight", g::NIGHT),
    ("Taskbar", "ms-settings:taskbar", g::APPS),
    ("Notifications", "ms-settings:notifications", g::BELL),
    ("Accessibility", "ms-settings:easeofaccess", g::ACCESS),
    ("VPN", "ms-settings:network-vpn", g::VPN),
    ("Hotspot", "ms-settings:network-mobilehotspot", g::HOTSPOT),
    ("Touchpad", "ms-settings:devices-touchpad", g::DEVICES),
    ("Fonts", "ms-settings:fonts", g::TEXT),
    ("Themes", "ms-settings:themes", g::BRUSH),
    ("Lock screen", "ms-settings:lockscreen", g::LOCK),
    ("Multitasking", "ms-settings:multitasking", g::WINDOW),
    ("Camera", "ms-settings:privacy-webcam", g::CAMERA),
    ("Microphone", "ms-settings:privacy-microphone", g::MIC),
    ("Recovery", "ms-settings:recovery", g::RESTART),
    ("About this PC", "ms-settings:about", g::INFO),
];

pub fn hit(title: &str, sub: &str, icon: IconRef, kind: &'static str, act: Act, score: i32) -> Hit {
    Hit { title: title.into(), sub: sub.into(), icon, act, kind, more: vec![], score, lit: vec![], key: String::new(), path: None, folder: false, asks: false }
}
fn keyed(mut h: Hit, key: String) -> Hit {
    h.key = key;
    h
}

pub fn app_hit(st: &State, id: &str, score: i32) -> Hit {
    let key = st.cfg.bar.icons.get(id).cloned().unwrap_or(id.into());
    let game = id.starts_with("steam:");
    let mut h = hit(&st.app_name(id), "", IconRef::App(key), if game { tr("Game") } else { tr("App") }, Act::Launch(id.into()), score);
    h.more = with_app(st, id).concat();
    keyed(h, format!("app:{id}"))
}
/// A project of VS Code. One without a language is told by what it is.
pub fn project_hit(p: &Rc<Project>, score: i32) -> Hit {
    let remote = matches!(p.at, Place::Remote(_));
    let kind = p.stack.map_or(if p.workspace { tr("Workspace") } else if remote { tr("Remote") } else { tr("Folder") }, |s| s.name);
    let mut h = hit(&p.name, &p.place, IconRef::Folder(crate::folder::Folder::of(p)), kind, Act::Code(p.clone()), score);
    (h.path, h.folder) = (p.path().map(String::from), !p.workspace);
    if let Some(path) = p.path() {
        h.more = vec![(g::FOLDER, tr("Show in folder"), Act::Reveal(path.into())), (g::COPY, tr("Copy the path"), Act::Copy(path.into()))];
    }
    keyed(h, p.key())
}
/// Where the program of an app is.
pub fn place(st: &State, id: &str) -> Option<(char, &'static str, Act)> {
    let a = st.app(id);
    let act = match a {
        // A pinned program goes by its path.
        None if id.contains(":\\") => Act::Reveal(id.into()),
        Some(a) if a.target.contains(":\\") => Act::Reveal(a.target.clone()),
        Some(a) if !a.place.is_empty() => Act::Url(a.place.clone()),
        _ => return None,
    };
    Some((g::FOLDER, tr("Open file location"), act))
}
/// What else can be done with an app: to run it, to have it at hand, to be rid of it.
pub fn with_app(st: &State, id: &str) -> [Vec<(char, &'static str, Act)>; 3] {
    let mut run = vec![];
    if !id.starts_with("steam:") {
        run.push((g::SHIELD, tr("Run as administrator"), Act::Admin(id.into())));
    }
    run.extend(place(st, id));
    if let Some((family, _)) = id.split_once('!') {
        run.push((g::SETTINGS, tr("App settings"), Act::Url(format!("ms-settings:appsfeatures-app?{family}"))));
    }
    let mut v = vec![];
    let start = crate::views::start::pinned(st).iter().any(|p| p == id);
    v.push(if start { (g::UNPIN, tr("Unpin from Start"), Act::StartPin(id.into(), false)) } else { (g::PIN, tr("Pin to Start"), Act::StartPin(id.into(), true)) });
    let bar = st.pins().iter().any(|p| p == id);
    v.push(if bar { (g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.into())) } else { (g::PIN, tr("Pin to the bar"), Act::Pin(id.into())) });
    let gone = match st.app(id).map_or(&Remove::No, |a| &a.remove) {
        Remove::No => vec![],
        // Steam asks by itself, and the list of Windows has a button of its own.
        Remove::Steam(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Uninstall(id.into()))],
        Remove::List => vec![(g::DELETE, tr("Uninstall…"), Act::Url("ms-settings:appsfeatures".into()))],
        Remove::Package(_) | Remove::Entry(_) => vec![(g::DELETE, tr("Uninstall…"), Act::Open(What::Menu(Menu::Uninstall(id.into()))))],
    };
    [run, v, gone]
}
/// After something was pinned or unpinned, with the results still on the screen.
pub fn pins_changed(st: &mut State) {
    let more: Vec<_> = st.results.iter().map(|h| if let Act::Launch(id) = &h.act { Some(with_app(st, id).concat()) } else { None }).collect();
    for (h, more) in st.results.iter_mut().zip(more) {
        h.more = more.unwrap_or(std::mem::take(&mut h.more));
    }
}
pub fn file_hit(f: &smooth_platform::files::Hit, score: i32) -> Hit {
    let dir = std::path::Path::new(&f.path).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut h = hit(&f.name, &dir, IconRef::File(f.path.clone()), if f.folder { tr("Folder") } else { tr("File") }, Act::Url(f.path.clone()), score);
    h.more = vec![
        (g::FOLDER, tr("Show in folder"), Act::Reveal(f.path.clone())),
        (g::COPY, tr("Copy the path"), Act::Copy(f.path.clone())),
        (g::INFO, tr("Properties"), Act::OnFile(OnFile::Properties, f.path.clone())),
    ];
    (h.path, h.folder) = (Some(f.path.clone()), f.folder);
    keyed(h, format!("file:{}", f.path.to_lowercase()))
}
/// The files that answer `query`, best first, each worth what its name and its place say.
pub fn file_hits(query: &str, files: &[smooth_platform::files::Hit]) -> Vec<Hit> {
    let (home, path) = (std::env::var("USERPROFILE").unwrap_or_default(), smooth_platform::files::typed_path(query).is_some());
    let worth = |i: usize, f: &smooth_platform::files::Hit| if path { 59 } else { search::file_score(query, &f.name, &f.path, &home).unwrap_or(50) - i as i32 };
    files.iter().enumerate().map(|(i, f)| file_hit(f, worth(i, f))).collect()
}

/// The projects these words mean, the best first; without any words all of them, the latest first.
fn listed(st: &State, words: &str) -> Vec<Hit> {
    let now = util::now();
    let mut v: Vec<Hit> = st.projects.iter().flatten().filter_map(|p| Some(project_hit(p, projects::answers(p, words)?))).collect();
    if !words.is_empty() {
        v.iter_mut().for_each(|h| h.score += st.habits.boost(&h.key, now));
        v.sort_by_key(|h| std::cmp::Reverse(h.score));
    }
    // VS Code itself is what `code` finds as well.
    v.extend(st.apps.iter().filter(|a| words.is_empty() && a.name.to_lowercase().starts_with("visual studio code")).map(|a| app_hit(st, &a.id, 0)));
    v.iter_mut().for_each(|h| h.lit = search::lit(words, &h.title));
    v
}
/// Everything that can be answered at once. Files arrive later, from `file_hits`.
pub fn results(st: &State, query: &str) -> Vec<Hit> {
    let q = query.trim();
    if q.is_empty() {
        return vec![];
    }
    if let Some(words) = projects::asked(q).filter(|_| st.lists_projects_for(q)) {
        return listed(st, words);
    }
    let mut v = vec![];
    if let Some(p) = smooth_platform::files::typed_path(q) {
        // Until the disk has answered, so that Enter opens it at once and does not ask the web.
        let at = std::path::Path::new(&p);
        let (name, dir) = (at.file_name().unwrap_or(at.as_os_str()).to_string_lossy(), at.parent().map(|d| d.to_string_lossy()).unwrap_or_default());
        return vec![hit(&name, &dir, IconRef::Glyph(g::FILE), tr("File"), Act::Url(p.clone()), 58)];
    }
    if let Some(x) = calc::eval(q, smooth_platform::util::decimal_comma()) {
        let s = calc::show(x);
        v.push(hit(&s, q, IconRef::Glyph(g::CALC), tr("Result"), Act::Copy(s.replace(' ', "")), 1000));
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if let Some(s) = quickadd::timer(q) {
        v.push(hit(&format!("{} {}", tr("Timer"), smooth_core::i18n::exact(s)), "", IconRef::Glyph(g::TIMER), tr("Command"), Act::Timer(s), 990));
    }
    if let Some((name, url)) = search::shortcut(q) {
        v.push(hit(&format!("{}: {}", name, words[1..].join(" ")), "", IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(url), 950));
    }
    for a in &st.apps {
        if let Some(s) = search::score(q, &a.name) {
            // Something already open or pinned is more likely to be meant.
            let known = st.tasks.iter().any(|t| t.id == a.id) as i32 * 25;
            v.push(app_hit(st, &a.id, s + known));
        }
    }
    for p in st.projects.iter().flatten() {
        if let Some(s) = search::score(q, &p.name) {
            v.push(project_hit(p, s - 60));
        }
    }
    let commands: [(&'static str, char, Act); 14] = [
        ("Settings", g::SETTINGS, Act::Open(What::Settings(Page::General))),
        ("Lock", g::LOCK, Act::Session(Session::Lock)),
        ("Sleep", g::MOON, Act::Session(Session::Sleep)),
        ("Restart", g::RESTART, Act::Session(Session::Restart)),
        ("Shut down", g::POWER, Act::Session(Session::ShutDown)),
        ("Sign out", g::SIGN_OUT, Act::Session(Session::SignOut)),
        ("Empty the Recycle Bin", g::DELETE, Act::EmptyBin),
        ("Focus", g::FOCUS, Act::Focus),
        ("Quick settings", g::SETTINGS, Act::Open(What::Quick(Quick::Main))),
        ("Screenshot", g::PICTURE, Act::Url("ms-screenclip:".into())),
        ("Clipboard", g::STASH, Act::Open(What::Clips)),
        ("Drop Zone", g::SHARE, Act::Open(What::Zone)),
        ("Colour picker", g::PICKER, Act::ColorPicker),
        ("Weather", g::SUN, Act::Open(What::Weather)),
    ];
    for (name, glyph, act) in commands {
        if name == "Weather" && st.weather.is_none() || name == "Drop Zone" && !st.cfg.drop.on {
            continue;
        }
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            // What cannot be taken back asks first.
            let asks = matches!(act, Act::EmptyBin | Act::Session(Session::Restart | Session::ShutDown | Session::SignOut));
            let h = hit(tr(name), smooth_core::APP, IconRef::Glyph(glyph), tr("Command"), act, s - 30);
            v.push(keyed(Hit { asks, ..h }, format!("do:{name}")));
        }
    }
    for (name, url, glyph) in PAGES {
        if let Some(s) = search::score(q, tr(name)).max(search::score(q, name)) {
            let h = hit(tr(name), tr("Windows settings"), IconRef::Glyph(*glyph), tr("Settings"), Act::Url(url.to_string()), s - 45);
            v.push(keyed(h, format!("page:{url}")));
        }
    }
    v.extend(crate::tools::hits(st, q));
    for w in &st.wins {
        if q.chars().count() >= 3 {
            if let Some(s) = search::score(q, &w.title).filter(|s| *s > 100) {
                let id = st.owner.get(&w.hwnd).cloned().unwrap_or_default();
                v.push(hit(&w.title, &st.app_name(&id), IconRef::App(id), tr("Open window"), Act::Window(w.hwnd), s - 70));
            }
        }
    }
    if let Some(u) = search::as_url(q) {
        v.push(hit(q, tr("Open in the browser"), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(u), 940));
    }
    let e = st.cfg.search.engine;
    v.push(hit(q, &tr("Search with {}").replace("{}", e.name()), IconRef::Glyph(g::GLOBE), tr("Web"), Act::Url(e.url(q)), 40));
    settle(st, q, &mut v);
    v
}
/// What was chosen before comes up, everything finds its place, and the letters that were typed light up.
fn settle(st: &State, q: &str, v: &mut Vec<Hit>) {
    let now = util::now();
    v.iter_mut().for_each(|h| {
        h.score += st.habits.boost(&h.key, now);
        // What was typed, word for word, is no name that was found.
        h.lit = if matches!(h.act, Act::Copy(_)) || h.title == q { vec![] } else { search::lit(q, &h.title) };
    });
    sort(v);
}
fn sort(v: &mut Vec<Hit>) {
    // Files come in the order of how well they answer, which stays.
    let len = |h: &Hit| if h.is_file() { 0 } else { h.title.len() };
    v.sort_by(|a, b| b.score.cmp(&a.score).then(len(a).cmp(&len(b))));
    if v.len() > LISTED {
        // The web stays the last way out.
        let last = v.pop();
        v.truncate(LISTED - 1);
        v.extend(last);
    }
}
/// The files that were found for `q`, among what was found at once. A folder that is a project is there already.
pub fn with_files(st: &State, q: &str, mut found: Vec<Hit>, files: Vec<Hit>) -> Vec<Hit> {
    if found.first().is_some_and(|h| matches!(h.act, Act::Code(_))) && st.lists_projects_for(q) {
        return found;
    }
    found.retain(|h| !h.is_file());
    if smooth_platform::files::typed_path(q).is_some() {
        // What the disk says takes the place of what was typed.
        return files;
    }
    let known: Vec<String> = found.iter().filter_map(|h| h.path.as_ref().map(|p| p.to_lowercase())).collect();
    let now = util::now();
    found.extend(files.into_iter().filter(|f| f.path.as_ref().is_none_or(|p| !known.contains(&p.to_lowercase()))).map(|mut f| {
        f.score += st.habits.boost(&f.key, now);
        f.lit = search::lit(q, &f.title);
        f
    }));
    sort(&mut found);
    found
}
/// The answers to `query`, with the files that are on the screen and still belong there until the disk has been asked again: a
/// list that loses them for a moment would jump.
pub fn refresh(st: &State, query: &str, previous: &[Hit]) -> Vec<Hit> {
    let q = query.trim();
    let found = results(st, query);
    if found.is_empty() || smooth_platform::files::typed_path(q).is_some() {
        return found;
    }
    let again: Vec<_> = previous.iter().filter(|h| h.is_file()).map(|h| smooth_platform::files::Hit { name: h.title.clone(), path: h.path.clone().unwrap_or_default(), folder: h.folder }).collect();
    let still: Vec<_> = again.into_iter().filter(|f| search::score(q, &f.name).is_some()).collect();
    with_files(st, q, found, file_hits(q, &still))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        let mut st = State::new(Default::default(), look);
        st.apps = ["Notepad", "Notion", "Steam", "Calculator"].iter().map(|n| smooth_platform::apps::App { id: n.to_lowercase(), name: n.to_string(), ..Default::default() }).collect();
        st
    }
    #[test]
    fn the_obvious_answer_comes_first() {
        let st = state();
        let first = |q: &str| results(&st, q)[0].title.clone();
        assert_eq!(first("notep"), "Notepad");
        assert_eq!(first("2+2*3"), "8");
        assert_eq!(first("timer 10"), "Timer 10m");
        assert_eq!(first("таймер 10"), "Timer 10m");
        assert_eq!(first("таймер 1ч 30м"), "Timer 1h 30m");
        assert_eq!(first("yt lofi beats"), "YouTube: lofi beats");
        assert_eq!(first("rust-lang.org"), "rust-lang.org");
        assert_eq!(first("shut"), "Shut down");
        assert_eq!(first("how tall is the eiffel tower"), "how tall is the eiffel tower");
        assert!(results(&st, "  ").is_empty());
    }
    #[test]
    fn pinning_from_the_results_can_be_taken_back() {
        let mut st = state();
        st.results = results(&st, "notep");
        let can = |st: &State, on: bool| st.results[0].more.iter().any(|m| matches!(&m.2, Act::StartPin(id, x) if id == "notepad" && *x == on));
        assert!(can(&st, true) && !can(&st, false));
        st.cfg.bar.start_pins = Some(vec!["notepad".into()]);
        pins_changed(&mut st);
        assert!(can(&st, false) && !can(&st, true));
        assert!(st.results.iter().filter(|h| !matches!(h.act, Act::Launch(_))).all(|h| h.more.is_empty()));
    }
    #[test]
    fn an_app_can_be_found_and_removed() {
        let mut st = state();
        let what = |st: &State, id: &str| with_app(st, id).concat().iter().map(|m| m.1).collect::<Vec<_>>();
        let (at, off) = ("Open file location", "Uninstall…");
        assert!(![at, off].iter().any(|t| what(&st, "notepad").contains(t)));
        (st.apps[0].target, st.apps[0].remove) = (r"C:\Notes\n.exe".into(), Remove::Entry(Default::default()));
        assert!([at, off].iter().all(|t| what(&st, "notepad").contains(t)));
        // Nothing goes without a question.
        assert!(with_app(&st, "notepad")[2].iter().all(|m| matches!(&m.2, Act::Open(What::Menu(Menu::Uninstall(id))) if id == "notepad")));
        (st.apps[1].id, st.apps[1].place) = ("Notion_x!App".into(), r"C:\Apps\Notion".into());
        assert!([at, "App settings"].iter().all(|t| what(&st, "Notion_x!App").contains(t)));
        assert!(what(&st, r"D:\tool.exe").contains(&at));
    }
    /// Reads the sources, so that no text of the interface is forgotten.
    #[test]
    fn everything_has_a_translation() {
        fn walk(dir: &std::path::Path, out: &mut Vec<String>) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                if f.path().is_dir() {
                    walk(&f.path(), out);
                } else if f.path().extension().is_some_and(|e| e == "rs") {
                    let s = std::fs::read_to_string(f.path()).unwrap();
                    out.extend(s.split("tr(\"").skip(1).filter_map(|t| Some(t[..t.find("\")")?].to_string())));
                }
            }
        }
        let mut all: Vec<String> = PAGES.iter().map(|p| p.0.to_string()).collect();
        all.extend(crate::tools::TOOLS[..crate::tools::IN_MENU].iter().map(|t| t.name.to_string()));
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.retain(|t| !t.contains("\").skip"));
        assert!(all.len() > 300);
        let missing: Vec<_> = all.iter().filter(|t| !smooth_core::i18n::known(t)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }
    #[test]
    fn a_path_is_not_for_the_web() {
        let path = r"C:\Some where\Green Meadow - promo.mp4";
        let v = results(&state(), path);
        assert!(v.len() == 1 && v[0].title == "Green Meadow - promo.mp4" && matches!(&v[0].act, Act::Url(u) if u == path));
    }
    #[test]
    fn the_web_is_always_an_option() {
        assert!(results(&state(), "zzzz").iter().any(|h| matches!(&h.act, Act::Url(u) if u.contains("zzzz"))));
    }
    #[test]
    fn refresh_drops_uninstalled_apps_and_keeps_files() {
        let mut st = state();
        let mut prev = results(&st, "notep");
        prev.push(file_hit(&file("notep.txt"), 59));
        prev.push(file_hit(&file("other.txt"), 59));
        st.apps.retain(|a| a.id != "notepad");
        let after = refresh(&st, "notep", &prev);
        assert!(!after.iter().any(|h| matches!(&h.act, Act::Launch(id) if id == "notepad")));
        // Only those that still answer.
        assert_eq!(files(&after), ["notep.txt"]);
    }
    fn file(name: &str) -> smooth_platform::files::Hit {
        smooth_platform::files::Hit { name: name.into(), path: format!(r"C:\{name}"), folder: false }
    }
    fn files(v: &[Hit]) -> Vec<&str> {
        v.iter().filter(|h| h.is_file()).map(|h| h.title.as_str()).collect()
    }
    fn project(uri: &str, stack: Option<&'static str>) -> Rc<Project> {
        let mut p = projects::project(uri, false, "").unwrap();
        p.stack = stack.map(|name| projects::Stack { name, short: "Rs", color: smooth_core::color::rgb(0xe88f5a) });
        Rc::new(p)
    }
    #[test]
    fn code_lists_the_projects() {
        let mut st = state();
        st.apps.push(smooth_platform::apps::App { id: "code".into(), name: "Visual Studio Code".into(), ..Default::default() });
        let titles = |v: &[Hit]| v.iter().map(|h| h.title.clone()).collect::<Vec<_>>();
        // Without VS Code it is a word like any other.
        assert_eq!(titles(&results(&st, "code"))[0], "Visual Studio Code");
        st.projects = Some(vec![project("file:///c%3A/dev/snow", Some("Rust")), project("file:///c%3A/dev/lake", None), project("file:///c%3A/dev/snowman", Some("Go"))]);
        assert_eq!(titles(&results(&st, "code")), ["snow", "lake", "snowman", "Visual Studio Code"]);
        assert_eq!(titles(&results(&st, "code snow")), ["snow", "snowman"]);
        assert_eq!(titles(&results(&st, "code go")), ["snowman"]);
        assert_eq!(results(&st, "code snow")[0].lit, [(0, 4)]);
        assert!(results(&st, "code nothing").is_empty());
        // Files do not mix with them.
        let v = with_files(&st, "code", results(&st, "code"), file_hits("code", &[file("code.txt")]));
        assert!(files(&v).is_empty());
        // One that is used comes up, also when it is looked for by its name alone.
        for _ in 0..4 {
            st.habits.note(&st.projects.as_ref().unwrap()[2].key(), util::now());
        }
        assert_eq!(titles(&results(&st, "code sno"))[0], "snowman");
        let v = results(&st, "snow");
        assert!(matches!(&v[0].act, Act::Code(_)) && matches!(v[0].icon, IconRef::Folder(_)) && v[0].path.as_deref() == Some(r"C:\dev\snow"));
        // Its folder is not listed a second time.
        let twice = smooth_platform::files::Hit { name: "snow".into(), path: r"c:\DEV\snow".into(), folder: true };
        assert_eq!(files(&with_files(&st, "snow", v, file_hits("snow", &[twice, file("snow.txt")]))), ["snow.txt"]);
    }
    #[test]
    fn a_habit_beats_a_better_name_but_not_the_right_one() {
        let mut st = state();
        assert_eq!(results(&st, "not")[0].title, "Notion");
        for _ in 0..3 {
            st.habits.note("app:notepad", util::now());
        }
        assert_eq!(results(&st, "not")[0].title, "Notepad");
        assert_eq!(results(&st, "notion")[0].title, "Notion");
        assert_eq!(results(&st, "not")[0].lit, [(0, 3)]);
    }
    #[test]
    fn a_file_with_the_right_name_comes_before_a_vague_answer() {
        let st = state();
        let v = with_files(&st, "note", results(&st, "note"), file_hits("note", &[file("note.txt"), file("my keynote.txt")]));
        let at = |t: &str| v.iter().position(|h| h.title == t).unwrap();
        assert!(at("Notepad") < at("note.txt") && at("note.txt") < at("my keynote.txt"));
        assert_eq!(at("note"), v.len() - 1, "the web comes last");
        // Many of them do not push it out.
        let many: Vec<_> = (0..90).map(|i| file(&format!("note {i}.txt"))).collect();
        let v = with_files(&st, "note", results(&st, "note"), file_hits("note", &many));
        assert!(v.len() == LISTED && v[LISTED - 1].title == "note");
    }
    #[test]
    fn what_ends_everything_asks_first() {
        let st = state();
        for (q, asks) in [("shut", true), ("restart", true), ("sign out", true), ("empty", true), ("lock", false), ("notepad", false)] {
            assert_eq!(results(&st, q)[0].asks, asks, "{q}");
        }
    }
    #[test]
    fn everything_that_is_found_has_a_name_of_its_own() {
        let mut st = state();
        st.projects = Some(vec![project("file:///c%3A/dev/snow", None)]);
        for q in ["not", "s", "code", "display", "services", "res"] {
            let mut keys: Vec<_> = results(&st, q).into_iter().map(|h| h.key).filter(|k| !k.is_empty()).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            assert!(n > 0 && keys.len() == n, "{q}: {keys:?}");
        }
    }
}

//! The projects VS Code had open lately, from the list it keeps for itself. That is only read, and only when somebody
//! is about to search.
use crate::sqlite::Db;
use crate::util;
use smooth_core::projects::{self, Place, Project};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::GetDriveTypeW;

/// Its folder for the settings, the one it is installed in, its program, and what it is called on a command line.
const EDITIONS: [[&str; 4]; 2] = [["Code", "Microsoft VS Code", "Code.exe", "code.cmd"], ["Code - Insiders", "Microsoft VS Code Insiders", "Code - Insiders.exe", "code-insiders.cmd"]];

struct Known {
    exe: PathBuf,
    /// Its list as it was written there.
    list: String,
    projects: Vec<Project>,
    at: Instant,
}
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// What a project is written in hardly ever changes.
const FRESH: Duration = Duration::from_secs(600);

fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}
fn program([_, folder, exe, command]: [&str; 4]) -> Option<PathBuf> {
    let usual = [var("LOCALAPPDATA").map(|d| d.join("Programs")), var("ProgramFiles"), var("ProgramFiles(x86)")];
    let there = usual.into_iter().flatten().map(|d| d.join(folder).join(exe)).find(|p| p.is_file());
    // Unpacked somewhere else: its command is in a folder next to it.
    let paths = || std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    there.or_else(|| paths().into_iter().filter(|d| d.join(command).is_file()).find_map(|d| Some(d.parent()?.join(exe)).filter(|p| p.is_file())))
}

/// The list of its history, and then the folders it remembers something about: those stay when the history is cleared.
fn read(user: &Path) -> Option<String> {
    let db = Db::open(&user.join("globalStorage").join("state.vscdb"))?;
    let rows = db.rows(c"SELECT value FROM ItemTable WHERE key = 'history.recentlyOpenedPathsList'", 0)?;
    Some(rows.into_iter().flatten().next().unwrap_or_default())
}
fn remembered(user: &Path) -> Vec<(String, bool)> {
    let one = |d: std::fs::DirEntry| {
        let used = ["state.vscdb", "workspace.json"].iter().find_map(|f| std::fs::metadata(d.path().join(f)).ok()?.modified().ok())?;
        Some((used, projects::storage(&std::fs::read_to_string(d.path().join("workspace.json")).ok()?)?))
    };
    let mut v: Vec<_> = std::fs::read_dir(user.join("workspaceStorage")).into_iter().flatten().flatten().filter_map(one).collect();
    v.sort_by_key(|f| std::cmp::Reverse(f.0));
    v.into_iter().map(|f| f.1).collect()
}

/// A place on the network may take very long to say that it is not there.
fn at_hand(path: &str) -> bool {
    const REMOTE: u32 = 4;
    !path.starts_with(r"\\") && path.get(..3).is_some_and(|d| unsafe { GetDriveTypeW(&HSTRING::from(d)) } != REMOTE)
}
fn look_at(p: &mut Project) -> bool {
    let Place::Path(path) = &p.at else { return true };
    if !at_hand(path) {
        return true;
    }
    if p.workspace {
        return Path::new(path).is_file();
    }
    let Ok(files) = std::fs::read_dir(path) else { return false };
    let names: Vec<String> = files.flatten().take(500).map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    let package = Path::new(path).join("package.json");
    p.stack = projects::stack(&names, || std::fs::metadata(&package).ok().filter(|m| m.len() < 1 << 20).and_then(|_| std::fs::read_to_string(&package).ok()));
    true
}
fn all(list: &str, user: &Path) -> Vec<Project> {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let mut seen = HashSet::new();
    let found = projects::history(list).into_iter().chain(remembered(user)).filter_map(|(uri, workspace)| projects::project(&uri, workspace, &home));
    found.filter(|p| seen.insert(p.key())).filter_map(|mut p| look_at(&mut p).then_some(p)).take(projects::MOST).collect()
}

/// `None` when VS Code is not on this computer. Takes some milliseconds, so not for the thread of the interface.
pub fn projects() -> Option<Vec<Project>> {
    let mut known = KNOWN.lock().unwrap();
    let app_data = var("APPDATA")?;
    for e in EDITIONS {
        let user = app_data.join(e[0]).join("User");
        let kept = known.as_ref().filter(|k| k.exe.ends_with(e[2]) && k.exe.is_file()).map(|k| k.exe.clone());
        let Some(exe) = user.is_dir().then(|| kept.or_else(|| program(e))).flatten() else { continue };
        // It may be writing there right now. Then what was read before is good enough.
        let list = read(&user);
        if let Some(k) = known.as_ref().filter(|k| k.exe == exe && k.at.elapsed() < FRESH && list.as_ref().is_none_or(|l| *l == k.list)) {
            return Some(k.projects.clone());
        }
        let list = list.unwrap_or_default();
        let projects = all(&list, &user);
        *known = Some(Known { exe, list, projects: projects.clone(), at: Instant::now() });
        return Some(projects);
    }
    None
}

/// What its program is started with.
fn arguments(p: &Project) -> String {
    match &p.at {
        // A backslash at the end would take the quotation mark along.
        Place::Path(path) => format!("\"{}\"", path.strip_suffix('\\').map_or(path.clone(), |d| format!("{d}\\\\"))),
        Place::Remote(uri) => format!("{} \"{uri}\"", if p.workspace { "--file-uri" } else { "--folder-uri" }),
    }
}
/// Open it there; a window that has it already comes to the front.
pub fn open(p: &Project) -> bool {
    let exe = KNOWN.lock().unwrap().as_ref().map(|k| k.exe.clone());
    exe.is_some_and(|exe| util::run_in(&exe.to_string_lossy(), &arguments(p), false, &std::env::var("USERPROFILE").unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projects_are_opened_as_what_they_are() {
        let of = |uri: &str, workspace| arguments(&projects::project(uri, workspace, "").unwrap());
        assert_eq!(of("file:///c%3A/my%20code/x", false), r#""C:\my code\x""#);
        assert_eq!(of("file:///d%3A/", false), r#""D:\\""#);
        assert_eq!(of("vscode-remote://wsl%2Bubuntu/home/ada/x", false), r#"--folder-uri "vscode-remote://wsl%2Bubuntu/home/ada/x""#);
        assert_eq!(of("vscode-remote://wsl%2Bubuntu/home/ada/x.code-workspace", true), r#"--file-uri "vscode-remote://wsl%2Bubuntu/home/ada/x.code-workspace""#);
    }
    #[test]
    fn what_is_gone_is_left_out_and_nothing_comes_twice() {
        let dir = std::env::temp_dir().join(format!("smooth code {}", std::process::id()));
        let (user, a, b) = (dir.join("User"), dir.join("one"), dir.join("two"));
        for d in [&a, &b, &user.join("workspaceStorage").join("x1"), &user.join("workspaceStorage").join("x2")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(a.join("Cargo.toml"), "").unwrap();
        let uri = |p: &Path| format!("file:///{}", p.to_string_lossy().replace('\\', "/").replace(':', "%3A").replace(' ', "%20"));
        for (n, p) in [("x1", &a), ("x2", &b)] {
            std::fs::write(user.join("workspaceStorage").join(n).join("workspace.json"), format!("{{\"folder\":\"{}\"}}", uri(p))).unwrap();
        }
        let list = format!("{{\"entries\":[{{\"folderUri\":\"{}\"}},{{\"folderUri\":\"{}\"}}]}}", uri(&dir.join("gone")), uri(&a));
        let found: Vec<_> = all(&list, &user).into_iter().map(|p| (p.name, p.stack.map(|s| s.name))).collect();
        assert_eq!(found, [("one".to_string(), Some("Rust")), ("two".to_string(), None)]);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    #[ignore = "looks at the projects of this computer"]
    fn this_computer() {
        let t = Instant::now();
        let v = projects();
        let first = t.elapsed();
        let t = Instant::now();
        let again = projects().map(|v| v.len());
        println!("{:?} projects, {:?} with a language, in {first:?}, again {:?}", v.as_ref().map(Vec::len), v.as_ref().map(|v| v.iter().filter(|p| p.stack.is_some()).count()), t.elapsed());
        assert_eq!(v.map(|v| v.len()), again);
    }
}

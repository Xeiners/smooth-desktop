//! The projects VS Code had open lately: what its own list says, where they are and what they are written in.
use crate::color::{rgb, Color};
use crate::search;
use serde_json::Value;

/// How many are kept.
pub const MOST: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    /// Where it is, in short.
    pub place: String,
    pub at: Place,
    /// A file that names several folders.
    pub workspace: bool,
    pub stack: Option<Stack>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A folder or a workspace file on this computer or on the network.
    Path(String),
    /// Only VS Code gets there: the address it knows it by.
    Remote(String),
}
impl Project {
    pub fn path(&self) -> Option<&str> {
        match &self.at {
            Place::Path(p) => Some(p),
            Place::Remote(_) => None,
        }
    }
    /// What it is remembered by.
    pub fn key(&self) -> String {
        let (Place::Path(p) | Place::Remote(p)) = &self.at;
        format!("project:{}", p.to_lowercase())
    }
}

/// What a project is written in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub name: &'static str,
    /// Two or three letters for it, small enough for a folder; `atom` is the sign of React.
    pub short: &'static str,
    pub color: Color,
}

/// An address and whether it is a workspace, in the order of VS Code's list, the latest first. Single files are left out.
pub fn history(json: &str) -> Vec<(String, bool)> {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let one = |e: &Value| {
        let folder = e.get("folderUri").and_then(Value::as_str).map(|u| (u.to_string(), false));
        folder.or_else(|| e.get("workspace")?.get("configPath")?.as_str().map(|u| (u.to_string(), true)))
    };
    v.get("entries").and_then(Value::as_array).map_or(vec![], |a| a.iter().filter_map(one).collect())
}
/// The same from the small file VS Code keeps for every folder it had open.
pub fn storage(json: &str) -> Option<(String, bool)> {
    let v = serde_json::from_str::<Value>(json).ok()?;
    let get = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
    get("folder").map(|u| (u, false)).or_else(|| get("workspace").map(|u| (u, true)))
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// `file:///c%3A/dev/x` as Windows writes it.
fn local(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file://")?;
    let (host, path) = rest.split_once('/')?;
    let path = decode(path).replace('/', "\\");
    if !host.is_empty() {
        return Some(format!(r"\\{}\{path}", decode(host)));
    }
    let mut c = path.chars();
    match (c.next(), c.next()) {
        (Some(d), Some(':')) if d.is_ascii_alphabetic() => {
            let rest = c.as_str().trim_end_matches('\\');
            Some(format!("{}:{}", d.to_ascii_uppercase(), if rest.is_empty() { "\\" } else { rest }))
        }
        _ => None,
    }
}
/// `vscode-remote://wsl%2Bubuntu/home/me/x`: what it is on, and where there.
fn remote(uri: &str) -> Option<(String, String)> {
    let rest = uri.split_once("://")?.1;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = decode(host);
    let (kind, name) = host.split_once('+').unwrap_or((&host, ""));
    let mut name = name.to_string();
    // Some names are an answer of their own, written as numbers.
    if name.starts_with("7b") && name.is_ascii() && name.len() % 2 == 0 {
        let bytes: Option<Vec<u8>> = (0..name.len() / 2).map(|i| u8::from_str_radix(&name[i * 2..i * 2 + 2], 16).ok()).collect();
        let v = bytes.and_then(|b| serde_json::from_slice::<Value>(&b).ok());
        name = v.and_then(|v| Some(v.get("hostName")?.as_str()?.to_string())).unwrap_or_default();
    }
    let kind = match kind {
        "wsl" => "WSL",
        "ssh-remote" => "SSH",
        "dev-container" | "attached-container" => "Container",
        "codespaces" => "Codespaces",
        "tunnel" => "Tunnel",
        k => k,
    };
    // The names of containers are numbers that say nothing.
    let host = if name.is_empty() || matches!(kind, "Container" | "Codespaces") { kind.to_string() } else { format!("{kind}: {name}") };
    Some((host, format!("/{}", decode(path))))
}

/// `C:\Users\me\dev` as `~\dev`, and without its middle when it is long.
fn short(path: &str, home: &str) -> String {
    let inside = path.get(..home.len()).filter(|h| !home.is_empty() && h.eq_ignore_ascii_case(home)).map(|_| &path[home.len()..]);
    let s = match inside {
        Some(r) if r.is_empty() || r.starts_with('\\') => format!("~{r}"),
        _ => path.to_string(),
    };
    const LONG: usize = 52;
    let n = s.chars().count();
    if n <= LONG {
        return s;
    }
    let (first, last): (String, String) = (s.chars().take(14).collect(), s.chars().skip(n - (LONG - 15)).collect());
    format!("{first}…{last}")
}

/// What VS Code's address means. `home` is the folder of the user.
pub fn project(uri: &str, workspace: bool, home: &str) -> Option<Project> {
    let name = |path: &str, sep: char| {
        let n = path.trim_end_matches(sep).rsplit(sep).next().unwrap_or_default();
        let n = if workspace { n.strip_suffix(".code-workspace").unwrap_or(n) } else { n };
        if n.is_empty() {
            path.to_string()
        } else {
            n.to_string()
        }
    };
    if uri.starts_with("file:") {
        let path = local(uri)?;
        let dir = path.trim_end_matches('\\').rsplit_once('\\').map_or(path.as_str(), |d| d.0);
        // `C:` alone is not a place.
        let place = short(&if dir.ends_with(':') { format!("{dir}\\") } else { dir.to_string() }, home);
        return Some(Project { name: name(&path, '\\'), place, at: Place::Path(path), workspace, stack: None });
    }
    let (host, path) = remote(uri)?;
    Some(Project { name: name(&path, '/'), place: format!("{host} · {path}"), at: Place::Remote(uri.into()), workspace, stack: None })
}

macro_rules! stack {
    ($name:expr, $short:expr, $color:expr) => {
        Some(Stack { name: $name, short: $short, color: rgb($color) })
    };
}
/// What it is written in, by the files next to each other in its folder. `package` reads `package.json`.
pub fn stack(files: &[String], package: impl FnOnce() -> Option<String>) -> Option<Stack> {
    let files: Vec<String> = files.iter().map(|f| f.to_lowercase()).collect();
    let is = |names: &[&str]| files.iter().any(|f| names.contains(&f.as_str()));
    let ends = |ends: &[&str]| files.iter().any(|f| ends.iter().any(|e| f.ends_with(e)));
    if ends(&[".sln", ".slnx", ".csproj", ".fsproj"]) {
        return stack!("C# / .NET", "C#", 0xa179dc);
    }
    if is(&["pubspec.yaml"]) {
        return stack!("Flutter", "Fl", 0x4fc3f7);
    }
    if is(&["package.json"]) {
        let v = package().and_then(|p| serde_json::from_str::<Value>(&p).ok()).unwrap_or_default();
        let uses = |names: &[&str]| ["dependencies", "devDependencies"].iter().filter_map(|d| v.get(d)?.as_object()).any(|d| names.iter().any(|n| d.contains_key(*n)));
        // The more it says the sooner it is asked for: Next is React too.
        let known: [(&[&str], &str, &str, u32); 8] = [
            (&["react-native", "expo"], "React Native", "atom", 0x61dafb),
            (&["next"], "Next.js", "N", 0xe6e6e6),
            (&["electron"], "Electron", "E", 0x9feaf9),
            (&["@angular/core"], "Angular", "A", 0xf03e5c),
            (&["vue", "nuxt"], "Vue", "V", 0x42b883),
            (&["svelte"], "Svelte", "S", 0xff6a33),
            (&["react"], "React", "atom", 0x61dafb),
            (&["astro"], "Astro", "As", 0xff7a50),
        ];
        return match known.iter().find(|k| uses(k.0)) {
            Some((_, name, short, color)) => stack!(name, short, *color),
            None if is(&["tsconfig.json"]) => stack!("TypeScript", "TS", 0x4d9be6),
            None => stack!("Node.js", "JS", 0x8cc84b),
        };
    }
    /// Names of files, endings of files, the language with its sign, its colour.
    type Known<'a> = (&'a [&'a str], &'a [&'a str], [&'static str; 2], u32);
    let rest: [Known; 10] = [
        (&["cargo.toml"], &[], ["Rust", "Rs"], 0xe88f5a),
        (&["go.mod"], &[], ["Go", "Go"], 0x00add8),
        (&["pyproject.toml", "requirements.txt", "setup.py"], &[".py"], ["Python", "Py"], 0xffd34e),
        (&["build.gradle.kts", "settings.gradle.kts"], &[], ["Kotlin", "Kt"], 0xb18cff),
        (&["pom.xml", "build.gradle"], &[], ["Java", "Jv"], 0xf09a3e),
        (&["composer.json"], &[], ["PHP", "php"], 0x8f93d9),
        (&["gemfile"], &[], ["Ruby", "Rb"], 0xe54b4b),
        (&["cmakelists.txt"], &[".vcxproj", ".cpp", ".c"], ["C / C++", "C++"], 0xf34b7d),
        (&["package.swift"], &[".xcodeproj"], ["Swift", "Sw"], 0xf6643c),
        (&["index.html"], &[], ["Web", "</>"], 0xf16529),
    ];
    let (_, _, [name, short], color) = rest.iter().find(|r| is(r.0) || ends(r.1))?;
    stack!(name, short, *color)
}

/// The words after `code`, when that is what was typed: `code` alone asks for all of them.
pub fn asked(query: &str) -> Option<&str> {
    let q = query.trim_start();
    let (first, rest) = q.split_at_checked(4)?;
    (first.eq_ignore_ascii_case("code") && (rest.is_empty() || rest.starts_with(char::is_whitespace))).then(|| rest.trim())
}
/// How well a project answers these words; the name counts most, but they may also be found in its place or its language.
/// `None` when it does not.
pub fn answers(p: &Project, words: &str) -> Option<i32> {
    if words.is_empty() {
        return Some(0);
    }
    search::score(words, &p.name).or_else(|| {
        let all = format!("{} {} {}", p.name, p.place, p.stack.map_or("", |s| s.name));
        search::score(words, &all).map(|s| s.min(900) / 4)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOME: &str = r"C:\Users\ada";
    fn names(f: &[&str]) -> Vec<String> {
        f.iter().map(|s| s.to_string()).collect()
    }
    #[test]
    fn the_list_of_vs_code_is_read_in_its_order() {
        let json = r#"{"entries":[
            {"folderUri":"file:///c%3A/dev/snow"},
            {"fileUri":"file:///c%3A/notes.txt"},
            {"workspace":{"id":"1","configPath":"file:///d%3A/all/two%20parts.code-workspace"}},
            {"folderUri":"vscode-remote://wsl%2Bubuntu/home/ada/lake","remoteAuthority":"wsl+ubuntu"},
            {"label":"nothing"}]}"#;
        let v: Vec<_> = history(json).iter().filter_map(|(u, w)| project(u, *w, HOME)).collect();
        let of = |p: &Project| (p.name.clone(), p.place.clone(), p.path().map(String::from), p.workspace);
        assert_eq!(of(&v[0]), ("snow".into(), r"C:\dev".into(), Some(r"C:\dev\snow".into()), false));
        assert_eq!(of(&v[1]), ("two parts".into(), r"D:\all".into(), Some(r"D:\all\two parts.code-workspace".into()), true));
        assert_eq!(of(&v[2]), ("lake".into(), "WSL: ubuntu · /home/ada/lake".into(), None, false));
        assert_eq!(v.len(), 3);
        for bad in ["", "{}", "[1]", r#"{"entries":4}"#] {
            assert!(history(bad).is_empty());
        }
        assert_eq!(storage(r#"{"folder":"file:///c%3A/x"}"#), Some(("file:///c%3A/x".into(), false)));
        assert_eq!(storage(r#"{"workspace":"file:///c%3A/x.code-workspace"}"#).map(|s| s.1), Some(true));
        assert_eq!(storage(r#"{"configuration":1}"#), None);
    }
    #[test]
    fn addresses_become_paths() {
        assert_eq!(local("file:///c%3A/dev/caf%C3%A9%20noir/").as_deref(), Some(r"C:\dev\café noir"));
        assert_eq!(local("file:///D%3A/").as_deref(), Some(r"D:\"));
        assert_eq!(local("file://server/share/x").as_deref(), Some(r"\\server\share\x"));
        assert_eq!(local("file:///home/ada"), None);
        assert_eq!(local("https://example.com/x"), None);
        // A stray sign is left as it is.
        assert_eq!(decode("100%zz%"), "100%zz%");
        assert_eq!(project("file:///c%3A/dev", false, HOME).unwrap().place, r"C:\");
        assert_eq!(project("file:///c%3A/Users/Ada/dev/x", false, HOME).unwrap().place, r"~\dev");
        assert_eq!(project("file:///c%3A/Users/adam/x", false, HOME).unwrap().place, r"C:\Users\adam");
        let long = project(&format!("file:///c%3A/{}/x", "folder/".repeat(20)), false, HOME).unwrap().place;
        assert!(long.chars().count() == 52 && long.contains('…'), "{long}");
    }
    #[test]
    fn places_far_away_say_what_they_are() {
        let at = |u: &str| project(u, false, HOME).unwrap().place;
        assert_eq!(at("vscode-remote://ssh-remote%2Bforge/srv/app"), "SSH: forge · /srv/app");
        // The name of the host as VS Code writes it when it is not simple.
        let hex: String = r#"{"hostName":"Forge"}"#.bytes().map(|b| format!("{b:02x}")).collect();
        assert_eq!(at(&format!("vscode-remote://ssh-remote%2B{hex}/srv/app")), "SSH: Forge · /srv/app");
        assert_eq!(at(&format!("vscode-remote://dev-container%2B{hex}/work/app")), "Container · /work/app");
        assert_eq!(at("vscode-remote://tunnel%2Bdesk/c/app"), "Tunnel: desk · /c/app");
        assert_eq!(at("vscode-vfs://github/ada/app"), "github · /ada/app");
    }
    #[test]
    fn the_files_tell_the_language() {
        let of = |f: &[&str], package: &str| stack(&names(f), || Some(package.into())).map(|s| s.name);
        assert_eq!(of(&["App.sln", "package.json"], "{}"), Some("C# / .NET"));
        assert_eq!(of(&["Cargo.toml", "README.md"], ""), Some("Rust"));
        assert_eq!(of(&["package.json", "tsconfig.json"], r#"{"dependencies":{"next":"1","react":"1"}}"#), Some("Next.js"));
        assert_eq!(of(&["package.json"], r#"{"devDependencies":{"svelte":"1"}}"#), Some("Svelte"));
        assert_eq!(of(&["package.json", "tsconfig.json"], "{}"), Some("TypeScript"));
        assert_eq!(of(&["package.json"], "not json"), Some("Node.js"));
        assert_eq!(of(&["main.PY"], ""), Some("Python"));
        // The sign has to fit on a folder.
        for f in ["a.sln", "pubspec.yaml", "package.json", "cargo.toml", "go.mod", "a.py", "build.gradle.kts", "pom.xml", "gemfile", "a.cpp", "package.swift", "index.html"] {
            let short = stack(&names(&[f]), || None).unwrap().short;
            assert!((1..=3).contains(&short.len()), "{f}: {short}");
        }
        assert_eq!(of(&["notes.txt"], ""), None);
        assert_eq!(of(&[], ""), None);
    }
    #[test]
    fn code_asks_for_projects_and_only_that() {
        assert_eq!(asked("code"), Some(""));
        assert_eq!(asked(" Code  snow lake "), Some("snow lake"));
        for q in ["cod", "codec", "decode", "vs code", "", "é"] {
            assert_eq!(asked(q), None, "{q}");
        }
    }
    #[test]
    fn a_project_is_found_by_its_name_first() {
        let mut p = project("file:///c%3A/dev/snow", false, HOME).unwrap();
        p.stack = stack(&names(&["cargo.toml"]), || None);
        assert_eq!(answers(&p, ""), Some(0));
        let (name, other) = (answers(&p, "sno").unwrap(), answers(&p, "rust").unwrap());
        assert!(name > other && other > 0);
        assert!(answers(&p, "snow rust").is_some() && answers(&p, "dev").is_some());
        assert_eq!(answers(&p, "lake"), None);
        assert_eq!(p.key(), r"project:c:\dev\snow");
    }
}

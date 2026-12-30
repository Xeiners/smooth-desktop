//! A talk between this computer and the phones that opened its page: texts, links, pictures and files, both ways. What is said,
//! who gets in, and how a browser asks for it. The page itself is in `share.html`.
use crate::i18n::tr;
use serde_json::{json, Value};

/// A text longer than this is a file.
pub const LONGEST: usize = 64 * 1024;
/// Pictures up to this size show in the talk by themselves.
pub const PICTURE: u64 = 100 << 20;
/// The head of a request.
pub const HEAD: usize = 16 * 1024;
/// Letters that cannot be taken for each other.
pub const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
/// Letters in the key of a talk.
pub const KEY: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Link,
    Picture,
    File,
}
/// How it stands with something that was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// There to be seen or fetched.
    Here,
    /// On its way from the phone.
    Coming,
    /// Here, but nobody has said yet that it may stay.
    Waiting,
    Kept,
    Refused,
    /// It stopped on the way.
    Lost,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    /// Goes up with every change, so that a page can ask for what is new.
    pub seq: u64,
    /// From this computer, not from a phone.
    pub ours: bool,
    /// Minutes since midnight.
    pub at: i64,
    pub kind: Kind,
    pub stage: Stage,
    /// The words, or the name of the file.
    pub text: String,
    /// Where it is on this computer.
    pub path: String,
    pub size: u64,
    pub folder: bool,
    /// Bytes that have come, or that a phone has fetched.
    pub done: u64,
}
impl Message {
    pub fn words(ours: bool, text: &str) -> Option<Message> {
        let text = text.trim();
        let kind = if link(text).is_some() { Kind::Link } else { Kind::Text };
        (!text.is_empty() && text.len() <= LONGEST).then(|| Message { text: text.into(), kind, ..Message::file(ours, "", "", 0) })
    }
    pub fn file(ours: bool, name: &str, path: &str, size: u64) -> Message {
        let kind = if picture(name) && size <= PICTURE { Kind::Picture } else { Kind::File };
        Message { id: String::new(), seq: 0, ours, at: 0, kind, stage: Stage::Here, text: name.into(), path: path.into(), size, folder: false, done: 0 }
    }
    /// How much of it has been moved, while that goes on.
    pub fn part(&self) -> Option<f32> {
        (self.done > 0 && self.done < self.size || self.stage == Stage::Coming).then(|| (self.done as f64 / self.size.max(1) as f64).min(1.0) as f32)
    }
    fn json(&self, clock: &dyn Fn(i64) -> String) -> Value {
        let kind = match self.kind {
            Kind::Text => "text",
            Kind::Link => "link",
            Kind::Picture => "picture",
            Kind::File => "file",
        };
        let stage = match self.stage {
            Stage::Here => "here",
            Stage::Coming => "coming",
            Stage::Waiting => "waiting",
            Stage::Kept => "kept",
            Stage::Refused => "refused",
            Stage::Lost => "lost",
        };
        json!({ "id": self.id, "ours": self.ours, "at": clock(self.at), "kind": kind, "stage": stage, "text": self.text, "url": link(&self.text).filter(|_| self.kind == Kind::Link), "size": self.size, "folder": self.folder })
    }
}

/// Everything said so far.
#[derive(Default)]
pub struct Talk {
    pub seq: u64,
    pub all: Vec<Message>,
}
impl Talk {
    pub fn add(&mut self, mut m: Message) {
        self.seq += 1;
        m.seq = self.seq;
        self.all.push(m);
    }
    pub fn get(&self, id: &str) -> Option<&Message> {
        self.all.iter().find(|m| m.id == id)
    }
    /// Something the pages have to know about.
    pub fn change(&mut self, id: &str, f: impl FnOnce(&mut Message)) {
        let Some(m) = self.all.iter_mut().find(|m| m.id == id) else { return };
        f(m);
        self.seq += 1;
        m.seq = self.seq;
    }
    /// Something only this computer shows.
    pub fn quietly(&mut self, id: &str, f: impl FnOnce(&mut Message)) {
        if let Some(m) = self.all.iter_mut().find(|m| m.id == id) {
            f(m);
        }
    }
    /// What has changed since a page last asked. A number from another talk gets it all.
    pub fn news(&self, since: u64, clock: &dyn Fn(i64) -> String) -> String {
        let since = if since > self.seq { 0 } else { since };
        let items: Vec<Value> = self.all.iter().filter(|m| m.seq > since).map(|m| m.json(clock)).collect();
        json!({ "seq": self.seq, "items": items }).to_string()
    }
}

/// Who gets in: whoever has the key from the picture, or types the short code. After ten wrong codes nobody can try for a minute.
#[derive(Default)]
pub struct Door {
    pub key: String,
    pub code: String,
    wrong: u32,
    shut: i64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    In,
    Wrong,
    Shut,
}
impl Door {
    pub fn new(key: String, code: String) -> Door {
        Door { key, code, ..Default::default() }
    }
    /// `now` in seconds.
    pub fn knock(&mut self, code: &str, now: i64) -> Entry {
        if now < self.shut {
            return Entry::Shut;
        }
        if code == self.code {
            self.wrong = 0;
            return Entry::In;
        }
        self.wrong += 1;
        if self.wrong >= 10 {
            (self.wrong, self.shut) = (0, now + 60);
            return Entry::Shut;
        }
        Entry::Wrong
    }
}

/// What a browser asked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub query: String,
    pub length: Option<u64>,
    pub range: Option<String>,
    pub name: String,
    /// What the page calls the file it sends.
    pub id: String,
    pub agent: String,
}
/// The lines before the empty one.
pub fn head(raw: &str) -> Option<Head> {
    let mut lines = raw.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?, first.next()?);
    if !first.next()?.starts_with("HTTP/1.") || !target.starts_with('/') {
        return None;
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut h = Head { method: method.into(), path: path.into(), query: query.into(), ..Default::default() };
    for (k, v) in lines.filter_map(|l| l.split_once(':')) {
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "content-length" => h.length = Some(v.parse().ok()?),
            "range" => h.range = Some(v.into()),
            "x-name" => h.name = decode(v),
            "x-id" => h.id = v.into(),
            "user-agent" => h.agent = v.into(),
            _ => {}
        }
    }
    Some(h)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Page,
    /// What was said since then.
    News(u64),
    /// Something from the talk, to look at or to keep.
    Get(String, bool),
    Say,
    Give,
    /// Without the key: the page that asks for the code, or a code already.
    Knock(Option<String>),
    Nothing,
}
pub fn ask(h: &Head, key: &str) -> Ask {
    let get = matches!(h.method.as_str(), "GET" | "HEAD");
    let value = |k: &str| h.query.split('&').find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
    let path = h.path.trim_start_matches('/');
    let Some(rest) = path.strip_prefix(key).filter(|_| !key.is_empty()) else {
        let code = value("code").unwrap_or(path.trim_end_matches('/'));
        return match code {
            _ if !get => Ask::Nothing,
            c if c.len() == 4 && c.bytes().all(|b| b.is_ascii_digit()) => Ask::Knock(Some(c.into())),
            // An old key or nothing. What browsers look for by themselves is not a visit.
            c if c.contains('.') => Ask::Nothing,
            _ => Ask::Knock(None),
        };
    };
    match (get, rest) {
        (true, "/") => Ask::Page,
        (true, "/news") => Ask::News(value("since").and_then(|v| v.parse().ok()).unwrap_or(0)),
        (false, "/say") if h.method == "POST" => Ask::Say,
        (false, "/give") if h.method == "POST" => Ask::Give,
        (true, r) => r.strip_prefix("/get/").filter(|id| !id.is_empty()).map_or(Ask::Nothing, |id| Ask::Get(id.into(), value("save").is_some())),
        _ => Ask::Nothing,
    }
}
/// There is no such part of a file.
#[derive(Debug, PartialEq, Eq)]
pub struct Beyond;
/// The part of a file a browser wants, both ends included.
pub fn range(asked: Option<&str>, size: u64) -> Result<Option<(u64, u64)>, Beyond> {
    let Some(r) = asked.and_then(|r| r.strip_prefix("bytes=")).filter(|r| !r.contains(',')) else { return Ok(None) };
    let Some((a, b)) = r.split_once('-') else { return Ok(None) };
    let (a, b) = (a.trim(), b.trim());
    let (from, to) = match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(a), Ok(b)) => (a, b.min(size.saturating_sub(1))),
        (Ok(a), Err(_)) if b.is_empty() => (a, size.saturating_sub(1)),
        // The last so many.
        (Err(_), Ok(n)) if a.is_empty() => (size.saturating_sub(n), size.saturating_sub(1)),
        _ => return Ok(None),
    };
    if from >= size || from > to {
        return Err(Beyond);
    }
    Ok(Some((from, to)))
}

/// `%20` and the like.
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).filter(|_| b[i] == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// A name from elsewhere as one that Windows can keep, and that stays in the folder it is put in.
pub fn safe(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    // Letters that turn the direction of the text can hide what kind of file it is.
    let bad =
        |c: char| c.is_control() || "<>:\"|?*".contains(c) || ('\u{202A}'..='\u{202E}').contains(&c) || ('\u{2066}'..='\u{2069}').contains(&c) || matches!(c, '\u{200E}' | '\u{200F}' | '\u{FFFD}');
    let clean: String = last.chars().map(|c| if bad(c) { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches(['.', ' ']);
    let (stem, dot, end) = clean.rsplit_once('.').map_or((clean, "", ""), |(s, e)| (s, ".", e));
    let (stem, dot, end) = if end.chars().count() > 20 { (clean, "", "") } else { (stem, dot, end) };
    let stem: String = stem.chars().take(120).collect();
    let first = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p: &str| first.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    let device = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT");
    match (stem.trim().is_empty(), device) {
        (true, _) => format!("{}{dot}{end}", tr("File")),
        (_, true) => format!("_{stem}{dot}{end}"),
        _ => format!("{stem}{dot}{end}"),
    }
}
/// The name, or one like it that is still free.
pub fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, end) = name.rfind('.').filter(|i| *i > 0).map_or((name, ""), |i| name.split_at(i));
    let mut names = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{stem} ({n}){end}")));
    names.find(|n| !taken(n)).unwrap_or_default()
}

/// The text, if it is nothing but an address.
pub fn link(text: &str) -> Option<&str> {
    let t = text.trim();
    let rest = ["https://", "http://"].iter().find_map(|s| t.get(..s.len()).filter(|h| h.eq_ignore_ascii_case(s)).map(|_| &t[s.len()..]))?;
    (rest.starts_with(|c: char| c.is_alphanumeric() || c == '[') && !t.contains(|c: char| c.is_whitespace() || c.is_control())).then_some(t)
}
const PICTURES: [(&str, &str); 6] = [("png", "image/png"), ("jpg", "image/jpeg"), ("jpeg", "image/jpeg"), ("gif", "image/gif"), ("webp", "image/webp"), ("bmp", "image/bmp")];
fn ending(name: &str) -> String {
    name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}
/// Something every browser and Windows can show.
pub fn picture(name: &str) -> bool {
    let e = ending(name);
    PICTURES.iter().any(|p| p.0 == e)
}
/// What a browser is told a file is. Pages and scripts are not named: nothing of the kind may run at our address.
pub fn mime(name: &str) -> &'static str {
    let e = ending(name);
    if let Some(p) = PICTURES.iter().find(|p| p.0 == e) {
        return p.1;
    }
    match e.as_str() {
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" | "log" | "md" | "csv" => "text/plain; charset=utf-8",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "heic" => "image/heic",
        "apk" => "application/vnd.android.package-archive",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}
/// What kind of device a browser says it runs on.
pub fn device(agent: &str) -> &'static str {
    let names = [("iPhone", "iPhone"), ("iPad", "iPad"), ("Android", "Android"), ("Macintosh", "Mac"), ("Windows", "PC")];
    names.iter().find(|n| agent.contains(n.0)).map_or("", |n| n.1)
}

/// The words of the page, by the names it has for them.
fn words() -> Value {
    json!({
        "title": tr("Wi-Fi sharing"),
        "ready": tr("You are connected"),
        "hint": tr("What you send appears on the computer right away."),
        "photo": tr("Photo"),
        "files": tr("Files"),
        "paste": tr("Paste"),
        "message": tr("Message or link"),
        "send": tr("Send"),
        "copy": tr("Copy"),
        "copied": tr("Copied"),
        "save": tr("Save"),
        "close": tr("Close"),
        "again": tr("Try again"),
        "queued": tr("Waiting its turn"),
        "sending": tr("Sending"),
        "waiting": tr("Waiting for the computer to accept it"),
        "kept": tr("The computer kept it"),
        "refused": tr("The computer refused it"),
        "lost": tr("Interrupted"),
        "failed": tr("That did not work"),
        "folder": tr("Folder"),
        "gone": tr("The computer no longer answers. If sharing was closed, open it again there and scan the new code."),
        "how": tr("Hold your finger on the text field to paste"),
        "units": [tr("KB"), tr("MB"), tr("GB")],
        "comma": crate::i18n::decimal_comma(),
    })
}
/// Text that stands inside a script cannot end it.
fn inside(v: &Value) -> String {
    v.to_string().replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}
fn html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// Two colours of the bar as `#rrggbb`: the accent, and what can be read on it.
pub type Ink = [String; 2];
fn dressed(page: &str, ink: &Ink) -> String {
    page.replace("/*accent*/", &ink[0]).replace("/*on*/", &ink[1]).replace("<!--title-->", &html(tr("Wi-Fi sharing")))
}
/// The page of the talk, with everything it needs in it.
pub fn page(ink: &Ink) -> String {
    let letters = std::str::from_utf8(LETTERS).unwrap_or_default();
    dressed(include_str!("share.html"), ink).replace("/*letters*/", letters).replace("/*words*/{}", &inside(&words()))
}
/// The page that asks for the code.
pub fn gate(ink: &Ink, said: Entry) -> String {
    let (note, bad) = match said {
        Entry::In => (tr("Type the four digits shown on the computer, below the QR code."), ""),
        Entry::Wrong => (tr("That is not the code. Try again."), "bad"),
        Entry::Shut => (tr("Too many wrong codes. Try again in a minute."), "bad"),
    };
    dressed(include_str!("gate.html"), ink).replace("<!--bad-->", bad).replace("<!--note-->", &html(note)).replace("<!--open-->", &html(tr("Open")))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn get(target: &str) -> Head {
        head(&format!("GET {target} HTTP/1.1\r\nHost: x\r\n")).unwrap()
    }
    #[test]
    fn requests_are_read() {
        let h = head("POST /k/give HTTP/1.1\r\nHost: 1.2.3.4\r\nContent-Length: 12\r\nX-Name: Caf%C3%A9%20%26.png\r\nUser-Agent: Mozilla (iPhone; x)\r\nRange: bytes=0-\r\n").unwrap();
        assert_eq!((h.method.as_str(), h.path.as_str(), h.length, h.name.as_str()), ("POST", "/k/give", Some(12), "Café &.png"));
        assert_eq!((h.range.as_deref(), device(&h.agent)), (Some("bytes=0-"), "iPhone"));
        for bad in ["", "GET", "GET / FTP", "GET http://x/ HTTP/1.1", "GET / HTTP/2", "GET / HTTP/1.1\r\nContent-Length: -1"] {
            assert_eq!(head(bad), None, "{bad}");
        }
    }
    #[test]
    fn only_the_key_opens_the_talk() {
        let a = |t: &str| ask(&get(t), "abcdefghij");
        assert_eq!(a("/abcdefghij/"), Ask::Page);
        assert_eq!(a("/abcdefghij/news?since=7"), Ask::News(7));
        assert_eq!(a("/abcdefghij/news?since=x"), Ask::News(0));
        assert_eq!(a("/abcdefghij/get/q2?save=1"), Ask::Get("q2".into(), true));
        assert_eq!(a("/abcdefghij/get/"), Ask::Nothing);
        assert_eq!(a("/abcdefghij/say"), Ask::Nothing);
        assert_eq!(a("/4821"), Ask::Knock(Some("4821".into())));
        assert_eq!(a("/?code=0042"), Ask::Knock(Some("0042".into())));
        for t in ["/", "/oldkeyoldk/", "/oldkeyoldk/news?since=1", "/48213"] {
            assert_eq!(a(t), Ask::Knock(None), "{t}");
        }
        assert_eq!(a("/favicon.ico"), Ask::Nothing);
        assert_eq!(ask(&get("/news"), ""), Ask::Knock(None));
        let post = head("POST /abcdefghij/say HTTP/1.1\r\n").unwrap();
        assert_eq!((ask(&post, "abcdefghij"), ask(&post, "other")), (Ask::Say, Ask::Nothing));
    }
    #[test]
    fn guessing_the_code_takes_too_long() {
        let mut d = Door::new("k".into(), "4821".into());
        for _ in 0..9 {
            assert_eq!(d.knock("0000", 100), Entry::Wrong);
        }
        assert_eq!(d.knock("0000", 100), Entry::Shut);
        assert_eq!(d.knock("4821", 159), Entry::Shut);
        assert_eq!(d.knock("4821", 160), Entry::In);
    }
    #[test]
    fn a_part_of_a_file() {
        let r = |s: &str| range(Some(s), 100);
        assert_eq!(range(None, 100), Ok(None));
        assert_eq!((r("bytes=0-"), r("bytes=10-19"), r("bytes=90-500"), r("bytes=-10")), (Ok(Some((0, 99))), Ok(Some((10, 19))), Ok(Some((90, 99))), Ok(Some((90, 99)))));
        assert_eq!((r("bytes=100-"), r("bytes=5-4"), range(Some("bytes=0-"), 0)), (Err(Beyond), Err(Beyond), Err(Beyond)));
        assert_eq!((r("bytes=0-1,5-6"), r("lines=1-2"), r("bytes=x-y")), (Ok(None), Ok(None), Ok(None)));
    }
    #[test]
    fn names_stay_in_their_folder() {
        for (from, to) in [
            ("photo.jpg", "photo.jpg"),
            (r"..\..\Windows\evil.exe", "evil.exe"),
            ("../a/b.txt", "b.txt"),
            ("a:b?.txt", "a_b_.txt"),
            ("con.txt", "_con.txt"),
            ("COM1", "_COM1"),
            ("COM²", "_COM²"),
            ("nul.tar.gz", "_nul.tar.gz"),
            ("name. . ", "name"),
            ("..", "File"),
            ("", "File"),
            (".gitignore", "File.gitignore"),
            ("exe.\u{202E}gpj", "exe._gpj"),
        ] {
            assert_eq!(safe(from), to, "{from:?}");
        }
        assert!(safe(&format!("{}.pdf", "x".repeat(400))).len() < 130);
        let taken = |n: &str| matches!(n, "a.txt" | "a (2).txt" | "b");
        assert_eq!((free("a.txt", taken), free("b", taken), free("c.txt", taken)), ("a (3).txt".into(), "b (2)".into(), "c.txt".into()));
    }
    #[test]
    fn links_are_only_links() {
        assert_eq!(link(" https://example.com/a?b=c "), Some("https://example.com/a?b=c"));
        assert_eq!(link("HTTP://example.com"), Some("HTTP://example.com"));
        for t in ["see https://example.com", "https://a b", "javascript:alert(1)", "https://", "ftp://x", "é", "http:/x"] {
            assert_eq!(link(t), None, "{t}");
        }
    }
    #[test]
    fn a_page_hears_only_what_is_new() {
        let mut t = Talk::default();
        let say = |text: &str, id: &str| Message { id: id.into(), ..Message::words(true, text).unwrap() };
        t.add(say("one", "a"));
        t.add(say("https://example.com", "b"));
        t.add(Message { id: "c".into(), stage: Stage::Waiting, path: r"C:\Secret\x.zip".into(), ..Message::file(false, "x.zip", "", 9) });
        let clock = |m: i64| m.to_string();
        let news = |t: &Talk, since| {
            let v: Value = serde_json::from_str(&t.news(since, &clock)).unwrap();
            (v["seq"].as_u64().unwrap(), v["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap().to_string()).collect::<Vec<_>>().join(""))
        };
        assert_eq!(news(&t, 0), (3, "abc".into()));
        assert_eq!(news(&t, 2), (3, "c".into()));
        t.change("a", |m| m.stage = Stage::Lost);
        assert_eq!((news(&t, 3), news(&t, 4), news(&t, 90)), ((4, "a".into()), (4, String::new()), (4, "abc".into())));
        t.quietly("a", |m| m.done = 5);
        assert_eq!(news(&t, 4).1, "");
        assert!(!t.news(0, &clock).contains("Secret"), "nobody learns where files are");
        assert!(Message::words(true, "  ").is_none() && Message::words(true, &"x".repeat(LONGEST + 1)).is_none());
    }
    #[test]
    fn pages_carry_their_words() {
        let ink = || ["#112233".to_string(), "#ffffff".to_string()];
        let p = page(&ink());
        assert!(p.contains("#112233") && p.contains("You are connected") && !p.contains("/*words*/") && !p.contains("<!--title-->"));
        // Everything the script asks for is there.
        let w = words();
        for k in p.split("T.").skip(1).map(|s| s.split(|c: char| !c.is_ascii_alphabetic()).next().unwrap()) {
            assert!(!w[k].is_null(), "{k}");
        }
        for k in p.split("data-t=\"").skip(1).map(|s| s.split('"').next().unwrap()) {
            assert!(!w[k].is_null(), "{k}");
        }
        assert!(gate(&ink(), Entry::Wrong).contains("bad") && !gate(&ink(), Entry::In).contains("<!--"));
        assert_eq!(inside(&json!("</script>\u{2028}")), "\"\\u003c/script>\\u2028\"");
        assert!(!p.contains("http://") && !p.contains("https://"), "it works without the internet");
    }
}

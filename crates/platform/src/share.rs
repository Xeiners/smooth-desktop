//! A small web server for the phones around: a page to talk with this computer and to pass files both ways, straight through the
//! router. It exists only while a talk is open, listens on nothing but the address of that network, and sleeps between requests.
use crate::crypt::{digits, letters};
use crate::lan::Place;
use crate::util::now;
use crate::Post;
use smooth_core::share::{self, Ask, Door, Entry, Head, Ink, Kind, Message, Stage, Talk};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL};

/// Without a port in the address when the usual one is free.
const PORTS: [u16; 3] = [80, 8080, 0];
const MOST: usize = 64;
const PIECE: usize = 256 * 1024;
/// How long a page waits for news before it asks again.
const POLL: Duration = Duration::from_secs(20);
/// Between two of its questions, a page is still there.
const BLINK: Duration = Duration::from_secs(6);
/// The talk ends when nobody has it open for so long, or when it is open and nothing is said.
const ALONE: Duration = Duration::from_secs(10 * 60);
const SILENT: Duration = Duration::from_secs(2 * 3600);
const STEP: Duration = Duration::from_millis(200);
/// Files on their way have this name, and are not to be seen.
const PART: &str = ".smooth-share-";

/// Writes files and folders as one ZIP. It is told about every step, and stops when that says so.
pub type Pack = fn(&[PathBuf], &mut dyn Write, &mut dyn FnMut(u64) -> bool) -> io::Result<()>;

pub struct Setup {
    pub place: Place,
    pub ink: Ink,
    pub pack: Pack,
    /// Where files go that may stay.
    pub keep: PathBuf,
    /// A folder of our own, for pictures as long as they are only looked at.
    pub own: PathBuf,
    /// Minutes since midnight in words.
    pub clock: Box<dyn Fn(i64) -> String + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Something was said, moved on, or a phone came or went.
    Moved,
    /// A phone sent this.
    Came(String),
    Closed(Why),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Nobody was there any more.
    Idle,
    /// This computer has left the network.
    Moved,
}

/// What there is to see of a talk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub messages: Vec<Message>,
    /// The phones that have the page open.
    pub phones: Vec<&'static str>,
}

struct Phone {
    name: &'static str,
    /// Questions it waits for an answer to.
    asks: usize,
    seen: Instant,
}
struct Inner {
    setup: Setup,
    talk: Mutex<Talk>,
    /// Something is new, or it is over.
    fresh: Condvar,
    door: Mutex<Door>,
    key: String,
    open: AtomicBool,
    guests: AtomicUsize,
    phones: Mutex<HashMap<IpAddr, Phone>>,
    /// When something was last said or moved.
    last: Mutex<Instant>,
    /// Files that may stay before they are here.
    early: Mutex<Vec<String>>,
    tell: Post<News>,
}

/// An open talk. It ends when this is dropped.
pub struct Sharing {
    me: Arc<Inner>,
    at: SocketAddr,
    code: String,
}

impl Sharing {
    pub fn open(setup: Setup, tell: Post<News>) -> io::Result<Sharing> {
        let ip = setup.place.ip;
        let mut listener = Err(io::Error::from(io::ErrorKind::AddrInUse));
        for port in PORTS {
            listener = TcpListener::bind((ip, port));
            if listener.is_ok() {
                break;
            }
        }
        Self::on(listener?, setup, tell)
    }
    fn on(listener: TcpListener, setup: Setup, tell: Post<News>) -> io::Result<Sharing> {
        let at = listener.local_addr()?;
        sweep(&setup.keep);
        let _ = std::fs::remove_dir_all(&setup.own);
        let (key, code) = (letters(share::KEY, share::LETTERS), digits());
        let me = Arc::new(Inner {
            setup,
            talk: Default::default(),
            fresh: Condvar::new(),
            door: Mutex::new(Door::new(key.clone(), code.clone())),
            key,
            open: AtomicBool::new(true),
            guests: AtomicUsize::new(0),
            phones: Default::default(),
            last: Mutex::new(Instant::now()),
            early: Default::default(),
            tell,
        });
        let (a, b) = (me.clone(), me.clone());
        spawn("share", move || a.listen(listener))?;
        spawn("share watch", move || b.watch(at))?;
        Ok(Sharing { me, at, code })
    }
    fn host(&self) -> String {
        if self.at.port() == 80 {
            self.at.ip().to_string()
        } else {
            self.at.to_string()
        }
    }
    /// What the QR code says.
    pub fn address(&self) -> String {
        format!("http://{}/{}/", self.host(), self.me.key)
    }
    /// Short enough to be typed.
    pub fn typed(&self) -> String {
        format!("{}/{}", self.host(), self.code)
    }
    pub fn look(&self) -> Look {
        let messages = lock(&self.me.talk).all.clone();
        let mut phones: Vec<_> = lock(&self.me.phones).values().filter(|p| p.here()).map(|p| p.name).collect();
        phones.sort_unstable();
        Look { messages, phones }
    }
    /// `false` when it is too long, or nothing.
    pub fn say(&self, text: &str) -> bool {
        Message::words(true, text).map(|m| self.me.add(m)).is_some()
    }
    /// Offer files and folders. They stay where they are until a phone fetches them.
    pub fn give(&self, paths: &[String]) {
        for p in paths {
            let Ok(about) = std::fs::metadata(p) else { continue };
            let name = Path::new(p).file_name().map_or_else(|| p.trim_end_matches(['\\', ':']).to_string(), |n| n.to_string_lossy().into_owned());
            let m = Message::file(true, &name, p, about.len());
            self.me.add(if about.is_dir() { Message { folder: true, kind: Kind::File, size: 0, ..m } } else { m });
        }
    }
    /// Let something from a phone stay, or not. Says where it is now.
    pub fn decide(&self, id: &str, keep: bool) -> io::Result<Option<PathBuf>> {
        self.me.decide(id, keep)
    }
    pub fn close(&self) {
        self.me.close(self.at);
    }
    pub fn is_open(&self) -> bool {
        self.me.is_open()
    }
}
impl Drop for Sharing {
    fn drop(&mut self) {
        self.close();
        let undecided: Vec<_> = lock(&self.me.talk).all.iter().filter(|m| m.stage == Stage::Waiting).map(|m| m.path.clone()).collect();
        for p in undecided {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// A thread that panicked must not take the others with it.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> io::Result<()> {
    std::thread::Builder::new().name(name.into()).stack_size(256 * 1024).spawn(f).map(drop)
}
/// What an earlier run left behind when it was ended in the middle of something.
fn sweep(dir: &Path) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with(PART)) {
        let _ = std::fs::remove_file(f.path());
    }
}
fn attributes(p: &Path, hidden: bool) {
    unsafe {
        let _ = SetFileAttributesW(&HSTRING::from(p), if hidden { FILE_ATTRIBUTE_HIDDEN } else { FILE_ATTRIBUTE_NORMAL });
    }
}
/// Windows asks before it starts a program that came from elsewhere.
fn mark(p: &Path) {
    let mut stream = p.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    let _ = std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

impl Phone {
    fn here(&self) -> bool {
        self.asks > 0 || self.seen.elapsed() < BLINK
    }
}

/// The rest of a request, after its head.
struct Body<'a> {
    first: &'a [u8],
    from: &'a TcpStream,
    left: u64,
}
impl Read for Body<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let most = b.len().min(self.left.min(usize::MAX as u64) as usize);
        if most == 0 {
            // Windows would wait for more, even with no room for it.
            return Ok(0);
        }
        let n = if self.first.is_empty() { self.from.read(&mut b[..most])? } else { (&self.first[..self.first.len().min(most)]).read(&mut b[..most])? };
        self.first = &self.first[n.min(self.first.len())..];
        self.left -= n as u64;
        Ok(n)
    }
}
/// The body of an answer whose length nobody knows yet.
struct Chunks<'a>(&'a TcpStream);
impl Write for Chunks<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if !b.is_empty() {
            self.0.write_all(format!("{:x}\r\n", b.len()).as_bytes())?;
            self.0.write_all(b)?;
            self.0.write_all(b"\r\n")?;
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn answer(s: &TcpStream, status: &str, more: &str, body: &[u8]) -> io::Result<()> {
    let mut s = s;
    let head =
        format!("HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n{more}Content-Length: {}\r\n\r\n", body.len());
    s.write_all(&[head.as_bytes(), body].concat())
}
fn page(s: &TcpStream, html: String) -> io::Result<()> {
    // Nothing but what is in the page itself, and nobody else may show it.
    const RULES: &str = "Content-Security-Policy: default-src 'none'; img-src 'self' data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\n";
    answer(s, "200 OK", &format!("Content-Type: text/html; charset=utf-8\r\n{RULES}"), html.as_bytes())
}
fn json(s: &TcpStream, status: &str, body: &str) -> io::Result<()> {
    answer(s, status, "Content-Type: application/json\r\n", body.as_bytes())
}
fn missing(s: &TcpStream) -> io::Result<()> {
    answer(s, "404 Not Found", "", b"")
}

impl Inner {
    fn is_open(&self) -> bool {
        self.open.load(SeqCst)
    }
    fn touch(&self) {
        *lock(&self.last) = Instant::now();
    }
    fn add(&self, mut m: Message) {
        if m.id.is_empty() {
            m.id = letters(12, share::LETTERS);
        }
        m.at = crate::util::local_now().rem_euclid(86_400) / 60;
        self.touch();
        lock(&self.talk).add(m);
        self.fresh.notify_all();
        (self.tell)(News::Moved);
    }
    fn change(&self, id: &str, f: impl FnOnce(&mut Message)) {
        lock(&self.talk).change(id, f);
        self.fresh.notify_all();
        (self.tell)(News::Moved);
    }
    fn close(&self, at: SocketAddr) {
        if self.open.swap(false, SeqCst) {
            self.fresh.notify_all();
            // The thread that waits for guests gets one last.
            let _ = TcpStream::connect_timeout(&at, Duration::from_millis(500));
        }
    }

    fn listen(self: Arc<Self>, listener: TcpListener) {
        for s in listener.incoming() {
            if !self.is_open() {
                return;
            }
            let Ok(s) = s else {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            let far = |ip: Ipv4Addr| !(ip.is_private() || ip.is_loopback() || ip.is_link_local());
            let stranger = self.setup.place.ip.is_private() && s.peer_addr().is_ok_and(|p| matches!(p.ip(), IpAddr::V4(ip) if far(ip)));
            if stranger || self.guests.load(SeqCst) >= MOST {
                continue;
            }
            self.guests.fetch_add(1, SeqCst);
            let me = self.clone();
            let started = spawn("share guest", move || {
                // However it ends, there is room for another one.
                struct Leaving(Arc<Inner>);
                impl Drop for Leaving {
                    fn drop(&mut self) {
                        self.0.guests.fetch_sub(1, SeqCst);
                    }
                }
                let me = Leaving(me);
                let _ = me.0.guest(&s);
                let _ = s.shutdown(Shutdown::Write);
            });
            if started.is_err() {
                self.guests.fetch_sub(1, SeqCst);
            }
        }
    }
    /// Ends the talk when it is time, and notices phones that leave.
    fn watch(self: Arc<Self>, at: SocketAddr) {
        let mut there = 0;
        while self.is_open() {
            let wait = if there > 0 { 5 } else { 30 };
            let guard = lock(&self.talk);
            drop(self.fresh.wait_timeout(guard, Duration::from_secs(wait)));
            if !self.is_open() {
                return;
            }
            let here = lock(&self.phones).values().filter(|p| p.here()).count();
            if here != there {
                there = here;
                (self.tell)(News::Moved);
            }
            let quiet = lock(&self.last).elapsed();
            let left = lock(&self.phones).values().map(|p| p.seen.elapsed()).min().unwrap_or(quiet).min(quiet);
            let why = if here == 0 && left > ALONE || quiet > SILENT {
                Why::Idle
            } else if !crate::lan::has(self.setup.place.ip) {
                Why::Moved
            } else {
                continue;
            };
            // Nothing is to be reachable that nobody is told about.
            self.close(at);
            return (self.tell)(News::Closed(why));
        }
    }

    fn guest(&self, s: &TcpStream) -> io::Result<()> {
        s.set_read_timeout(Some(POLL))?;
        s.set_write_timeout(Some(Duration::from_secs(30)))?;
        s.set_nodelay(true)?;
        let (mut b, mut n) = (vec![0u8; share::HEAD], 0);
        let end = loop {
            let got = { s }.read(&mut b[n..])?;
            // A browser that insists on encryption: it is quicker to try without when nobody answers.
            if got == 0 || b[0] == 0x16 {
                return Ok(());
            }
            let from = n.saturating_sub(3);
            n += got;
            if let Some(i) = b[from..n].windows(4).position(|w| w == b"\r\n\r\n") {
                break from + i;
            }
            if n == b.len() {
                return answer(s, "431 Request Header Fields Too Large", "", b"");
            }
        };
        let Some(h) = std::str::from_utf8(&b[..end]).ok().and_then(share::head) else {
            return answer(s, "400 Bad Request", "", b"");
        };
        let body = Body { first: &b[end + 4..n], from: s, left: h.length.unwrap_or(0) };
        match share::ask(&h, &self.key) {
            Ask::Page => page(s, share::page(&self.setup.ink)),
            Ask::News(since) => self.news(s, &h, since),
            Ask::Get(id, save) => self.get(s, &h, &id, save),
            Ask::Say => self.say(s, body),
            Ask::Give => self.take(s, &h, body),
            Ask::Knock(None) => page(s, share::gate(&self.setup.ink, Entry::In)),
            Ask::Knock(Some(code)) => match lock(&self.door).knock(&code, now()) {
                Entry::In => answer(s, "303 See Other", &format!("Location: /{}/\r\n", self.key), b""),
                no => page(s, share::gate(&self.setup.ink, no)),
            },
            Ask::Nothing => missing(s),
        }
    }

    fn news(&self, s: &TcpStream, h: &Head, since: u64) -> io::Result<()> {
        let who = s.peer_addr()?.ip();
        let fresh = {
            let mut all = lock(&self.phones);
            let p = all.entry(who).or_insert(Phone { name: "", asks: 0, seen: Instant::now() - BLINK });
            let fresh = !p.here();
            (p.name, p.asks) = (share::device(&h.agent), p.asks + 1);
            fresh
        };
        if fresh {
            self.touch();
            self.fresh.notify_all();
            (self.tell)(News::Moved);
        }
        let talk = lock(&self.talk);
        let (talk, _) = self.fresh.wait_timeout_while(talk, POLL, |t| t.seq == since && self.is_open()).unwrap_or_else(|e| e.into_inner());
        let text = talk.news(since, &self.setup.clock);
        drop(talk);
        if let Some(p) = lock(&self.phones).get_mut(&who) {
            (p.asks, p.seen) = (p.asks - 1, Instant::now());
        }
        if !self.is_open() {
            return missing(s);
        }
        json(s, "200 OK", &text)
    }

    fn say(&self, s: &TcpStream, mut body: Body) -> io::Result<()> {
        if body.left > share::LONGEST as u64 {
            // Heard out first, or the browser never gets to the answer.
            io::copy(&mut body.take(1 << 20), &mut io::sink())?;
            return json(s, "413 Content Too Large", "{}");
        }
        let mut b = vec![];
        body.read_to_end(&mut b)?;
        let Some(mut m) = Message::words(false, &String::from_utf8_lossy(&b)) else { return json(s, "400 Bad Request", "{}") };
        m.id = letters(12, share::LETTERS);
        let id = m.id.clone();
        self.add(m);
        (self.tell)(News::Came(id));
        json(s, "200 OK", "{}")
    }

    /// A file from a phone. A picture is there at once; anything else waits until somebody here says that it may stay.
    fn take(&self, s: &TcpStream, h: &Head, body: Body) -> io::Result<()> {
        let name = share::safe(&h.name);
        // The page chose it, to find its own file in the talk again.
        let id = Some(h.id.clone()).filter(|i| i.len() == 12 && i.bytes().all(|b| share::LETTERS.contains(&b)) && lock(&self.talk).get(i).is_none());
        let (Some(size), Some(id)) = (h.length, id) else { return json(s, "400 Bad Request", "{}") };
        let mut m = Message::file(false, &name, "", size);
        let picture = m.kind == Kind::Picture;
        let path = if picture { self.setup.own.join(&id).join(&name) } else { self.setup.keep.join(format!("{PART}{id}")) };
        (m.id, m.stage, m.path) = (id.clone(), Stage::Coming, path.to_string_lossy().into_owned());
        self.add(m);
        let ended = self.write(&id, &path, body, size, picture);
        let refused = lock(&self.talk).get(&id).is_some_and(|m| m.stage == Stage::Refused);
        if ended.is_err() || refused {
            let _ = std::fs::remove_file(&path);
            if !refused {
                self.change(&id, |m| m.stage = Stage::Lost);
            }
            return json(s, if refused { "403 Forbidden" } else { "507 Insufficient Storage" }, "{}");
        }
        self.change(&id, |m| m.stage = if picture { Stage::Here } else { Stage::Waiting });
        let early = lock(&self.early).contains(&id);
        if early {
            let _ = self.decide(&id, true);
        }
        (self.tell)(News::Came(id));
        json(s, "200 OK", "{}")
    }
    fn write(&self, id: &str, path: &Path, mut body: Body, size: u64, picture: bool) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let hidden = if picture { 0 } else { FILE_ATTRIBUTE_HIDDEN.0 };
        let mut f = File::options().write(true).create_new(true).attributes(hidden).open(path)?;
        let (mut b, mut done, mut told) = (vec![0; PIECE], 0u64, Instant::now());
        while done < size {
            let n = body.read(&mut b)?;
            if n == 0 || !self.is_open() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            f.write_all(&b[..n])?;
            done += n as u64;
            if told.elapsed() > STEP {
                told = Instant::now();
                if !self.step(id, done) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
        }
        self.step(id, size);
        Ok(())
    }
    /// So much has been moved; `false` when it is no longer wanted.
    fn step(&self, id: &str, done: u64) -> bool {
        self.touch();
        let mut talk = lock(&self.talk);
        talk.quietly(id, |m| m.done = done);
        let wanted = talk.get(id).is_some_and(|m| m.stage != Stage::Refused);
        drop(talk);
        (self.tell)(News::Moved);
        wanted
    }

    fn decide(&self, id: &str, keep: bool) -> io::Result<Option<PathBuf>> {
        let Some(m) = lock(&self.talk).get(id).cloned() else { return Ok(None) };
        let from = PathBuf::from(&m.path);
        match (m.stage, keep) {
            _ if m.ours || m.path.is_empty() => return Ok(None),
            (Stage::Coming, true) => {
                lock(&self.early).push(id.into());
                return Ok(None);
            }
            (Stage::Coming | Stage::Waiting, false) => {
                self.change(id, |m| m.stage = Stage::Refused);
                if m.stage == Stage::Waiting {
                    let _ = std::fs::remove_file(from);
                }
                return Ok(None);
            }
            (Stage::Waiting, true) | (Stage::Here, true) => {}
            _ => return Ok(None),
        }
        std::fs::create_dir_all(&self.setup.keep)?;
        let to = self.setup.keep.join(share::free(&m.text, |n| self.setup.keep.join(n).exists()));
        if m.stage == Stage::Here {
            // It is still being looked at.
            std::fs::copy(&from, &to)?;
        } else {
            std::fs::rename(&from, &to)?;
            attributes(&to, false);
        }
        mark(&to);
        self.change(id, |x| (x.stage, x.path) = (Stage::Kept, to.to_string_lossy().into_owned()));
        Ok(Some(to))
    }

    fn get(&self, mut s: &TcpStream, h: &Head, id: &str, save: bool) -> io::Result<()> {
        let there = |m: &Message| !m.path.is_empty() && (m.ours || matches!(m.kind, Kind::Picture)) && !matches!(m.stage, Stage::Coming | Stage::Refused | Stage::Lost);
        let Some(m) = lock(&self.talk).get(id).filter(|m| there(m)).cloned() else { return missing(s) };
        self.touch();
        let name = if m.folder { format!("{}.zip", m.text) } else { m.text.clone() };
        // Only pictures are shown at our address, everything else is kept.
        let show = m.kind == Kind::Picture && !save;
        let how = if show { "inline" } else { "attachment" };
        let kind = share::mime(&name);
        let about = format!("Connection: close\r\nCache-Control: private, no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; sandbox\r\nContent-Type: {kind}\r\nContent-Disposition: {how}; filename*=UTF-8''{}\r\n", share::encode(&name));
        if m.folder {
            s.write_all(format!("HTTP/1.1 200 OK\r\n{about}Transfer-Encoding: chunked\r\n\r\n").as_bytes())?;
            if h.method == "HEAD" {
                return Ok(());
            }
            let mut told = Instant::now();
            let mut out = BufWriter::with_capacity(PIECE, Chunks(s));
            (self.setup.pack)(&[PathBuf::from(&m.path)], &mut out, &mut |_| {
                if told.elapsed() > STEP {
                    told = Instant::now();
                    self.touch();
                }
                self.is_open()
            })?;
            out.flush()?;
            drop(out);
            s.write_all(b"0\r\n\r\n")?;
            // How large it was is not known, only that it is over.
            self.step(id, u64::MAX);
            return Ok(());
        }
        let Ok(mut f) = File::options().read(true).share_mode(7).open(&m.path) else { return missing(s) };
        let size = f.metadata()?.len();
        let (status, from, to) = match share::range(h.range.as_deref(), size) {
            Err(share::Beyond) => return answer(s, "416 Range Not Satisfiable", &format!("Content-Range: bytes */{size}\r\n"), b""),
            Ok(None) => ("200 OK".to_string(), 0, size),
            Ok(Some((a, b))) => (format!("206 Partial Content\r\nContent-Range: bytes {a}-{b}/{size}"), a, b + 1),
        };
        s.write_all(format!("HTTP/1.1 {status}\r\n{about}Accept-Ranges: bytes\r\nContent-Length: {}\r\n\r\n", to - from).as_bytes())?;
        if h.method == "HEAD" {
            return Ok(());
        }
        f.seek(SeekFrom::Start(from))?;
        let (mut b, mut at, mut told) = (vec![0; PIECE.min((to - from) as usize + 1)], from, Instant::now());
        while at < to {
            let most = b.len().min((to - at) as usize);
            let n = f.read(&mut b[..most])?;
            if n == 0 || !self.is_open() {
                // Cut off, so that nobody takes the half for the whole.
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            s.write_all(&b[..n])?;
            at += n as u64;
            if !show && m.ours && told.elapsed() > STEP {
                told = Instant::now();
                self.step(id, at);
            }
        }
        if !show && m.ours {
            self.step(id, at);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    struct Room {
        s: Sharing,
        news: Mutex<Receiver<News>>,
        dir: PathBuf,
    }
    impl Drop for Room {
        fn drop(&mut self) {
            self.s.close();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    /// Only for this computer: Windows would ask the user about anything else.
    fn room(name: &str) -> Room {
        room_in(name, Ipv4Addr::LOCALHOST)
    }
    fn room_in(name: &str, ip: Ipv4Addr) -> Room {
        let dir = std::env::temp_dir().join(format!("smooth-share-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("keep")).unwrap();
        let pack: Pack = |paths, out, go| {
            assert!(go(1));
            out.write_all(format!("ZIP of {}", paths[0].file_name().unwrap().display()).as_bytes())
        };
        let setup = Setup {
            place: Place { ip, wireless: false },
            ink: ["#000000".into(), "#ffffff".into()],
            pack,
            keep: dir.join("keep"),
            own: dir.join("own"),
            clock: Box::new(|m| format!("{}:{:02}", m / 60, m % 60)),
        };
        let (tx, news) = channel();
        let tx = Mutex::new(tx);
        let s = Sharing::on(TcpListener::bind("127.0.0.1:0").unwrap(), setup, Arc::new(move |n| drop(tx.lock().unwrap().send(n)))).unwrap();
        Room { s, news: Mutex::new(news), dir }
    }
    impl Room {
        fn ask(&self, head: &str, body: &[u8]) -> (String, Vec<u8>) {
            let mut c = TcpStream::connect(self.s.at).unwrap();
            let head = head.replace("KEY", &self.s.me.key);
            c.write_all(
                format!("{head} HTTP/1.1\r\nHost: x\r\nUser-Agent: Mozilla (Linux; Android 16)\r\nContent-Length: {}\r\n\r\n", body.len())
                    .replacen(" HTTP/1.1\r\nHost", "\r\nHost", if head.contains(" HTTP/1.1") { 1 } else { 0 })
                    .as_bytes(),
            )
            .unwrap();
            c.write_all(body).unwrap();
            let mut out = vec![];
            c.read_to_end(&mut out).unwrap();
            let i = out.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            (String::from_utf8(out[..i].to_vec()).unwrap(), out[i + 4..].to_vec())
        }
        fn get(&self, path: &str) -> (String, String) {
            let (h, b) = self.ask(&format!("GET {path}"), b"");
            (h, String::from_utf8_lossy(&b).into_owned())
        }
        fn give(&self, name: &str, id: &str, body: &[u8]) -> String {
            self.ask(&format!("POST /KEY/give HTTP/1.1\r\nX-Name: {}\r\nX-Id: {id}", share::encode(name)), body).0
        }
        fn came(&self) -> Message {
            loop {
                if let News::Came(id) = lock(&self.news).recv_timeout(Duration::from_secs(5)).unwrap() {
                    return self.s.look().messages.into_iter().find(|m| m.id == id).unwrap();
                }
            }
        }
    }

    #[test]
    fn a_phone_gets_in_with_the_key_or_the_code_only() {
        let r = room("door");
        assert!(r.s.address().ends_with(&format!("/{}/", r.s.me.key)));
        let (h, b) = r.get("/KEY/");
        assert!(h.starts_with("HTTP/1.1 200") && h.contains("Content-Security-Policy") && b.contains("id=\"talk\""));
        let (h, b) = r.get("/");
        assert!(h.starts_with("HTTP/1.1 200") && b.contains("name=\"code\"") && !b.contains(&r.s.me.key));
        let (h, _) = r.get(&format!("/{}", r.s.typed().rsplit('/').next().unwrap()));
        assert!(h.starts_with("HTTP/1.1 303") && h.contains(&format!("Location: /{}/", r.s.me.key)));
        assert!(!r.get("/zzzzzzzzzz/news?since=0").1.contains("\"items\""));
        assert!(r.get("/KEY/get/nothing").0.starts_with("HTTP/1.1 404"));
        // What is not HTTP at all.
        for b in [&b"\x16\x03\x01"[..], b"nonsense\r\n\r\n", &[b'a'; share::HEAD]] {
            let mut c = TcpStream::connect(r.s.at).unwrap();
            c.write_all(b).unwrap();
            let mut out = vec![];
            let _ = c.read_to_end(&mut out);
            assert!(out.is_empty() || out.starts_with(b"HTTP/1.1 4"));
        }
    }
    #[test]
    fn words_go_both_ways_at_once() {
        let r = room("words");
        assert!(r.s.say("  hello <b> ") && !r.s.say("  "));
        let (_, b) = r.get("/KEY/news?since=0");
        assert!(b.contains(r#""seq":1"#) && b.contains(r#""text":"hello <b>""#) && b.contains(r#""ours":true"#), "{b}");
        assert_eq!(r.s.look().phones, ["Android"]);
        // A page that waits hears it the moment it is said.
        std::thread::scope(|all| {
            let waits = all.spawn(|| {
                let t = Instant::now();
                (r.get("/KEY/news?since=1").1, t.elapsed())
            });
            std::thread::sleep(Duration::from_millis(150));
            r.s.say("https://example.com");
            let (b, took) = waits.join().unwrap();
            assert!(b.contains(r#""kind":"link""#) && !b.contains("hello") && took < Duration::from_secs(3), "{b} {took:?}");
        });
        assert!(r.ask("POST /KEY/say", "Grüße".as_bytes()).0.starts_with("HTTP/1.1 200"));
        let m = r.came();
        assert_eq!((m.text.as_str(), m.ours, m.kind), ("Grüße", false, Kind::Text));
        assert!(r.ask("POST /KEY/say", &vec![b'x'; share::LONGEST + 1]).0.starts_with("HTTP/1.1 413"));
    }
    #[test]
    fn a_file_from_a_phone_waits_to_be_accepted() {
        let r = room("files");
        let body: Vec<u8> = (0..700_000u32).map(|i| ((i * 31) >> 3) as u8).collect();
        assert!(r.give(r"..\..\report.pdf", "aaaaaaaaaaaa", &body).starts_with("HTTP/1.1 200"));
        let m = r.came();
        assert_eq!((m.text.as_str(), m.stage, m.size, m.part()), ("report.pdf", Stage::Waiting, 700_000, None));
        let keep = r.dir.join("keep");
        let names = || {
            let mut v: Vec<_> = std::fs::read_dir(&keep).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
            v.sort();
            v
        };
        assert_eq!(names(), [format!("{PART}aaaaaaaaaaaa")]);
        assert!(r.get("/KEY/get/aaaaaaaaaaaa?save=1").0.starts_with("HTTP/1.1 404"), "nobody else gets it");
        std::fs::write(keep.join("report.pdf"), "mine").unwrap();
        let to = r.s.decide(&m.id, true).unwrap().unwrap();
        assert_eq!((names(), to.file_name().unwrap().to_str().unwrap()), (vec!["report (2).pdf".to_string(), "report.pdf".to_string()], "report (2).pdf"));
        assert!(std::fs::read(&to).unwrap() == body);
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", to.display())).unwrap().contains("ZoneId=3"));
        assert!(!r.s.decide(&m.id, false).unwrap().is_some() && to.exists(), "decided is decided");
        // One that may not stay, and one that cannot be told from another.
        r.give("virus.exe", "bbbbbbbbbbbb", b"MZ");
        let m = r.came();
        r.s.decide(&m.id, false).unwrap();
        assert_eq!(names().len(), 2);
        assert!(r.get("/KEY/news?since=0").1.contains("refused"));
        for id in ["bbbbbbbbbbbb", "short", r"..\..\..\..\x"] {
            assert!(r.give("x", id, b"x").starts_with("HTTP/1.1 400"));
        }
    }
    #[test]
    fn a_file_can_be_accepted_or_refused_on_its_way() {
        let r = room("way");
        let start = |id: &str| {
            let mut c = TcpStream::connect(r.s.at).unwrap();
            c.write_all(format!("POST /{}/give HTTP/1.1\r\nX-Name: big.zip\r\nX-Id: {id}\r\nContent-Length: 10\r\n\r\nhello", r.s.me.key).as_bytes()).unwrap();
            while !r.s.look().messages.iter().any(|m| m.id == id) {
                std::thread::sleep(Duration::from_millis(5));
            }
            c
        };
        let mut c = start("aaaaaaaaaaaa");
        assert_eq!(r.s.look().messages[0].part(), Some(0.0));
        assert_eq!(r.s.decide("aaaaaaaaaaaa", true).unwrap(), None);
        c.write_all(b"world").unwrap();
        assert_eq!(r.came().stage, Stage::Kept);
        assert_eq!(std::fs::read(r.dir.join("keep").join("big.zip")).unwrap(), b"helloworld");
        // Somebody hangs up in the middle.
        drop(start("bbbbbbbbbbbb"));
        let gone = || std::fs::read_dir(r.dir.join("keep")).unwrap().count() == 1;
        let until = |f: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until(&|| r.s.look().messages[1].stage == Stage::Lost && gone());
        let mut c = start("cccccccccccc");
        r.s.decide("cccccccccccc", false).unwrap();
        c.write_all(b"world").unwrap();
        until(&gone);
        assert_eq!(r.s.look().messages[2].stage, Stage::Refused);
    }
    #[test]
    fn files_of_this_computer_can_be_fetched_whole_or_in_parts() {
        let r = room("fetch");
        let path = r.dir.join("Été 1.txt");
        std::fs::write(&path, "0123456789").unwrap();
        let folder = r.dir.join("Trip");
        std::fs::create_dir(&folder).unwrap();
        r.s.give(&[path.to_string_lossy().into(), folder.to_string_lossy().into(), r"C:\no\such file".into()]);
        let m = r.s.look().messages;
        assert_eq!((m.len(), m[0].kind, m[1].folder), (2, Kind::File, true));
        let (h, b) = r.get(&format!("/KEY/get/{}?save=1", m[0].id));
        assert!(h.contains("attachment; filename*=UTF-8''%C3%89t%C3%A9%201.txt") && b == "0123456789", "{h}");
        assert_eq!(r.s.look().messages[0].done, 10);
        let (h, b) = r.ask(&format!("GET /KEY/get/{} HTTP/1.1\r\nRange: bytes=3-5", m[0].id), b"");
        assert!(h.starts_with("HTTP/1.1 206") && h.contains("bytes 3-5/10") && b == b"345", "{h}");
        assert!(r.ask(&format!("GET /KEY/get/{} HTTP/1.1\r\nRange: bytes=30-", m[0].id), b"").0.starts_with("HTTP/1.1 416"));
        let (h, b) = r.get(&format!("/KEY/get/{}?save=1", m[1].id));
        assert!(h.contains("Trip.zip") && b == "b\r\nZIP of Trip\r\n0\r\n\r\n", "{h} {b:?}");
        std::fs::remove_file(&path).unwrap();
        assert!(r.get(&format!("/KEY/get/{}", m[0].id)).0.starts_with("HTTP/1.1 404"));
    }
    #[test]
    fn pictures_show_at_once_and_stay_when_asked() {
        let r = room("pictures");
        assert!(r.give("Beach.PNG", "pppppppppppp", b"\x89PNG").starts_with("HTTP/1.1 200"));
        let m = r.came();
        assert_eq!((m.kind, m.stage), (Kind::Picture, Stage::Here));
        let (h, _) = r.get("/KEY/get/pppppppppppp");
        assert!(h.contains("Content-Type: image/png") && h.contains("inline"), "{h}");
        let to = r.s.decide(&m.id, true).unwrap().unwrap();
        assert!(to.ends_with("Beach.PNG") && std::fs::read(to).unwrap() == b"\x89PNG");
        assert_eq!(r.s.look().messages[0].stage, Stage::Kept);
        // A page or a script never runs at our address.
        for n in ["a.html", "a.svg", "a.js"] {
            assert_eq!(share::mime(n), "application/octet-stream");
        }
    }
    #[test]
    fn it_ends_when_it_is_closed() {
        let r = room("end");
        r.give("a.zip", "aaaaaaaaaaaa", b"x");
        let at = r.s.at;
        std::thread::scope(|all| {
            let waits = all.spawn(|| r.get("/KEY/news?since=99"));
            std::thread::sleep(Duration::from_millis(50));
            drop(waits.join());
            let waits = all.spawn(|| r.get(&format!("/KEY/news?since={}", lock(&r.s.me.talk).seq)));
            std::thread::sleep(Duration::from_millis(150));
            r.s.close();
            assert!(waits.join().unwrap().0.starts_with("HTTP/1.1 404"));
        });
        let t = Instant::now();
        while Arc::strong_count(&r.s.me) > 1 {
            assert!(t.elapsed() < Duration::from_secs(3), "its threads are gone");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(TcpStream::connect_timeout(&at, Duration::from_millis(300)).is_err());
        assert_eq!(r.s.look().messages.len(), 1, "what was said can still be read");
    }
    #[test]
    fn it_ends_by_itself_when_the_network_is_gone() {
        // An address that no computer has.
        let r = room_in("gone", Ipv4Addr::new(203, 0, 113, 77));
        let t = Instant::now();
        while r.s.is_open() {
            assert!(t.elapsed() < Duration::from_secs(5));
            r.s.say("still there?");
            std::thread::sleep(Duration::from_millis(5));
        }
        while lock(&r.news).recv_timeout(Duration::from_secs(5)).unwrap() != News::Closed(Why::Moved) {}
        assert!(TcpStream::connect_timeout(&r.s.at, Duration::from_millis(300)).is_err(), "nobody listens any more");
    }
}

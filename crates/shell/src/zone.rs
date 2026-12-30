//! The drop zone: files that become a link anybody can open, and the talk with a phone on the same network. While neither is
//! going on, all there is of it is a short list of links.
use crate::acts::At;
use crate::app::{file, App, Tick};
use crate::jobs::{Link, Msg};
use crate::overlay::Side;
use crate::state::*;
use crate::ui::bytes;
use crate::views::topic;
use smooth_core::config::Island;
use smooth_core::i18n::tr;
use smooth_core::qr::Qr;
use smooth_core::send::{self, Sent};
use smooth_core::share::{self, Kind};
use smooth_core::stash::StashKind;
use smooth_core::{date, store};
use smooth_platform::clipboard::{self, Clip};
use smooth_platform::send::Failed;
use smooth_platform::share::{Look, News, Setup, Sharing, Why};
use smooth_platform::util::{self, thread};
use smooth_platform::{image, lan, notify};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where things go that are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// Sealed, and up to a server that gives a link for it.
    #[default]
    Link,
    /// To a phone on the same network.
    Phone,
    /// Into the stash, as ever.
    Keep,
}

/// What can be asked of it.
#[derive(Clone, Debug, PartialEq)]
pub enum Zoned {
    /// Open it at that page, or close it.
    Turn(Way),
    Show(Way),
    /// Where something is let go while it is dragged.
    Target(Way),
    /// Choose files to go that way.
    Pick(Way),
    Give(Way, Vec<String>),
    /// Tell the phone.
    Say(String),
    Cancel(u64),
    Again(u64),
    /// What it is, and the words to copy.
    Copy(String, String),
    /// Take a link off the list.
    Forget(String),
    Open,
    Close,
    /// Be done with a talk that is over.
    Clear,
    /// Show the QR code again, or the talk.
    Code(bool),
    /// Something from a phone may stay, or not.
    Decide(String, bool),
}

/// How far a link has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Queued,
    /// Several files become one.
    Packing,
    Going,
    /// There is no way out for now; it goes on by itself.
    Waiting,
    Failed(&'static str),
}
#[derive(Clone, Debug)]
pub struct Upload {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub moved: u64,
    /// Bytes a second.
    pub pace: f64,
    pub stage: Stage,
    paths: Vec<PathBuf>,
    hours: u32,
    tries: u32,
    stop: Arc<AtomicBool>,
}
impl Upload {
    pub fn new(id: u64, paths: Vec<PathBuf>, hours: u32) -> Upload {
        let own = |p: &PathBuf| p.file_name().map_or_else(|| p.display().to_string().trim_end_matches(['\\', ':']).to_string(), |n| n.to_string_lossy().into_owned());
        let one = paths.first().map(own).unwrap_or_default();
        // More than one thing travels as a ZIP, and so does a folder.
        let name = match paths.len() {
            1 if packs(&paths) => format!("{one}.zip"),
            1 => one,
            n => format!("{} + {}.zip", paths[0].file_stem().map_or(one, |s| s.to_string_lossy().into_owned()), n - 1),
        };
        Upload { id, name, size: 0, moved: 0, pace: 0.0, stage: Stage::Queued, paths, hours, tries: 0, stop: Default::default() }
    }
    pub fn part(&self) -> f32 {
        (self.moved as f64 / self.size.max(1) as f64).min(1.0) as f32
    }
    /// Seconds it is going to take, once that can be told.
    pub fn left(&self) -> Option<i64> {
        (self.stage == Stage::Going && self.pace > 1.0 && self.moved > 0).then(|| (self.size.saturating_sub(self.moved) as f64 / self.pace).ceil() as i64)
    }
    fn runs(&self) -> bool {
        matches!(self.stage, Stage::Packing | Stage::Going)
    }
}
fn packs(paths: &[PathBuf]) -> bool {
    paths.len() != 1 || paths[0].is_dir()
}

/// A talk with a phone, open or over.
pub struct Talk {
    /// What the QR code says, and what can be typed instead.
    pub qr: Qr,
    pub typed: String,
    pub look: Look,
    /// A phone has been here.
    pub met: bool,
    /// The code is shown although one has.
    pub code: bool,
    pub over: Option<Ended>,
    /// How wide and how tall the words of each message are: they never change.
    pub sizes: RefCell<HashMap<String, (f32, f32)>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// By hand.
    Here,
    /// Nobody was there any more.
    Idle,
    /// This computer has left the network.
    Moved,
}
/// Why there is no talk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NoNetwork,
    Failed,
}

/// Something that is being dragged.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    /// Files, not only words.
    pub files: bool,
    pub over: Option<Way>,
    pub since: Instant,
}

/// How the last upload ended, for a moment.
pub struct Said {
    pub good: bool,
    pub title: &'static str,
    /// Of the file.
    pub name: String,
    pub until: Instant,
}
/// What there is to see of it beside the pill, which goes on with what it shows.
pub enum Bubble<'a> {
    Going(&'a Upload),
    Said(&'a Said),
    /// A phone can come in, or has.
    Phone(&'a Talk),
}
impl<'a> Bubble<'a> {
    /// While this stays the same, only numbers change.
    pub fn key(&self) -> String {
        match self {
            Bubble::Going(u) => format!("going {}", u.id),
            Bubble::Said(s) => format!("said {} {}", s.title, s.name),
            Bubble::Phone(t) => format!("phone {}", t.look.phones.join(" ")),
        }
    }
    /// The file it is about.
    pub fn about(&self) -> Option<&'a str> {
        match self {
            Bubble::Going(u) => Some(&u.name),
            Bubble::Said(s) => Some(&s.name),
            Bubble::Phone(_) => None,
        }
    }
}

#[derive(Default)]
pub struct Zone {
    pub way: Way,
    /// Those under way, the first of them first.
    pub uploads: Vec<Upload>,
    /// Those that work, the newest first.
    pub links: Vec<Sent>,
    pub opening: bool,
    pub talk: Option<Talk>,
    pub trouble: Option<Trouble>,
    pub drag: Option<Drag>,
    pub said: Option<Said>,
    /// How tall the panel is, whatever is in it; see `level_zone`.
    pub tall: f32,
    /// What was copied last, to say so where it was.
    pub copied: Option<String>,
}
impl Zone {
    pub fn bubble(&self) -> Option<Bubble<'_>> {
        let said = || self.said.as_ref().filter(|s| s.until > Instant::now()).map(Bubble::Said);
        self.going().map(Bubble::Going).or_else(said).or_else(|| self.open().map(Bubble::Phone))
    }
    /// The upload that is under way.
    pub fn going(&self) -> Option<&Upload> {
        self.uploads.iter().find(|u| u.runs() || u.stage == Stage::Waiting)
    }
    /// The talk, while phones can take part in it.
    pub fn open(&self) -> Option<&Talk> {
        self.talk.as_ref().filter(|t| t.over.is_none())
    }
    /// Whether there is something to write to and to read, not only a code to scan.
    pub fn talks(&self) -> bool {
        self.talk.as_ref().is_some_and(|t| t.over.is_some() || t.met && !t.code)
    }
}

/// Something for the phone that waits until it can be handed over.
pub enum Thing {
    Files(Vec<String>),
    Words(String),
}

/// What happens to an upload.
pub enum Step {
    Stage(Stage, u64),
    /// So many bytes, and how fast.
    Moved(u64, f64),
    Done(Result<Sent, Failed>),
}

/// What only the program itself has to know about it.
#[derive(Default)]
pub struct Hands {
    sharing: Option<Arc<Sharing>>,
    /// For the phone, as soon as there is a talk.
    ready: Vec<Thing>,
    last: u64,
}

/// How long nothing is meant yet by where the pointer is: it was on its way to the pill.
const SURE: Duration = Duration::from_millis(400);
/// How often a server in trouble is asked again.
const TRIES: u32 = 4;
/// How often an upload says how far it is.
const TELL: Duration = Duration::from_millis(120);

/// Where files are put together that travel as one.
fn packing() -> PathBuf {
    util::data_dir().join("send")
}
/// Pictures from the phone, as long as they are only looked at.
fn seen() -> PathBuf {
    util::data_dir().join("share")
}
/// What an earlier run left behind when it was ended in the middle of something.
pub fn sweep() {
    for d in [packing(), seen()].into_iter().filter(|d| d.exists()) {
        thread("sweep", move || drop(std::fs::remove_dir_all(d)));
    }
}

/// Tells now and then how far something is, and how fast it goes.
struct Meter {
    told: Instant,
    at: Instant,
    was: u64,
    pace: f64,
}
impl Meter {
    fn new() -> Meter {
        let now = Instant::now();
        Meter { told: now, at: now, was: 0, pace: 0.0 }
    }
    fn at(&mut self, moved: u64, now: Instant) -> Option<(u64, f64)> {
        if now - self.told < TELL {
            return None;
        }
        self.told = now;
        // Over a longer time than between two answers, or the number would be nervous.
        let dt = (now - self.at).as_secs_f64();
        if dt >= 0.5 {
            let v = moved.saturating_sub(self.was) as f64 / dt;
            self.pace = if self.pace == 0.0 { v } else { self.pace * 0.6 + v * 0.4 };
            (self.at, self.was) = (now, moved);
        }
        Some((moved, self.pace))
    }
}

/// Everything about one link happens here, on a thread of its own.
fn upload(link: &Link, u: &Upload) {
    let (link, id, name, hours, stop, paths) = (link.clone(), u.id, u.name.clone(), u.hours, u.stop.clone(), u.paths.clone());
    thread("upload", move || {
        let tell = |s| link.send(Msg::Upload(id, s));
        let zip = packing().join(format!("{id}.zip"));
        let made = || -> Result<(String, u64), Failed> {
            let path = if packs(&paths) {
                // Still there from the last try.
                if !zip.exists() {
                    pack(&paths, &zip, &stop, &tell)?;
                }
                zip.clone()
            } else {
                paths[0].clone()
            };
            let size = path.metadata().map_err(|_| Failed::File)?.len();
            tell(Step::Stage(Stage::Going, size));
            let mut meter = Meter::new();
            let link = smooth_platform::send::send(send::SERVER, &path, &name, hours, &stop, &mut |n| {
                if let Some((n, pace)) = meter.at(n, Instant::now()) {
                    tell(Step::Moved(n, pace));
                }
            })?;
            Ok((link, size))
        };
        let done = made();
        if matches!(done, Ok(_) | Err(Failed::Stopped | Failed::File | Failed::TooBig)) {
            let _ = std::fs::remove_file(&zip);
        }
        tell(Step::Done(done.map(|(link, size)| Sent { name: name.clone(), size, link, ends: util::now() + hours as i64 * 3600 })));
    });
}
fn pack(paths: &[PathBuf], zip: &PathBuf, stop: &AtomicBool, tell: &dyn Fn(Step)) -> Result<(), Failed> {
    let size = rust_explorer::pack::size(paths).map_err(|_| Failed::File)?;
    if send::travels(size) > send::MOST {
        return Err(Failed::TooBig);
    }
    tell(Step::Stage(Stage::Packing, size));
    let (mut meter, mut moved) = (Meter::new(), 0);
    let mut write = || -> io::Result<()> {
        std::fs::create_dir_all(packing())?;
        let mut out = BufWriter::with_capacity(1 << 18, File::create(zip)?);
        rust_explorer::pack::pack(paths, &mut out, &mut |n| {
            moved += n;
            if let Some((n, pace)) = meter.at(moved, Instant::now()) {
                tell(Step::Moved(n, pace));
            }
            !stop.load(SeqCst)
        })?;
        io::Write::flush(&mut out)
    };
    write().map_err(|_| {
        // Half of it is of no use to a second try.
        let _ = std::fs::remove_file(zip);
        if stop.load(SeqCst) {
            Failed::Stopped
        } else {
            Failed::File
        }
    })
}

impl App {
    pub fn zone(&mut self, z: Zoned, at: At) {
        self.dirty |= topic::ZONE;
        match z {
            Zoned::Target(_) => {}
            Zoned::Turn(way) => {
                self.st.toast.take_if(|t| t.to == To::Zone(way));
                self.st.zone.said.take_if(|_| way == Way::Link);
                self.dirty |= topic::NOTES;
                if self.is_open(&What::Zone, at.monitor) && !self.soft {
                    return self.close(true);
                }
                self.st.zone.way = way;
                self.open(What::Zone, Some(at.monitor), None);
            }
            Zoned::Show(way) => {
                (self.st.zone.way, self.st.zone.copied) = (way, None);
                self.set_field(None);
                self.set_field(self.home_field());
            }
            Zoned::Pick(way) => {
                self.close(false);
                let link = self.link.clone();
                thread("choose", move || {
                    let v = crate::pick::files();
                    if !v.is_empty() {
                        link.send(Msg::Chosen(way, v));
                    }
                });
            }
            Zoned::Give(way, files) => self.hand(way, Thing::Files(files), false),
            Zoned::Say(text) => self.hand(Way::Phone, Thing::Words(text), false),
            Zoned::Cancel(id) => {
                let Some(i) = self.st.zone.uploads.iter().position(|u| u.id == id) else { return };
                let u = self.st.zone.uploads.remove(i);
                u.stop.store(true, SeqCst);
                if !u.runs() {
                    let _ = std::fs::remove_file(packing().join(format!("{id}.zip")));
                }
                self.dirty |= topic::PILL;
                self.next_upload();
            }
            Zoned::Again(id) => {
                if let Some(u) = self.st.zone.uploads.iter_mut().find(|u| u.id == id) {
                    (u.stage, u.tries, u.moved) = (Stage::Queued, 0, 0);
                }
                self.next_upload();
            }
            Zoned::Copy(what, text) => {
                if self.copy(&text) {
                    self.st.zone.copied = Some(what);
                }
            }
            Zoned::Forget(link) => {
                self.st.zone.links.retain(|l| l.link != link);
                self.links_changed();
            }
            Zoned::Open => self.share(),
            Zoned::Close => {
                self.st.zone.opening = false;
                self.hands.ready.clear();
                if let Some(s) = &self.hands.sharing {
                    s.close();
                }
                self.over(Ended::Here);
            }
            Zoned::Clear => {
                (self.hands.sharing, self.st.zone.talk) = (None, None);
                self.set_field(None);
            }
            Zoned::Code(on) => {
                if let Some(t) = &mut self.st.zone.talk {
                    t.code = on;
                }
                self.set_field(None);
                self.set_field(self.home_field());
            }
            Zoned::Decide(id, keep) => {
                let Some(s) = self.hands.sharing.clone() else { return };
                let link = self.link.clone();
                thread("decide", move || {
                    if s.decide(&id, keep).is_err() {
                        link.send(Msg::Undecided);
                    }
                });
            }
        }
    }
    /// Have it on show. `soft`: it leaves with the pointer.
    fn show_zone(&mut self, way: Way, soft: bool) {
        self.st.zone.way = way;
        self.dirty |= topic::ZONE;
        if self.panel() == Some(&What::Zone) {
            self.set_field(self.home_field());
            return;
        }
        let monitor = self.shown.panel.as_ref().map(|p| p.monitor);
        match (soft, monitor.and_then(|m| Some((m, self.screen(m)?.island(Island::Pill)?)))) {
            (true, Some((m, r))) => {
                self.look_at_zone();
                self.open_soft(What::Zone, m, r)
            }
            _ => self.open(What::Zone, monitor, None),
        }
    }
    /// Send something that way, and show it going. `soft`: the panel leaves with the pointer if there is nothing to do in it.
    pub fn hand(&mut self, way: Way, what: Thing, soft: bool) {
        match (way, what) {
            (Way::Link, Thing::Files(files)) => {
                if files.is_empty() || self.run.hands_off {
                    return;
                }
                self.hands.last += 1;
                let u = Upload::new(self.hands.last, files.into_iter().map(PathBuf::from).collect(), self.st.cfg.drop.hours);
                self.st.zone.uploads.push(u);
                self.next_upload();
                self.show_zone(Way::Link, soft);
            }
            (_, what) => {
                let met = self.st.zone.open().is_some_and(|t| t.met);
                self.hands.ready.push(what);
                self.give();
                self.share();
                self.show_zone(Way::Phone, soft && met);
            }
        }
    }

    // Links.

    /// One after the other: together they would only be in each other's way.
    fn next_upload(&mut self) {
        let all = &mut self.st.zone.uploads;
        if all.iter().any(|u| u.runs() || u.stage == Stage::Waiting) {
            return;
        }
        if let Some(u) = all.iter_mut().find(|u| u.stage == Stage::Queued) {
            (u.stage, u.moved, u.pace) = (if packs(&u.paths) { Stage::Packing } else { Stage::Going }, 0, 0.0);
            upload(&self.link, u);
        }
        self.dirty |= topic::ZONE | topic::PILL;
    }
    pub fn try_again(&mut self) {
        for u in self.st.zone.uploads.iter_mut().filter(|u| u.stage == Stage::Waiting) {
            u.stage = Stage::Queued;
        }
        self.next_upload();
    }
    pub fn upload_step(&mut self, id: u64, s: Step) {
        // Nobody wants it any more.
        let Some(i) = self.st.zone.uploads.iter().position(|u| u.id == id) else { return };
        let u = &mut self.st.zone.uploads[i];
        self.dirty |= topic::ZONE;
        match s {
            Step::Stage(stage, size) => {
                (u.stage, u.size, u.moved, u.pace) = (stage, size, 0, 0.0);
                self.dirty |= topic::PILL;
            }
            Step::Moved(moved, pace) => {
                (u.moved, u.pace) = (moved, pace);
            }
            Step::Done(Ok(sent)) => {
                self.st.zone.uploads.remove(i);
                let copied = self.copy(&sent.link);
                self.st.zone.copied = copied.then(|| sent.link.clone());
                self.ended(true, if copied { tr("Link copied") } else { tr("Encrypted link") }, &sent.name);
                self.st.zone.links.insert(0, sent);
                self.links_changed();
                self.next_upload();
            }
            Step::Done(Err(why)) => {
                u.tries += 1;
                u.moved = 0;
                let again = why == Failed::Away || why == Failed::Trouble && u.tries < TRIES;
                if again {
                    u.stage = Stage::Waiting;
                    let wait = send::wait(u.tries);
                    self.later(Tick::Zone, wait * 1000);
                } else {
                    let says = match why {
                        Failed::TooBig => tr("Too large for a link"),
                        Failed::File => tr("It could not be read"),
                        Failed::Refused(_) => tr("The service did not take it"),
                        _ => tr("The service does not answer"),
                    };
                    u.stage = Stage::Failed(says);
                    let name = u.name.clone();
                    self.ended(false, says, &name);
                    self.next_upload();
                }
                self.dirty |= topic::PILL;
            }
        }
    }
    fn links_changed(&mut self) {
        self.unsaved.links = true;
        self.after(Tick::Save, 500);
    }
    /// Links that no longer work have nothing to do in the list.
    pub fn look_at_zone(&mut self) {
        if send::alive(&mut self.st.zone.links, util::now()) {
            self.links_changed();
        }
        self.st.zone.copied = None;
    }

    // The talk with a phone.

    fn share(&mut self) {
        if self.st.zone.opening || self.st.zone.open().is_some() || self.run.hands_off {
            return;
        }
        // The last one makes room.
        (self.hands.sharing, self.st.zone.talk) = (None, None);
        (self.st.zone.opening, self.st.zone.trouble) = (true, None);
        let (h24, ink, link) = (self.st.h24(), [self.st.pal.accent.hex(), self.st.pal.on_accent.hex()], self.link.clone());
        thread("share", move || {
            let open = || {
                let place = lan::here().ok_or(Trouble::NoNetwork)?;
                let keep = smooth_platform::apps::downloads().ok_or(Trouble::Failed)?;
                let setup = Setup { place, ink, pack: rust_explorer::pack::pack, keep, own: seen(), clock: Box::new(move |m| date::clock(m, h24)) };
                Sharing::open(setup, link.post(Msg::Talk)).map_err(|_| Trouble::Failed)
            };
            link.send(Msg::Shared(open()));
        });
    }
    pub fn shared(&mut self, r: Result<Sharing, Trouble>) {
        self.dirty |= topic::ZONE | topic::PILL;
        // It was called off in the meantime.
        if !std::mem::take(&mut self.st.zone.opening) {
            return;
        }
        let made = r.and_then(|s| Ok((Qr::new(&s.address()).ok_or(Trouble::Failed)?, s)));
        match made {
            Ok((qr, s)) => {
                self.st.zone.talk = Some(Talk { qr, typed: s.typed(), look: s.look(), met: false, code: false, over: None, sizes: Default::default() });
                self.hands.sharing = Some(Arc::new(s));
                self.give();
            }
            Err(t) => {
                self.st.zone.trouble = Some(t);
                self.hands.ready.clear();
            }
        }
    }
    /// Hand over what waits for it, if there is somebody to hand it to.
    fn give(&mut self) {
        let Some(s) = self.hands.sharing.clone().filter(|_| self.st.zone.open().is_some()) else { return };
        let all = std::mem::take(&mut self.hands.ready);
        if all.is_empty() {
            return;
        }
        // Whatever lies on another computer can take a while to look at.
        thread("give", move || {
            for x in all {
                match x {
                    Thing::Files(f) => s.give(&f),
                    Thing::Words(t) => drop(s.say(&t)),
                }
            }
        });
    }
    /// What was written in the talk goes to the phone.
    pub fn say_to_phone(&mut self, text: &str) -> bool {
        self.hands.sharing.as_ref().is_some_and(|s| s.say(&text.replace(BREAK, "\n")))
    }
    /// Files or a picture that was copied, and is pasted into the talk.
    pub fn paste_to_phone(&mut self) {
        let Some(s) = self.hands.sharing.clone() else { return };
        thread("paste", move || {
            let p = match clipboard::read(0) {
                Some(Clip::Files(f)) => return s.give(&f),
                Some(Clip::Image(p)) => p,
                Some(Clip::Png(b)) => match image::decode(&b, 0) {
                    Ok(p) => p,
                    Err(_) => return,
                },
                _ => return,
            };
            let path = seen().join(format!("{} {}.png", tr("Picture"), date::stamp(util::local_now())));
            if std::fs::create_dir_all(seen()).is_ok() && image::save_png(&path, &p).is_ok() {
                s.give(&[path.to_string_lossy().into_owned()]);
            }
        });
    }
    pub fn talk(&mut self, n: News) {
        let Some(s) = self.hands.sharing.clone() else { return };
        let Some(t) = &mut self.st.zone.talk else { return };
        let was = std::mem::replace(&mut t.look, s.look());
        self.dirty |= topic::ZONE;
        if was.phones != t.look.phones {
            self.dirty |= topic::PILL;
        }
        if !t.look.phones.is_empty() && !std::mem::replace(&mut t.met, true) {
            // The first one is in: the code gives way to the talk.
            if self.panel() == Some(&What::Zone) && self.st.field.is_none() && !self.soft {
                self.set_field(self.home_field());
            }
        }
        match n {
            News::Moved => {}
            // That was the one before.
            News::Closed(_) if s.is_open() => {}
            News::Closed(Why::Idle) => self.over(Ended::Idle),
            News::Closed(Why::Moved) => self.over(Ended::Moved),
            News::Came(id) => {
                if self.panel() == Some(&What::Zone) && self.st.zone.way == Way::Phone && self.st.zone.talks() {
                    return;
                }
                let t = self.st.zone.talk.as_ref();
                let Some(m) = t.and_then(|t| t.look.messages.iter().find(|m| m.id == id)) else { return };
                let from = t.and_then(|t| t.look.phones.first().copied()).unwrap_or(tr("Phone"));
                let body = match m.kind {
                    Kind::File if m.stage == share::Stage::Waiting => format!("{} · {} · {}", m.text, bytes(m.size), tr("Keep it?")),
                    Kind::File => format!("{} · {}", m.text, bytes(m.size)),
                    Kind::Picture => tr("Picture").to_string(),
                    _ => m.text.chars().take(200).collect(),
                };
                if !self.quiet() {
                    self.tell(Way::Phone, from, &body);
                }
            }
        }
    }
    /// The talk has ended. What was said stays until somebody has seen it.
    fn over(&mut self, how: Ended) {
        self.dirty |= topic::ZONE | topic::PILL;
        if self.st.zone.talk.as_ref().is_some_and(|t| t.look.messages.is_empty() && how == Ended::Here) {
            (self.hands.sharing, self.st.zone.talk) = (None, None);
        }
        if let Some(t) = &mut self.st.zone.talk {
            t.over.get_or_insert(how);
        }
        if self.st.field == Some(Field::Talk) {
            self.set_field(None);
        }
    }
    /// The drop zone is as tall as the home panel, so that nothing moves on the way from one to the other. It keeps that for as
    /// long as it is open, whatever page it is on and whatever would change the home panel in the meantime.
    pub fn level_zone(&mut self, what: &What) {
        let zone = |w: Option<&What>| matches!(w, Some(What::Zone | What::Drop));
        if zone(Some(what)) && !zone(self.panel()) {
            self.st.zone.tall = crate::views::home::tall(&self.st);
        }
    }
    /// How an upload has ended is said where it was seen going. With the bar hidden, the pill comes out to say it.
    fn ended(&mut self, good: bool, title: &'static str, name: &str) {
        if !self.screens.iter().any(|s| s.side == Side::Here) {
            return self.tell(Way::Link, title, name);
        }
        // What went wrong is worth a longer look.
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64) * if good { 1 } else { 5 };
        self.st.zone.said = Some(Said { good, title, name: name.into(), until: Instant::now() + secs });
        crate::uia::announce(self, &format!("{title} {name}"));
        self.dirty |= topic::PILL;
    }
    /// The pill says something that leads here.
    fn tell(&mut self, way: Way, title: &str, body: &str) {
        let n = notify::Note { id: 0, app: smooth_core::APP.into(), aumid: String::new(), title: title.into(), body: body.into(), at: util::now(), face: None, link: None };
        let secs = Duration::from_secs(self.st.cfg.alerts.seconds as u64);
        self.st.toast = Some(Toast { note: n, until: Instant::now() + secs, to: To::Zone(way) });
        crate::uia::announce(self, &format!("{title} {body}"));
        self.dirty |= topic::NOTES;
    }
    /// It is switched off, or the program ends.
    pub fn end_zone(&mut self) {
        for u in self.st.zone.uploads.drain(..) {
            u.stop.store(true, SeqCst);
        }
        self.hands = Hands { last: self.hands.last, ..Default::default() };
        (self.st.zone.talk, self.st.zone.opening) = (None, false);
        self.dirty |= topic::ZONE | topic::PILL;
    }

    // Dragging.

    /// Which of the places the pointer is over.
    pub fn over_place(&self, n: usize) -> Option<Way> {
        let (x, y) = self.screens[n].desktop_point(self.last.0, self.last.1);
        let (slot, place) = self.screens[n].hit(&self.st, x, y)?;
        let there = |act: &Act| match act {
            Act::Zone(Zoned::Target(w)) => Some(*w),
            _ => None,
        };
        match self.panel()? {
            What::Drop => there(&self.screens[n].spot(slot, place?)?.0.act),
            // Whoever drops something on an open page means that page.
            What::Zone => (self.front() == Some((n, slot))).then_some(self.st.zone.way),
            _ => None,
        }
    }
    pub fn dragged_over(&mut self, n: usize) {
        let (over, open) = (self.over_place(n), self.panel() == Some(&What::Zone));
        if let Some(d) = &mut self.st.zone.drag {
            // Nobody is on the way to the pill on a page that was open before. Words do not go behind a link.
            let over = over.filter(|w| if open { d.files || *w == Way::Phone } else { *w == Way::Keep || d.since.elapsed() > SURE });
            if d.over != over {
                d.over = over;
                self.dirty |= topic::ZONE;
            }
        }
    }
    /// Something was let go. `false`: it goes to the stash.
    pub fn dropped_on_zone(&mut self, n: usize, files: &[String], text: Option<&str>) -> bool {
        self.dirty |= topic::ZONE;
        let way = match (self.st.zone.drag.take(), self.panel()) {
            (Some(d), Some(What::Drop)) => d.over,
            (_, Some(What::Zone)) => self.over_place(n),
            _ => None,
        };
        let what = match text.filter(|t| !t.trim().is_empty()) {
            _ if !files.is_empty() => Thing::Files(files.to_vec()),
            Some(t) => Thing::Words(t.into()),
            None => return false,
        };
        match (way, &what) {
            (Some(Way::Link), Thing::Files(_)) | (Some(Way::Phone), _) => {
                self.hand(way.unwrap_or_default(), what, true);
                true
            }
            _ => false,
        }
    }
}

/// Stands for the end of a line in a field that has only one.
pub const BREAK: char = '↵';

/// The places there are for what is dragged. The stash is last, next to the bar: whoever just lets go on the pill means that.
pub fn ways(st: &State) -> Vec<Way> {
    let files = st.zone.drag.is_none_or(|d| d.files);
    [(files, Way::Link), (true, Way::Phone), (st.cfg.home.stash, Way::Keep)].into_iter().filter(|w| w.0).map(|w| w.1).collect()
}

/// What a list of things copied is, for the phone or for a link.
pub fn files_of(k: &StashKind) -> Option<Vec<String>> {
    match k {
        StashKind::Files(f) => Some(f.clone()),
        StashKind::Image(p) => Some(vec![p.clone()]),
        _ => None,
    }
}

pub fn load() -> Zone {
    Zone { links: store::load(&file("links.json")), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn several_things_travel_under_one_name() {
        let name = |v: &[&str]| Upload::new(1, v.iter().map(PathBuf::from).collect(), 24).name;
        assert_eq!(name(&[r"C:\none\a.txt"]), "a.txt");
        assert_eq!(name(&[r"C:\none\a.txt", r"C:\none\b.txt", r"C:\none\c"]), "a + 2.zip");
        // A folder that is there.
        assert_eq!(name(&[r"C:\Windows"]), "Windows.zip");
        assert_eq!(name(&[r"C:\"]), "C.zip");
    }
    #[test]
    fn a_meter_is_quiet_and_steady() {
        let mut m = Meter::new();
        let t = m.at;
        let ms = |n| t + Duration::from_millis(n);
        assert_eq!(m.at(10, ms(50)), None);
        assert_eq!(m.at(100, ms(130)), Some((100, 0.0)));
        assert_eq!(m.at(1000, ms(500)), Some((1000, 2000.0)));
        assert_eq!(m.at(1500, ms(560)), None);
        assert_eq!(m.at(3000, ms(1000)), Some((3000, 2800.0)));
    }
    #[test]
    fn only_what_is_under_way_is_told_beside_the_pill() {
        let mut z = Zone::default();
        let up = |stage| Upload { stage, ..Upload::new(1, vec!["a".into()], 1) };
        z.uploads = vec![up(Stage::Failed("no")), up(Stage::Queued)];
        assert!(z.going().is_none() && z.bubble().is_none());
        let now = Instant::now();
        let said = |until| Some(Said { good: true, title: "Link copied", name: "a".into(), until });
        z.said = said(now + Duration::from_secs(9));
        assert!(matches!(z.bubble(), Some(Bubble::Said(_))));
        z.uploads.push(Upload { size: 100, moved: 50, pace: 10.0, ..up(Stage::Going) });
        assert_eq!(z.going().map(|u| (u.part(), u.left())), Some((0.5, Some(5))));
        assert!(matches!(z.bubble(), Some(Bubble::Going(u)) if u.moved == 50));
        z.uploads.clear();
        z.said = said(now);
        assert!(z.bubble().is_none() && !z.talks() && z.open().is_none());
    }
}

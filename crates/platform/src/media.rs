//! What is playing, from whichever app plays it.
use crate::image::{self, Pixels};
use crate::Post;
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::*;
use windows::Storage::Streams::*;

type Session = GlobalSystemMediaTransportControlsSession;
type Manager = GlobalSystemMediaTransportControlsSessionManager;

#[derive(Clone, Debug)]
pub struct Track {
    /// The player it comes from, for as long as that is there.
    pub id: u64,
    pub app: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<Arc<Pixels>>,
    pub playing: bool,
    /// Seconds at the moment `at`.
    pub position: f64,
    pub duration: f64,
    pub at: Instant,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_seek: bool,
}
impl Track {
    pub fn now(&self) -> f64 {
        let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0.0 };
        if self.duration > 0.0 {
            p.min(self.duration)
        } else {
            p
        }
    }
}
impl PartialEq for Track {
    fn eq(&self, o: &Self) -> bool {
        let same_cover = match (&self.cover, &o.cover) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        same_cover
            && (self.id, &self.app, &self.title, &self.artist, &self.album, self.playing, self.duration, self.can_next, self.can_prev, self.can_seek)
                == (o.id, &o.app, &o.title, &o.artist, &o.album, o.playing, o.duration, o.can_next, o.can_prev, o.can_seek)
            && (self.now() - o.now()).abs() < 1.5
    }
}

/// All that offers something to play.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    /// How many times `Cmd::Show` was heard before: until then it is old news.
    pub turn: u32,
    pub track: Option<Track>,
    /// Of the other players, the one that would be next first.
    pub behind: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmd {
    /// Sessions came or went; look again.
    Sessions,
    /// Something about the current one changed.
    Changed,
    /// Title or cover changed, of this player.
    Song(u64),
    Toggle,
    Next,
    Prev,
    Seek(f64),
    /// Follow this player from now on.
    Show(u64),
    Players,
    Preview(u64, Button),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Previous,
    Play,
    Pause,
    Next,
}

/// Window previews need only the transport state, even for players that are not current.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub key: u64,
    pub app: String,
    pub playing: bool,
    pub can_play_pause: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

struct Transport {
    key: u64,
    app: String,
    session: Session,
    token: i64,
}
impl Transport {
    fn new(key: u64, session: Session, tx: &Sender<Cmd>) -> Result<Self> {
        let app = session.SourceAppUserModelId()?.to_string();
        let tx = tx.clone();
        let token = session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Players);
            Ok(())
        }))?;
        Ok(Self { key, app, session, token })
    }

    fn state(&self) -> Result<Player> {
        let info = self.session.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        Ok(Player {
            key: self.key,
            app: self.app.clone(),
            playing,
            can_play_pause: c.IsPlayPauseToggleEnabled()? || if playing { c.IsPauseEnabled()? } else { c.IsPlayEnabled()? },
            can_prev: c.IsPreviousEnabled()?,
            can_next: c.IsNextEnabled()?,
        })
    }

    fn press(&self, button: Button) -> Result<()> {
        let s = &self.session;
        let info = s.GetPlaybackInfo()?;
        let c = info.Controls()?;
        let playing = info.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        match button {
            Button::Previous if c.IsPreviousEnabled()? => {
                s.TrySkipPreviousAsync()?;
            }
            Button::Next if c.IsNextEnabled()? => {
                s.TrySkipNextAsync()?;
            }
            Button::Pause if playing && c.IsPauseEnabled()? => {
                s.TryPauseAsync()?;
            }
            Button::Play if !playing && c.IsPlayEnabled()? => {
                s.TryPlayAsync()?;
            }
            Button::Play | Button::Pause if playing == (button == Button::Pause) && c.IsPlayPauseToggleEnabled()? => {
                s.TryTogglePlayPauseAsync()?;
            }
            _ => {}
        }
        Ok(())
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.token);
    }
}

const TICKS: f64 = 1e7;
/// Seconds a position may be off before it is told again.
const CLOSE: f64 = 0.2;

/// The answer of a program, unless it takes longer than this: one that hangs must not keep the others waiting.
macro_rules! within {
    ($op:expr, $time:expr) => {
        $op.ok().and_then(|op| {
            let (done, wait) = channel();
            op.when(move |_| {
                let _ = done.send(());
            })
            .ok()?;
            if wait.recv_timeout($time).is_err() {
                let _ = op.Cancel();
                return None;
            }
            op.GetResults().ok()
        })
    };
}

fn cover(r: &IRandomAccessStreamReference, time: Duration) -> Option<Pixels> {
    let s = within!(r.OpenReadAsync(), time)?;
    let n = s.Size().ok()?;
    if n == 0 || n > 20_000_000 {
        return None;
    }
    let rd = DataReader::CreateDataReader(&s.GetInputStreamAt(0).ok()?).ok()?;
    within!(rd.LoadAsync(n as u32), time)?;
    let mut b = vec![0u8; n as usize];
    rd.ReadBytes(&mut b).ok()?;
    image::decode(&b, 400).ok()
}

type Song = (String, String, String, Option<Arc<Pixels>>);

/// One player.
struct Source {
    id: u64,
    app: String,
    session: Session,
    song: Song,
    /// Nobody has looked since it said that its song has changed.
    unread: bool,
    token: i64,
}
impl Source {
    fn new(id: u64, app: String, session: Session, song: Song, tx: &Sender<Cmd>) -> Source {
        let tx = tx.clone();
        let changed = TypedEventHandler::new(move |_, _| {
            let _ = tx.send(Cmd::Song(id));
            Ok(())
        });
        let token = session.MediaPropertiesChanged(&changed).unwrap_or_default();
        Source { id, app, session, song, unread: true, token }
    }
    fn read(&mut self, time: Duration) {
        self.unread = false;
        let Some(p) = within!(self.session.TryGetMediaPropertiesAsync(), time) else { return };
        let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
        let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
        let album = p.AlbumTitle().map(|t| t.to_string()).unwrap_or_default();
        let new = p.Thumbnail().ok().and_then(|t| cover(&t, time));
        // Keep the same picture object when nothing changed, so nothing is redrawn.
        let song = &self.song;
        if (&song.0, &song.1, &song.2, song.3.as_deref()) != (&title, &artist, &album, new.as_ref()) {
            self.song = (title, artist, album, new.map(Arc::new));
        }
    }
    /// What it offers; nothing without a name.
    fn track(&self) -> Option<Track> {
        read(self).ok().filter(|t| !t.title.is_empty())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.token);
    }
}
/// Those that are there now. Each keeps its number and its place, though Windows may hand out another object for it.
fn renew(old: Vec<Source>, now: Vec<Session>, last: &mut u64, tx: &Sender<Cmd>) -> Vec<Source> {
    let (known, mut new): (Vec<Session>, Vec<Session>) = now.into_iter().partition(|s| old.iter().any(|o| o.session == *s));
    let name = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
    let mut all = vec![];
    for o in old {
        if known.contains(&o.session) {
            all.push(o);
        } else if let Some(i) = new.iter().position(|s| name(s) == o.app) {
            all.push(Source::new(o.id, o.app.clone(), new.remove(i), o.song.clone(), tx));
        }
    }
    for s in new {
        *last += 1;
        all.push(Source::new(*last, name(&s), s, Song::default(), tx));
    }
    all
}

/// For the one that is followed: does it play, and where is it?
struct Watch {
    id: u64,
    session: Session,
    tokens: [i64; 2],
}
impl Watch {
    fn new(id: u64, session: Session, tx: &Sender<Cmd>) -> Result<Watch> {
        let send = || {
            let tx = tx.clone();
            move || {
                let _ = tx.send(Cmd::Changed);
                Ok(())
            }
        };
        let (a, b) = (send(), send());
        let tokens = [session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| a()))?, session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| b()))?];
        Ok(Watch { id, session, tokens })
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[0]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[1]);
    }
}

fn read(from: &Source) -> Result<Track> {
    let (s, song) = (&from.session, &from.song);
    let i = s.GetPlaybackInfo()?;
    let c = i.Controls()?;
    let t = s.GetTimelineProperties()?;
    let playing = i.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let end = t.EndTime()?.Duration as f64 / TICKS - t.StartTime()?.Duration as f64 / TICKS;
    // The position is as old as its timestamp says.
    let stamp = t.LastUpdatedTime()?.UniversalTime as f64 / TICKS - 11_644_473_600.0;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let age = if playing && stamp > 1e9 { (now - stamp).clamp(0.0, 6.0 * 3600.0) } else { 0.0 };
    Ok(Track {
        id: from.id,
        app: from.app.clone(),
        title: song.0.clone(),
        artist: song.1.clone(),
        album: song.2.clone(),
        cover: song.3.clone(),
        playing,
        position: (t.Position()?.Duration as f64 / TICKS + age).max(0.0),
        duration: end.max(0.0),
        at: Instant::now(),
        can_next: c.IsNextEnabled()?,
        can_prev: c.IsPreviousEnabled()?,
        can_seek: c.IsPlaybackPositionEnabled()? && end > 0.0,
    })
}

/// How long the player that is followed may take to tell its song, and how long the others.
const PATIENCE: [Duration; 2] = [Duration::from_secs(4), Duration::from_millis(1200)];

pub fn start(post: Post<Playing>, post_players: Post<Vec<Player>>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let own = tx.clone();
    crate::util::thread("media", move || {
        let Ok(m) = Manager::RequestAsync().and_then(|a| a.join()) else { return };
        let send = own.clone();
        let _ = m.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let send = own.clone();
        let _ = m.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            let _ = send.send(Cmd::Sessions);
            Ok(())
        }));
        let mut watch: Option<Watch> = None;
        let mut picked: Option<u64> = None;
        let mut last = Playing::default();
        let mut cmd = Cmd::Sessions;
        let mut transports = Vec::new();
        let mut players = Vec::new();
        let mut sequence = 0;
        let mut sources: Vec<Source> = vec![];
        let mut numbers = 0;
        loop {
            if cmd == Cmd::Sessions {
                let all: Vec<Session> = m.GetSessions().map(|v| v.into_iter().collect()).unwrap_or_default();
                // A stale preview click must never control a replacement session.
                transports = all
                    .iter()
                    .filter_map(|s| {
                        sequence += 1;
                        Transport::new(sequence, s.clone(), &own).ok()
                    })
                    .collect();
                sources = renew(sources, all, &mut numbers, &own);
            }
            if let Cmd::Preview(key, button) = cmd {
                if let Some(p) = transports.iter().find(|p| p.key == key) {
                    let _ = p.press(button);
                }
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Players) {
                let next: Vec<_> = transports.iter().filter_map(|p| p.state().ok()).collect();
                if players != next {
                    players = next;
                    post_players(players.clone());
                }
            }
            let mut turn = last.turn;
            if let Cmd::Show(id) = cmd {
                (picked, turn) = (Some(id), turn + 1);
            }
            if let Cmd::Song(id) = cmd {
                sources.iter_mut().filter(|s| s.id == id).for_each(|s| s.unread = true);
            }
            if matches!(cmd, Cmd::Sessions | Cmd::Show(_)) || watch.is_none() {
                let theirs = || {
                    let s = m.GetCurrentSession().ok()?;
                    let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
                    sources.iter().find(|x| x.session == s).or_else(|| sources.iter().find(|x| x.app == app))
                };
                let chosen = picked.and_then(|p| sources.iter().find(|s| s.id == p)).or_else(theirs);
                if !matches!((&watch, chosen), (Some(w), Some(c)) if w.session == c.session) {
                    watch = chosen.and_then(|c| Watch::new(c.id, c.session.clone(), &own).ok());
                }
            }
            if let Some(w) = &watch {
                let s = &w.session;
                let _: Result<()> = match cmd {
                    Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                    Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                    Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                    Cmd::Seek(t) => s.TryChangePlaybackPositionAsync((t * TICKS) as i64).map(|_| ()),
                    _ => Ok(()),
                };
            }
            let front = watch.as_ref().and_then(|w| sources.iter().position(|s| s.id == w.id));
            if let Some(s) = front.map(|i| &mut sources[i]).filter(|s| s.unread) {
                s.read(PATIENCE[0]);
            }
            let track = front.and_then(|i| sources[i].track());
            // Nothing else tells of the others, so nobody looks at them more often.
            let theirs = matches!(cmd, Cmd::Sessions | Cmd::Show(_) | Cmd::Song(_) | Cmd::Players);
            let others = |sources: &[Source]| -> Vec<Track> {
                let n = sources.len();
                front.map_or(vec![], |f| (1..n).filter_map(|i| sources[(f + i) % n].track()).collect())
            };
            let behind = if theirs { others(&sources) } else { last.behind.clone() };
            // Lyrics need the position closer than anything drawn from it.
            let off = track.as_ref().zip(last.track.as_ref()).is_some_and(|(a, b)| a.playing && (a.now() - b.now()).abs() > CLOSE);
            let now = Playing { turn, track, behind };
            if now != last || off {
                last = now;
                post(last.clone());
            }
            // The song that is heard does not wait for the names of the others.
            if theirs && sources.iter().any(|s| s.unread) {
                sources.iter_mut().filter(|s| s.unread).for_each(|s| s.read(PATIENCE[1]));
                let behind = others(&sources);
                if behind != last.behind {
                    last.behind = behind;
                    post(last.clone());
                }
            }
            cmd = match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            };
            // Players announce every change several times over.
            while cmd == Cmd::Changed {
                match rx.try_recv() {
                    Ok(c) => cmd = c,
                    Err(_) => break,
                }
            }
        }
    });
    tx
}

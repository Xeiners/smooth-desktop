//! The words of the song that plays: when to look for them, and when the next line begins. Between two lines this
//! sleeps, and while nobody can see them it does not even wake up.
use crate::app::{App, Tick};
use crate::jobs;
use crate::views::topic;
use smooth_core::lyrics::Lyrics;
use smooth_core::song::{is_browser, Song};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A line comes a little early: the eye needs a moment, and so does the line on its way.
const LEAD: f64 = 0.25;
/// How long the name of a new song has to stay the same. Players tell it bit by bit, and some skip through many.
const SETTLED: u64 = 500;
/// How long to wait when nobody answers.
const AGAIN: u64 = 30_000;
/// How often to ask for one song. A live stream gets longer all the time and would never stop asking.
const TRIES: u8 = 3;
/// How long the words stay where somebody has scrolled them to.
const READING: Duration = Duration::from_secs(5);
/// How many songs to remember, those without words too.
const KEPT: usize = 60;

/// What is known about the words of songs, for as long as we run.
#[derive(Default)]
pub struct Words {
    song: Option<Song>,
    tries: u8,
    known: Vec<(Song, Option<Arc<Lyrics>>)>,
}
impl Words {
    fn of(&self, s: &Song) -> Option<Option<Arc<Lyrics>>> {
        self.known.iter().find(|k| same(&k.0, s)).map(|k| k.1.clone())
    }
    fn keep(&mut self, s: Song, words: Option<Arc<Lyrics>>) {
        self.known.retain(|k| !same(&k.0, &s));
        if self.known.len() >= KEPT {
            self.known.remove(0);
        }
        self.known.push((s, words));
    }
}
fn named(a: &Song, b: &Song) -> bool {
    (&a.title, &a.artist) == (&b.title, &b.artist)
}
/// Players round the length of a song, each in its own way.
fn same(a: &Song, b: &Song) -> bool {
    named(a, b) && a.album == b.album && (a.seconds - b.seconds).abs() < 2.0
}

impl App {
    /// The song may be another one, or more is known about it now. `asked`: somebody has just switched the lyrics on.
    pub fn find_words(&mut self, asked: bool) {
        let wanted = self.st.cfg.wants_lyrics();
        let Some(t) = self.st.track.as_ref().filter(|_| wanted) else {
            self.words.song = None;
            self.cancel(Tick::Words);
            return self.words_are(None);
        };
        let song = Song { title: t.title.clone(), artist: t.artist.clone(), album: t.album.clone(), seconds: t.duration, browser: is_browser(&t.app) };
        let asked = asked || t.playing;
        if self.words.song.as_ref().is_some_and(|s| same(s, &song)) {
            return;
        }
        if !self.words.song.as_ref().is_some_and(|s| named(s, &song)) {
            (self.words.song, self.words.tries) = (None, 0);
            self.words_are(None);
        }
        let known = self.words.of(&song);
        // Who only opens a player does not need them yet.
        if known.is_none() && !asked {
            return;
        }
        self.words.song = Some(song);
        match known {
            Some(w) => {
                self.cancel(Tick::Words);
                self.words_are(w);
            }
            None => self.later(Tick::Words, SETTLED),
        }
    }
    /// The name has settled: ask.
    pub fn ask_words(&mut self) {
        let Some(song) = self.words.song.clone().filter(|_| self.words.tries < TRIES) else { return };
        self.words.tries += 1;
        jobs::lyrics(&self.link, song);
    }
    /// `Err`: nobody answered.
    pub fn words_came(&mut self, song: Song, words: Result<Option<Arc<Lyrics>>, ()>) {
        let current = self.words.song.as_ref().is_some_and(|s| same(s, &song));
        match words {
            Ok(w) => {
                // What was found with less to go by is better than nothing.
                if current && (w.is_some() || self.st.lyrics.is_none()) {
                    self.words_are(w.clone());
                }
                self.words.keep(song, w);
            }
            Err(()) if current => self.later(Tick::Words, AGAIN),
            Err(()) => {}
        }
    }
    fn words_are(&mut self, w: Option<Arc<Lyrics>>) {
        if self.st.lyrics.is_some() || w.is_some() {
            (self.st.lyrics, self.st.line) = (w, None);
            self.dirty |= topic::MEDIA;
        }
    }

    /// Go on with the song from one of its lines.
    pub fn sing_from(&mut self, line: usize) {
        let Some(at) = self.st.lyrics.as_ref().and_then(|w| w.lines().get(line)).map(|l| l.at) else { return };
        if let Some(t) = &mut self.st.track {
            (t.position, t.at) = (at, Instant::now());
            let _ = self.to.media.send(smooth_platform::media::Cmd::Seek(at));
            self.dirty |= topic::MEDIA;
        }
        (self.st.line, self.st.reading) = (None, None);
    }
    /// The wheel turned over the words: for a while they stay where they are.
    pub fn read_on(&mut self) {
        self.st.reading = Some(Instant::now() + READING);
    }
    /// Which line it is by now, and where in the song that is; `None` while there is nothing to follow.
    pub fn follow_song(&mut self) -> Option<(Arc<Lyrics>, f64)> {
        let st = &mut self.st;
        let (t, playing) = st.track.as_ref().map(|t| (t.now() + LEAD, t.playing))?;
        let words = st.lyrics.clone()?;
        st.line = words.at(t, st.line);
        playing.then_some((words, t))
    }
    /// Show the line of this moment, and be back when the next one begins. Nothing else is painted or laid out anew.
    pub fn sing(&mut self) {
        self.cancel(Tick::Line);
        if !self.shows() || !self.screens.iter().any(|s| s.has_verse()) {
            return;
        }
        // Also in a song that has paused somebody may go to another place.
        let on = self.follow_song();
        for s in &mut self.screens {
            s.sing(&self.st, self.motion);
        }
        if matches!(self.hover, Some((_, crate::overlay::Slot::Beside, _))) {
            self.rehover();
        }
        let Some((words, t)) = on else { return };
        if let Some(next) = words.next(self.st.line) {
            self.at(Tick::Line, Instant::now() + Duration::from_secs_f64((next - t).max(0.03)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(title: &str, seconds: f64) -> Song {
        Song { title: title.into(), seconds, ..Default::default() }
    }
    #[test]
    fn a_song_is_the_same_whatever_way_its_length_is_rounded() {
        assert!(same(&song("a", 200.0), &song("a", 200.96)));
        assert!(!same(&song("a", 0.0), &song("a", 200.0)), "its length is known now");
        assert!(!same(&song("a", 200.0), &song("b", 200.0)));
    }
    #[test]
    fn songs_without_words_are_remembered_and_old_ones_forgotten() {
        let mut w = Words::default();
        assert_eq!(w.of(&song("0", 1.0)), None);
        for i in 0..KEPT + 1 {
            w.keep(song(&i.to_string(), 100.0), None);
            w.keep(song(&i.to_string(), 100.5), None);
        }
        assert_eq!((w.known.len(), w.of(&song("0", 100.0)), w.of(&song("1", 100.0))), (KEPT, None, Some(None)));
    }
}

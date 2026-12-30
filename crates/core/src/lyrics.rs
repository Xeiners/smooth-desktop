//! Synced lyrics: reading the LRC text, and which line is sung at a moment.

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds from the start of the song.
    pub at: f64,
    /// Empty while nobody sings.
    pub text: String,
}

/// Never without a line, always in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Lyrics {
    lines: Vec<Line>,
}

/// What is sung at a moment: the line, the one after it, how far into the line we are and how long it lasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Verse<'a> {
    pub now: &'a str,
    pub next: &'a str,
    pub lasts: f64,
}

/// A break shorter than this is a breath: the line before it stays.
const BREATH: f64 = 5.0;
/// A line with nothing after it for `LONELY` seconds was sung in `HELD`; what follows is music.
const LONELY: f64 = 15.0;
const HELD: f64 = 9.0;
/// Players tell where they are a little early or late. A line that has begun does not end because of that.
const JITTER: f64 = 0.6;

impl Lyrics {
    /// `None` when not one line has both a time and words.
    pub fn parse(lrc: &str) -> Option<Lyrics> {
        let mut offset = 0.0;
        let mut all: Vec<Line> = vec![];
        for raw in lrc.lines() {
            let mut rest = raw.trim();
            if let Some(ms) = tag(rest).and_then(|(t, _)| offset_of(t)) {
                offset = ms / 1000.0;
                continue;
            }
            let mut times = vec![];
            while let Some((t, after)) = tag(rest) {
                let Some(at) = time(t) else { break };
                times.push(at);
                rest = after;
            }
            if times.is_empty() {
                continue;
            }
            let text = without_word_times(rest);
            all.extend(times.into_iter().map(|at| Line { at, text: text.clone() }));
        }
        for l in &mut all {
            l.at = (l.at - offset).max(0.0);
        }
        all.sort_by(|a, b| a.at.total_cmp(&b.at));

        let mut lines: Vec<Line> = vec![];
        for (i, l) in all.iter().enumerate() {
            let until = all.get(i + 1).map_or(f64::INFINITY, |n| n.at);
            if l.text.is_empty() {
                if until - l.at >= BREATH && lines.last().is_some_and(|b| !b.text.is_empty()) {
                    lines.push(l.clone());
                }
                continue;
            }
            lines.push(l.clone());
            if until - l.at >= LONELY {
                lines.push(Line { at: l.at + HELD, text: String::new() });
            }
        }
        (!lines.is_empty()).then_some(Lyrics { lines })
    }

    /// The line sung `t` seconds into the song; `None` before the first. `was` is the line of a moment ago.
    pub fn at(&self, t: f64, was: Option<usize>) -> Option<usize> {
        let i = self.lines.partition_point(|l| l.at <= t);
        if was == Some(i) && self.lines.get(i).is_some_and(|l| l.at - t < JITTER) {
            return was;
        }
        i.checked_sub(1)
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// When the line after `line` begins.
    pub fn next(&self, line: Option<usize>) -> Option<f64> {
        self.lines.get(line.map_or(0, |i| i + 1)).map(|l| l.at)
    }

    /// `None` while there is only music.
    pub fn verse(&self, line: Option<usize>) -> Option<Verse<'_>> {
        let i = line?;
        let l = self.lines.get(i).filter(|l| !l.text.is_empty())?;
        let next = self.lines[i + 1..].iter().find(|l| !l.text.is_empty()).map_or("", |l| l.text.as_str());
        Some(Verse { now: &l.text, next, lasts: self.next(line).map_or(HELD, |n| n - l.at) })
    }
}

/// `[inside]` at the start of a line, and what follows it.
fn tag(s: &str) -> Option<(&str, &str)> {
    s.strip_prefix('[')?.split_once(']')
}

/// `offset:+250`: the words come that many milliseconds earlier.
fn offset_of(tag: &str) -> Option<f64> {
    let (name, ms) = tag.split_once(':')?;
    name.trim().eq_ignore_ascii_case("offset").then(|| ms.trim().parse::<i32>().ok().map(f64::from))?
}

/// `mm:ss`, `mm:ss.xx` or `mm:ss:xx`.
fn time(s: &str) -> Option<f64> {
    let (m, s) = s.split_once(':')?;
    let (s, part) = s.split_once(['.', ':']).unwrap_or((s, ""));
    let digits = |s: &str, max: usize| s.len() <= max && s.bytes().all(|b| b.is_ascii_digit());
    if m.is_empty() || s.is_empty() || !digits(m, 3) || !digits(s, 2) || !digits(part, 3) {
        return None;
    }
    let part = if part.is_empty() { 0.0 } else { part.parse::<f64>().ok()? / 10f64.powi(part.len() as i32) };
    Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()? + part)
}

/// Some files time every word: `<00:12.30>`. A line of notes or dots only counts as empty.
fn without_word_times(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        match rest[i + 1..].split_once('>').filter(|(t, _)| time(t).is_some()) {
            Some((_, after)) => rest = after,
            None => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    if !out.chars().any(char::is_alphanumeric) {
        return String::new();
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(lrc: &str) -> Vec<(f64, String)> {
        Lyrics::parse(lrc).map(|l| l.lines.into_iter().map(|l| (l.at, l.text)).collect()).unwrap_or_default()
    }
    fn pair(at: f64, text: &str) -> (f64, String) {
        (at, text.into())
    }

    #[test]
    fn lines_are_read_in_order() {
        let l = of("[ar:Somebody]\n[ti:Song]\n\n[00:12.50]Second\r\n[00:10]First\n[01:02:345] Third \nno time\n[00:14.00]");
        assert_eq!(l[..3], [pair(10.0, "First"), pair(12.5, "Second"), pair(14.0, "")]);
        assert_eq!(l[3].1, "Third");
        assert!((l[3].0 - 62.345).abs() < 1e-9);
    }
    #[test]
    fn a_chorus_is_written_once() {
        let l = of("[00:10.00][00:20.00]La la\n[00:15.00]Verse");
        assert_eq!(l[..3], [pair(10.0, "La la"), pair(15.0, "Verse"), pair(20.0, "La la")]);
    }
    #[test]
    fn an_offset_moves_everything_wherever_it_stands() {
        assert_eq!(of("[offset:+500]\n[00:10.00]A")[0], pair(9.5, "A"));
        assert_eq!(of("[00:10.00]A\n[Offset: -500]")[0], pair(10.5, "A"));
        assert_eq!(of("[offset:9000]\n[00:01.00]A")[0], pair(0.0, "A"));
    }
    #[test]
    fn times_of_words_are_dropped() {
        assert_eq!(of("[00:10.00]<00:10.00>I <00:10.50>love  <3 you")[0], pair(10.0, "I love <3 you"));
    }
    #[test]
    fn a_breath_is_no_break() {
        assert_eq!(of("[00:10.00]A\n[00:12.00]\n[00:15.00]B\n[00:18.00]♪\n[00:25.00]C\n[00:27.00]")[..5], [pair(10.0, "A"), pair(15.0, "B"), pair(18.0, ""), pair(25.0, "C"), pair(27.0, "")]);
    }
    #[test]
    fn a_line_does_not_stay_through_a_solo() {
        assert_eq!(of("[00:10.00]A\n[00:50.00]B"), [pair(10.0, "A"), pair(19.0, ""), pair(50.0, "B"), pair(59.0, "")]);
    }
    #[test]
    fn nothing_to_sing_is_none() {
        for s in ["", "words without a time", "[00:10.00]", "[ar:x]", "[00:10.00]♪ ♪", "[1:2:3:4]x", "[aa:10]x", "[", "[]", "[00:"] {
            assert_eq!(Lyrics::parse(s), None, "{s}");
        }
    }
    #[test]
    fn the_line_of_a_moment() {
        let l = Lyrics::parse("[00:10.00]A\n[00:12.00]B\n[00:14.00]\n[00:30.00]C").unwrap();
        assert_eq!([9.9, 10.0, 11.9, 12.0, 20.0, 31.0].map(|t| l.at(t, None)), [None, Some(0), Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!((l.next(None), l.next(Some(0)), l.next(Some(4))), (Some(10.0), Some(12.0), None));
        assert_eq!(l.verse(Some(0)), Some(Verse { now: "A", next: "B", lasts: 2.0 }));
        assert_eq!(l.verse(Some(1)).map(|v| v.next), Some("C"));
        assert_eq!((l.verse(None), l.verse(Some(2)), l.verse(Some(99))), (None, None, None));
    }
    #[test]
    fn a_line_does_not_flicker_when_the_player_corrects_itself() {
        let l = Lyrics::parse("[00:10.00]A\n[00:12.00]B").unwrap();
        assert_eq!(l.at(11.7, Some(1)), Some(1));
        assert_eq!(l.at(9.8, Some(0)), Some(0));
        assert_eq!(l.at(11.2, Some(1)), Some(0), "going back for real");
        assert_eq!(l.at(11.7, Some(0)), Some(0));
    }
}

//! Which synced lyrics belong to the song that plays. Players and browsers name songs in a hundred ways, so a name is
//! read every way it can be meant, and what LRCLIB answers is scored. Rather no lyrics than those of another song.
use crate::search::{encode, fold};
use serde::Deserialize;

/// What the player tells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 0 when the player does not tell.
    pub seconds: f64,
    /// A browser plays it: the artist may be only the channel that posted the video.
    pub browser: bool,
}

/// One answer of LRCLIB.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Found {
    pub id: i64,
    #[serde(rename = "trackName")]
    pub title: Option<String>,
    #[serde(rename = "artistName")]
    pub artist: Option<String>,
    #[serde(rename = "albumName")]
    pub album: Option<String>,
    #[serde(rename = "duration")]
    pub seconds: Option<f64>,
    #[serde(rename = "syncedLyrics")]
    pub words: Option<String>,
}

/// One way to read the name of a song. The main artist is the first one.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    title: String,
    artists: Vec<String>,
    versions: Versions,
}

/// Good enough to stop asking.
pub const SURE: f64 = 90.0;
const ACCEPT: f64 = 72.0;
/// Without a length there is nothing that tells one version from another.
const ACCEPT_BLIND: f64 = 85.0;
const MOST_GAP: f64 = 8.0;
/// Without an artist who confirms it.
const MOST_GAP_ALONE: f64 = 3.0;
const OTHER_VERSION: f64 = 30.0;

/// Live, remix, acoustic: a set of the rows of `VERSIONS`.
type Versions = u16;
const LIVE: Versions = 1;
const ACOUSTIC: Versions = 1 << 2;
const VERSIONS: [&[&str]; 9] = [
    &["live", "en direct", "en vivo", "ao vivo", "concert"],
    &["remix", "rmx", "rework", "bootleg", "vip mix", "club mix", "dub mix"],
    &["acoustic", "acoustique", "acustico", "unplugged", "stripped"],
    &["instrumental", "karaoke", "backing track"],
    &["demo"],
    &["cover", "reprise"],
    &["sped up", "speed up", "spedup", "nightcore", "slowed", "reverb", "8d"],
    &["orchestral", "symphonic", "piano version"],
    &["acapella", "a cappella", "a capella"],
];

/// Every program that shows videos under the name of whoever posted them.
pub fn is_browser(app: &str) -> bool {
    let app = app.to_lowercase();
    let known = ["chrome", "msedge", "edge", "firefox", "308046b0af4a39cb", "opera", "brave", "vivaldi", "zen", "floorp", "librewolf", "waterfox", "thorium", "yandex", "chromium"];
    known.iter().any(|b| app.contains(b)) || app.split(|c: char| !c.is_alphanumeric()).any(|w| w == "arc")
}

/// What LRCLIB sent: one song or a list of them.
pub fn found(json: &str) -> Option<Vec<Found>> {
    if json.trim_start().starts_with('[') {
        serde_json::from_str(json).ok()
    } else {
        serde_json::from_str(json).ok().map(|f| vec![f])
    }
}

/// The addresses to ask, best first. Stop as soon as something is `SURE`.
pub fn asks(song: &Song, readings: &[Reading]) -> Vec<String> {
    const AT: &str = "https://lrclib.net/api";
    let mut out: Vec<String> = vec![];
    let mut add = |s: String| {
        if !out.contains(&s) {
            out.push(s);
        }
    };
    if readings.is_empty() {
        return vec![];
    }
    if !song.album.is_empty() && !song.artist.is_empty() && song.seconds > 0.0 {
        add(format!("{AT}/get?track_name={}&artist_name={}&album_name={}&duration={:.0}", encode(&song.title), encode(&song.artist), encode(&song.album), song.seconds));
    }
    let named: Vec<&Reading> = readings.iter().filter(|r| !r.artists.is_empty()).collect();
    for r in if named.is_empty() { readings.iter().collect() } else { named }.into_iter().take(2) {
        let who = r.artists.first().map(|a| format!("&artist_name={}", encode(a))).unwrap_or_default();
        add(format!("{AT}/search?track_name={}{who}", encode(&r.title)));
    }
    // Wider: the words of both together, then the titles alone.
    let main = &readings[0];
    let mut words: Vec<String> = vec![];
    for w in key(&format!("{} {}", main.artists.first().map_or("", |a| a), main.title)).split(' ') {
        if !words.iter().any(|x| x == w) {
            words.push(w.into());
        }
    }
    let mut wide = vec![words.join(" ")];
    let alone: Vec<String> = readings.iter().filter(|r| r.artists.is_empty()).map(|r| key(&r.title)).collect();
    wide.extend(if alone.is_empty() { vec![key(&readings.get(1).unwrap_or(main).title)] } else { alone });
    let mut seen: Vec<String> = vec![];
    for q in wide.into_iter().filter(|q| !q.is_empty()) {
        if !seen.contains(&q) && seen.len() < 3 {
            add(format!("{AT}/search?q={}", encode(&q)));
            seen.push(q);
        }
    }
    out
}

/// The ways a name can be meant: as it stands, « Artist - Title » and the other way round, « Artist「Title」 », and for a
/// video the title alone, whoever sings it.
pub fn readings(song: &Song) -> Vec<Reading> {
    let title = clean(&song.title);
    let artists = credit(&song.artist);
    let mut versions = title.versions | of_album(&song.album);
    let mut ways: Vec<(String, Vec<String>)> = vec![(title.core.clone(), [artists.clone(), title.guests.clone()].concat())];
    let mut titles = vec![title.core.clone()];
    if let Some((left, right)) = halves(&title.core) {
        let (l, r) = (clean(left), clean(right));
        versions |= r.versions;
        ways.push((r.core.clone(), [credit(left), r.guests, artists.clone()].concat()));
        ways.push((l.core.clone(), [credit(right), artists.clone()].concat()));
        titles.extend([l.core, r.core]);
    }
    if let Some((who, what)) = quoted(&title.core) {
        let what = clean(what).core;
        ways.push((what.clone(), [credit(who), artists.clone()].concat()));
        titles.push(what);
    }
    // Never for a music player, whose artist is the singer: another song of the same name and length would do otherwise.
    if artists.is_empty() || title.video || song.browser {
        ways.extend(titles.into_iter().map(|t| (t, vec![])));
    }
    let mut out: Vec<Reading> = vec![];
    for (title, who) in ways {
        let artists = distinct(who);
        let k = key(&title);
        if !k.is_empty() && !out.iter().any(|r| key(&r.title) == k && r.artists.first() == artists.first()) {
            out.push(Reading { title, artists, versions });
        }
    }
    // What was learnt last holds for every reading.
    out.iter_mut().for_each(|r| r.versions = versions);
    out
}

/// The best of `all` with synced words and its score out of 100, when one is good enough.
pub fn best<'a>(song: &Song, readings: &[Reading], all: &'a [Found]) -> Option<(&'a Found, f64)> {
    let mut best: Option<(&Found, f64)> = None;
    for f in all.iter().filter(|f| f.words.as_ref().is_some_and(|w| !w.trim().is_empty())) {
        for r in readings {
            let Some(s) = score(song, r, f) else { continue };
            if best.is_none_or(|b| s > b.1) && (!r.artists.is_empty() || one_singer(&r.title, all)) {
                best = Some((f, s));
            }
        }
    }
    best
}

/// Twenty songs are called « Someone Like You ». A title without an artist counts only when just one sings it.
fn one_singer(title: &str, all: &[Found]) -> bool {
    let k = key(title);
    let mut who = all.iter().filter(|f| alike(&k, &key(&clean(text(&f.title)).core)) >= 0.93).map(|f| {
        let names = credit(text(&f.artist));
        key(names.get(1).or(names.first()).map_or("", |n| n))
    });
    let first = who.next();
    who.all(|w| Some(&w) == first.as_ref())
}

fn text(s: &Option<String>) -> &str {
    s.as_deref().unwrap_or("")
}

/// Title 45, artist 35, length 15, all brought to 100; the album adds a little, another version costs a lot.
fn score(song: &Song, r: &Reading, f: &Found) -> Option<f64> {
    let title = clean(text(&f.title));
    let same_title = alike(&key(&r.title), &key(&title.core));
    if same_title < 0.75 {
        return None;
    }
    let (mut weight, mut total) = (45.0, 45.0 * same_title);
    if !r.artists.is_empty() {
        let same = same_artist(&r.artists, &[credit(text(&f.artist)), title.guests].concat(), text(&f.artist));
        if same < 0.6 {
            return None;
        }
        weight += 35.0;
        total += 35.0 * same;
    }
    let gap = f.seconds.filter(|s| *s > 0.0 && song.seconds > 0.0).map(|s| (s - song.seconds).abs());
    if let Some(gap) = gap {
        if gap > MOST_GAP {
            return None;
        }
        weight += 15.0;
        total += 15.0 * if gap <= 1.5 { 1.0 } else { 1.0 - (gap - 1.5) / (MOST_GAP - 1.5) * 0.7 };
    }
    let mut score = total / weight * 100.0;
    let album = text(&f.album);
    if !song.album.is_empty() && !album.is_empty() && alike(&key(&clean(&song.album).core), &key(&clean(album).core)) >= 0.8 {
        score += 5.0;
    }
    let other = (title.versions | of_album(album)) ^ r.versions;
    score -= other.count_ones().min(2) as f64 * OTHER_VERSION;
    if r.artists.is_empty() {
        if same_title < 0.93 || gap.is_none_or(|g| g > MOST_GAP_ALONE) {
            return None;
        }
        score -= 5.0;
    }
    (score >= if gap.is_some() { ACCEPT } else { ACCEPT_BLIND }).then_some(score.min(100.0))
}

/// The best pair of artists; a guest counts a little less than who the song is by.
fn same_artist(wanted: &[String], found: &[String], credit: &str) -> f64 {
    let mut best = alike(&key(&wanted[0]), &key(credit));
    for (i, w) in wanted.iter().enumerate() {
        for f in found {
            let s = alike(&key(w), &key(f));
            best = best.max(if i <= 1 { s } else { s * 0.9 });
        }
    }
    best
}

// Titles

#[derive(Debug, Default, PartialEq)]
struct Title {
    core: String,
    versions: Versions,
    guests: Vec<String>,
    /// It says itself that it names a video.
    video: bool,
}

const DASHES: [char; 3] = ['-', '–', '—'];
const BARS: [char; 5] = ['-', '–', '—', '|', '~'];
const QUOTES: [char; 7] = ['"', '\'', '“', '”', '«', '»', '’'];

/// « Get Lucky (feat. Pharrell Williams) - Radio Edit » is « Get Lucky » with Pharrell Williams.
fn clean(title: &str) -> Title {
    let mut t = Title::default();
    let whole = title.replace('\u{a0}', " ");
    let whole = whole.trim().trim_matches(QUOTES).trim();
    let core = brackets(whole, &mut t);
    let mut core = one_dash(&core);
    while let Some((left, cut)) = decoration(&core) {
        t.versions |= versions(&cut);
        t.video = true;
        core = left;
    }
    while let Some((left, tail)) = core.char_indices().rev().find_map(|(i, c)| spaced(&core, i, c, &DASHES)) {
        let guests = after_feat(tail, false);
        if guests.is_none() && !is_ending(tail) {
            break;
        }
        t.guests.extend(guests.map(credit).unwrap_or_default());
        t.versions |= versions(tail);
        core = left.to_string();
    }
    if let Some((left, who)) = inline_feat(&core) {
        t.guests.extend(credit(who));
        core = left.to_string();
    }
    t.core = squeeze(&core).trim_matches(|c: char| c.is_whitespace() || BARS.contains(&c) || c == ':').to_string();
    if t.core.is_empty() {
        t.core = squeeze(&whole.replace(['(', ')', '[', ']'], " "));
    }
    t
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Takes out everything in brackets and keeps what it tells. A title in 「」 stays unless it only says « video ».
fn brackets(s: &str, t: &mut Title) -> String {
    const OPEN: &str = "([{【（「『";
    const CLOSE: &str = ")]}】）」』";
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let end = OPEN.contains(c).then(|| {
            let mut depth = 1;
            after.char_indices().find(|(_, x)| {
                depth += OPEN.contains(*x) as i32 - CLOSE.contains(*x) as i32;
                depth == 0
            })
        });
        let Some((i, close)) = end.flatten() else {
            out.push(c);
            rest = after;
            continue;
        };
        let inside = &after[..i];
        let japanese = matches!(c, '「' | '『');
        if japanese && !is_kind(inside, true) {
            out.push(c);
            out.push_str(inside);
            out.push(close);
        } else {
            match after_feat(inside, true) {
                Some(who) => t.guests.extend(credit(who)),
                None => {
                    t.versions |= versions(inside);
                    let k = format!(" {} ", key(inside));
                    let says = ["official", "officiel", "video", "audio", "lyric", "lyrics", "mv", "m v", "amv", "gmv", "pv", "clip", "visualizer", "visualiser", "hd", "4k"];
                    t.video |= japanese || says.iter().any(|w| k.contains(&format!(" {w} ")));
                }
            }
            out.push(' ');
        }
        rest = &after[i + close.len_utf8()..];
    }
    out
}

/// « Title - - MV » is left once something between two dashes went.
fn one_dash(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let run = rest.find(|c: char| !c.is_whitespace() && !BARS.contains(&c)).unwrap_or(rest.len());
        if rest[..run].chars().filter(|c| BARS.contains(c)).count() > 1 {
            out.push_str(" - ");
        } else {
            out.push_str(&rest[..run]);
        }
        rest = &rest[run..];
        let word = rest.find(|c: char| c.is_whitespace() || BARS.contains(&c)).unwrap_or(rest.len());
        out.push_str(&rest[..word]);
        rest = &rest[word..];
    }
    out
}

/// Whether a text only says what kind of video this is.
fn is_kind(s: &str, japanese: bool) -> bool {
    let k = key(s);
    let mut k = k.as_str();
    while let Some(r) = ["anime ", "official ", "animated "].iter().find_map(|p| k.strip_prefix(p)) {
        k = r;
    }
    let kinds = "amv|gmv|mv|m v|pv|mmd|music video|lyric|lyrics|lyric video|lyrics video|video clip|video|audio|visualizer|visualiser|clip|clip officiel|video officielle|hd|4k|nightcore";
    kinds.split('|').any(|w| w == k) || (japanese && matches!(k, "official" | "歌詞"))
}

/// « Title | Official Video » or « AMV - Title »: the title without that, and what went.
fn decoration(s: &str) -> Option<(String, String)> {
    let marks = |c: char| BARS.contains(&c) || c == ':';
    if let Some((i, c)) = s.char_indices().rev().find(|(_, c)| marks(*c)) {
        let tail = &s[i + c.len_utf8()..];
        if is_kind(tail, false) {
            return Some((s[..i].trim_end().to_string(), tail.to_string()));
        }
    }
    let end = s.trim_end();
    if let Some((left, last)) = end.rsplit_once(char::is_whitespace) {
        if matches!(last.to_ascii_lowercase().as_str(), "amv" | "gmv" | "pv" | "mmd") && !left.trim().is_empty() {
            return Some((left.trim_end().to_string(), last.to_string()));
        }
    }
    let (i, c) = s.char_indices().find(|(_, c)| marks(*c))?;
    let head = key(&s[..i]);
    matches!(head.strip_prefix("anime ").unwrap_or(&head), "amv" | "gmv" | "mv" | "pv" | "mmd" | "nightcore").then(|| (s[i + c.len_utf8()..].trim_start().to_string(), head))
}

/// The two sides of the mark `c` at `i`, when it stands between spaces.
fn spaced<'a>(s: &'a str, i: usize, c: char, marks: &[char]) -> Option<(&'a str, &'a str)> {
    let (left, right) = (&s[..i], &s[i + c.len_utf8()..]);
    (marks.contains(&c) && left.ends_with(char::is_whitespace) && right.starts_with(char::is_whitespace)).then(|| (left.trim(), right.trim()))
}

/// Whether what follows a dash says a version, as music services write it: « Remastered 2011 », « Radio Edit », « Live at
/// Wembley », « From "Frozen" ». A title that only begins like one stays: « Oasis - Live Forever ».
fn is_ending(tail: &str) -> bool {
    let k = key(tail);
    let w: Vec<&str> = k.split(' ').collect();
    let year = |s: &str| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit());
    let mut r = &w[(year(w[0]) as usize)..];
    if r.first().is_some_and(|x| matches!(*x, "digital" | "digitally")) {
        r = &r[1..];
    }
    if r.first().is_some_and(|x| matches!(*x, "remaster" | "remastered")) && r[1..].iter().all(|x| year(x) || *x == "version") {
        return true;
    }
    if w.last().is_some_and(|x| matches!(*x, "version" | "edit" | "remix" | "rmx" | "mix")) {
        return true;
    }
    if w[0] == "live" {
        return w.len() == 1 || matches!(w[1], "at" | "in" | "from" | "on" | "au" | "aux" | "a" | "en");
    }
    if let Some(from) = tail.get(..4).filter(|f| f.eq_ignore_ascii_case("from")).map(|_| tail[4..].trim_start()) {
        return from.starts_with(QUOTES);
    }
    let mut end = w.len();
    if end > 1 && year(w[end - 1]) {
        end -= 1;
    }
    matches!(w[..end].join(" ").as_str(), "acoustic" | "instrumental" | "demo" | "mono" | "stereo" | "unplugged" | "sped up" | "slowed" | "slowed reverb" | "slowed and reverb" | "bonus track")
}

/// Whom « feat. X » names, at the start of a text. `wide`: in brackets « with X » says the same.
fn after_feat(s: &str, wide: bool) -> Option<&str> {
    let s = s.trim();
    let low = s.to_ascii_lowercase();
    let words: &[&str] = if wide { &["feat", "ft", "featuring", "with", "avec", "prod by", "prod. by"] } else { &["feat", "ft", "featuring"] };
    words.iter().find_map(|w| {
        let r = low.strip_prefix(w)?;
        let r = if w.ends_with('t') && r.starts_with('.') { &r[1..] } else { r };
        let who = s[s.len() - r.len()..].trim_start();
        (!who.is_empty() && (r.starts_with(char::is_whitespace) || low[..low.len() - r.len()].ends_with('.'))).then_some(who)
    })
}

fn inline_feat(s: &str) -> Option<(&str, &str)> {
    s.char_indices().filter(|(i, c)| *i > 0 && c.is_whitespace()).find_map(|(i, _)| after_feat(&s[i..], false).map(|who| (s[..i].trim(), who))).filter(|(l, _)| !l.is_empty())
}

/// « Artist - Title », « Title | Artist », « Artist // Title »: the first mark counts.
fn halves(s: &str) -> Option<(&str, &str)> {
    s.char_indices().find_map(|(i, c)| spaced(s, i, c, &BARS).or_else(|| s[i..].strip_prefix("//").map(|r| (s[..i].trim(), r.trim())))).filter(|(l, r)| !l.is_empty() && !r.is_empty())
}

/// « Artist「Title」 » and « Artist "Title" ».
fn quoted(s: &str) -> Option<(&str, &str)> {
    let (i, c) = s.char_indices().find(|(_, c)| "「『\"“".contains(*c))?;
    let inside = &s[i + c.len_utf8()..];
    let end = inside.find(|c| "」』\"”".contains(c))?;
    let (who, what) = (s[..i].trim(), inside[..end].trim());
    (!who.is_empty() && !what.is_empty()).then_some((who, what))
}

fn versions(s: &str) -> Versions {
    let k = format!(" {} ", key(s));
    VERSIONS.iter().enumerate().filter(|(_, words)| words.iter().any(|w| k.contains(&format!(" {w} ")))).fold(0, |v, (i, _)| v | 1 << i)
}

/// « Live at Wembley », « MTV Unplugged »: the name of an album tells the version of all its songs.
fn of_album(album: &str) -> Versions {
    if album.is_empty() {
        return 0;
    }
    let k = key(album);
    let w: Vec<&str> = k.split(' ').collect();
    let live = w[0] == "live"
        || w.last() == Some(&"live")
        || w.windows(2).any(|p| p[0] == "live" && matches!(p[1], "at" | "in" | "from" | "on" | "a" | "au" | "aux" | "en"))
        || w.windows(2).any(|p| p == ["en", "concert"]);
    clean(album).versions | if live { LIVE } else { 0 } | if k.contains("unplugged") { ACOUSTIC } else { 0 }
}

// Artists

/// The whole credit first, for « Tyler, The Creator » is one, then everyone in it.
fn credit(s: &str) -> Vec<String> {
    let mut s = s.trim();
    // The names YouTube gives the channels of artists.
    if let Some(r) = s.len().checked_sub(5).and_then(|n| s.get(n..).filter(|e| e.eq_ignore_ascii_case("topic")).map(|_| s[..n].trim_end())) {
        s = r.strip_suffix('-').map_or(s, str::trim_end);
    }
    if let Some(r) = s.len().checked_sub(4).and_then(|n| s.get(n..).filter(|e| e.eq_ignore_ascii_case("vevo")).map(|_| s[..n].trim_end())) {
        s = r;
    }
    if s.is_empty() {
        return vec![];
    }
    let mut out = vec![s.to_string()];
    for part in s.split([',', ';', '&', '+', '/']) {
        let words: Vec<&str> = part.split_whitespace().collect();
        let mut from = 0;
        for i in 1..words.len().saturating_sub(1) {
            if i > from && matches!(words[i].to_lowercase().as_str(), "feat" | "feat." | "ft" | "ft." | "featuring" | "with" | "x" | "×" | "vs" | "vs." | "et") {
                out.push(words[from..i].join(" "));
                from = i + 1;
            }
        }
        out.push(words[from..].join(" "));
    }
    distinct(out)
}

fn distinct(names: Vec<String>) -> Vec<String> {
    let mut keys: Vec<String> = vec![];
    names
        .into_iter()
        .filter(|n| {
            let k = key(n);
            let new = !k.is_empty() && !keys.contains(&k);
            keys.push(k);
            new
        })
        .collect()
}

// Comparing

/// How a text is compared: small letters without accents, « & » as « and », every other mark a space.
fn key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str(if out.ends_with(' ') || out.is_empty() { "and " } else { " and " }),
            // « don’t » and « dont » are the same; so is an accent that comes as a letter of its own.
            '\'' | '’' | '`' | '´' | '\u{300}'..='\u{36f}' => {}
            c if c.is_alphanumeric() => out.push(fold(c)),
            _ if !out.is_empty() && !out.ends_with(' ') => out.push(' '),
            _ => {}
        }
    }
    out.truncate(out.trim_end().len());
    out
}

/// How alike two keys are, 0 to 1: a slip of a letter, words in another order, or one inside the other.
fn alike(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let tight = |s: &str| s.chars().filter(|c| *c != ' ').collect::<Vec<char>>();
    let (x, y) = (tight(a), tight(b));
    if x == y {
        return 0.97;
    }
    let edits = 1.0 - distance(&x, &y) as f64 / x.len().max(y.len()).min(LONGEST) as f64;
    let set = |s: &str| s.split(' ').map(String::from).collect::<std::collections::BTreeSet<_>>();
    let (wa, wb) = (set(a), set(b));
    let words = 2.0 * wa.intersection(&wb).count() as f64 / (wa.len() + wb.len()) as f64;
    let (short, long) = if x.len() <= y.len() { (&x, &y) } else { (&y, &x) };
    let inside = if short.len() >= 4 && long.windows(short.len()).any(|w| w == short.as_slice()) { 0.6 + 0.3 * short.len() as f64 / long.len() as f64 } else { 0.0 };
    edits.max(words).max(inside)
}

/// Longer than any name; keeps `distance` cheap whatever a web page calls itself.
const LONGEST: usize = 120;

/// Levenshtein.
fn distance(a: &[char], b: &[char]) -> usize {
    let (a, b) = (&a[..a.len().min(LONGEST)], &b[..b.len().min(LONGEST)]);
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let here = (corner + (x != y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], here);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(title: &str, artist: &str, album: &str, seconds: f64) -> Song {
        Song { title: title.into(), artist: artist.into(), album: album.into(), seconds, browser: false }
    }
    fn video(title: &str, channel: &str, seconds: f64) -> Song {
        Song { browser: true, ..song(title, channel, "", seconds) }
    }
    fn hit(id: i64, title: &str, artist: &str, album: &str, seconds: f64) -> Found {
        Found { id, title: Some(title.into()), artist: Some(artist.into()), album: Some(album.into()), seconds: Some(seconds), words: Some("[00:01.00]la".into()) }
    }
    fn pick(s: &Song, all: &[Found]) -> Option<i64> {
        best(s, &readings(s), all).map(|(f, _)| f.id)
    }
    fn core(s: &str) -> String {
        clean(s).core
    }

    #[test]
    fn titles_lose_what_players_add() {
        for (from, to) in [
            ("Get Lucky (feat. Pharrell Williams) - Radio Edit", "Get Lucky"),
            ("Here Comes The Sun - Remastered 2009", "Here Comes The Sun"),
            ("Heroes - 2017 Remaster", "Heroes"),
            ("Bohemian Rhapsody - Live at Wembley", "Bohemian Rhapsody"),
            ("Let It Go - From \"Frozen\"", "Let It Go"),
            ("Umbrella ft. JAY-Z", "Umbrella"),
            ("Blinding Lights [Official Video] (4K)", "Blinding Lights"),
            ("Blinding Lights | Official Lyric Video", "Blinding Lights"),
            ("AMV - Unravel", "Unravel"),
            ("Unravel「AMV」", "Unravel"),
            ("Song (one (two) three) End", "Song End"),
            ("Smooth (", "Smooth ("),
            ("Creep (Acoustic)", "Creep"),
            ("(What's the Story)", "What's the Story"),
            ("  \"Quoted\"  ", "Quoted"),
            ("Song - Jay-Z Remix", "Song"),
            ("Song - Slowed + Reverb", "Song"),
        ] {
            assert_eq!(core(from), to, "{from}");
        }
    }
    #[test]
    fn titles_that_only_look_like_an_ending_stay() {
        for t in ["Oasis - Live Forever", "Anti-Hero", "Live and Let Die", "Lift Off", "Left - Right", "24/7", "From Me to You", "a-ha", "Video Killed the Radio Star", "紅蓮華"] {
            assert_eq!(core(t), t);
        }
    }
    #[test]
    fn what_was_taken_out_is_remembered() {
        let t = clean("Get Lucky (feat. Pharrell Williams & Nile Rodgers) - Live in Paris");
        assert_eq!((t.versions, t.video), (LIVE, false));
        assert_eq!(t.guests, ["Pharrell Williams & Nile Rodgers", "Pharrell Williams", "Nile Rodgers"]);
        assert!(clean("X (Official Video)").video && !clean("X (Deluxe)").video);
        assert_eq!(versions("Acoustic Live Version"), LIVE | ACOUSTIC);
        assert_eq!((versions("Alive"), versions("Olive")), (0, 0));
        assert_eq!((of_album("Live at Wembley"), of_album("MTV Unplugged in New York"), of_album("Live"), of_album("Alive 2007")), (LIVE, ACOUSTIC, LIVE, 0));
    }
    #[test]
    fn credits_are_taken_apart() {
        assert_eq!(credit("Tyler, The Creator"), ["Tyler, The Creator", "Tyler", "The Creator"]);
        assert_eq!(credit("Drake x Future feat. Rihanna"), ["Drake x Future feat. Rihanna", "Drake", "Future", "Rihanna"]);
        assert_eq!((credit("Coldplay - Topic"), credit("AdeleVEVO"), credit("Topic")), (vec!["Coldplay".to_string()], vec!["Adele".to_string()], vec!["Topic".to_string()]));
        assert_eq!(credit("X Ambassadors"), ["X Ambassadors"]);
        assert!(credit("  ").is_empty() && credit("VEVO").is_empty());
    }
    #[test]
    fn keys_and_likeness() {
        assert_eq!(key("  Beyoncé & JAY‐Z — Don’t! "), "beyonce and jay z dont");
        assert_eq!(key("Cafe\u{301}&co"), "cafe and co");
        assert_eq!(key("!!!"), "");
        assert_eq!(alike("ac dc", "acdc"), 0.97);
        assert!(alike("someone like you", "someone like u") > 0.8);
        assert!(alike("hello", "goodbye") < 0.5);
        assert_eq!(distance(&['a', 'b', 'c'], &['b', 'c', 'd', 'e']), 3);
        assert_eq!((distance(&[], &['a']), distance(&['a'], &[])), (1, 1));
    }
    #[test]
    fn a_plain_song_is_found() {
        let s = song("Yellow", "Coldplay", "Parachutes", 267.0);
        let all = [hit(1, "Yellow (Live)", "Coldplay", "Live 2003", 268.0), hit(2, "Yellow", "Coldplay", "Parachutes", 266.8), hit(3, "Yellow", "Somebody Else", "", 267.0)];
        assert_eq!(pick(&s, &all), Some(2));
        assert_eq!(best(&s, &readings(&s), &all).unwrap().1, 100.0);
        assert_eq!(pick(&s, &all[..1]), None, "a concert is another song to sing along");
        assert_eq!(pick(&s, &all[2..]), None);
    }
    #[test]
    fn another_length_is_another_recording() {
        let s = song("Yellow", "Coldplay", "", 267.0);
        assert_eq!(pick(&s, &[hit(1, "Yellow", "Coldplay", "", 276.0)]), None);
        assert_eq!(pick(&s, &[hit(1, "Yellow", "Coldplay", "", 270.0)]), Some(1));
        assert_eq!(pick(&song("Yellow", "Coldplay", "", 0.0), &[hit(1, "Yellow", "Coldplay", "", 270.0)]), Some(1), "no length told, but both names fit");
    }
    #[test]
    fn a_remix_needs_the_remix() {
        let all = [hit(1, "Midnight City", "M83", "", 243.0), hit(2, "Midnight City - Eric Prydz Remix", "M83", "", 243.0)];
        assert_eq!(pick(&song("Midnight City (Eric Prydz Remix)", "M83", "", 243.0), &all), Some(2));
        assert_eq!(pick(&song("Midnight City", "M83", "", 243.0), &all), Some(1));
    }
    #[test]
    fn videos_name_the_artist_in_the_title() {
        let all = [hit(1, "Blinding Lights", "The Weeknd", "After Hours", 200.0)];
        for t in ["The Weeknd - Blinding Lights (Official Audio)", "Blinding Lights | The Weeknd", "The Weeknd「Blinding Lights」", "The Weeknd \"Blinding Lights\" [HD]"] {
            assert_eq!(pick(&video(t, "SomeChannel", 201.0), &all), Some(1), "{t}");
        }
    }
    #[test]
    fn a_title_alone_counts_only_when_one_sings_it() {
        let one = [hit(1, "Unravel", "TK from Ling Tosite Sigure", "", 238.0)];
        assert_eq!(pick(&video("Unravel - Tokyo Ghoul [AMV]", "AnimeChannel", 238.0), &one), Some(1));
        let two = [one[0].clone(), hit(2, "Unravel", "Someone", "", 300.0)];
        assert_eq!(pick(&video("Unravel - Tokyo Ghoul [AMV]", "AnimeChannel", 238.0), &two), None);
        assert_eq!(pick(&song("Unravel", "Another Band", "", 238.0), &one), None, "a music player knows who sings");
    }
    #[test]
    fn songs_without_times_do_not_count() {
        let mut f = hit(1, "Yellow", "Coldplay", "", 267.0);
        f.words = None;
        assert_eq!(pick(&song("Yellow", "Coldplay", "", 267.0), &[f]), None);
    }
    #[test]
    fn what_is_asked_and_in_which_order() {
        let s = song("Yellow", "Coldplay", "Parachutes", 267.4);
        let a = asks(&s, &readings(&s));
        assert_eq!(a[0], "https://lrclib.net/api/get?track_name=Yellow&artist_name=Coldplay&album_name=Parachutes&duration=267");
        assert_eq!(a[1..], ["https://lrclib.net/api/search?track_name=Yellow&artist_name=Coldplay", "https://lrclib.net/api/search?q=coldplay%20yellow", "https://lrclib.net/api/search?q=yellow"]);
        let s = song("", "", "", 0.0);
        assert!(asks(&s, &readings(&s)).is_empty());
        let s = video("A - B (Official Video)", "C", 100.0);
        assert!(asks(&s, &readings(&s)).len() <= 6);
    }
    #[test]
    fn answers_are_read_with_holes_in_them() {
        let one = found(r#"{"id":3,"trackName":"A","artistName":null,"duration":12.5,"instrumental":false,"syncedLyrics":"[00:01.00]x"}"#).unwrap();
        assert_eq!((one.len(), one[0].id, one[0].artist.clone(), one[0].seconds), (1, 3, None, Some(12.5)));
        assert_eq!(found(r#"[{"id":1},{"id":2,"syncedLyrics":null}]"#).unwrap().len(), 2);
        assert_eq!((found("[]"), found("<html>")), (Some(vec![]), None));
    }
    #[test]
    fn browsers() {
        assert!(["Chrome", "MSEdge", "308046B0AF4A39CB", "TheBrowserCompany.Arc_xyz"].iter().all(|a| is_browser(a)));
        assert!(!["Spotify.exe", "SpotifyAB.SpotifyMusic", "Microsoft.ZuneMusic", "foobar2000.exe", "March"].iter().any(|a| is_browser(a)));
    }
    #[test]
    fn strange_names_do_not_break_anything() {
        for t in ["-", " - ", "()", "((((", "))))", "「", "- - -", "feat.", "ft. ", "//", "\"", "é", "Ⅷ - ﷽", "a -", "- a", "|", "from", "From \"", "live", "İ - ß", "\u{300}", "2011", "2011 - 2012"]
        {
            for by in ["", "x", "- Topic", "&", "vevo", "Ünï"] {
                let s = Song { browser: true, ..song(t, by, t, 10.0) };
                let r = readings(&s);
                let _ = (asks(&s, &r), best(&s, &r, &[hit(1, t, by, t, 10.0), hit(2, by, t, by, 10.0)]));
            }
        }
    }
}

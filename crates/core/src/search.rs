//! Ranking for Start and Alt+Tab: accent-blind, forgiving, and fast enough to run on every key.

pub fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ă' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' | 'ľ' | 'ĺ' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ő' => 'o',
        'ř' | 'ŕ' => 'r',
        'ś' | 'š' | 'ß' | 'ș' | 'ş' => 's',
        'ť' | 'ț' | 'ţ' => 't',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' | 'ű' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// Higher is better; `None` when `query` does not match. Every query word must match somewhere.
pub fn score(query: &str, name: &str) -> Option<i32> {
    let name: Vec<char> = name.chars().collect();
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut total = 0;
    let mut any = false;
    for word in query.split_whitespace() {
        any = true;
        let q: Vec<char> = word.chars().map(fold).collect();
        total += word_score(&q, &low, &start)?;
    }
    any.then_some(total - (low.len() as i32) / 4)
}

fn word_score(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Option<i32> {
    let n = q.len();
    if n > low.len() {
        return None;
    }
    let mut best: Option<i32> = None;
    for i in 0..=low.len() - n {
        if low[i..i + n] == *q {
            let s = if i == 0 && n == low.len() {
                1000
            } else if i == 0 {
                800
            } else if start(i) {
                600
            } else {
                300 - i.min(40) as i32
            };
            best = best.max(Some(s + n as i32 * 4));
        }
    }
    if best.is_some() {
        return best;
    }
    // Initials: "vsc" finds Visual Studio Code.
    let initials: Vec<char> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).map(|i| low[i]).collect();
    if n >= 2 && initials.starts_with(q) {
        return Some(500 + n as i32 * 4);
    }
    // Letters in order, starting at a word, without big holes.
    if n < 3 {
        return None;
    }
    (0..low.len())
        .filter(|&i| low[i] == q[0] && start(i))
        .filter_map(|s| {
            let (mut at, mut gaps) = (s, 0i32);
            for &c in &q[1..] {
                let next = low[at + 1..].iter().position(|&x| x == c)?;
                gaps += next as i32;
                at += next + 1;
            }
            (gaps <= n as i32).then_some(200 - gaps * 15)
        })
        .max()
}

/// The letters of `name` that `query` means, as ranges of them in their order: the ones `score` has counted.
pub fn lit(query: &str, name: &str) -> Vec<(usize, usize)> {
    let name: Vec<char> = name.chars().collect();
    let low: Vec<char> = name.iter().map(|&c| fold(c)).collect();
    let start = |i: usize| i == 0 || !low[i - 1].is_alphanumeric() || (name[i].is_uppercase() && name[i - 1].is_lowercase()) || (low[i].is_ascii_digit() && !low[i - 1].is_ascii_digit());
    let mut on = vec![false; low.len()];
    for word in query.split_whitespace() {
        let q: Vec<char> = word.chars().map(fold).collect();
        word_lit(&q, &low, &start).into_iter().for_each(|i| on[i] = true);
    }
    let mut out: Vec<(usize, usize)> = vec![];
    for i in (0..on.len()).filter(|i| on[*i]) {
        match out.last_mut() {
            Some(l) if l.1 == i => l.1 = i + 1,
            _ => out.push((i, i + 1)),
        }
    }
    out
}
/// The same ways in the same order as `word_score`.
fn word_lit(q: &[char], low: &[char], start: &dyn Fn(usize) -> bool) -> Vec<usize> {
    let n = q.len();
    if n == 0 || n > low.len() {
        return vec![];
    }
    let whole: Vec<usize> = (0..=low.len() - n).filter(|&i| low[i..i + n] == *q).collect();
    if let Some(i) = whole.iter().find(|i| start(**i)).or(whole.first()) {
        return (*i..i + n).collect();
    }
    let initials: Vec<usize> = (0..low.len()).filter(|&i| low[i].is_alphanumeric() && start(i)).collect();
    if n >= 2 && initials.len() >= n && initials.iter().zip(q).all(|(i, c)| low[*i] == *c) {
        return initials[..n].to_vec();
    }
    let follow = |s: usize| {
        let mut v = vec![s];
        for c in &q[1..] {
            let at = *v.last()?;
            v.push(at + 1 + low[at + 1..].iter().position(|x| x == c)?);
        }
        Some(v)
    };
    let gaps = |v: &Vec<usize>| v[n - 1] - v[0] + 1 - n;
    (0..low.len()).filter(|&i| n >= 3 && low[i] == q[0] && start(i)).filter_map(follow).filter(|v| gaps(v) <= n).min_by_key(gaps).unwrap_or_default()
}

/// The folders people keep their own things in.
const OWN: [&str; 7] = ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive"];
/// What a file is worth among everything else that was found: by its name, and a little by where it is. `None` when only its
/// folder answers. `home` is the folder of the user.
pub fn file_score(query: &str, name: &str, path: &str, home: &str) -> Option<i32> {
    // `report` is all of `report.pdf`.
    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
    let s = score(query, name).max(score(query, stem))? / 2;
    let inside = path.get(..home.len()).filter(|h| !home.is_empty() && h.eq_ignore_ascii_case(home)).map(|_| path[home.len()..].trim_start_matches('\\'));
    let folders: Vec<&str> = inside.unwrap_or(path).split('\\').collect();
    let own = inside.is_some() && OWN.iter().any(|o| folders[0].eq_ignore_ascii_case(o));
    let deep = (folders.len() as i32 - 3).clamp(0, 8) * 6;
    Some(s + if own { 30 } else { 0 } - deep - if inside.is_none() { 40 } else { 0 })
}

/// `yt lofi` and friends. Returns the label and the address.
pub fn shortcut(query: &str) -> Option<(&'static str, String)> {
    let (key, rest) = query.trim().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let (name, base) = match key.to_lowercase().as_str() {
        "yt" => ("YouTube", "https://www.youtube.com/results?search_query="),
        "gh" => ("GitHub", "https://github.com/search?q="),
        "wiki" | "w" => ("Wikipedia", "https://en.wikipedia.org/w/index.php?search="),
        "maps" => ("Google Maps", "https://www.google.com/maps/search/"),
        "so" => ("Stack Overflow", "https://stackoverflow.com/search?q="),
        "crates" => ("crates.io", "https://crates.io/search?q="),
        _ => return None,
    };
    Some((name, format!("{base}{}", encode(rest))))
}

pub fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// `example.com/x` typed into search is an address, `file.txt` is not.
pub fn as_url(q: &str) -> Option<String> {
    let q = q.trim();
    if q.contains(char::is_whitespace) {
        return None;
    }
    if ["https://", "http://"].iter().any(|s| q.get(..s.len()).is_some_and(|b| b.eq_ignore_ascii_case(s))) {
        return (q.len() > 10).then(|| q.to_string());
    }
    let host = q.split(['/', '?', '#']).next()?;
    let (host, port) = host.split_once(':').unwrap_or((host, "443"));
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    let known = ["com", "org", "net", "io", "dev", "pl", "eu", "de", "uk", "app", "ai", "gg", "tv", "me", "co", "gov", "edu", "xyz", "rs"];
    (host.contains('.') && !host.starts_with('.') && !host.contains('@') && port.parse::<u16>().is_ok() && known.contains(&tld.as_str())).then(|| format!("https://{q}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn best<'a>(q: &str, names: &[&'a str]) -> Option<&'a str> {
        names.iter().filter_map(|n| score(q, n).map(|s| (s, *n))).max_by_key(|x| x.0).map(|x| x.1)
    }
    #[test]
    fn ranks() {
        let apps = ["Visual Studio Code", "Discord", "Disk Cleanup", "Microsoft Edge", "Settings", "Źródło", "Paint 3D", "Notepad++", "Steam"];
        assert_eq!(best("disc", &apps), Some("Discord"));
        assert_eq!(best("vsc", &apps), Some("Visual Studio Code"));
        assert_eq!(best("code", &apps), Some("Visual Studio Code"));
        assert_eq!(best("zrodlo", &apps), Some("Źródło"));
        assert_eq!(best("edge mic", &apps), Some("Microsoft Edge"));
        assert_eq!(best("dscrd", &apps), Some("Discord"));
        assert_eq!(best("qqq", &apps), None);
        assert_eq!(best("", &apps), None);
        assert!(score("steam", "Steam") > score("steam", "Steam Support Center"));
    }
    #[test]
    fn accents_need_not_be_typed() {
        for (typed, name) in
            [("priklad", "Příklad"), ("tazky", "Ťažký"), ("dabel", "Ďábel"), ("lubica", "Ľubica"), ("erzsebet furdo", "Erzsébet Fürdő"), ("stiri tari", "Știri Țări"), ("dorde", "Đorđe")]
        {
            assert!(score(typed, name).is_some(), "{typed}");
            assert_eq!(score(typed, name), score(name, name), "{typed}");
        }
    }
    #[test]
    fn the_letters_that_were_meant_light_up() {
        let show = |q: &str, name: &str| {
            let on = lit(q, name);
            name.chars().enumerate().map(|(i, c)| if on.iter().any(|r| (r.0..r.1).contains(&i)) { c } else { '.' }).collect::<String>()
        };
        assert_eq!(show("disc", "Discord"), "Disc...");
        assert_eq!(show("code", "Visual Studio Code"), "..............Code");
        assert_eq!(show("vsc", "Visual Studio Code"), "V......S......C...");
        assert_eq!(show("dscrd", "Discord"), "D.sc.rd");
        assert_eq!(show("zrodlo", "Źródło"), "Źródło");
        // The start of a word before the middle of one.
        assert_eq!(show("an", "Pan and zoom"), "....an......");
        assert_eq!(show("edge mic", "Microsoft Edge"), "Mic.......Edge");
        assert_eq!((show("qqq", "Paint"), show("", "Paint"), show("paint 3d", "Paint")), (".....".into(), ".....".into(), "Paint".into()));
        // Whatever has a score has something to light up.
        for n in ["Visual Studio Code", "Discord", "Paint 3D", "Notepad++", "Źródło", "7-Zip"] {
            for q in ["vsc", "dscd", "pa", "3d", "note", "zip", "7", "od", "zd"] {
                assert_eq!(score(q, n).is_some(), !lit(q, n).is_empty(), "{q} in {n}");
            }
        }
    }
    #[test]
    fn a_file_counts_by_its_name_and_its_place() {
        let home = r"C:\Users\ada";
        let of = |q: &str, path: &str| file_score(q, path.rsplit('\\').next().unwrap(), path, home);
        let near = of("report", r"C:\Users\ada\Documents\report.pdf").unwrap();
        assert!(near > of("report", r"C:\Users\ada\Documents\a\b\c\d\report.pdf").unwrap());
        assert!(near > of("report", r"C:\Users\ada\dev\report.pdf").unwrap());
        assert!(near > of("report", r"D:\backup\report.pdf").unwrap());
        assert!(of("report", r"D:\backup\report.pdf").unwrap() > of("report", r"C:\Users\ada\Documents\my old report.pdf").unwrap());
        // The name of an app that begins like this is still the better answer.
        assert!(score("report", "Report Builder").unwrap() > near);
        assert_eq!(of("report", r"C:\Users\ada\reports\x.pdf"), None);
    }
    #[test]
    fn urls_and_shortcuts() {
        assert_eq!(as_url("github.com/x").as_deref(), Some("https://github.com/x"));
        assert_eq!(as_url("notes.txt"), None);
        assert_eq!(as_url("hello world.com"), None);
        for q in ["GITHUB.COM", "example.com:8443/x", "example.com?q=a.b", "example.com#top"] {
            assert_eq!(as_url(q), Some(format!("https://{q}")));
        }
        assert_eq!(as_url("HTTPS://Example.com").as_deref(), Some("HTTPS://Example.com"));
        for q in ["ola@example.com", "example.com:x", "example.com:", "example.com:99999", "notes.txt?a.com", ".com:80", "https://"] {
            assert_eq!(as_url(q), None, "{q}");
        }
        assert_eq!(shortcut("yt lo fi").unwrap().1, "https://www.youtube.com/results?search_query=lo%20fi");
        assert_eq!(encode("zażółć"), "za%C5%BC%C3%B3%C5%82%C4%87");
    }
}

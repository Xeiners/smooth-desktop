//! The way to a link on a Send server (<https://github.com/timvisee/send>): what is said to it, and how a file is cut up so that
//! only whoever has the link can read it. The secret is in the part of the link that browsers keep to themselves.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Where links are made: the public server of the project.
pub const SERVER: &str = "https://send.vis.ee";
/// The most that server takes.
pub const MOST: u64 = 2_684_354_560;
/// How often a file may be fetched before the server drops it.
pub const FETCHES: u32 = 20;
/// Hours a link may live, for the user to choose from.
pub const LIVES: [u32; 4] = [1, 12, 24, 72];

/// One encrypted piece, and what of the file is in it: the rest is a mark of where it ends and its seal.
pub const PIECE: usize = 65_536;
pub const TEXT: usize = PIECE - SEAL - 1;
pub const SEAL: usize = 16;

/// What goes before the first piece: the salt, how long the pieces are, and that the key has no name.
pub fn head(salt: &[u8; 16]) -> [u8; 21] {
    let mut h = [0; 21];
    h[..16].copy_from_slice(salt);
    h[16..20].copy_from_slice(&(PIECE as u32).to_be_bytes());
    h
}
/// The number of a piece is part of what it is sealed with, so none can be moved or left out.
pub fn nonce(base: &[u8; 12], n: u32) -> [u8; 12] {
    let mut out = *base;
    out.iter_mut().skip(8).zip(n.to_be_bytes()).for_each(|(o, b)| *o ^= b);
    out
}
/// Ends the text of a piece before it is sealed: all but the last are full.
pub fn end(text: &mut Vec<u8>, last: bool) {
    text.push(if last { 2 } else { 1 });
}
/// How many bytes travel for a file of that size.
pub fn travels(size: u64) -> u64 {
    let pieces = size.div_ceil(TEXT as u64).max(1);
    21 + size + pieces * (SEAL as u64 + 1)
}

/// What the page behind the link shows about the file; sealed as well.
pub fn about(name: &str, size: u64, mime: &str) -> String {
    json!({ "name": name, "size": size, "type": mime, "manifest": { "files": [{ "name": name, "size": size, "type": mime }] } }).to_string()
}
pub fn hello(about: &[u8], key: &[u8], hours: u32) -> String {
    json!({
        "fileMetadata": b64(about),
        "authorization": format!("send-v1 {}", b64(key)),
        "bearer": null,
        "timeLimit": hours * 3600,
        "dlimit": FETCHES,
    })
    .to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// The page of the file, without the secret.
    Page(String),
    Done,
    /// It will not, and says so with a number as in HTTP.
    No(u16),
    Unclear,
}
pub fn answer(text: &str) -> Answer {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Answer::Unclear };
    if let Some(e) = v.get("error") {
        return Answer::No(e.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(500));
    }
    match v.get("url").and_then(Value::as_str) {
        Some(u) if u.starts_with("https://") => Answer::Page(u.into()),
        _ if v.get("ok").and_then(Value::as_bool) == Some(true) => Answer::Done,
        _ => Answer::Unclear,
    }
}
pub fn link(page: &str, secret: &[u8]) -> String {
    format!("{}#{}", page.split('#').next().unwrap_or(page), b64(secret))
}

/// Base64 as it goes into addresses, without the signs that fill it up.
pub fn b64(b: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..=c.len()).for_each(|i| out.push(ABC[(v >> (18 - 6 * i) & 63) as usize] as char));
    }
    out
}

/// A link that was made, kept until it no longer works.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sent {
    pub name: String,
    pub size: u64,
    pub link: String,
    /// Seconds in UTC.
    pub ends: i64,
}
pub fn alive(all: &mut Vec<Sent>, now: i64) -> bool {
    let was = all.len();
    all.retain(|s| s.ends > now);
    was != all.len()
}

/// How long to wait before trying again. A server in trouble is asked a few times, a missing network for as long as it takes.
pub fn wait(tries: u32) -> u64 {
    (2u64 << tries.min(5)).min(60)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_get_plain_letters() {
        for (b, s) in [(&b""[..], ""), (b"f", "Zg"), (b"fo", "Zm8"), (b"foo", "Zm9v"), (b"foob", "Zm9vYg"), (&[0xfb, 0xff, 0xfe], "-__-")] {
            assert_eq!(b64(b), s);
        }
        assert_eq!(link("https://send.example/download/ab/#x", &[0; 16]), format!("https://send.example/download/ab/#{}", "A".repeat(22)));
    }
    #[test]
    fn pieces_are_numbered_and_ended() {
        let base = [9, 9, 9, 9, 9, 9, 9, 9, 0, 0, 0, 7];
        assert_eq!(nonce(&base, 0), base);
        assert_eq!(nonce(&base, 0x0102_0304)[8..], [1, 2, 3, 3]);
        assert_eq!(nonce(&base, 5)[..8], base[..8]);
        let h = head(&[7; 16]);
        assert_eq!(h[16..], [0, 1, 0, 0, 0]);
        let mut t = b"ab".to_vec();
        end(&mut t, true);
        assert_eq!(t, [b'a', b'b', 2]);
        assert_eq!(travels(0), 21 + 17);
        assert_eq!(travels(TEXT as u64), 21 + PIECE as u64);
        assert_eq!(travels(TEXT as u64 + 1), 21 + PIECE as u64 + 18);
    }
    #[test]
    fn the_server_is_understood() {
        assert_eq!(answer(r#"{"url":"https://send.example/download/a/","ownerToken":"x","id":"a"}"#), Answer::Page("https://send.example/download/a/".into()));
        assert_eq!(answer(r#"{"ok":true}"#), Answer::Done);
        assert_eq!(answer(r#"{"error":413}"#), Answer::No(413));
        assert_eq!(answer(r#"{"error":"x"}"#), Answer::No(500));
        // No link may lead away from the encrypted web.
        for t in [r#"{"url":"http://send.example/a"}"#, "{}", "", "[1]", r#"{"ok":false}"#] {
            assert_eq!(answer(t), Answer::Unclear);
        }
    }
    #[test]
    fn it_says_what_send_expects() {
        let v: Value = serde_json::from_str(&hello(&[1, 2, 3], &[4; 64], 24)).unwrap();
        assert_eq!((&v["fileMetadata"], &v["timeLimit"], &v["dlimit"]), (&json!("AQID"), &json!(86400), &json!(20)));
        assert!(v["bearer"].is_null() && v["authorization"].as_str().unwrap().starts_with("send-v1 BAQE"));
        let v: Value = serde_json::from_str(&about("a \"b\".txt", 5, "text/plain")).unwrap();
        assert_eq!((&v["manifest"]["files"][0]["name"], &v["size"]), (&json!("a \"b\".txt"), &json!(5)));
    }
    #[test]
    fn dead_links_go() {
        let s = |ends| Sent { ends, ..Default::default() };
        let mut v = vec![s(10), s(20)];
        assert!(!alive(&mut v, 5) && alive(&mut v, 10));
        assert_eq!(v, [s(20)]);
        assert_eq!((wait(0), wait(1), wait(4), wait(5), wait(99)), (2, 4, 32, 60, 60));
    }
}

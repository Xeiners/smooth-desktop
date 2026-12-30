//! Sends a file to a Send server, sealed on this computer, and gets a link to it.
use crate::crypt::{derive, random, Sealer};
use crate::web::{code, unreachable, Socket};
use smooth_core::send::{self, Answer};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// A connection over which nothing moves for so long is dead.
const STALL: Duration = Duration::from_secs(75);
const STEP: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// Nobody wants it any more.
    Stopped,
    /// There is no way to the server for now.
    Away,
    /// Something went wrong there.
    Trouble,
    /// It does not take this file, and will not later.
    Refused(u16),
    /// The file is gone or cannot be read.
    File,
    TooBig,
}
fn failed(e: windows::core::Error) -> Failed {
    match code(&e) {
        Some(c @ 400..=499) if c != 408 && c != 429 => Failed::Refused(c),
        Some(_) => Failed::Trouble,
        None if unreachable(&e) => Failed::Away,
        None => Failed::Trouble,
    }
}

/// `moved` hears a few times a second how much of the file is gone.
pub fn send(server: &str, path: &Path, name: &str, hours: u32, stop: &AtomicBool, moved: &mut dyn FnMut(u64)) -> Result<String, Failed> {
    let mut f = File::open(path).map_err(|_| Failed::File)?;
    let size = f.metadata().map_err(|_| Failed::File)?.len();
    if send::travels(size) > send::MOST {
        return Err(Failed::TooBig);
    }
    let secret: [u8; 16] = random();
    let salt: [u8; 16] = random();
    let broken = |_| Failed::Trouble;
    let key = |purpose: &str| derive::<16>(&secret, &[], purpose.as_bytes()).map_err(broken);
    let mut about = vec![];
    Sealer::new(&key("metadata")?).and_then(|s| s.seal(&[0; 12], send::about(name, size, smooth_core::share::mime(name)).as_bytes(), &mut about)).map_err(broken)?;
    let hello = send::hello(&about, &derive::<64>(&secret, &[], b"authentication").map_err(broken)?, hours);
    let sealer = derive(&secret, &salt, b"Content-Encoding: aes128gcm\0").and_then(|k| Sealer::new(&k)).map_err(broken)?;
    let base: [u8; 12] = derive(&secret, &salt, b"Content-Encoding: nonce\0").map_err(broken)?;

    let line = Socket::open(&format!("{server}/api/ws")).map_err(failed)?;
    std::thread::scope(|all| {
        let (beat, beats) = channel::<()>();
        let watched = &line;
        all.spawn(move || loop {
            match beats.recv_timeout(STALL) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => watched.cut(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        });
        // What it says about a broken connection tells more than that it broke.
        let why = |e| match line.hear().map(|a| send::answer(&a)) {
            Ok(Answer::No(c)) => no(c),
            _ => failed(e),
        };
        line.text(&hello).map_err(failed)?;
        let page = match send::answer(&line.hear().map_err(failed)?) {
            Answer::Page(p) => p,
            Answer::No(c) => return Err(no(c)),
            _ => return Err(Failed::Trouble),
        };
        line.bytes(&send::head(&salt)).map_err(why)?;
        let (mut text, mut piece) = (Vec::with_capacity(send::PIECE), Vec::with_capacity(send::PIECE));
        let (mut done, mut told, mut n) = (0u64, Instant::now(), 0u32);
        loop {
            if stop.load(SeqCst) {
                return Err(Failed::Stopped);
            }
            let most = (size - done).min(send::TEXT as u64);
            text.clear();
            piece.clear();
            // The size has been promised: what is written to the file from now on does not count.
            let got = (&mut f).take(most).read_to_end(&mut text).map_err(|_| Failed::File)?;
            if got as u64 != most {
                return Err(Failed::File);
            }
            done += most;
            let last = done == size;
            send::end(&mut text, last);
            sealer.seal(&send::nonce(&base, n), &text, &mut piece).map_err(broken)?;
            line.bytes(&piece).map_err(why)?;
            let _ = beat.send(());
            n += 1;
            if last {
                break;
            }
            if told.elapsed() > STEP {
                told = Instant::now();
                moved(done);
            }
        }
        moved(size);
        line.bytes(&[0]).map_err(why)?;
        match send::answer(&line.hear().map_err(failed)?) {
            Answer::Done => Ok(send::link(&page, &secret)),
            Answer::No(c) => Err(no(c)),
            _ => Err(Failed::Trouble),
        }
    })
}
fn no(c: u16) -> Failed {
    match c {
        413 => Failed::TooBig,
        400..=499 => Failed::Refused(c),
        _ => Failed::Trouble,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA1_ALG_HANDLE};

    /// One message of a browser, put together from its frames.
    fn message(s: &mut TcpStream) -> (u8, Vec<u8>) {
        let (mut kind, mut out) = (0, vec![]);
        loop {
            let mut h = [0; 2];
            s.read_exact(&mut h).unwrap();
            let len = match h[1] & 127 {
                126 => {
                    let mut b = [0; 2];
                    s.read_exact(&mut b).unwrap();
                    u16::from_be_bytes(b) as usize
                }
                127 => {
                    let mut b = [0; 8];
                    s.read_exact(&mut b).unwrap();
                    u64::from_be_bytes(b) as usize
                }
                n => n as usize,
            };
            let mut mask = [0; 4];
            s.read_exact(&mut mask).unwrap();
            let mut b = vec![0; len];
            s.read_exact(&mut b).unwrap();
            // Signs of life and goodbyes come between the frames of a message.
            if h[0] & 15 >= 8 {
                continue;
            }
            out.extend(b.iter().zip(mask.iter().cycle()).map(|(a, m)| a ^ m));
            kind = kind.max(h[0] & 15);
            if h[0] & 128 != 0 {
                return (kind, out);
            }
        }
    }
    fn say(s: &mut TcpStream, text: &str) {
        s.write_all(&[&[0x81, text.len() as u8], text.as_bytes()].concat()).unwrap();
    }
    fn greet(l: &TcpListener) -> TcpStream {
        let (mut s, _) = l.accept().unwrap();
        let (mut head, mut b) = (String::new(), [0; 1]);
        while !head.ends_with("\r\n\r\n") {
            s.read_exact(&mut b).unwrap();
            head.push(b[0] as char);
        }
        assert!(head.starts_with("GET /api/ws HTTP/1.1"), "{head}");
        let key = head.lines().find_map(|l| l.split_once(": ").filter(|p| p.0.eq_ignore_ascii_case("sec-websocket-key"))).unwrap().1;
        let mut sum = [0; 20];
        unsafe { BCryptHash(BCRYPT_SHA1_ALG_HANDLE, None, format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(), &mut sum) }.unwrap();
        let accept = send::b64(&sum).replace('-', "+").replace('_', "/") + "=";
        s.write_all(format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").as_bytes()).unwrap();
        s
    }
    fn made(name: &str, b: &[u8]) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("smooth-send-{}-{name}", std::process::id()));
        std::fs::write(&p, b).unwrap();
        p
    }
    fn bytes(b64: &str) -> Vec<u8> {
        let v: Vec<u32> = b64.bytes().map(|c| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".iter().position(|x| *x == c).unwrap() as u32).collect();
        v.chunks(4).flat_map(|c| (0..c.len() - 1).map(|i| (c.iter().fold(0, |n, d| n << 6 | d) << (6 * (4 - c.len())) >> (16 - 8 * i)) as u8)).collect()
    }

    #[test]
    fn what_was_sent_can_be_opened_with_the_link_alone() {
        // Nothing, a little, exactly one piece, and a few.
        for size in [0, 5, send::TEXT, send::TEXT * 3 + 1] {
            let want: Vec<u8> = (0..size).map(|i| (i * 7 + i / 251) as u8).collect();
            let path = made(&size.to_string(), &want);
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            let server = std::thread::spawn(move || {
                let mut s = greet(&l);
                let (kind, hello) = message(&mut s);
                assert_eq!(kind, 1);
                say(&mut s, r#"{"url":"https://send.example/download/ab/","id":"ab"}"#);
                let mut body = vec![];
                loop {
                    match message(&mut s) {
                        (2, b) if b == [0] => break,
                        (2, b) => body.extend(b),
                        other => panic!("{other:?}"),
                    }
                }
                say(&mut s, r#"{"ok":true}"#);
                (hello, body)
            });
            let mut moved = 0;
            let link = send(&at, &path, "a.txt", 24, &AtomicBool::new(false), &mut |n| moved = n).unwrap();
            let (hello, body) = server.join().unwrap();
            let _ = std::fs::remove_file(path);
            assert_eq!((moved, body.len() as u64), (size as u64, send::travels(size as u64)));
            let (page, secret) = link.split_once('#').unwrap();
            assert_eq!(page, "https://send.example/download/ab/");
            let secret = bytes(secret);
            assert_eq!(secret.len(), 16);
            // The name of the file.
            let hello = String::from_utf8(hello).unwrap();
            let about = bytes(hello.split("\"fileMetadata\":\"").nth(1).unwrap().split('"').next().unwrap());
            let about = Sealer::new(&derive(&secret, &[], b"metadata").unwrap()).unwrap().open(&[0; 12], &about).unwrap();
            assert!(String::from_utf8(about).unwrap().contains(r#""name":"a.txt""#));
            // The file itself.
            let salt = &body[..16];
            let key = Sealer::new(&derive(&secret, salt, b"Content-Encoding: aes128gcm\0").unwrap()).unwrap();
            let base: [u8; 12] = derive(&secret, salt, b"Content-Encoding: nonce\0").unwrap();
            let mut got = vec![];
            let pieces: Vec<_> = body[21..].chunks(send::PIECE).collect();
            for (n, p) in pieces.iter().enumerate() {
                let mut text = key.open(&send::nonce(&base, n as u32), p).unwrap();
                assert_eq!(text.pop(), Some(if n + 1 == pieces.len() { 2 } else { 1 }));
                got.extend(text);
            }
            assert!(got == want, "{size}");
        }
    }
    #[test]
    fn a_refusal_is_told_from_a_missing_network() {
        let path = made("refused", b"x");
        let go = |at: &str| send(at, &path, "x", 1, &AtomicBool::new(false), &mut |_| {});
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for no in [r#"{"error":413}"#, r#"{"error":400}"#, r#"{"error":500}"#] {
                let mut s = greet(&l);
                message(&mut s);
                say(&mut s, no);
            }
            let (mut s, _) = l.accept().unwrap();
            let _ = s.read(&mut [0; 4096]);
            s.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        assert_eq!((go(&at), go(&at), go(&at), go(&at)), (Err(Failed::TooBig), Err(Failed::Refused(400)), Err(Failed::Trouble), Err(Failed::Trouble)));
        server.join().unwrap();
        assert_eq!(go(&at), Err(Failed::Away), "nobody is there any more");
        assert_eq!(send(&at, Path::new(r"C:\no\such file"), "x", 1, &AtomicBool::new(false), &mut |_| {}), Err(Failed::File));
        let _ = std::fs::remove_file(path);
    }
    #[test]
    #[ignore = "asks the real server, with five bytes that mean nothing"]
    fn the_real_server_takes_a_file() {
        let path = made("real", b"hello");
        let link = send(send::SERVER, &path, "hello.txt", 1, &AtomicBool::new(false), &mut |_| {});
        let _ = std::fs::remove_file(path);
        let link = link.unwrap();
        assert!(link.starts_with("https://send.vis.ee/download/"), "{link}");
        let id = link.split("/download/").nth(1).unwrap().split(['/', '#']).next().unwrap();
        assert!(crate::web::get(&format!("{}/api/exists/{id}", send::SERVER)).unwrap().contains("requiresPassword"));
    }
}

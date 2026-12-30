//! Fetching documents, and conversations over a web socket.
use std::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering::SeqCst};
use windows::core::*;
use windows::Win32::Foundation::{E_INVALIDARG, WIN32_ERROR};
use windows::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Result<Handle> {
        if p.is_null() {
            Err(Error::from_thread())
        } else {
            Ok(Handle(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

const LIMIT: usize = 8 << 20;

pub fn get(url: &str) -> Result<String> {
    fetch(url, LIMIT, |_| {}).map(|b| String::from_utf8_lossy(&b).into_owned())
}
fn status(code: u32) -> HRESULT {
    HRESULT(0x8019_0000u32 as i32 | code as i32)
}

/// Whether the server answered that there is no such thing.
pub fn missing(e: &Error) -> bool {
    e.code() == status(404)
}

/// A request that has not been sent yet, and what it needs to live.
struct Request {
    r: Handle,
    _c: Handle,
    _s: Handle,
}
/// `patience`: how long to wait for something to be sent, and for an answer.
fn request(url: &str, patience: (i32, i32)) -> Result<Request> {
    unsafe {
        let wide: Vec<u16> = url.encode_utf16().collect();
        // A length of 0 tells WinHTTP to look for a terminating NUL, which wide does not have.
        if wide.is_empty() {
            return Err(E_INVALIDARG.into());
        }
        let mut u = URL_COMPONENTS { dwStructSize: size_of::<URL_COMPONENTS>() as u32, dwHostNameLength: u32::MAX, dwUrlPathLength: u32::MAX, ..Default::default() };
        WinHttpCrackUrl(&wide, 0, &mut u)?;
        // Nothing the shell fetches has a reason to travel unencrypted. Tests talk to themselves.
        let secure = u.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        if !secure && !(cfg!(test) && url.starts_with("http://127.0.0.1:")) {
            return Err(E_INVALIDARG.into());
        }
        let host = HSTRING::from_wide(std::slice::from_raw_parts(u.lpszHostName.0, u.dwHostNameLength as usize));
        // SAFETY: the host pointer lies inside wide, which outlives this block.
        let after = u.lpszHostName.0.offset_from(wide.as_ptr()) as usize + u.dwHostNameLength as usize;
        let path = HSTRING::from_wide(&request_path(&wide[after..]));
        let agent = HSTRING::from(concat!("SmoothDesktop/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        WinHttpSetTimeouts(s.0, 5000, 5000, patience.0, patience.1)?;
        // No compression: with it, reading fails on some machines, and the documents are small.
        let c = Handle::new(WinHttpConnect(s.0, &host, u.nPort, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("GET"), &path, None, None, std::ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        Ok(Request { r, _c: c, _s: s })
    }
}
impl Request {
    /// Send it, and see that the answer is the one hoped for.
    fn send(&self, hoped: u32) -> Result<()> {
        unsafe {
            WinHttpSendRequest(self.r.0, None, None, 0, 0, 0)?;
            WinHttpReceiveResponse(self.r.0, std::ptr::null_mut())?;
            let (mut code, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(self.r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
            if code != hoped {
                return Err(Error::new(status(code), format!("HTTP {code}")));
            }
            Ok(())
        }
    }
}

/// Not more than about `limit` bytes. `so_far` hears how many there are.
pub fn fetch(url: &str, limit: usize, mut so_far: impl FnMut(usize)) -> Result<Vec<u8>> {
    let q = request(url, (5000, 10000))?;
    q.send(200)?;
    unsafe {
        let mut out = vec![];
        let mut b = [0u8; 16384];
        loop {
            let mut n = 0;
            WinHttpReadData(q.r.0, b.as_mut_ptr() as _, b.len() as u32, &mut n)?;
            if n == 0 || out.len() > limit {
                break;
            }
            out.extend_from_slice(&b[..n as usize]);
            so_far(out.len());
        }
        Ok(out)
    }
}

/// A web socket.
pub struct Socket {
    line: AtomicPtr<c_void>,
    _q: Request,
}
// SAFETY: WinHTTP takes its handles from any thread, and only one of them closes this one.
unsafe impl Sync for Socket {}
impl Socket {
    /// `url` as for any page, with `https://`.
    pub fn open(url: &str) -> Result<Socket> {
        let q = request(url, (60_000, 60_000))?;
        unsafe {
            WinHttpSetOption(Some(q.r.0), WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, None)?;
            q.send(101)?;
            let line = Handle::new(WinHttpWebSocketCompleteUpgrade(q.r.0, None))?;
            let socket = Socket { line: AtomicPtr::new(line.0), _q: q };
            std::mem::forget(line);
            Ok(socket)
        }
    }
    pub fn text(&self, s: &str) -> Result<()> {
        self.put(WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE, s.as_bytes())
    }
    pub fn bytes(&self, b: &[u8]) -> Result<()> {
        self.put(WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE, b)
    }
    fn put(&self, kind: WINHTTP_WEB_SOCKET_BUFFER_TYPE, b: &[u8]) -> Result<()> {
        WIN32_ERROR(unsafe { WinHttpWebSocketSend(self.line.load(SeqCst), kind, Some(b)) }).ok()
    }
    /// The next message, whatever it is made of. An error when the other side hangs up.
    pub fn hear(&self) -> Result<String> {
        let (mut out, mut b) = (vec![], [0u8; 4096]);
        loop {
            let (mut n, mut kind) = (0, WINHTTP_WEB_SOCKET_BUFFER_TYPE::default());
            WIN32_ERROR(unsafe { WinHttpWebSocketReceive(self.line.load(SeqCst), b.as_mut_ptr() as _, b.len() as u32, &mut n, &mut kind) }).ok()?;
            out.extend_from_slice(&b[..n as usize]);
            match kind {
                WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE | WINHTTP_WEB_SOCKET_BINARY_FRAGMENT_BUFFER_TYPE if out.len() < LIMIT => {}
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE | WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE => return Ok(String::from_utf8_lossy(&out).into_owned()),
                _ => return Err(WIN32_ERROR(ERROR_WINHTTP_CONNECTION_ERROR).into()),
            }
        }
    }
    /// Give up on it from another thread, while this one waits in vain.
    pub fn cut(&self) {
        let line = self.line.swap(std::ptr::null_mut(), SeqCst);
        if !line.is_null() {
            drop(Handle(line));
        }
    }
}
impl Drop for Socket {
    fn drop(&mut self) {
        self.cut();
    }
}
/// Whether nobody could be reached at all: no network, or not the right one.
pub fn unreachable(e: &Error) -> bool {
    const ALL: [u32; 5] = [ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR, ERROR_WINHTTP_TIMEOUT, ERROR_WINHTTP_OPERATION_CANCELLED];
    ALL.iter().any(|c| e.code() == WIN32_ERROR(*c).to_hresult())
}
/// The number of an answer as in HTTP, if there was one.
pub fn code(e: &Error) -> Option<u16> {
    (e.code().0 as u32 >> 16 == 0x8019).then_some(e.code().0 as u16)
}

/// What follows the host in a URL, as the path of a request: `:port` is dropped, a missing path
/// becomes `/` (also before a query), and the `#fragment` is never sent.
fn request_path(rest: &[u16]) -> Vec<u16> {
    let rest = rest.strip_prefix(&[b':' as u16]).map_or(rest, |r| {
        let n = r.iter().take_while(|c| (b'0' as u16..=b'9' as u16).contains(c)).count();
        &r[n..]
    });
    let rest = &rest[..rest.iter().position(|c| *c == b'#' as u16).unwrap_or(rest.len())];
    let mut out = vec![];
    if rest.first() != Some(&(b'/' as u16)) {
        out.push(b'/' as u16);
    }
    out.extend_from_slice(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(s: &str) -> String {
        String::from_utf16(&request_path(&s.encode_utf16().collect::<Vec<_>>())).unwrap()
    }
    #[test]
    fn a_missing_path_is_the_root() {
        assert_eq!(path(""), "/");
        assert_eq!(path("?ics=1"), "/?ics=1");
        assert_eq!(path(":8443"), "/");
        assert_eq!(path(":8443?x=1#f"), "/?x=1");
    }
    #[test]
    fn paths_stay_and_fragments_go() {
        assert_eq!(path("/a/b?x=1#frag"), "/a/b?x=1");
        assert_eq!(path(":443/cal.ics#top"), "/cal.ics");
    }
    #[test]
    fn only_https_is_fetched() {
        assert!(fetch("http://example.com/a", 10, |_| {}).is_err());
        assert!(fetch("", 10, |_| {}).is_err());
    }
}

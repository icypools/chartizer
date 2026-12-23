//! A websocket: tungstenite's on Linux, Windows and Android, the app's own on Apple (`set_carrier`: URLSession, so the
//! Mac and iPhone need no TLS stack of their own). Whoever opens one reads it the same way. Dropped, it is closed.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// What the app does with its socket of a number: opens it at an address, sends a text, pings, closes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Open,
    Send,
    Ping,
    Close,
}

pub type Carrier = Box<dyn Fn(Op, u64, &str) + Send + Sync>;

#[derive(Debug, PartialEq)]
pub enum Heard {
    Text(String),
    /// A pong or another sign of life.
    Alive,
    /// The time passed, or `wake` was called.
    Nothing,
}

static CARRIER: OnceLock<Carrier> = OnceLock::new();

/// The app carries the websockets and tells what they hear with `heard`. Call it before anything is asked.
pub fn set_carrier(f: Carrier) {
    let _ = CARRIER.set(f);
}

/// The app's open sockets, by number. None: it failed.
static OPEN: Mutex<BTreeMap<u64, Sender<Option<Heard>>>> = Mutex::new(BTreeMap::new());

fn open() -> std::sync::MutexGuard<'static, BTreeMap<u64, Sender<Option<Heard>>>> {
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the app's socket `id` heard; None when it failed.
pub fn heard(id: u64, what: Option<Heard>) {
    if let Some(s) = open().get(&id) {
        let _ = s.send(what);
    }
}

/// Every socket being read answers now: what its reader wants has changed.
pub fn wake() {
    for s in open().values() {
        let _ = s.send(Some(Heard::Nothing));
    }
}

pub enum Socket {
    App(u64, Receiver<Option<Heard>>),
    #[cfg(feature = "native-http")]
    Own(Box<own::Ws>, Duration),
}

impl Socket {
    /// Opens `url` (wss). The app's may still fail after this, which the first `read` says.
    pub fn open(url: &str) -> Result<Socket, String> {
        if !url.starts_with("wss://") {
            return Err("not a wss address".into());
        }
        if let Some(carry) = CARRIER.get() {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let (tell, listen) = channel();
            open().insert(id, tell);
            carry(Op::Open, id, url);
            return Ok(Socket::App(id, listen));
        }
        #[cfg(feature = "native-http")]
        return own::connect(url).map(|w| Socket::Own(Box::new(w), Duration::ZERO));
        #[cfg(not(feature = "native-http"))]
        Err("no websockets".into())
    }

    pub fn send(&mut self, text: &str) -> Result<(), String> {
        self.act(Op::Send, text)
    }

    /// A ping frame; its pong is read as `Heard::Alive`.
    pub fn ping(&mut self) -> Result<(), String> {
        self.act(Op::Ping, "")
    }

    fn act(&mut self, op: Op, text: &str) -> Result<(), String> {
        match self {
            Socket::App(id, _) => {
                if op == Op::Close {
                    open().remove(id);
                }
                if let Some(carry) = CARRIER.get() {
                    carry(op, *id, text);
                }
                Ok(())
            }
            #[cfg(feature = "native-http")]
            Socket::Own(w, _) => own::act(w, op, text),
        }
    }

    /// The next thing heard, waiting up to `wait` (the core's own sockets: half a second at most, as nothing wakes them).
    /// An error: the socket is gone.
    pub fn read(&mut self, wait: Duration) -> Result<Heard, String> {
        match self {
            Socket::App(_, r) => match r.recv_timeout(wait) {
                Ok(Some(h)) => Ok(h),
                Err(RecvTimeoutError::Timeout) => Ok(Heard::Nothing),
                _ => Err("the connection failed".into()),
            },
            #[cfg(feature = "native-http")]
            Socket::Own(w, set) => own::read(w, set, wait),
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let _ = self.act(Op::Close, "");
    }
}

#[cfg(feature = "native-http")]
mod own {
    use super::{Heard, Op};
    use std::io::ErrorKind;
    use std::net::{TcpStream, ToSocketAddrs};
    use std::sync::Arc;
    use std::time::Duration;
    use tungstenite::{stream::MaybeTlsStream, Message};

    pub type Ws = tungstenite::WebSocket<MaybeTlsStream<TcpStream>>;

    pub fn connect(url: &str) -> Result<Ws, String> {
        let authority = url.split('/').nth(2).unwrap_or("");
        let (host, port) = authority.rsplit_once(':').map_or((authority, 443), |(h, p)| (h, p.parse().unwrap_or(443)));
        let addr = (host, port).to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("no address")?;
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| e.to_string())?;
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
        let tls = tungstenite::Connector::Rustls(tls());
        tungstenite::client_tls_with_config(url, stream, None, Some(tls)).map(|(ws, _)| ws).map_err(|e| e.to_string())
    }

    pub fn act(w: &mut Ws, op: Op, text: &str) -> Result<(), String> {
        match op {
            Op::Send => w.send(Message::text(text)),
            Op::Ping => w.send(Message::Ping(Vec::new().into())),
            Op::Close => w.close(None),
            Op::Open => Ok(()),
        }
        .map_err(|e| e.to_string())
    }

    pub fn read(w: &mut Ws, set: &mut Duration, wait: Duration) -> Result<Heard, String> {
        let wait = wait.clamp(Duration::from_millis(50), Duration::from_millis(500));
        if *set != wait {
            if let MaybeTlsStream::Rustls(s) = w.get_ref() {
                s.sock.set_read_timeout(Some(wait)).ok();
            }
            *set = wait;
        }
        match w.read() {
            Ok(Message::Text(t)) => Ok(Heard::Text(t.as_str().to_string())),
            Ok(Message::Binary(b)) => Ok(Heard::Text(String::from_utf8_lossy(&b).into_owned())),
            Ok(_) => Ok(Heard::Alive),
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(Heard::Nothing),
            Err(e) => Err(e.to_string()),
        }
    }

    fn tls() -> Arc<rustls::ClientConfig> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        Arc::new(
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .with_root_certificates(roots)
                .with_no_client_auth(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_apps_socket_is_read_like_any_other() {
        static DID: Mutex<Vec<(Op, u64, String)>> = Mutex::new(vec![]);
        set_carrier(Box::new(|op, id, text| {
            DID.lock().unwrap().push((op, id, text.to_string()));
            if op == Op::Send {
                heard(id, Some(Heard::Text(format!("re: {text}"))));
            }
        }));
        let ms = Duration::from_millis;
        assert!(Socket::open("http://x").is_err());
        let mut s = Socket::open("wss://x").unwrap();
        s.send("hello").unwrap();
        assert_eq!(s.read(ms(500)), Ok(Heard::Text("re: hello".into())));
        assert_eq!(s.read(ms(1)), Ok(Heard::Nothing));
        std::thread::spawn(wake);
        let t = std::time::Instant::now();
        assert_eq!(s.read(ms(5000)), Ok(Heard::Nothing));
        assert!(t.elapsed() < ms(4000), "woken");
        let id = DID.lock().unwrap()[0].1;
        heard(id, None);
        assert!(s.read(ms(500)).is_err());
        drop(s);
        heard(id, Some(Heard::Alive));
        let did = DID.lock().unwrap();
        assert_eq!(did.iter().map(|d| d.0).collect::<Vec<_>>(), [Op::Open, Op::Send, Op::Close]);
    }
}

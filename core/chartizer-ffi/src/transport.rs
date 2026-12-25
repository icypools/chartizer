//! What travels through the app on the Mac and iPhone, where Apple's own networking carries it: the requests
//! (`cz_set_http`) and the websockets (`cz_set_sockets`). The core says what to send and reads what comes. Elsewhere it
//! has its own transport and none of this is called.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chartizer_data::net;
use chartizer_data::socket::{self, Heard, Op};
use serde_json::{json, Map, Value};
use std::ffi::{c_char, c_void, CStr, CString};

/// The app's request handler: given a slot and the request (`{"method","url","headers":{…},"body"?: base64,"timeout"}`),
/// it performs it and calls `cz_http_reply` with the slot before returning.
pub type CzHttp = extern "C" fn(slot: *mut c_void, request: *const c_char);

struct Slot(Option<Result<net::Answer, String>>);

/// Sends the core's HTTP requests through the app.
#[no_mangle]
pub extern "C" fn cz_set_http(f: Option<CzHttp>) {
    net::set_transport(f.map(|f| {
        Box::new(move |r: &net::Request| {
            let headers: Map<String, Value> = r.headers.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
            let mut req = json!({ "method": r.method, "url": r.url, "headers": headers, "timeout": r.timeout });
            if let Some(b) = &r.body {
                req["body"] = Value::String(B64.encode(b));
            }
            let text = CString::new(req.to_string()).map_err(|e| e.to_string())?;
            let mut slot = Slot(None);
            f(&mut slot as *mut Slot as *mut c_void, text.as_ptr());
            slot.0.unwrap_or_else(|| Err("no answer".into()))
        }) as net::Transport
    }));
}

/// A request's answer: its status, body and stamp (the ETag and Last-Modified headers, null without one), or (status <
/// 0) the error's description in `error`.
#[no_mangle]
pub extern "C" fn cz_http_reply(slot: *mut c_void, status: i32, body: *const u8, len: usize, etag: *const c_char, modified: *const c_char, error: *const c_char) {
    if slot.is_null() {
        return;
    }
    let slot = unsafe { &mut *(slot as *mut Slot) };
    let text = |p: *const c_char| (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned());
    slot.0 = Some(if status < 0 {
        Err(text(error).unwrap_or_else(|| "network error".into()))
    } else {
        let body = if body.is_null() || len == 0 { vec![] } else { unsafe { std::slice::from_raw_parts(body, len) }.to_vec() };
        Ok(net::Answer { status: status as u16, body, stamp: net::Stamp { etag: text(etag), modified: text(modified) } })
    });
}

/// One thing to do with a websocket: `op` 0 open `text` (a URL) as socket `id`, 1 send `text`, 2 ping, 3 close.
pub type CzSocket = extern "C" fn(op: i32, id: u64, text: *const c_char);

/// The app carries the websockets. Call it once, before anything is asked.
#[no_mangle]
pub extern "C" fn cz_set_sockets(f: CzSocket) {
    socket::set_carrier(Box::new(move |op, id, text| {
        let op = match op {
            Op::Open => 0,
            Op::Send => 1,
            Op::Ping => 2,
            Op::Close => 3,
        };
        if let Ok(t) = CString::new(text) {
            f(op, id, t.as_ptr());
        }
    }));
}

/// What socket `id` heard: `kind` 0 a message (`text`), 1 a pong, 2 it failed. Any thread.
#[no_mangle]
pub extern "C" fn cz_socket_event(id: u64, kind: i32, text: *const c_char) {
    let text = || if text.is_null() { String::new() } else { unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned() };
    socket::heard(id, match kind {
        0 => Some(Heard::Text(text())),
        1 => Some(Heard::Alive),
        _ => None,
    });
}

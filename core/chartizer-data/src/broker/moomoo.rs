//! moomoo, through its OpenD program running on this computer (a gateway, as Interactive Brokers has one): the
//! person signs in to OpenD with their moomoo login, and Chartizer talks to it at 127.0.0.1:11111 in OpenD's own
//! framing (a 44-byte header, then the message as JSON). Quotes (market snapshots) and chart history for US stocks
//! and ETFs. Chartizer never sees the moomoo login, and only quote messages are sent (no trading message exists here).
//! Desktop only: OpenD doesn't run on a phone.
//! Untested with a live OpenD: written against moomoo's OpenAPI reference (openapi.moomoo.com) and a stand-in OpenD.

use super::{base_minutes, list, num, str_of, time_of, BrokerError, Ctx};
use crate::Quote;
use chartizer_core::{Bar, Interval};
use serde_json::{json as j, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const DEFAULT_GATEWAY: &str = "127.0.0.1:11111";
const HEADER: usize = 44;
/// OpenD's message numbers.
const INIT_CONNECT: u32 = 1001;
const GLOBAL_STATE: u32 = 1002;
const SNAPSHOT: u32 = 3203;
const HISTORY_KL: u32 = 3103;
/// QotMarket_US_Security.
const US: i64 = 11;
/// Bar sizes OpenD has, in minutes, and its KLType numbers for them.
pub const SIZES: [i64; 5] = [1, 5, 15, 30, 60];

fn kl_type(minutes: Option<i64>) -> i64 {
    match minutes {
        Some(1) => 1,
        Some(5) => 6,
        Some(15) => 7,
        Some(30) => 8,
        Some(60) => 9,
        _ => 2, // a day
    }
}

/// "host:port" of OpenD, which must be this computer.
pub fn address(gateway: &str) -> Result<SocketAddr, BrokerError> {
    let g = gateway.trim().trim_start_matches("tcp://");
    let g = if g.is_empty() { DEFAULT_GATEWAY } else { g };
    let local = || BrokerError::Bad(format!("OpenD must run on this computer ({DEFAULT_GATEWAY})"));
    let addr = g.to_socket_addrs().map_err(|_| local())?.find(|a| a.ip().is_loopback()).ok_or_else(local)?;
    Ok(addr)
}

/// One message in OpenD's framing: "FT", the message number, format 1 (JSON), version 0, a serial number, the body's
/// length and SHA-1, 8 spare bytes; numbers little-endian.
pub fn frame(proto: u32, serial: u32, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + body.len());
    out.extend_from_slice(b"FT");
    out.extend_from_slice(&proto.to_le_bytes());
    out.push(1);
    out.push(0);
    out.extend_from_slice(&serial.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, body).as_ref());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(body);
    out
}

/// A header's message number, serial number and body length.
pub fn read_header(h: &[u8]) -> Option<(u32, u32, usize)> {
    if h.len() < HEADER || &h[..2] != b"FT" {
        return None;
    }
    let u = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
    Some((u(2), u(8), u(12) as usize))
}

/// A connection to OpenD, greeted (InitConnect, no encryption: OpenD on this computer needs none by default).
pub struct OpenD {
    stream: TcpStream,
    serial: u32,
}

impl OpenD {
    pub fn connect(gateway: &str) -> Result<OpenD, BrokerError> {
        let addr = address(gateway)?;
        let off = |e: std::io::Error| BrokerError::Network(format!("OpenD isn't answering at {addr} ({e}): start it and sign in"));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(off)?;
        stream.set_read_timeout(Some(Duration::from_secs(15))).map_err(off)?;
        stream.set_write_timeout(Some(Duration::from_secs(5))).map_err(off)?;
        let mut d = OpenD { stream, serial: 0 };
        d.call(INIT_CONNECT, j!({"clientVer": 100, "clientID": "Chartizer", "recvNotify": false, "packetEncAlgo": -1, "pushProtoFmt": 1}))?;
        Ok(d)
    }

    /// Sends one request and returns its answer's "s2c" (messages OpenD pushes in between are skipped).
    pub fn call(&mut self, proto: u32, c2s: Value) -> Result<Value, BrokerError> {
        self.serial += 1;
        let net = |e: std::io::Error| BrokerError::Network(format!("OpenD: {e}"));
        self.stream.write_all(&frame(proto, self.serial, j!({"c2s": c2s}).to_string().as_bytes())).map_err(net)?;
        loop {
            let mut h = [0u8; HEADER];
            self.stream.read_exact(&mut h).map_err(net)?;
            let (p, serial, len) = read_header(&h).ok_or_else(|| BrokerError::Bad("OpenD's answer wasn't in its framing".into()))?;
            if len > 64 * 1024 * 1024 {
                return Err(BrokerError::Bad("OpenD's answer was too long".into()));
            }
            let mut body = vec![0u8; len];
            self.stream.read_exact(&mut body).map_err(net)?;
            if p != proto || serial != self.serial {
                continue;
            }
            let v: Value = serde_json::from_slice(&body).map_err(|_| BrokerError::Bad("OpenD's answer wasn't JSON".into()))?;
            return answer(v);
        }
    }
}

/// {retType, retMsg, s2c}: retType 0 is success; anything else is OpenD's own message.
pub fn answer(v: Value) -> Result<Value, BrokerError> {
    if num(&v["retType"]).unwrap_or(-1.0) != 0.0 {
        let why = v["retMsg"].as_str().filter(|s| !s.is_empty()).unwrap_or("the request was refused");
        return Err(BrokerError::Bad(format!("OpenD: {why}")));
    }
    Ok(v["s2c"].clone())
}

fn gateway(ctx: &Ctx) -> &str {
    ctx.creds.get("gateway").unwrap_or(DEFAULT_GATEWAY)
}

/// OpenD is running and signed in for quotes.
pub fn check_sign_in(ctx: &Ctx) -> Result<(), BrokerError> {
    let s = OpenD::connect(gateway(ctx))?.call(GLOBAL_STATE, j!({"userID": 0}))?;
    if s["qotLogined"].as_bool() == Some(false) {
        return Err(BrokerError::Auth("OpenD is running but not signed in: sign in to OpenD with your moomoo login".into()));
    }
    Ok(())
}

fn security(sym: &str) -> Value {
    j!({"market": US, "code": sym.to_uppercase()})
}

pub fn quotes(ctx: &Ctx, syms: &[String]) -> Result<HashMap<String, Quote>, BrokerError> {
    let mut d = OpenD::connect(gateway(ctx))?;
    let mut out = HashMap::new();
    // "Up to 400 codes per request."
    for chunk in syms.chunks(400) {
        out.extend(parse_snapshots(&d.call(SNAPSHOT, j!({"securityList": chunk.iter().map(|s| security(s)).collect::<Vec<_>>()}))?));
    }
    Ok(out)
}

/// snapshotList[].basic {security{code}, curPrice, lastClosePrice, updateTimestamp}.
pub fn parse_snapshots(s2c: &Value) -> HashMap<String, Quote> {
    let mut out = HashMap::new();
    for s in list(&s2c["snapshotList"]) {
        let b = &s["basic"];
        let (Some(code), Some(last)) = (str_of(&b["security"]["code"]), num(&b["curPrice"])) else { continue };
        out.insert(
            code.to_uppercase(),
            Quote { price: last, previous_close: num(&b["lastClosePrice"]).unwrap_or(last), time: time_of(&b["updateTimestamp"]), ..Default::default() },
        );
    }
    out
}

fn day(t: f64) -> String {
    chartizer_core::option_chain::day(t)
}

pub fn bars(ctx: &Ctx, sym: &str, interval: Interval) -> Result<Vec<Bar>, BrokerError> {
    let minutes = interval.minutes().filter(|_| interval.is_intraday()).map(|_| base_minutes(interval, &SIZES));
    let days_back = match minutes {
        Some(1) => 10.0,
        Some(m) if m < 60 => 90.0,
        Some(_) => 365.0,
        None => 20.0 * 365.25,
    };
    let mut d = OpenD::connect(gateway(ctx))?;
    let mut req = j!({
        "rehabType": 1,
        "klType": kl_type(minutes),
        "security": security(sym),
        "beginTime": day(ctx.now - days_back * 86400.0),
        "endTime": day(ctx.now + 86400.0),
        "maxAckKLNum": 1000,
    });
    let mut out = vec![];
    for _ in 0..12 {
        let s = d.call(HISTORY_KL, req.clone())?;
        out.extend(parse_klines(&s, minutes));
        match str_of(&s["nextReqKey"]) {
            Some(k) => req["nextReqKey"] = j!(k),
            None => break,
        }
    }
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out.dedup_by(|a, b| a.time == b.time);
    Ok(out)
}

/// klList[] {timestamp, openPrice, highPrice, lowPrice, closePrice, volume}. OpenD stamps an intraday bar with the time
/// it closes, so it is moved back by its length to where it opens; a daily bar sits at 00:00 New York of its day.
pub fn parse_klines(s2c: &Value, minutes: Option<i64>) -> Vec<Bar> {
    list(&s2c["klList"])
        .into_iter()
        .filter(|k| k["isBlank"].as_bool() != Some(true))
        .filter_map(|k| {
            let t = time_of(&k["timestamp"])?;
            Some(Bar {
                time: match minutes {
                    Some(m) => t - m as f64 * 60.0,
                    None => chartizer_core::model::ny_day_start(t),
                },
                open: num(&k["openPrice"])?,
                high: num(&k["highPrice"])?,
                low: num(&k["lowPrice"])?,
                close: num(&k["closePrice"])?,
                volume: num(&k["volume"]).unwrap_or(0.0),
            })
        })
        .collect()
}

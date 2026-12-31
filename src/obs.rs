//! Is OBS live (right-click > Extras > On air sign)? The kitten talks to OBS's own WebSocket server (built into OBS 28
//! and later, Tools > WebSocket Server Settings) on this PC: streaming or recording lights the ON AIR sign.
//!
//! One thread keeps one connection open: it asks for the stream and the recording state, then waits on OBS's
//! output events, asking again every few seconds in case an event is missed. No OBS, or its server off: it tries
//! again every 10 seconds and the sign stays dark; why goes to the log, once. Nobody asking (the sign unchecked, the
//! kitten hidden): it lets go of OBS until someone does. The port and the password come from OBS's own settings file
//! (`%APPDATA%\obs-studio\plugin_config\obs-websocket\config.json`); `obs_port=` and `obs_password=` in the
//! kitten's ini win over it.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static LIVE: AtomicBool = AtomicBool::new(false);
static STARTED: OnceLock<Instant> = OnceLock::new();
/// When `live` was last asked, in seconds since STARTED.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// OBS is streaming or recording right now. The first call starts the thread that watches it.
pub fn live() -> bool {
    let mut first = false;
    let start = STARTED.get_or_init(|| {
        first = true;
        Instant::now()
    });
    ASKED.store(start.elapsed().as_secs(), Ordering::Relaxed);
    if first {
        let _ = std::thread::Builder::new().name("obs".into()).spawn(run);
    }
    LIVE.load(Ordering::Relaxed)
}

/// The kitten asks every 2 seconds while the sign is on.
fn wanted() -> bool {
    STARTED.get().is_some_and(|s| s.elapsed().as_secs().saturating_sub(ASKED.load(Ordering::Relaxed)) < 10)
}

fn run() {
    let mut said = String::new();
    loop {
        while !wanted() {
            std::thread::sleep(Duration::from_secs(1));
        }
        let r = watch(&mut said);
        LIVE.store(false, Ordering::Relaxed);
        if let Err(e) = r {
            // the same reason once, not every 10 seconds
            if e != said {
                crate::log(&format!("on air sign: {e}"));
                said = e;
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    }
}

/// Port and password: the kitten's ini first, then OBS's own settings.
fn settings() -> (u16, Option<String>) {
    let obs = std::env::var("APPDATA")
        .ok()
        .and_then(|a| std::fs::read_to_string(format!("{a}\\obs-studio\\plugin_config\\obs-websocket\\config.json")).ok())
        .unwrap_or_default();
    let port = crate::win::setting("obs_port")
        .and_then(|p| p.trim().parse().ok())
        .or_else(|| field(&obs, "server_port").and_then(|v| v.parse().ok()))
        .unwrap_or(4455);
    let password = crate::win::setting("obs_password")
        .filter(|p| !p.is_empty())
        .or_else(|| (field(&obs, "auth_required") == Some("true")).then(|| string(&obs, "server_password")).flatten());
    (port, password)
}

/// One connection, until OBS closes it, something fails or nobody asks anymore (Ok). `said` is the last failure
/// logged: a connection that works clears it.
fn watch(said: &mut String) -> Result<(), String> {
    let (port, password) = settings();
    let mut ws = Ws::connect(port).map_err(|e| format!("can't reach OBS on port {port} (closed, or its WebSocket server is off): {e}"))?;
    let hello = ws.recv()?;
    if field(&hello, "op") != Some("0") {
        return Err("no hello from OBS".into());
    }
    // op 1 Identify: protocol 1, the Outputs events (1 << 6) only
    let auth = match (string(&hello, "challenge"), string(&hello, "salt"), password) {
        (Some(challenge), Some(salt), Some(pw)) => {
            let secret = base64(&sha256(format!("{pw}{salt}").as_bytes()));
            format!(",\"authentication\":\"{}\"", base64(&sha256(format!("{secret}{challenge}").as_bytes())))
        }
        (Some(_), _, None) => return Err("OBS wants a password (obs_password= in the ini)".into()),
        _ => String::new(),
    };
    ws.send(&format!("{{\"op\":1,\"d\":{{\"rpcVersion\":1,\"eventSubscriptions\":64{auth}}}}}"))?;
    if field(&ws.recv()?, "op") != Some("2") {
        return Err("OBS did not accept the kitten".into());
    }
    said.clear();
    ws.stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
    let (mut stream, mut record) = (false, false);
    loop {
        for kind in ["GetStreamStatus", "GetRecordStatus"] {
            ws.send(&format!("{{\"op\":6,\"d\":{{\"requestType\":\"{kind}\",\"requestId\":\"{kind}\"}}}}"))?;
        }
        // answers and events until five quiet seconds pass, then ask again
        loop {
            if !wanted() {
                return Ok(());
            }
            let msg = match ws.recv() {
                Ok(m) => m,
                Err(e) if e == "timeout" => break,
                Err(e) => return Err(e),
            };
            let active = field(&msg, "outputActive") == Some("true");
            let what = string(&msg, "requestType").or_else(|| string(&msg, "eventType")).unwrap_or_default();
            match what.as_str() {
                "GetStreamStatus" | "StreamStateChanged" => stream = active,
                "GetRecordStatus" | "RecordStateChanged" => record = active,
                _ => continue,
            }
            LIVE.store(stream || record, Ordering::Relaxed);
        }
    }
}

/// A WebSocket client just big enough for OBS on this PC: text messages, ping, close.
struct Ws {
    stream: TcpStream,
    seed: u64,
}

impl Ws {
    fn connect(port: u16) -> Result<Ws, String> {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
        stream.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        let mut ws = Ws { stream, seed };
        let key: Vec<u8> = (0..16).map(|_| ws.rand() as u8).collect();
        let req = format!(
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: obswebsocket.json\r\n\r\n",
            base64(&key)
        );
        ws.stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
        // the answer's headers end at the first empty line; read them a byte at a time so no frame is eaten
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if head.len() > 4096 || ws.stream.read(&mut b).map_err(|e| e.to_string())? == 0 {
                return Err("bad answer from OBS".into());
            }
            head.push(b[0]);
        }
        if !head.starts_with(b"HTTP/1.1 101") {
            return Err("OBS refused the WebSocket".into());
        }
        Ok(ws)
    }

    fn rand(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// One frame; client frames are always masked.
    fn frame(&mut self, op: u8, data: &[u8]) -> Result<(), String> {
        let mut f = vec![0x80 | op];
        match data.len() {
            n if n < 126 => f.push(0x80 | n as u8),
            n if n < 65536 => {
                f.push(0x80 | 126);
                f.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                f.push(0x80 | 127);
                f.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        let mask = (self.rand() as u32).to_be_bytes();
        f.extend_from_slice(&mask);
        f.extend(data.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&f).map_err(|e| e.to_string())
    }

    fn send(&mut self, text: &str) -> Result<(), String> {
        self.frame(1, text.as_bytes())
    }

    /// The next text message ("timeout" when nothing came in time).
    fn recv(&mut self) -> Result<String, String> {
        let mut msg = Vec::new();
        loop {
            let mut h = [0u8; 2];
            self.read(&mut h)?;
            let (fin, op) = (h[0] & 0x80 != 0, h[0] & 0x0F);
            let mut len = (h[1] & 0x7F) as u64;
            if len == 126 {
                let mut l = [0u8; 2];
                self.read(&mut l)?;
                len = u16::from_be_bytes(l) as u64;
            } else if len == 127 {
                let mut l = [0u8; 8];
                self.read(&mut l)?;
                len = u64::from_be_bytes(l);
            }
            if len > 1 << 20 {
                return Err("frame too big".into());
            }
            let mut mask = [0u8; 4];
            if h[1] & 0x80 != 0 {
                self.read(&mut mask)?;
            }
            let mut data = vec![0u8; len as usize];
            self.read(&mut data)?;
            if h[1] & 0x80 != 0 {
                data.iter_mut().enumerate().for_each(|(i, b)| *b ^= mask[i % 4]);
            }
            match op {
                // a code and OBS's reason, such as 4009 for a wrong password
                8 => {
                    let code = data.get(..2).map_or(0, |c| u16::from_be_bytes([c[0], c[1]]));
                    let hint = if code == 4009 { ": wrong password (obs_password= in the ini)" } else { "" };
                    return Err(format!("OBS closed the connection ({code} {}){hint}", String::from_utf8_lossy(data.get(2..).unwrap_or_default()).trim()));
                }
                9 => self.frame(10, &data)?,
                10 => {}
                _ => {
                    msg.extend_from_slice(&data);
                    if fin {
                        return Ok(String::from_utf8_lossy(&msg).into_owned());
                    }
                }
            }
        }
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<(), String> {
        self.stream.read_exact(buf).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => "timeout".to_string(),
            _ => e.to_string(),
        })
    }
}

/// The raw value of the first `"key":` in a JSON text (a number, true / false, or a string with its quotes).
pub(crate) fn field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let at = json.find(&pat)? + pat.len();
    let rest = json[at..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with('"') {
        let mut esc = false;
        for (i, c) in rest.char_indices().skip(1) {
            match c {
                '\\' if !esc => esc = true,
                '"' if !esc => return Some(&rest[..=i]),
                _ => esc = false,
            }
        }
        None
    } else {
        let end = rest.find([',', '}', ']']).unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
}

/// A string field, unescaped.
pub(crate) fn string(json: &str, key: &str) -> Option<String> {
    let raw = field(json, key)?.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'u' => {
                let hex: String = chars.by_ref().take(4).collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('?'));
            }
            other => out.push(other),
        }
    }
    Some(out)
}

pub(crate) fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

pub(crate) fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut m = data.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for block in m.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[4 * i], block[4 * i + 1], block[4 * i + 2], block[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut out = [0u8; 32];
    for (i, x) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_base64_and_json_fields() {
        assert_eq!(base64(&sha256(b"abc")), "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=");
        assert_eq!(base64(b"ab"), "YWI=");
        let j = r#"{"d":{"eventType":"RecordStateChanged","eventData":{"outputActive": true,"outputPath":"C:\\x \"y\""}},"op":5}"#;
        assert_eq!(field(j, "op"), Some("5"));
        assert_eq!(field(j, "outputActive"), Some("true"));
        assert_eq!(string(j, "eventType").as_deref(), Some("RecordStateChanged"));
        assert_eq!(string(j, "outputPath").as_deref(), Some("C:\\x \"y\""));
    }

    /// Talks to the OBS on this PC (run by hand: --ignored --nocapture obs_says).
    #[test]
    #[ignore]
    fn obs_says() {
        let (port, _) = settings();
        let mut ws = Ws::connect(port).expect("connect");
        let hello = ws.recv().expect("hello");
        println!("hello: {hello}");
        ws.send("{\"op\":1,\"d\":{\"rpcVersion\":1,\"eventSubscriptions\":64}}").unwrap();
        println!("identified: {}", ws.recv().expect("identified"));
        for kind in ["GetStreamStatus", "GetRecordStatus"] {
            ws.send(&format!("{{\"op\":6,\"d\":{{\"requestType\":\"{kind}\",\"requestId\":\"{kind}\"}}}}")).unwrap();
            let r = ws.recv().expect("answer");
            println!("{kind}: outputActive={:?}", field(&r, "outputActive"));
        }
    }
}

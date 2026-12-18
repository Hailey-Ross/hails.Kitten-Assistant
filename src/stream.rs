//! Stream view: the kitten as a source for streaming software (OBS and the like) that works whatever the window does
//! (always on top or not, covered, off screen). Right-click > Streaming > Browser source turns it on: a tiny read-only
//! server on 127.0.0.1 serves a page with the kitten on a transparent background, to add as a Browser Source.
//!
//! GET /kitten?key=K   the page (a canvas that keeps fetching the newest frame)
//! GET /frame?key=K    the newest frame as a PNG
//!
//! The key (`stream-key.txt` next to the exe, made on first use) keeps other local programs and web pages from reading
//! the bubble's text. Nothing here changes what the kitten shows: there are no write calls.

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tiny_skia::Pixmap;

/// The stream view's address: next to the local endpoint's default port.
pub const ADDR: &str = "127.0.0.1:47614";
const MAX_OPEN: usize = 8;

static ON: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicUsize = AtomicUsize::new(0);
/// When a frame was last asked for (ms since the Unix epoch): frames are only encoded while someone watches.
static ASKED: AtomicU64 = AtomicU64::new(0);
static LATEST: Mutex<Option<Arc<Vec<u8>>>> = Mutex::new(None);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn key_path() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("stream-key.txt"))
}

/// The key, made (16 random bytes, hex) and saved the first time.
pub fn key() -> Result<String, String> {
    let p = key_path().ok_or("no exe folder")?;
    if let Ok(k) = std::fs::read_to_string(&p) {
        let k = k.trim().to_string();
        if k.len() >= 32 && k.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(k);
        }
    }
    let mut b = [0u8; 16];
    use windows_sys::Win32::Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG};
    if unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), b.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) } != 0 {
        return Err("could not make a stream key".into());
    }
    let k: String = b.iter().map(|x| format!("{x:02x}")).collect();
    std::fs::write(&p, &k).map_err(|e| format!("could not save {}: {e}", p.display()))?;
    Ok(k)
}

/// The URL to paste into a Browser Source.
pub fn url() -> Result<String, String> {
    Ok(format!("http://{ADDR}/kitten?key={}", key()?))
}

/// Turns the stream view on or off. The server starts the first time; off, it answers 404 to everything.
pub fn set(on: bool) -> Result<(), String> {
    if on && !STARTED.load(Ordering::SeqCst) {
        let key = key()?;
        let listener = TcpListener::bind(ADDR).map_err(|e| format!("stream view {ADDR}: {e}"))?;
        STARTED.store(true, Ordering::SeqCst);
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                if OPEN.load(Ordering::SeqCst) >= MAX_OPEN {
                    continue;
                }
                OPEN.fetch_add(1, Ordering::SeqCst);
                let key = key.clone();
                std::thread::spawn(move || {
                    let _ = serve(conn, &key);
                    OPEN.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
    }
    ON.store(on, Ordering::SeqCst);
    if !on {
        *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    Ok(())
}

/// Someone asked for a frame in the last 3 seconds.
pub fn wanted() -> bool {
    ON.load(Ordering::Relaxed) && now_ms().saturating_sub(ASKED.load(Ordering::Relaxed)) < 3000
}

/// The frame just drawn, for the page (call only when `wanted`).
pub fn publish(pix: &Pixmap) {
    if let Ok(png) = pix.encode_png() {
        *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(png));
    }
}

/// The page: a canvas the size of the frame, redrawn from /frame as fast as frames come (at most 30 a second).
fn page(key: &str) -> String {
    format!(
        r#"<!doctype html>
<html><head><meta charset="utf-8"><title>Kitten Assistant</title>
<style>html,body{{margin:0;background:transparent;overflow:hidden}}canvas{{display:block;width:100vw;height:100vh;object-fit:contain}}</style>
</head><body><canvas id="c"></canvas><script>
const c = document.getElementById('c'), g = c.getContext('2d');
async function tick() {{
  const t0 = performance.now();
  try {{
    const r = await fetch('/frame?key={key}', {{cache: 'no-store'}});
    if (r.ok) {{
      const img = await createImageBitmap(await r.blob());
      if (c.width !== img.width || c.height !== img.height) {{ c.width = img.width; c.height = img.height; }}
      g.clearRect(0, 0, c.width, c.height);
      g.drawImage(img, 0, 0);
      img.close();
    }}
  }} catch (e) {{}}
  setTimeout(tick, Math.max(0, 33 - (performance.now() - t0)));
}}
tick();
</script></body></html>"#
    )
}

fn reply(conn: &mut TcpStream, code: u16, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match code {
        200 => "OK",
        204 => "No Content",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Error",
    };
    write!(
        conn,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    conn.write_all(body)
}

fn serve(mut conn: TcpStream, key: &str) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(5)))?;
    conn.set_write_timeout(Some(Duration::from_secs(5)))?;
    let Some(req) = crate::listen::read_request(&mut conn).as_deref().and_then(crate::listen::parse) else {
        return reply(&mut conn, 404, "text/plain", b"");
    };
    if !ON.load(Ordering::SeqCst) || req.method != "GET" {
        return reply(&mut conn, 404, "text/plain", b"");
    }
    if !req.fields.get("key").is_some_and(|k| crate::listen::same(k, key)) {
        return reply(&mut conn, 401, "text/plain", b"wrong or missing key");
    }
    match req.path.as_str() {
        "/kitten" => reply(&mut conn, 200, "text/html; charset=utf-8", page(key).as_bytes()),
        "/frame" => {
            ASKED.store(now_ms(), Ordering::Relaxed);
            let png = LATEST.lock().unwrap_or_else(|e| e.into_inner()).clone();
            match png {
                Some(p) => reply(&mut conn, 200, "image/png", &p),
                // the first frame comes with the kitten's next tick
                None => reply(&mut conn, 204, "image/png", b""),
            }
        }
        _ => reply(&mut conn, 404, "text/plain", b""),
    }
}

//! Crash reports and usage counts for submit.hails.app (protocol v2).
//!
//! - A panic leaves a crash file in `reports\` next to the exe (the process then aborts). On the next start the
//!   kitten asks on its line and in the right-click menu: show the report, send it, or don't. "Always send crash
//!   reports" (Extras) sends without asking.
//! - Usage counts are off until "Share usage counts" (Extras) is on: named counters only, never text.
//! - Nothing is sent from a dev build (no build number).
//! - The install's ECDSA P-256 key is made the first time something is sent and kept encrypted for the user with
//!   DPAPI. No key or secret is in the exe.
//! - Logs stay verbose: only credentials and secrets are scrubbed, by value, across the whole report.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SERVER: &str = "https://submit.hails.app";
const APP: &str = "kitten-assistant";
/// The crash log's most: 256 KB decoded.
const LOG_MAX: usize = 256 * 1024;
/// Log lines a crash file keeps from kitten-assistant.log.
const LOG_LINES: usize = 400;

/// The usage counters the server knows for this app (protocol v2, section 11).
pub const COUNTERS: [&str; 26] = [
    "start", "crash.restart", "cmd.say", "cmd.idle", "cmd.do", "cmd.wrap", "cmd.watch", "cmd.timer", "cmd.sign",
    "cmd.snapshot", "menu.open", "feature.on-top", "feature.stream", "feature.capture", "feature.now-playing",
    "feature.on-air", "feature.twitch", "feature.quiet", "feature.battery", "feature.hotkey", "feature.reminders",
    "feature.calendar", "feature.ping", "pet", "focus.session", "update.applied",
];

/// `reports\` next to the exe.
pub fn dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("reports"))
}

fn unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---------------------------------------------------------------------------------------------------------------
// Crash files

/// The panic hook's part: write a crash file (summary line, version, OS, backtrace, the log's tail). A dev build
/// writes none.
pub fn crashed(message: &str, location: &str, log: &Path) {
    if crate::update::is_dev_build() {
        return;
    }
    let Some(d) = dir() else { return };
    let _ = std::fs::create_dir_all(&d);
    let text = crash_text(message, location, &std::backtrace::Backtrace::force_capture().to_string(), &std::fs::read_to_string(log).unwrap_or_default());
    let _ = std::fs::write(d.join(format!("crash-{}.txt", unix())), text);
}

fn crash_text(message: &str, location: &str, backtrace: &str, log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    let tail = lines[lines.len().saturating_sub(LOG_LINES)..].join("\n");
    format!(
        "summary: {} at {location}\nversion: {}\nos: {}\n\nbacktrace:\n{backtrace}\n\n--- kitten-assistant.log, last {LOG_LINES} lines ---\n{tail}\n",
        message.replace(['\r', '\n'], " "),
        crate::update::label(),
        os()
    )
}

/// The oldest crash file waiting for an answer.
pub fn pending() -> Option<PathBuf> {
    pending_in(&dir()?)
}

fn pending_in(d: &Path) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(d)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("crash-") && n.ends_with(".txt") && !n.ends_with(".preview.txt")))
        .collect();
    v.sort();
    v.into_iter().next()
}

/// What a crash file would send: (summary, log), both scrubbed.
pub fn crash_report(file: &Path) -> Result<(String, String), String> {
    let raw = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let log = clean_log(&scrub(&drop_status_text(&raw)));
    let first = log.lines().find_map(|l| l.strip_prefix("summary: ")).unwrap_or("panic");
    Ok((summary(first), log))
}

/// Versions up to 0.1.1h logged the text of a status line passed without `say`; a log can still hold such lines.
fn drop_status_text(log: &str) -> String {
    let line = |l: &str| if l.starts_with("no command `") { "(a status line passed without `say`)".to_string() } else { l.to_string() };
    log.lines().map(line).collect::<Vec<_>>().join("\n") + if log.ends_with('\n') { "\n" } else { "" }
}

/// The scrubbed report written next to the crash file, for "Show the report".
pub fn preview(file: &Path) -> Result<PathBuf, String> {
    let (summary, log) = crash_report(file)?;
    let p = file.with_extension("preview.txt");
    std::fs::write(&p, format!("What would be sent to {SERVER}:\n\nsummary: {summary}\n\n{log}")).map_err(|e| e.to_string())?;
    Ok(p)
}

/// The crash file was answered: remove it and its preview.
pub fn done(file: &Path) {
    let _ = std::fs::remove_file(file.with_extension("preview.txt"));
    let _ = std::fs::remove_file(file);
}

// ---------------------------------------------------------------------------------------------------------------
// Scrubbing: credentials and secrets only, by value; everything else stays

/// Replace every credential-looking value with `[secret]`: GitHub tokens, `pt_` keys, Bearer / Authorization
/// values, private-key blocks, URL query strings and secret-looking URL path parts (calendar feeds, webhooks), and
/// any long letters-and-digits run that looks like a key.
pub fn scrub(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    // private-key blocks first: they span lines
    while let Some(at) = rest.find("-----BEGIN ") {
        let head_end = rest[at..].find('\n').map_or(rest.len(), |i| at + i);
        if !rest[at..head_end].contains("PRIVATE KEY") {
            out.push_str(&rest[..head_end]);
            rest = &rest[head_end..];
            continue;
        }
        out.push_str(&rest[..at]);
        out.push_str("[secret]");
        rest = match rest[at..].find("-----END ") {
            Some(e) => {
                let s = &rest[at + e + 9..];
                s.find("-----").map_or("", |i| &s[i + 5..])
            }
            None => "",
        };
    }
    out.push_str(rest);
    out.lines().map(scrub_line).collect::<Vec<_>>().join("\n") + if text.ends_with('\n') { "\n" } else { "" }
}

fn scrub_line(line: &str) -> String {
    // a header value: everything after it on the line
    for key in ["authorization:", "bearer "] {
        if let Some(i) = line.to_ascii_lowercase().find(key) {
            return format!("{}{}[secret]", scrub_line(&line[..i]), &line[i..i + key.len()]);
        }
    }
    let line = scrub_quoted(line);
    let mut out = String::with_capacity(line.len());
    let mut word = String::new();
    for c in line.chars() {
        if word_char(c) {
            word.push(c);
        } else {
            out.push_str(&scrub_word(&word));
            word.clear();
            out.push(c);
        }
    }
    out.push_str(&scrub_word(&word));
    // a link's `?token=...` is taken twice: as a value, then as the link's query
    out.replace("[secret][secret]", "[secret]")
}

/// `password="..."`, `password: ...`, `password = ...` and `"password":"..."` (escaped quotes too): the value goes, up
/// to its closing quote, or to the next space without one. `key=...` without quotes is `scrub_word`'s part.
fn scrub_quoted(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find([':', '=']) {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        out.push_str(&rest[..=at]);
        rest = after;
        let name = before.trim_end().trim_end_matches(['"', '\'', '\\']);
        let name = &name[name.rfind(|c: char| !(c.is_ascii_alphanumeric() || "_-".contains(c))).map_or(0, |i| i + name[i..].chars().next().map_or(1, char::len_utf8))..];
        let value = after.trim_start();
        let open = value.trim_start_matches('\\');
        let escaped = open.len() < value.len();
        let quote = open.chars().next().filter(|c| "\"'".contains(*c));
        let len = match quote {
            Some(q) if secret_name(name) => {
                let text = &open[1..];
                let mut skip = false;
                text.find(|c: char| {
                    if skip {
                        skip = false;
                        return false;
                    }
                    if c == '\\' && !escaped {
                        skip = true;
                        return false;
                    }
                    c == q || (escaped && c == '\\')
                })
                .unwrap_or(text.len())
            }
            // `token::name` is a Rust path and `token == x` a comparison, not a value
            None if plain_secret_name(name) && !value.starts_with([':', '=']) => value.find(char::is_whitespace).unwrap_or(value.len()),
            _ => continue,
        };
        if len == 0 {
            continue;
        }
        let from = after.len() - open.len() + quote.map_or(0, |_| 1);
        out.push_str(&after[..from]);
        out.push_str("[secret]");
        rest = &after[from + len..];
    }
    out.push_str(rest);
    out
}

/// Names that hold a secret even in plain `name: value` text, where `key:` or `pin:` is often just a word.
fn plain_secret_name(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    ["token", "secret", "password", "passwd", "apikey", "api_key", "api-key"].iter().any(|n| k.ends_with(n))
}

/// Characters of one "word": a token, a URL, a path piece.
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-+/=.%:?&~@#".contains(c)
}

fn scrub_word(w: &str) -> String {
    let lower = w.to_ascii_lowercase();
    if let Some(i) = ["https://", "http://", "webcal://"].iter().find_map(|p| lower.find(p)) {
        return format!("{}{}", scrub_word(&w[..i]), scrub_url(&w[i..]));
    }
    if ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "pt_"].iter().any(|p| lower.starts_with(p) && w.len() >= p.len() + 8) {
        return "[secret]".into();
    }
    // key=value: keep the key, judge the value
    if let Some((k, v)) = w.split_once('=') {
        if !v.is_empty() && (secret_name(k) || looks_secret(v)) {
            return format!("{k}=[secret]");
        }
    }
    // a signed web token (JWT): dotted base64 that starts with `{"`
    if looks_secret(w) || (w.starts_with("eyJ") && w.len() >= 24 && w.contains('.')) {
        return "[secret]".into();
    }
    w.to_string()
}

/// A URL: the query string goes, and any path part that looks like a key (a calendar's private feed, a webhook).
fn scrub_url(u: &str) -> String {
    let (base, query) = u.split_once('?').map_or((u, None), |(b, q)| (b, Some(q)));
    let (scheme, rest) = base.split_once("://").unwrap_or(("", base));
    let mut parts = rest.split('/');
    let host = parts.next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host.to_string(), |(_, h)| format!("[secret]@{h}"));
    let path: Vec<String> = parts.map(|p| if looks_secret(p) || p.starts_with("private-") { "[secret]".into() } else { p.to_string() }).collect();
    let mut out = format!("{scheme}://{host}");
    for p in path {
        out.push('/');
        out.push_str(&p);
    }
    if query.is_some() {
        out.push_str("?[secret]");
    }
    out
}

fn secret_name(k: &str) -> bool {
    let k = k.to_ascii_lowercase();
    ["token", "secret", "password", "passwd", "apikey", "api_key", "api-key", "auth", "key", "pin", "sig", "signature"].iter().any(|n| k.ends_with(n))
}

/// A key-looking run: 24 or more of letters, digits and `_-+/=` with both letters and digits, and not a path or
/// a dotted name.
fn looks_secret(w: &str) -> bool {
    let core = w.trim_end_matches('=');
    core.len() >= 24
        && core.chars().all(|c| c.is_ascii_alphanumeric() || "_-+/".contains(c))
        && core.chars().any(|c| c.is_ascii_digit())
        && core.chars().any(|c| c.is_ascii_alphabetic())
        && core.chars().filter(|&c| c == '/').count() <= 1
}

/// The one-line summary: printable ASCII only, `\` as `/` and `"` as `'`, at most 200.
pub fn summary(s: &str) -> String {
    let t: String = s.chars().filter_map(|c| match c {
        '\\' => Some('/'),
        '"' => Some('\''),
        c if (' '..='~').contains(&c) => Some(c),
        _ => None,
    }).collect();
    let t = t.trim();
    let t: String = t.chars().take(200).collect();
    if t.is_empty() { "panic".into() } else { t }
}

/// The log: `\n` line endings, tabs as spaces, no other control characters, at most 256 KB (its end kept).
fn clean_log(s: &str) -> String {
    let t: String = s.replace("\r\n", "\n").replace('\t', "    ").chars().filter(|&c| c == '\n' || !c.is_control()).collect();
    if t.len() <= LOG_MAX {
        return t;
    }
    let mut cut = t.len() - (LOG_MAX - 64);
    while !t.is_char_boundary(cut) {
        cut += 1;
    }
    let cut = t[cut..].find('\n').map_or(cut, |i| cut + i + 1);
    format!("(the start was cut to fit 256 KB)\n{}", &t[cut..])
}

// ---------------------------------------------------------------------------------------------------------------
// The OS

#[repr(C)]
struct OsVersion {
    size: u32,
    major: u32,
    minor: u32,
    build: u32,
    platform: u32,
    csd: [u16; 128],
}

#[link(name = "ntdll")]
extern "system" {
    fn RtlGetVersion(v: *mut OsVersion) -> i32;
}

/// `windows-11` from build 22000, else `windows-10`.
pub fn os() -> &'static str {
    let mut v = OsVersion { size: std::mem::size_of::<OsVersion>() as u32, major: 0, minor: 0, build: 0, platform: 0, csd: [0; 128] };
    // SAFETY: a valid, sized struct for the call to fill.
    let ok = unsafe { RtlGetVersion(&mut v) } == 0;
    if ok && v.major >= 10 && v.build >= 22000 { "windows-11" } else { "windows-10" }
}

// ---------------------------------------------------------------------------------------------------------------
// The install's key: ECDSA P-256 through Windows CNG, kept with DPAPI

pub struct Key {
    handle: windows_sys::Win32::Security::Cryptography::BCRYPT_KEY_HANDLE,
    /// 0x04 || X || Y
    pub point: [u8; 65],
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key handle this struct owns.
        unsafe { windows_sys::Win32::Security::Cryptography::BCryptDestroyKey(self.handle) };
    }
}

fn nt(status: i32, what: &str) -> Result<(), String> {
    if status == 0 { Ok(()) } else { Err(format!("{what} failed: 0x{:08x}", status as u32)) }
}

impl Key {
    /// The install's key from `file`, made and saved there the first time.
    pub fn load_or_make(file: &Path) -> Result<Key, String> {
        if let Ok(sealed) = std::fs::read(file) {
            return Key::import(&dpapi(&sealed, false)?);
        }
        let key = Key::generate()?;
        let blob = key.export()?;
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(file, dpapi(&blob, true)?).map_err(|e| format!("could not save the key: {e}"))?;
        Ok(key)
    }

    fn generate() -> Result<Key, String> {
        use windows_sys::Win32::Security::Cryptography::*;
        let mut h: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
        // SAFETY: the P-256 pseudo-handle; h is written by the call and finalized before use.
        unsafe {
            nt(BCryptGenerateKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, &mut h, 256, 0), "BCryptGenerateKeyPair")?;
            if let Err(e) = nt(BCryptFinalizeKeyPair(h, 0), "BCryptFinalizeKeyPair") {
                BCryptDestroyKey(h);
                return Err(e);
            }
        }
        Key::with_point(h)
    }

    fn import(blob: &[u8]) -> Result<Key, String> {
        use windows_sys::Win32::Security::Cryptography::*;
        let mut h: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
        // SAFETY: blob is a whole ECCPRIVATEBLOB this module exported.
        unsafe { nt(BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, std::ptr::null_mut(), BCRYPT_ECCPRIVATE_BLOB, &mut h, blob.as_ptr(), blob.len() as u32, 0), "BCryptImportKeyPair")? };
        Key::with_point(h)
    }

    fn with_point(h: windows_sys::Win32::Security::Cryptography::BCRYPT_KEY_HANDLE) -> Result<Key, String> {
        let mut key = Key { handle: h, point: [0; 65] };
        let blob = key.blob(windows_sys::Win32::Security::Cryptography::BCRYPT_ECCPUBLIC_BLOB)?;
        // BCRYPT_ECCKEY_BLOB: magic, cbKey (32), then X and Y
        if blob.len() != 8 + 64 {
            return Err("unexpected public key size".into());
        }
        key.point[0] = 4;
        key.point[1..].copy_from_slice(&blob[8..]);
        Ok(key)
    }

    fn export(&self) -> Result<Vec<u8>, String> {
        self.blob(windows_sys::Win32::Security::Cryptography::BCRYPT_ECCPRIVATE_BLOB)
    }

    fn blob(&self, kind: windows_sys::core::PCWSTR) -> Result<Vec<u8>, String> {
        use windows_sys::Win32::Security::Cryptography::BCryptExportKey;
        let mut n = 0u32;
        // SAFETY: a size query, then an export into a buffer of that size.
        unsafe {
            nt(BCryptExportKey(self.handle, std::ptr::null_mut(), kind, std::ptr::null_mut(), 0, &mut n, 0), "BCryptExportKey")?;
            let mut out = vec![0u8; n as usize];
            nt(BCryptExportKey(self.handle, std::ptr::null_mut(), kind, out.as_mut_ptr(), n, &mut n, 0), "BCryptExportKey")?;
            out.truncate(n as usize);
            Ok(out)
        }
    }

    /// The public key as sent: the uncompressed point in base64.
    pub fn public(&self) -> String {
        crate::obs::base64(&self.point)
    }

    /// The key id: the first 16 bytes of SHA-256(point), hex (the server's rate limits and bans go by it).
    pub fn id(&self) -> String {
        sha256(&self.point)[..16].iter().map(|b| format!("{b:02x}")).collect()
    }

    /// r || s over SHA-256(data), base64.
    pub fn sign(&self, data: &[u8]) -> Result<String, String> {
        use windows_sys::Win32::Security::Cryptography::BCryptSignHash;
        let hash = sha256(data);
        let mut sig = [0u8; 64];
        let mut n = 0u32;
        // SAFETY: a 32-byte hash in, a 64-byte buffer out.
        unsafe { nt(BCryptSignHash(self.handle, std::ptr::null(), hash.as_ptr(), 32, sig.as_mut_ptr(), 64, &mut n, 0), "BCryptSignHash")? };
        if n != 64 {
            return Err("unexpected signature size".into());
        }
        Ok(crate::obs::base64(&sig))
    }
}

fn sha256(data: &[u8]) -> [u8; 32] {
    crate::obs::sha256(data)
}

/// DPAPI for the current user: seal or open.
fn dpapi(data: &[u8], seal: bool) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: input points at data for the call; out is filled by Windows and freed with LocalFree below.
    unsafe {
        let ok = if seal {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            return Err(format!("DPAPI {} failed", if seal { "protect" } else { "unprotect" }));
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sending

/// POST `body` with curl.exe: (HTTP status, answer).
fn post(url: &str, content_type: &str, signature: Option<&str>, body: &[u8]) -> Result<(u16, String), String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut cmd = Command::new(root.join(r"System32\curl.exe"));
    cmd.args(["-sS", "--max-time", "60", "-X", "POST", "-A", "kitten-assistant", "-H", "Expect:", "-H"]).arg(format!("Content-Type: {content_type}"));
    if let Some(s) = signature {
        cmd.arg("-H").arg(format!("X-NM-Signature: {s}"));
    }
    cmd.args(["--data-binary", "@-", "-w", "\n%{http_code}", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = cmd.spawn().map_err(|e| format!("curl: {e}"))?;
    child.stdin.take().ok_or("curl: no stdin")?.write_all(body).map_err(|e| format!("curl: {e}"))?;
    let out = child.wait_with_output().map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let (answer, code) = text.rsplit_once('\n').unwrap_or(("", text.as_str()));
    Ok((code.trim().parse().unwrap_or(0), answer.to_string()))
}

fn number(json: &str, key: &str) -> Option<u64> {
    crate::obs::field(json, key)?.trim().parse().ok()
}

/// A challenge for `key`: (nonce, server time, when it was asked here).
fn challenge(server: &str, key: &Key) -> Result<(String, u64, std::time::Instant), String> {
    let asked = std::time::Instant::now();
    let (code, answer) = post(&format!("{server}/v1/challenge"), "application/json", None, format!("{{\"key\":\"{}\"}}", key.public()).as_bytes())?;
    if code != 200 {
        return Err(format!("challenge: HTTP {code}"));
    }
    let nonce = crate::obs::string(&answer, "nonce").ok_or("challenge: no nonce")?;
    let now = number(&answer, "now").ok_or("challenge: no time")?;
    if nonce.is_empty() || !nonce.chars().all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)) {
        return Err("challenge: odd nonce".into());
    }
    Ok((nonce, now, asked))
}

/// The package, byte for byte as the server rebuilds it.
fn package(kind: &str, version: &str, key: &str, nonce: &str, created: u64, body: &str) -> String {
    format!("{{\"v\":2,\"kind\":\"{kind}\",\"app\":\"{APP}\",\"version\":\"{version}\",\"key\":\"{key}\",\"nonce\":\"{nonce}\",\"created\":{created},\"body\":{body}}}")
}

/// The version as sent: `0.1.1 (build 57)`, only the allowed characters.
fn version() -> String {
    crate::update::label().chars().filter(|c| c.is_ascii_alphanumeric() || " .,()+-".contains(*c)).take(80).collect()
}

fn crash_body(summary: &str, log: &str) -> String {
    let mut log = log.to_string();
    // the smallest package is 512 bytes
    while log.len() < 400 {
        log.push_str("\n(end of report)");
    }
    format!("{{\"os\":\"{}\",\"summary\":\"{summary}\",\"log\":\"{}\"}}", os(), crate::obs::base64(log.as_bytes()))
}

/// Sign and send one package of `kind` with `body`: the receipt.
fn submit(server: &str, key_file: &Path, kind: &str, body: impl Fn(u64) -> Result<String, String>) -> Result<String, String> {
    if crate::update::is_dev_build() && server == SERVER {
        return Err("a dev build sends nothing".into());
    }
    let new = !key_file.exists();
    let key = Key::load_or_make(key_file)?;
    if new {
        crate::log(&format!("reports: made this install's key, id {}", key.id()));
    }
    let (nonce, now, asked) = challenge(server, &key)?;
    let created = now + asked.elapsed().as_secs();
    let pkg = package(kind, &version(), &key.public(), &nonce, created, &body(created)?);
    let sig = key.sign(pkg.as_bytes())?;
    let (code, answer) = post(&format!("{server}/v2/submit/{kind}"), "application/vnd.hails.package+json", Some(&sig), pkg.as_bytes())?;
    if code != 202 {
        return Err(format!("{kind}: HTTP {code}"));
    }
    crate::obs::string(&answer, "receipt").ok_or_else(|| format!("{kind}: no receipt"))
}

fn key_file() -> Result<PathBuf, String> {
    Ok(dir().ok_or("no reports folder")?.join("key.dpapi"))
}

/// Send one crash file; it is removed once the server took it.
pub fn send_crash(file: &Path) -> Result<String, String> {
    send_crash_to(SERVER, &key_file()?, file)
}

fn send_crash_to(server: &str, key_file: &Path, file: &Path) -> Result<String, String> {
    let (summary, log) = crash_report(file)?;
    let receipt = submit(server, key_file, "crash", |_| Ok(crash_body(&summary, &log)))?;
    done(file);
    Ok(receipt)
}

/// A crash report is on its way.
static SENDING: AtomicBool = AtomicBool::new(false);

/// A crash report is being sent right now: the menu doesn't offer it meanwhile.
pub fn sending() -> bool {
    SENDING.load(Ordering::SeqCst)
}

/// Send a crash file on a thread of its own, logging what happened. One at a time: a second click on "Send it"
/// while the first is on its way does nothing.
pub fn send_crash_later(file: PathBuf) {
    if SENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let sent = std::thread::Builder::new().name("crash report".into()).spawn(move || {
        match send_crash(&file) {
            Ok(r) => crate::log(&format!("crash report sent: receipt {r}")),
            Err(e) => crate::log(&format!("crash report: {e}")),
        }
        SENDING.store(false, Ordering::SeqCst);
    });
    if let Err(e) = sent {
        SENDING.store(false, Ordering::SeqCst);
        crate::log(&format!("crash report: {e}"));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Usage counts: `usage.txt` holds `from=<unix>` then one counter name per line

fn usage_file() -> Option<PathBuf> {
    Some(dir()?.join("usage.txt"))
}

/// Count one use of `name` when "Share usage counts" is on and this is not a dev build.
pub fn count(name: &str) {
    if crate::update::is_dev_build() || crate::win::setting("usage").as_deref() != Some("1") || !COUNTERS.contains(&name) {
        return;
    }
    if let Some(f) = usage_file() {
        count_in(&f, name);
    }
}

fn count_in(file: &Path, name: &str) {
    use std::io::Write;
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let new = !file.exists();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        if new {
            let _ = writeln!(f, "from={}", unix());
        }
        let _ = writeln!(f, "{name}");
    }
}

/// True the first time it is asked on `day` (Unix days), kept in `usage-day.txt` so a restart doesn't count the
/// features that are on again.
pub fn new_day(day: u64) -> bool {
    !crate::update::is_dev_build() && dir().is_some_and(|d| new_day_in(&d.join("usage-day.txt"), day))
}

fn new_day_in(file: &Path, day: u64) -> bool {
    if std::fs::read_to_string(file).is_ok_and(|s| s.trim() == day.to_string()) {
        return false;
    }
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(file, day.to_string());
    true
}

/// Sharing was turned off: the counts made so far are never sent.
pub fn forget_usage() {
    if let Some(d) = dir() {
        let _ = std::fs::remove_file(d.join("usage.txt"));
        let _ = std::fs::remove_file(d.join("usage-day.txt"));
    }
}

/// (from, counts in rising name order) from a usage file.
fn tally(text: &str) -> (Option<u64>, Vec<(String, u64)>) {
    let mut from = None;
    let mut m = std::collections::BTreeMap::new();
    for l in text.lines().map(str::trim) {
        if let Some(v) = l.strip_prefix("from=") {
            from = v.parse().ok();
        } else if COUNTERS.contains(&l) {
            *m.entry(l.to_string()).or_insert(0u64) += 1;
        }
    }
    (from, m.into_iter().map(|(k, v)| (k, v.min(10_000_000))).collect())
}

fn usage_body(from: u64, to: u64, counts: &[(String, u64)]) -> String {
    let from = from.max(to.saturating_sub(31 * 86_400)).min(to.saturating_sub(1));
    let pairs: Vec<String> = counts.iter().map(|(k, v)| format!("[\"{k}\",{v}]")).collect();
    format!("{{\"os\":\"{}\",\"from\":{from},\"to\":{to},\"counts\":[{}]}}", os(), pairs.join(","))
}

/// Send the counts once a day when sharing is on; the file starts over after the server took them.
pub fn send_usage_if_due() {
    if crate::update::is_dev_build() || crate::win::setting("usage").as_deref() != Some("1") {
        return;
    }
    let (Some(f), Ok(key)) = (usage_file(), key_file()) else { return };
    let Ok(text) = std::fs::read_to_string(&f) else { return };
    let (from, counts) = tally(&text);
    let Some(from) = from else { return };
    // a day, less an hour: the check comes once a day, and one a few seconds early would wait for the next day's
    if counts.is_empty() || unix() < from + 23 * 3600 {
        return;
    }
    let sent = std::thread::Builder::new().name("usage counts".into()).spawn(move || match send_usage_to(SERVER, &key, &f, from, &counts, text.len()) {
        Ok(r) => crate::log(&format!("usage counts sent: receipt {r}")),
        Err(e) => crate::log(&format!("usage counts: {e}")),
    });
    if let Err(e) = sent {
        crate::log(&format!("usage counts: {e}"));
    }
}

/// `read` is how much of the file the counts came from.
fn send_usage_to(server: &str, key_file: &Path, file: &Path, from: u64, counts: &[(String, u64)], read: usize) -> Result<String, String> {
    let receipt = submit(server, key_file, "usage", |created| Ok(usage_body(from, created, counts)))?;
    start_over(file, read);
    Ok(receipt)
}

/// The first `read` bytes were sent: what was counted meanwhile stays. No file (sharing was turned off) stays none.
fn start_over(file: &Path, read: usize) {
    if let Ok(text) = std::fs::read_to_string(file) {
        let _ = std::fs::write(file, format!("from={}\n{}", unix(), text.get(read..).unwrap_or("")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kitten-report-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn scrub_takes_secrets_and_keeps_paths() {
        let log = "calendar: curl https://calendar.google.com/calendar/ical/me%40x.com/private-0a1b2c3d4e5f/basic.ics: 404\n\
                   could not save C:\\Users\\User\\AppData\\Local\\KittenAssistant\\kitten-assistant.ini: denied\n\
                   token ghp_abcdefghijklmnopqrstuvwxyz0123456789 and pt_live_0123456789abcdef\n\
                   Authorization: Bearer abc.def.ghi\n\
                   https://discord.com/api/webhooks/123456789012345678/AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789?wait=true\n\
                   -----BEGIN EC PRIVATE KEY-----\nMHcCAQEEIabc\n-----END EC PRIVATE KEY-----\n\
                   password=hunter2 api_key=x panicked at src/scene.rs:120:5\n";
        let s = scrub(log);
        assert!(!s.contains("private-0a1b"), "{s}");
        assert!(s.contains("calendar.google.com/calendar/ical/me%40x.com/[secret]/basic.ics"), "{s}");
        assert!(s.contains(r"C:\Users\User\AppData\Local\KittenAssistant\kitten-assistant.ini"), "{s}");
        assert!(!s.contains("ghp_") && !s.contains("pt_live"), "{s}");
        assert!(s.contains("Authorization:[secret]") && !s.contains("abc.def"), "{s}");
        assert!(s.contains("discord.com/api/webhooks/123456789012345678/[secret]?[secret]"), "{s}");
        assert!(!s.contains("MHcCAQ") && !s.contains("PRIVATE KEY"), "{s}");
        assert!(s.contains("password=[secret] api_key=[secret]"), "{s}");
        assert!(s.contains("panicked at src/scene.rs:120:5"), "{s}");
    }

    #[test]
    fn scrub_takes_quoted_secrets() {
        for (raw, want) in [
            (r#"password="hunter2" next"#, r#"password="[secret]" next"#),
            (r#"password = 'hunter two', next"#, r#"password = '[secret]', next"#),
            (r#"{"token":"abc","n":1}"#, r#"{"token":"[secret]","n":1}"#),
            (r#"{\"token\":\"abc\",\"n\":1}"#, r#"{\"token\":\"[secret]\",\"n\":1}"#),
            (r#"secret="a\"b" next"#, r#"secret="[secret]" next"#),
            ("Password: hunter2 next", "Password: [secret] next"),
            ("password=hunter2 next", "password=[secret] next"),
            ("password=hunter!two next", "password=[secret] next"),
            ("password = hunter2 next", "password = [secret] next"),
            ("password=hunter,two next", "password=[secret] next"),
            ("https://h.example/feed?token=a!b next", "https://h.example/feed?[secret] next"),
            ("password=\"caf\u{e9} \u{b7}\" \u{b7}", "password=\"[secret]\" \u{b7}"),
            ("\u{b7}password: x", "\u{b7}password: [secret]"),
            ("t eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ4In0.c2ln", "t [secret]"),
        ] {
            assert_eq!(scrub(raw), want);
            assert_eq!(scrub(want), want, "scrubbing twice changes nothing");
        }
        // ordinary log and backtrace lines stay
        for keep in [
            "  12: kitten_assistant::token::parse at src/scene.rs:120:5",
            "reports: made this install's key, id 0a1b",
            "the menu key: Escape",
            "left: token == other",
            r#"title="My song" at C:\Users\User\x.txt: denied"#,
            "password:",
            "password=\"\"",
        ] {
            assert_eq!(scrub(keep), keep);
        }
    }

    #[test]
    fn a_report_leaves_out_status_text_an_older_version_logged() {
        let d = scratch("status-text");
        let f = d.join("crash-1.txt");
        std::fs::write(&f, crash_text("boom", "src/main.rs:1:2", "0: main", "before\nno command `Private words`: taken as say \"Private words\"\nafter")).unwrap();
        let (_, log) = crash_report(&f).unwrap();
        assert!(!log.contains("Private") && log.contains("before\n(a status line passed without `say`)\nafter"), "{log}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn features_count_once_a_day_and_counts_made_while_sending_stay() {
        let d = scratch("day");
        let day = d.join("usage-day.txt");
        assert!(new_day_in(&day, 20_000));
        assert!(!new_day_in(&day, 20_000), "a restart on the same day");
        assert!(new_day_in(&day, 20_001));
        let f = d.join("usage.txt");
        count_in(&f, "pet");
        let read = std::fs::read_to_string(&f).unwrap().len();
        count_in(&f, "cmd.say");
        start_over(&f, read);
        let (from, counts) = tally(&std::fs::read_to_string(&f).unwrap());
        assert!(from.is_some());
        assert_eq!(counts, vec![("cmd.say".into(), 1)]);
        std::fs::remove_file(&f).unwrap();
        start_over(&f, read);
        assert!(!f.exists(), "sharing was turned off meanwhile");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn summary_is_one_safe_line() {
        assert_eq!(summary("index out of range at C:\\x\\\"y\".rs:1\n"), "index out of range at C:/x/'y'.rs:1");
        assert_eq!(summary("caf\u{e9} \u{1}"), "caf");
        assert_eq!(summary(""), "panic");
        assert_eq!(summary(&"a".repeat(300)).len(), 200);
    }

    #[test]
    fn log_is_clean_and_capped() {
        assert_eq!(clean_log("a\r\nb\tc\u{7}\n"), "a\nb    c\n");
        let big = "x".repeat(100) + "\n";
        let t = clean_log(&big.repeat(4000));
        assert!(t.len() <= LOG_MAX && t.starts_with("(the start was cut"));
    }

    #[test]
    fn crash_file_round_trip() {
        let d = scratch("crash");
        assert!(pending_in(&d).is_none());
        let f = d.join("crash-100.txt");
        std::fs::write(&f, crash_text("boom \"x\"", "src/main.rs:1:2", "0: main", "line one\r\ncalendar: https://h.example/feed?token=abc")).unwrap();
        std::fs::write(d.join("crash-200.txt"), "summary: later").unwrap();
        assert_eq!(pending_in(&d).as_deref(), Some(f.as_path()));
        let (s, log) = crash_report(&f).unwrap();
        assert_eq!(s, "boom 'x' at src/main.rs:1:2");
        assert!(log.contains("line one\ncalendar: https://h.example/feed?[secret]"), "{log}");
        let body = crash_body(&s, &log);
        assert!(!body.contains('\n') && !body.contains("\\"), "{body}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn package_layout_is_exact() {
        let p = package("crash", "0.1.1 (build 57)", "BAAA", "bm9uY2U=", 1_700_000_000, "{\"os\":\"windows-11\"}");
        assert_eq!(p, "{\"v\":2,\"kind\":\"crash\",\"app\":\"kitten-assistant\",\"version\":\"0.1.1 (build 57)\",\"key\":\"BAAA\",\"nonce\":\"bm9uY2U=\",\"created\":1700000000,\"body\":{\"os\":\"windows-11\"}}");
        assert!(version().chars().all(|c| c.is_ascii_alphanumeric() || " .,()+-".contains(c)));
    }

    #[test]
    fn usage_tally_and_body() {
        let d = scratch("usage");
        let f = d.join("usage.txt");
        for n in ["cmd.say", "start", "cmd.say", "pet"] {
            count_in(&f, n);
        }
        std::fs::OpenOptions::new().append(true).open(&f).map(|mut h| std::io::Write::write_all(&mut h, b"bogus\n")).unwrap().ok();
        let (from, counts) = tally(&std::fs::read_to_string(&f).unwrap());
        assert!(from.is_some());
        assert_eq!(counts, vec![("cmd.say".into(), 2), ("pet".into(), 1), ("start".into(), 1)]);
        let b = usage_body(100, 100 + 40 * 86_400, &counts);
        assert!(b.contains(&format!("\"from\":{}", 100 + 9 * 86_400)), "{b}");
        assert!(b.ends_with("\"counts\":[[\"cmd.say\",2],[\"pet\",1],[\"start\",1]]}"), "{b}");
        let mut sorted = COUNTERS.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), COUNTERS.len());
        assert!(COUNTERS.iter().all(|n| n.len() <= 48 && n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Check r||s over SHA-256 against the point, as the server would.
    fn verify(point: &[u8; 65], data: &[u8], sig_b64: &str) -> bool {
        use windows_sys::Win32::Security::Cryptography::*;
        let sig = b64decode(sig_b64);
        let mut blob = Vec::new();
        blob.extend_from_slice(&0x3153_4345u32.to_le_bytes()); // BCRYPT_ECDSA_PUBLIC_P256_MAGIC
        blob.extend_from_slice(&32u32.to_le_bytes());
        blob.extend_from_slice(&point[1..]);
        let mut h: BCRYPT_KEY_HANDLE = std::ptr::null_mut();
        let hash = sha256(data);
        unsafe {
            if BCryptImportKeyPair(BCRYPT_ECDSA_P256_ALG_HANDLE, std::ptr::null_mut(), BCRYPT_ECCPUBLIC_BLOB, &mut h, blob.as_ptr(), blob.len() as u32, 0) != 0 {
                return false;
            }
            let ok = BCryptVerifySignature(h, std::ptr::null(), hash.as_ptr(), 32, sig.as_ptr(), sig.len() as u32, 0) == 0;
            BCryptDestroyKey(h);
            ok
        }
    }

    fn b64decode(s: &str) -> Vec<u8> {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let (mut acc, mut bits) = (0u32, 0);
        for c in s.bytes().filter(|&c| c != b'=') {
            acc = (acc << 6) | A.iter().position(|&a| a == c).unwrap() as u32;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((acc >> bits) as u8);
            }
        }
        out
    }

    #[test]
    fn key_is_kept_sealed_and_signs() {
        let d = scratch("key");
        let f = d.join("key.dpapi");
        let k1 = Key::load_or_make(&f).unwrap();
        let sealed = std::fs::read(&f).unwrap();
        assert!(!sealed.windows(32).any(|w| k1.point[1..33] == *w), "the file is sealed");
        let k2 = Key::load_or_make(&f).unwrap();
        assert_eq!(k1.point, k2.point);
        assert_eq!(k1.id().len(), 32);
        assert_eq!(b64decode(&k1.public()).len(), 65);
        let sig = k2.sign(b"hello").unwrap();
        assert_eq!(b64decode(&sig).len(), 64);
        assert!(verify(&k1.point, b"hello", &sig));
        assert!(!verify(&k1.point, b"hellp", &sig));
        drop((k1, k2));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A local stand-in for the server: the challenge, then a submit whose signature and layout it checks.
    #[test]
    fn sends_a_crash_to_a_local_server() {
        use std::io::{Read, Write};
        let d = scratch("send");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 65536];
                let (head, body) = loop {
                    let n = s.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf).into_owned();
                    if let Some(i) = text.find("\r\n\r\n") {
                        let len: usize = text[..i].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap();
                        if buf.len() >= i + 4 + len {
                            break (text[..i].to_string(), buf[i + 4..i + 4 + len].to_vec());
                        }
                    }
                };
                let answer = if head.starts_with("POST /v1/challenge ") {
                    "{\"expires\":2000000300,\"nonce\":\"bm9uY2Vub25jZW5vbmNlbm9uY2Vub25jZW5vbmNlMTI=\",\"now\":2000000000}"
                } else {
                    "{\"receipt\":\"20330518-0123456789abcdef\"}"
                };
                let code = if head.starts_with("POST /v1/challenge ") { "200 OK" } else { "202 Accepted" };
                write!(s, "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
                seen.push((head, body));
            }
            seen
        });
        let f = d.join("crash-1.txt");
        std::fs::write(&f, crash_text("boom", "src/main.rs:9:9", "0: main", "a line")).unwrap();
        let receipt = send_crash_to(&server, &d.join("key.dpapi"), &f).unwrap();
        assert_eq!(receipt, "20330518-0123456789abcdef");
        assert!(!f.exists(), "sent crash files are removed");
        let seen = handle.join().unwrap();
        let key = Key::load_or_make(&d.join("key.dpapi")).unwrap();
        assert_eq!(String::from_utf8(seen[0].1.clone()).unwrap(), format!("{{\"key\":\"{}\"}}", key.public()));
        let (head, body) = &seen[1];
        assert!(head.starts_with("POST /v2/submit/crash HTTP/1.1"), "{head}");
        assert!(head.contains("Content-Type: application/vnd.hails.package+json"), "{head}");
        assert!(!head.to_ascii_lowercase().contains("transfer-encoding"), "{head}");
        let sig = head.lines().find_map(|l| l.strip_prefix("X-NM-Signature: ")).unwrap();
        assert!(verify(&key.point, body, sig));
        let text = String::from_utf8(body.clone()).unwrap();
        assert!(text.starts_with(&format!("{{\"v\":2,\"kind\":\"crash\",\"app\":\"kitten-assistant\",\"version\":\"{}\",\"key\":\"{}\",\"nonce\":\"bm9uY2Vub25jZW5vbmNlbm9uY2Vub25jZW5vbmNlMTI=\",\"created\":20000000", version(), key.public())), "{text}");
        assert!(text.contains("\"summary\":\"boom at src/main.rs:9:9\""), "{text}");
        assert!(body.len() >= 512, "{text}");
        drop(key);
        let _ = std::fs::remove_dir_all(&d);
    }
}

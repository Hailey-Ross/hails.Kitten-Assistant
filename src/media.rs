//! What is playing (right-click > Extras > Now playing): the song, artist, album and time Windows shows in its media controls
//! (Spotify, a browser tab, the Media Player...), read on a thread of its own every 3 seconds. Nothing while paused.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static NOW: Mutex<Option<Track>> = Mutex::new(None);
static STARTED: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);

/// Start or stop looking. The thread starts the first time and then only sleeps while off.
pub fn set(on: bool) {
    ON.store(on, Ordering::SeqCst);
    if !on {
        *NOW.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    if on && !STARTED.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            // WinRT on this thread, multithreaded
            unsafe {
                let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
            }
            let mut logged = false;
            // asked for once and kept: Windows' list of media sessions
            let mut manager = None;
            loop {
                if ON.load(Ordering::SeqCst) {
                    let found = match look(&mut manager) {
                        Ok(v) => v,
                        Err(e) => {
                            manager = None;
                            if !logged {
                                crate::log(&format!("now playing: {e}"));
                                logged = true;
                            }
                            None
                        }
                    };
                    if ON.load(Ordering::SeqCst) {
                        *NOW.lock().unwrap_or_else(|e| e.into_inner()) = found;
                    }
                }
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        });
    }
}

/// The song playing, as Windows' media controls show it.
#[derive(Clone)]
pub struct Track {
    pub title: String,
    /// may be empty
    pub artist: String,
    /// may be empty
    pub album: String,
    /// seconds into the song when it was read (at `read`), and its length (0 = not known)
    pub pos: f32,
    pub len: f32,
    pub read: std::time::Instant,
    /// the playing app's id ("Spotify.exe"), for the analyzer to listen to
    pub app: String,
}

/// The song while one plays; nothing while paused or stopped.
pub fn now() -> Option<Track> {
    NOW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

type Manager = windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;

fn look(cached: &mut Option<Manager>) -> windows::core::Result<Option<Track>> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    if cached.is_none() {
        *cached = Some(Manager::RequestAsync()?.join()?);
    }
    let Some(manager) = cached.as_ref() else { return Ok(None) };
    let Ok(session) = manager.GetCurrentSession() else { return Ok(None) };
    let info = session.GetPlaybackInfo()?;
    if info.PlaybackStatus()? != Status::Playing {
        return Ok(None);
    }
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let text = |r: windows::core::Result<windows::core::HSTRING>| r.map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
    let title = text(props.Title());
    if title.is_empty() {
        return Ok(None);
    }
    // the position is as of the player's last report: add the time since, while it plays
    let (mut pos, mut len) = (0.0, 0.0);
    if let Ok(tl) = session.GetTimelineProperties() {
        let secs = |d: i64| d as f64 / 1e7;
        let start = tl.StartTime().map(|d| secs(d.Duration)).unwrap_or(0.0);
        let end = tl.EndTime().map(|d| secs(d.Duration)).unwrap_or(0.0);
        let at = tl.Position().map(|d| secs(d.Duration)).unwrap_or(0.0);
        let since = tl.LastUpdatedTime().map(|d| (now_filetime() - d.UniversalTime) as f64 / 1e7).unwrap_or(0.0);
        len = (end - start).max(0.0);
        pos = (at - start + since.clamp(0.0, 24.0 * 3600.0)).max(0.0);
        if len > 0.0 {
            pos = pos.min(len);
        }
    }
    Ok(Some(Track {
        title,
        artist: text(props.Artist()),
        album: text(props.AlbumTitle()),
        pos: pos as f32,
        len: len as f32,
        read: std::time::Instant::now(),
        app: session.SourceAppUserModelId().map(|s| s.to_string_lossy()).unwrap_or_default(),
    }))
}

/// Now, in 100 ns steps since 1601 (what WinRT's DateTime counts).
fn now_filetime() -> i64 {
    let mut ft = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime(&mut ft) };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}